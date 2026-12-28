//! Parsing of expressions.
use crate::parser::marker::CompletedMarker;
use crate::parser::{Context, Expected, Parser};
use lexer::TokenKind;
use syntax::SyntaxConstruct;

/// Binding power on the right of the operators of each level, from the loosest to the tightest.
/// On the left it's one less, so that they associate to the left.
/// See <https://docs.octave.org/v8.4.0/Operator-Precedence.html>.
const ASSIGN: u8 = 2;
const OR: u8 = 4;
const AND: u8 = 6;
const ELMT_OR: u8 = 8;
const ELMT_AND: u8 = 10;
const COMPARISON: u8 = 12;
const RANGE: u8 = 14;
const ADDITIVE: u8 = 16;
const MULTIPLICATIVE: u8 = 18;
const PREFIX: u8 = 20;
const POWER: u8 = 22;

/// Returns the binding powers of a binary operator to its left and right.
fn binding_power(operator: TokenKind) -> Option<(u8, u8)> {
    let level = match operator {
        // Assignment associates to the right
        TokenKind::Equals
        | TokenKind::PlusEquals
        | TokenKind::MinusEquals
        | TokenKind::AsteriskEquals
        | TokenKind::SlashEquals
        | TokenKind::ElmtMultEquals
        | TokenKind::ElmtDivEquals
        | TokenKind::ElmtPowEquals
        | TokenKind::PowEquals
        | TokenKind::OrEquals
        | TokenKind::AndEquals => return Some((ASSIGN, ASSIGN - 1)),
        TokenKind::Or => OR,
        TokenKind::And => AND,
        TokenKind::ElmtOr => ELMT_OR,
        TokenKind::ElmtAnd => ELMT_AND,
        TokenKind::EqualsEquals
        | TokenKind::NotEquals
        | TokenKind::TildeEquals
        | TokenKind::LessThan
        | TokenKind::GreaterThan
        | TokenKind::LessThanEquals
        | TokenKind::GreaterThanEquals => COMPARISON,
        TokenKind::Colon => RANGE,
        TokenKind::Plus | TokenKind::Minus => ADDITIVE,
        TokenKind::Asterisk
        | TokenKind::Slash
        | TokenKind::ElmtMult
        | TokenKind::ElmtDiv
        | TokenKind::LeftDiv
        | TokenKind::ElmtLeftDiv => MULTIPLICATIVE,
        TokenKind::Caret | TokenKind::ElmtPow => POWER,
        _ => return None,
    };
    Some((level - 1, level))
}

#[inline]
pub(super) fn expr(p: &mut Parser) -> Option<CompletedMarker> {
    expr_binding_power(p, 0)
}

/// Parses what a `for` loop iterates over: `i = 1:10`, optionally in parentheses. In a `parfor`
/// they can also have the maximum number of workers.
pub(super) fn for_header(p: &mut Parser) {
    if p.peek() != Some(TokenKind::LParen) {
        expr(p);
        return;
    }

    let m = p.start();
    p.bump();
    p.with_context(Context::Index, |p| {
        expr(p);
        if p.at(TokenKind::Comma) {
            p.bump();
            expr(p);
        }
        p.expect(TokenKind::RParen);
    });
    m.complete(p, SyntaxConstruct::ParenExpr.into());
}

/// Parses a node made of a single token.
fn leaf(p: &mut Parser, construct: SyntaxConstruct) -> CompletedMarker {
    let m = p.start();
    p.bump();
    m.complete(p, construct.into())
}

/// Parses an identifier, along with its arguments if it's a command.
fn variable_ref(p: &mut Parser) -> CompletedMarker {
    let m = p.start();
    p.bump();
    if p.peek() != Some(TokenKind::CommandArg) {
        return m.complete(p, SyntaxConstruct::VariableRef.into());
    }
    while p.peek() == Some(TokenKind::CommandArg) {
        p.bump();
    }
    m.complete(p, SyntaxConstruct::CommandExpr.into())
}

fn prefix_expr(p: &mut Parser, minimum_binding_power: u8) -> CompletedMarker {
    let m = p.start();
    p.bump();
    // An exponent can have a sign: `2^-1^2` is `(2^-1)^2`
    expr_binding_power(p, PREFIX.max(minimum_binding_power));
    m.complete(p, SyntaxConstruct::PrefixExpr.into())
}

fn paren_expr(p: &mut Parser) -> CompletedMarker {
    let m = p.start();
    p.bump();
    p.with_context(Context::Index, |p| {
        expr(p);
        p.expect(TokenKind::RParen);
    });
    m.complete(p, SyntaxConstruct::ParenExpr.into())
}

/// Parses `[...]` or `{...}`. Commas, semicolons, newlines and whitespace separate the elements.
fn matrix_expr(p: &mut Parser, close: TokenKind, construct: SyntaxConstruct) -> CompletedMarker {
    let m = p.start();
    p.bump();

    p.with_context(Context::Matrix, |p| {
        let mut after_comma = false;
        while !p.at(close) && !p.at_end() {
            let position = p.position();
            match p.peek() {
                Some(TokenKind::Semicolon) => {
                    p.bump();
                    after_comma = false;
                }
                Some(TokenKind::Comma) if !after_comma => {
                    p.bump();
                    after_comma = true;
                }
                _ => {
                    p.start_line();
                    argument(p, close);
                    after_comma = false;
                    if !p.space_before() && !at_separator(p, close) {
                        p.expecting(TokenKind::Comma);
                        p.expecting(close);
                        p.error();
                    }
                }
            }
            if p.position() == position {
                // The error has already been reported
                if p.peek() != Some(TokenKind::Comma) {
                    return;
                }
                p.skip();
            }
        }
        p.expect(close);
    });

    m.complete(p, construct.into())
}

fn at_separator(p: &mut Parser, close: TokenKind) -> bool {
    p.peek()
        .is_none_or(|kind| kind == close || matches!(kind, TokenKind::Comma | TokenKind::Semicolon))
}

/// Parses comma-separated arguments and the delimiters around them.
pub(super) fn arguments(p: &mut Parser, close: TokenKind) {
    p.bump();
    p.with_context(Context::Index, |p| {
        if p.at(close) {
            p.bump();
            return;
        }
        loop {
            argument(p, close);
            if !p.at(TokenKind::Comma) {
                break;
            }
            p.bump();
        }
        p.expect(close);
    });
}

fn argument(p: &mut Parser, close: TokenKind) {
    let is_whole_argument =
        matches!(p.peek_second(), Some(TokenKind::Comma)) || p.peek_second() == Some(close);
    if is_whole_argument && p.peek() == Some(TokenKind::Colon) {
        leaf(p, SyntaxConstruct::MagicColon);
    } else {
        expr(p);
    }
}

/// Parses `@name` or `@(parameters) body`.
fn function_handle(p: &mut Parser) -> CompletedMarker {
    let m = p.start();
    p.bump();

    if p.at(TokenKind::LParen) {
        let params = p.start();
        arguments(p, TokenKind::RParen);
        params.complete(p, SyntaxConstruct::ParamList.into());

        // Whitespace doesn't separate elements in here
        let context = match p.context() {
            Context::Matrix => Context::Statement,
            other => other,
        };
        p.with_context(context, expr);
        return m.complete(p, SyntaxConstruct::AnonFn.into());
    }

    dotted_name(p);
    m.complete(p, SyntaxConstruct::FnHandle.into())
}

/// Parses the name of a function or class, which may be in a package: `package.name`.
pub(super) fn dotted_name(p: &mut Parser) {
    p.expect(TokenKind::Identifier);
    while p.peek() == Some(TokenKind::Dot) && p.peek_second() == Some(TokenKind::Identifier) {
        p.bump();
        p.bump();
    }
}

fn lhs(p: &mut Parser, minimum_binding_power: u8) -> Option<CompletedMarker> {
    p.expecting(Expected::Expression);
    if p.at_line_end() {
        p.error();
        return None;
    }

    let cm = match p.peek() {
        Some(TokenKind::Number) => leaf(p, SyntaxConstruct::Literal),
        Some(TokenKind::String) => leaf(p, SyntaxConstruct::StringLiteral),
        Some(TokenKind::EndIndex) => leaf(p, SyntaxConstruct::MagicEnd),
        Some(TokenKind::Identifier) => variable_ref(p),
        Some(TokenKind::Tilde)
            if matches!(
                p.peek_second(),
                Some(TokenKind::Comma | TokenKind::RBracket | TokenKind::RParen)
            ) =>
        {
            leaf(p, SyntaxConstruct::Placeholder)
        }
        Some(
            TokenKind::Minus
            | TokenKind::Plus
            | TokenKind::Not
            | TokenKind::Tilde
            | TokenKind::PlusPlus
            | TokenKind::MinusMinus,
        ) => prefix_expr(p, minimum_binding_power),
        Some(TokenKind::LParen) => paren_expr(p),
        Some(TokenKind::LBracket) => {
            matrix_expr(p, TokenKind::RBracket, SyntaxConstruct::MatrixExpr)
        }
        Some(TokenKind::LBrace) => matrix_expr(p, TokenKind::RBrace, SyntaxConstruct::CellExpr),
        Some(TokenKind::At) => function_handle(p),
        Some(TokenKind::Question) => {
            let m = p.start();
            p.bump();
            dotted_name(p);
            m.complete(p, SyntaxConstruct::MetaclassQuery.into())
        }
        _ => {
            p.error();
            return None;
        }
    };

    Some(cm)
}

/// Parses an operator that comes after its operand, including calls, indexing and field access.
/// Returns the operand back if there is none.
fn postfix_expr(
    p: &mut Parser,
    lhs: CompletedMarker,
    minimum_binding_power: u8,
) -> Result<CompletedMarker, CompletedMarker> {
    let construct = match p.peek() {
        Some(TokenKind::LParen) => {
            let m = lhs.precede(p);
            arguments(p, TokenKind::RParen);
            return Ok(m.complete(p, SyntaxConstruct::CallExpr.into()));
        }
        Some(TokenKind::LBrace) => {
            let m = lhs.precede(p);
            arguments(p, TokenKind::RBrace);
            return Ok(m.complete(p, SyntaxConstruct::CellIndexExpr.into()));
        }
        Some(TokenKind::Dot) => {
            let m = lhs.precede(p);
            p.bump();
            if p.at_line_end() {
                p.expecting(TokenKind::Identifier);
                p.error();
            } else if p.at(TokenKind::LParen) {
                paren_expr(p);
            } else {
                p.expect(TokenKind::Identifier);
            }
            return Ok(m.complete(p, SyntaxConstruct::FieldExpr.into()));
        }
        Some(TokenKind::At) if !p.space_before() => {
            let m = lhs.precede(p);
            p.bump();
            dotted_name(p);
            return Ok(m.complete(p, SyntaxConstruct::SuperclassRef.into()));
        }
        // These bind as tightly as powers: `a^b'` is `(a^b)'`
        Some(
            TokenKind::Transpose
            | TokenKind::ElmtTranspose
            | TokenKind::PlusPlus
            | TokenKind::MinusMinus,
        ) if minimum_binding_power < POWER => SyntaxConstruct::PostfixExpr,
        _ => return Err(lhs),
    };

    let m = lhs.precede(p);
    p.bump();
    Ok(m.complete(p, construct.into()))
}

fn expr_binding_power(p: &mut Parser, minimum_binding_power: u8) -> Option<CompletedMarker> {
    p.nested(|p| operators(p, minimum_binding_power))
}

/// Parses an operand and all the operators after it that bind tightly enough.
fn operators(p: &mut Parser, minimum_binding_power: u8) -> Option<CompletedMarker> {
    let mut lhs = lhs(p, minimum_binding_power)?;

    while !p.at_line_end() && !p.at_new_element() {
        if p.is_too_tall() {
            p.expecting(Expected::LessNesting);
            break;
        }

        lhs = match postfix_expr(p, lhs, minimum_binding_power) {
            Ok(postfix) => {
                lhs = postfix;
                continue;
            }
            Err(lhs) => lhs,
        };

        let Some((left_binding_power, right_binding_power)) = p.peek().and_then(binding_power)
        else {
            // We're not at an operator; we don't know what to do next, so we return and let the
            // caller decide.
            break;
        };
        if left_binding_power < minimum_binding_power {
            break;
        }
        p.bump();

        let m = lhs.precede(p);
        let parsed_rhs = expr_binding_power(p, right_binding_power).is_some();
        lhs = m.complete(p, SyntaxConstruct::InfixExpr.into());

        if !parsed_rhs {
            break;
        }
    }

    Some(lhs)
}

#[cfg(test)]
mod tests {
    use crate::check;
    use expect_test::expect;

    #[test]
    fn parse_identifier() {
        check(
            "hello",
            expect![[r#"
                Root@0..5
                  VariableRef@0..5
                    Identifier@0..5 "hello""#]],
        );
    }

    #[test]
    fn parse_number() {
        check(
            "123",
            expect![[r#"
                Root@0..3
                  Literal@0..3
                    Number@0..3 "123""#]],
        );
    }

    #[test]
    fn parse_simple_binary_expression() {
        check(
            "1+2",
            expect![[r#"
                Root@0..3
                  InfixExpr@0..3
                    Literal@0..1
                      Number@0..1 "1"
                    Plus@1..2 "+"
                    Literal@2..3
                      Number@2..3 "2""#]],
        );
    }

    #[test]
    fn parse_left_associative_binary_expression() {
        check(
            "1+2+3+4",
            expect![[r#"
                Root@0..7
                  InfixExpr@0..7
                    InfixExpr@0..5
                      InfixExpr@0..3
                        Literal@0..1
                          Number@0..1 "1"
                        Plus@1..2 "+"
                        Literal@2..3
                          Number@2..3 "2"
                      Plus@3..4 "+"
                      Literal@4..5
                        Number@4..5 "3"
                    Plus@5..6 "+"
                    Literal@6..7
                      Number@6..7 "4""#]],
        );
    }

    #[test]
    fn parse_binary_expression_with_mixed_binding_power() {
        check(
            "1+2*3-4",
            expect![[r#"
                Root@0..7
                  InfixExpr@0..7
                    InfixExpr@0..5
                      Literal@0..1
                        Number@0..1 "1"
                      Plus@1..2 "+"
                      InfixExpr@2..5
                        Literal@2..3
                          Number@2..3 "2"
                        Asterisk@3..4 "*"
                        Literal@4..5
                          Number@4..5 "3"
                    Minus@5..6 "-"
                    Literal@6..7
                      Number@6..7 "4""#]],
        );
    }

    #[test]
    fn parse_negation() {
        check(
            "-1",
            expect![[r#"
                Root@0..2
                  PrefixExpr@0..2
                    Minus@0..1 "-"
                    Literal@1..2
                      Number@1..2 "1""#]],
        );
    }

    #[test]
    fn negation_has_higher_binding_power_than_infix_operators() {
        check(
            "-20+20",
            expect![[r#"
                Root@0..6
                  InfixExpr@0..6
                    PrefixExpr@0..3
                      Minus@0..1 "-"
                      Literal@1..3
                        Number@1..3 "20"
                    Plus@3..4 "+"
                    Literal@4..6
                      Number@4..6 "20""#]],
        );
    }

    #[test]
    fn parse_nested_parentheses() {
        check(
            "((((((10))))))",
            expect![[r#"
                Root@0..14
                  ParenExpr@0..14
                    LParen@0..1 "("
                    ParenExpr@1..13
                      LParen@1..2 "("
                      ParenExpr@2..12
                        LParen@2..3 "("
                        ParenExpr@3..11
                          LParen@3..4 "("
                          ParenExpr@4..10
                            LParen@4..5 "("
                            ParenExpr@5..9
                              LParen@5..6 "("
                              Literal@6..8
                                Number@6..8 "10"
                              RParen@8..9 ")"
                            RParen@9..10 ")"
                          RParen@10..11 ")"
                        RParen@11..12 ")"
                      RParen@12..13 ")"
                    RParen@13..14 ")""#]],
        );
    }

    #[test]
    fn parentheses_affect_precedence() {
        check(
            "5*(2+1)",
            expect![[r#"
                Root@0..7
                  InfixExpr@0..7
                    Literal@0..1
                      Number@0..1 "5"
                    Asterisk@1..2 "*"
                    ParenExpr@2..7
                      LParen@2..3 "("
                      InfixExpr@3..6
                        Literal@3..4
                          Number@3..4 "2"
                        Plus@4..5 "+"
                        Literal@5..6
                          Number@5..6 "1"
                      RParen@6..7 ")""#]],
        );
    }

    #[test]
    fn parse_number_preceded_by_whitespace() {
        check(
            "   9876",
            expect![[r#"
                Root@0..7
                  Whitespace@0..3 "   "
                  Literal@3..7
                    Number@3..7 "9876""#]],
        );
    }

    #[test]
    fn parse_number_followed_by_whitespace() {
        check(
            "999   ",
            expect![[r#"
                Root@0..6
                  Literal@0..6
                    Number@0..3 "999"
                    Whitespace@3..6 "   ""#]],
        );
    }

    #[test]
    fn parse_number_surrounded_by_whitespace() {
        check(
            " 123     ",
            expect![[r#"
                Root@0..9
                  Whitespace@0..1 " "
                  Literal@1..9
                    Number@1..4 "123"
                    Whitespace@4..9 "     ""#]],
        );
    }

    #[test]
    fn parse_binary_expression_with_whitespace() {
        check(
            " 1 +   2* 3 ",
            expect![[r#"
                Root@0..12
                  Whitespace@0..1 " "
                  InfixExpr@1..12
                    Literal@1..3
                      Number@1..2 "1"
                      Whitespace@2..3 " "
                    Plus@3..4 "+"
                    Whitespace@4..7 "   "
                    InfixExpr@7..12
                      Literal@7..8
                        Number@7..8 "2"
                      Asterisk@8..9 "*"
                      Whitespace@9..10 " "
                      Literal@10..12
                        Number@10..11 "3"
                        Whitespace@11..12 " ""#]],
        );
    }

    #[test]
    fn parse_binary_expression_followed_by_comments() {
        check(
            "1 + 1+ 10 # Add ten",
            expect![[r##"
Root@0..19
  InfixExpr@0..19
    InfixExpr@0..5
      Literal@0..2
        Number@0..1 "1"
        Whitespace@1..2 " "
      Plus@2..3 "+"
      Whitespace@3..4 " "
      Literal@4..5
        Number@4..5 "1"
    Plus@5..6 "+"
    Whitespace@6..7 " "
    Literal@7..19
      Number@7..9 "10"
      Whitespace@9..10 " "
      Comment@10..19 "# Add ten""##]],
        );
    }

    #[test]
    fn parse_unclosed_parentheses() {
        check(
            "(foo",
            expect![[r#"
                Root@0..4
                  ParenExpr@0..4
                    LParen@0..1 "("
                    VariableRef@1..4
                      Identifier@1..4 "foo"
                error at 1..4: expected ')'"#]],
        );
    }

    //     #[test]
    //     fn parse_whitespace_and_identifier() {
    //         check(
    //             "he + llo ",
    //             expect![[r#"
    // Root@0..7
    //   Identifier@0..2 "he"
    //   Whitespace@2..3 " "
    //   Identifier@3..6 "llo""#]],
    //         );
    //     }

    #[test]
    fn do_not_parse_operator_if_gettting_rhs_failed() {
        check(
            "(1+",
            expect![[r#"
                Root@0..3
                  ParenExpr@0..3
                    LParen@0..1 "("
                    InfixExpr@1..3
                      Literal@1..2
                        Number@1..2 "1"
                      Plus@2..3 "+"
                error at 2..3: expected expression"#]],
        );
    }

    #[test]
    fn parse_elementwise_mult() {
        check(
            "1 .* 2",
            expect![[r#"
Root@0..6
  InfixExpr@0..6
    Literal@0..2
      Number@0..1 "1"
      Whitespace@1..2 " "
    ElmtMult@2..4 ".*"
    Whitespace@4..5 " "
    Literal@5..6
      Number@5..6 "2""#]],
        );
    }

    #[test]
    fn parse_elementwise_div() {
        check(
            "1 ./ 2",
            expect![[r#"
Root@0..6
  InfixExpr@0..6
    Literal@0..2
      Number@0..1 "1"
      Whitespace@1..2 " "
    ElmtDiv@2..4 "./"
    Whitespace@4..5 " "
    Literal@5..6
      Number@5..6 "2""#]],
        );
    }

    #[test]
    fn parse_elementwise_pow() {
        check(
            "1 .^ 2",
            expect![[r#"
Root@0..6
  InfixExpr@0..6
    Literal@0..2
      Number@0..1 "1"
      Whitespace@1..2 " "
    ElmtPow@2..4 ".^"
    Whitespace@4..5 " "
    Literal@5..6
      Number@5..6 "2""#]],
        );
    }

    #[test]
    fn parse_power_left_assoc() {
        check(
            "1^2^3",
            expect![[r#"
                Root@0..5
                  InfixExpr@0..5
                    InfixExpr@0..3
                      Literal@0..1
                        Number@0..1 "1"
                      Caret@1..2 "^"
                      Literal@2..3
                        Number@2..3 "2"
                    Caret@3..4 "^"
                    Literal@4..5
                      Number@4..5 "3""#]],
        );
    }

    #[test]
    fn parse_assignment_right_assoc() {
        check(
            "a = b = c",
            expect![[r#"
Root@0..9
  InfixExpr@0..9
    VariableRef@0..2
      Identifier@0..1 "a"
      Whitespace@1..2 " "
    Equals@2..3 "="
    Whitespace@3..4 " "
    InfixExpr@4..9
      VariableRef@4..6
        Identifier@4..5 "b"
        Whitespace@5..6 " "
      Equals@6..7 "="
      Whitespace@7..8 " "
      VariableRef@8..9
        Identifier@8..9 "c""#]],
        );
    }

    #[test]
    fn parse_equality() {
        check(
            "1 == 2",
            expect![[r#"
Root@0..6
  InfixExpr@0..6
    Literal@0..2
      Number@0..1 "1"
      Whitespace@1..2 " "
    EqualsEquals@2..4 "=="
    Whitespace@4..5 " "
    Literal@5..6
      Number@5..6 "2""#]],
        );
    }

    #[test]
    fn parse_not_equals() {
        check(
            "1 ~= 2",
            expect![[r#"
Root@0..6
  InfixExpr@0..6
    Literal@0..2
      Number@0..1 "1"
      Whitespace@1..2 " "
    TildeEquals@2..4 "~="
    Whitespace@4..5 " "
    Literal@5..6
      Number@5..6 "2""#]],
        );
    }

    #[test]
    fn parse_logical_and() {
        check(
            "1 && 2",
            expect![[r#"
            Root@0..6
              InfixExpr@0..6
                Literal@0..2
                  Number@0..1 "1"
                  Whitespace@1..2 " "
                And@2..4 "&&"
                Whitespace@4..5 " "
                Literal@5..6
                  Number@5..6 "2""#]],
        );
    }

    #[test]
    fn parse_transpose() {
        check(
            "a'",
            expect![[r#"
Root@0..2
  PostfixExpr@0..2
    VariableRef@0..1
      Identifier@0..1 "a"
    Transpose@1..2 "'""#]],
        );
    }

    #[test]
    fn parse_elmt_transpose() {
        check(
            "a.'",
            expect![[r#"
Root@0..3
  PostfixExpr@0..3
    VariableRef@0..1
      Identifier@0..1 "a"
    ElmtTranspose@1..3 ".'""#]],
        );
    }

    #[test]
    fn parse_range() {
        check(
            "1:10",
            expect![[r#"
Root@0..4
  InfixExpr@0..4
    Literal@0..1
      Number@0..1 "1"
    Colon@1..2 ":"
    Literal@2..4
      Number@2..4 "10""#]],
        );
    }

    #[test]
    fn parse_not_prefix() {
        check(
            "!1",
            expect![[r#"
Root@0..2
  PrefixExpr@0..2
    Not@0..1 "!"
    Literal@1..2
      Number@1..2 "1""#]],
        );
    }

    #[test]
    fn parse_tilde_prefix() {
        check(
            "~1",
            expect![[r#"
Root@0..2
  PrefixExpr@0..2
    Tilde@0..1 "~"
    Literal@1..2
      Number@1..2 "1""#]],
        );
    }

    #[test]
    fn parse_power_over_add_precedence() {
        check(
            "a ^ b + c",
            expect![[r#"
            Root@0..9
              InfixExpr@0..9
                InfixExpr@0..6
                  VariableRef@0..2
                    Identifier@0..1 "a"
                    Whitespace@1..2 " "
                  Caret@2..3 "^"
                  Whitespace@3..4 " "
                  VariableRef@4..6
                    Identifier@4..5 "b"
                    Whitespace@5..6 " "
                Plus@6..7 "+"
                Whitespace@7..8 " "
                VariableRef@8..9
                  Identifier@8..9 "c""#]],
        );
    }

    #[test]
    fn parse_empty_matrix() {
        check(
            "[]",
            expect![[r#"
Root@0..2
  MatrixExpr@0..2
    LBracket@0..1 "["
    RBracket@1..2 "]""#]],
        );
    }

    #[test]
    fn parse_single_element_matrix() {
        check(
            "[1]",
            expect![[r#"
Root@0..3
  MatrixExpr@0..3
    LBracket@0..1 "["
    Literal@1..2
      Number@1..2 "1"
    RBracket@2..3 "]""#]],
        );
    }

    #[test]
    fn parse_matrix_two_elements() {
        check(
            "[1, 2]",
            expect![[r#"
            Root@0..6
              MatrixExpr@0..6
                LBracket@0..1 "["
                Literal@1..2
                  Number@1..2 "1"
                Comma@2..3 ","
                Whitespace@3..4 " "
                Literal@4..5
                  Number@4..5 "2"
                RBracket@5..6 "]""#]],
        );
    }

    #[test]
    fn parse_matrix_two_rows() {
        check(
            "[1; 2]",
            expect![[r#"
Root@0..6
  MatrixExpr@0..6
    LBracket@0..1 "["
    Literal@1..2
      Number@1..2 "1"
    Semicolon@2..3 ";"
    Whitespace@3..4 " "
    Literal@4..5
      Number@4..5 "2"
    RBracket@5..6 "]""#]],
        );
    }

    #[test]
    fn parse_call_no_args() {
        check(
            "f()",
            expect![[r#"
Root@0..3
  CallExpr@0..3
    VariableRef@0..1
      Identifier@0..1 "f"
    LParen@1..2 "("
    RParen@2..3 ")""#]],
        );
    }

    #[test]
    fn parse_call_one_arg() {
        check(
            "f(1)",
            expect![[r#"
Root@0..4
  CallExpr@0..4
    VariableRef@0..1
      Identifier@0..1 "f"
    LParen@1..2 "("
    Literal@2..3
      Number@2..3 "1"
    RParen@3..4 ")""#]],
        );
    }

    #[test]
    fn parse_call_two_args() {
        check(
            "f(1, 2)",
            expect![[r#"
Root@0..7
  CallExpr@0..7
    VariableRef@0..1
      Identifier@0..1 "f"
    LParen@1..2 "("
    Literal@2..3
      Number@2..3 "1"
    Comma@3..4 ","
    Whitespace@4..5 " "
    Literal@5..6
      Number@5..6 "2"
    RParen@6..7 ")""#]],
        );
    }

    #[test]
    fn parse_nested_calls() {
        check(
            "f(g(1))",
            expect![[r#"
            Root@0..7
              CallExpr@0..7
                VariableRef@0..1
                  Identifier@0..1 "f"
                LParen@1..2 "("
                CallExpr@2..6
                  VariableRef@2..3
                    Identifier@2..3 "g"
                  LParen@3..4 "("
                  Literal@4..5
                    Number@4..5 "1"
                  RParen@5..6 ")"
                RParen@6..7 ")""#]],
        );
    }

    #[test]
    fn parse_expression_followed_by_parens_is_call() {
        // (1+2)(3) — LHS is a ParenExpr, then parenthesized args
        check(
            "(1+2)(3)",
            expect![[r#"
            Root@0..8
              CallExpr@0..8
                ParenExpr@0..5
                  LParen@0..1 "("
                  InfixExpr@1..4
                    Literal@1..2
                      Number@1..2 "1"
                    Plus@2..3 "+"
                    Literal@3..4
                      Number@3..4 "2"
                  RParen@4..5 ")"
                LParen@5..6 "("
                Literal@6..7
                  Number@6..7 "3"
                RParen@7..8 ")""#]],
        );
    }

    #[test]
    fn parse_string_literal() {
        check(
            "'hello'",
            expect![[r#"
                Root@0..7
                  StringLiteral@0..7
                    String@0..7 "'hello'""#]],
        );
    }

    #[test]
    fn parse_string_empty() {
        check(
            "''",
            expect![[r#"
                Root@0..2
                  StringLiteral@0..2
                    String@0..2 "''""#]],
        );
    }

    #[test]
    fn parse_string_escaped_quote() {
        check(
            "'it''s'",
            expect![[r#"
                Root@0..7
                  StringLiteral@0..7
                    String@0..7 "'it''s'""#]],
        );
    }

    #[test]
    fn parse_string_unclosed() {
        check(
            "'hello",
            expect![[r#"
                Root@0..6
                  StringLiteral@0..6
                    String@0..6 "'hello""#]],
        );
    }

    #[test]
    fn parse_string_in_matrix() {
        check(
            "['a', 'b']",
            expect![[r#"
                Root@0..10
                  MatrixExpr@0..10
                    LBracket@0..1 "["
                    StringLiteral@1..4
                      String@1..4 "'a'"
                    Comma@4..5 ","
                    Whitespace@5..6 " "
                    StringLiteral@6..9
                      String@6..9 "'b'"
                    RBracket@9..10 "]""#]],
        );
    }
}
