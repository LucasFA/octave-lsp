use logos::Logos;
use num_enum::{IntoPrimitive, TryFromPrimitive};
use std::fmt;
use strum_macros::EnumCount;

/// The kind of a token produced by the lexer.
/// It is called this for consistency with Rowan, the parsing library.
#[derive(
    Logos,
    Debug,
    Copy,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    IntoPrimitive,
    TryFromPrimitive,
    EnumCount,
)]
#[cfg_attr(test, derive(strum_macros::EnumIter))]
#[repr(u8)]
pub enum TokenKind {
    #[regex("[#%].*")]
    Comment,

    /// A block comment. `Lexer` builds it, because the delimiters nest and must be alone on their line.
    BlockComment,

    /// `...` and everything after it, up to and including the end of the line.
    #[regex(r"\.\.\.[^\n]*\n?")]
    Continuation,

    #[token(";")]
    Semicolon,

    #[token("\n")]
    Newline,

    #[regex("[ \r\t]+")]
    Whitespace,

    // Refer to https://docs.octave.org/v7.3.0/Keywords.html
    // for a list of reserved keywords
    #[token("function")]
    FnKw,
    #[token("endfunction")]
    EndFnKw,
    #[token("if")]
    IfKw,
    #[token("elseif")]
    ElseIfKw,
    #[token("else")]
    ElseKw,
    #[token("endif")]
    EndIfKw,
    #[token("switch")]
    SwitchKw,
    #[token("case")]
    CaseKw,
    #[token("otherwise")]
    OtherwiseKw,
    #[token("endswitch")]
    EndSwitchKw,
    #[token("while")]
    WhileKw,
    #[token("endwhile")]
    EndWhileKw,
    #[token("do")]
    DoKw,
    #[token("until")]
    UntilKw,
    #[token("for")]
    ForKw,
    #[token("endfor")]
    EndForKw,
    #[token("break")]
    BreakKw,
    #[token("continue")]
    ContinueKw,
    #[token("unwind_protect")]
    UnwindProtectKw,
    #[token("unwind_protect_cleanup")]
    UnwindProtectCleanupKw,
    #[token("end_unwind_protect")]
    EndUnwindProtectKw,
    #[token("try")]
    TryKw,
    #[token("catch")]
    CatchKw,
    #[token("end_try_catch")]
    EndTryKw,
    #[token("endparfor")]
    EndParForKw,
    #[token("parfor")]
    ParForKw,
    #[token("spmd")]
    SpmdKw,
    #[token("endspmd")]
    EndSpmdKw,
    #[token("return")]
    ReturnKw,
    #[token("global")]
    GlobalKw,
    #[token("persistent")]
    PersistentKw,
    #[token("classdef")]
    ClassdefKw,
    #[token("endclassdef")]
    EndClassdefKw,
    #[token("endproperties")]
    EndPropertiesKw,
    #[token("endmethods")]
    EndMethodsKw,
    #[token("endevents")]
    EndEventsKw,
    #[token("endenumeration")]
    EndEnumerationKw,
    #[token("end")]
    EndKw,

    /// `end` used as an index, as in `x(end)`. Produced by `Lexer`, which tracks the nesting.
    EndIndex,

    // Operators
    #[token("+")]
    Plus,
    #[token("-")]
    Minus,
    #[token("*")]
    Asterisk,
    #[token(".*")]
    ElmtMult,
    #[token("/")]
    Slash,
    #[token("./")]
    ElmtDiv,
    #[token(r"\")]
    LeftDiv,
    #[token(r".\")]
    ElmtLeftDiv,
    #[token("^")]
    #[token("**")]
    Caret,
    #[token(".^")]
    #[token(".**")]
    ElmtPow,
    #[token("++")]
    PlusPlus,
    #[token("--")]
    MinusMinus,
    #[token("'")]
    Transpose,
    #[token(".'")]
    ElmtTranspose,
    #[token("!")]
    Not,
    #[token("~=")]
    TildeEquals,
    #[token("~")]
    Tilde,
    #[token("@")]
    At,
    #[token("?")]
    Question,
    #[token("&&")]
    And,
    #[token("||")]
    Or,
    #[token("&")]
    ElmtAnd,
    #[token("|")]
    ElmtOr,
    #[token("==")]
    EqualsEquals,
    #[token("!=")]
    NotEquals,
    #[token("<")]
    LessThan,
    #[token(">")]
    GreaterThan,
    #[token("<=")]
    LessThanEquals,
    #[token(">=")]
    GreaterThanEquals,
    #[token("=")]
    Equals,

    // Compound assignment
    #[token("+=")]
    PlusEquals,
    #[token("-=")]
    MinusEquals,
    #[token("*=")]
    AsteriskEquals,
    #[token("/=")]
    SlashEquals,
    #[token(".*=")]
    ElmtMultEquals,
    #[token("./=")]
    ElmtDivEquals,
    #[token(".^=")]
    ElmtPowEquals,
    #[token("^=")]
    PowEquals,
    #[token("|=")]
    OrEquals,
    #[token("&=")]
    AndEquals,

    #[token(":")]
    Colon,

    #[token(",")]
    Comma,

    #[token("{")]
    LBrace,
    #[token("}")]
    RBrace,

    #[token("[")]
    LBracket,
    #[token("]")]
    RBracket,

    #[token("(")]
    LParen,
    #[token(")")]
    RParen,

    // The name of a variable must be a sequence of letters, digits and underscores, but it may not begin with a digit.
    #[regex("[a-zA-Z_][a-zA-Z0-9_]*")]
    Identifier,
    /// A decimal, hexadecimal or binary number.
    /// Logos only matches the start, `Lexer` finds the end, since `1./x` is `1 ./ x`.
    #[regex(r"\.?[0-9]")]
    Number,

    /// Field access, as in `s.a`.
    #[token(".")]
    Dot,

    /// A whole string literal, quotes included. The first character tells which kind it is.
    /// Logos only matches the opening quote, `Lexer` finds the end.
    #[token("\"")]
    String,

    /// One word of a command syntax statement, as in `hold on`. Produced by `Lexer`.
    CommandArg,

    /// Text that is not valid Octave.
    Error,
}

impl TokenKind {
    #[must_use]
    pub fn is_trivia(self) -> bool {
        matches!(
            self,
            Self::Whitespace
                | Self::Newline
                | Self::Comment
                | Self::BlockComment
                | Self::Continuation
        )
    }
    #[must_use]
    pub fn is_keyword_statement(&self) -> bool {
        (TokenKind::FnKw..=TokenKind::EndKw).contains(self)
    }
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Whitespace => "whitespace",
            Self::FnKw => "'function'",
            Self::Identifier => "identifier",
            Self::Number => "number",
            Self::Plus => "'+'",
            Self::Minus => "'-'",
            Self::Asterisk => "'*'",
            Self::Slash => "'/'",
            Self::Equals => "'='",
            Self::LParen => "'('",
            Self::RParen => "')'",
            Self::LBrace => "'{'",
            Self::RBrace => "'}'",
            Self::Comment => "comment",
            Self::BlockComment => "block comment",
            Self::Continuation => "'...'",
            Self::Semicolon => "';'",
            Self::Colon => "':'",
            Self::Comma => "','",
            Self::Tilde => "'~'",
            Self::TildeEquals => "'~='",
            Self::At => "'@'",
            Self::Question => "'?'",
            Self::PlusEquals => "'+='",
            Self::MinusEquals => "'-='",
            Self::AsteriskEquals => "'*='",
            Self::SlashEquals => "'/='",
            Self::ElmtMultEquals => "'.*='",
            Self::ElmtDivEquals => "'./='",
            Self::ElmtPowEquals => "'.^='",
            Self::Newline => "newline",
            Self::LBracket => "'['",
            Self::RBracket => "']'",
            Self::ElmtMult => "'.*'",
            Self::ElmtDiv => "'./'",
            Self::LeftDiv => r"'\'",
            Self::ElmtLeftDiv => r"'.\'",
            Self::Caret => "'^'",
            Self::ElmtPow => "'.^'",
            Self::PlusPlus => "'++'",
            Self::MinusMinus => "'--'",
            Self::ElmtAnd => "'&'",
            Self::ElmtOr => "'|'",
            Self::PowEquals => "'^='",
            Self::OrEquals => "'|='",
            Self::AndEquals => "'&='",
            Self::Dot => "'.'",
            Self::String => "string",
            Self::CommandArg => "command argument",
            Self::Error => "invalid character",
            Self::Transpose => "''",
            Self::ElmtTranspose => "'.''",
            Self::Not => "'!'",
            Self::And => "'&&'",
            Self::Or => "'||'",
            Self::EqualsEquals => "'=='",
            Self::NotEquals => "'!='",
            Self::LessThan => "'<'",
            Self::GreaterThan => "'>'",
            Self::LessThanEquals => "'<='",
            Self::GreaterThanEquals => "'>='",
            Self::EndFnKw => "'endfunction'",
            Self::IfKw => "'if'",
            Self::ElseIfKw => "'elseif'",
            Self::ElseKw => "'else'",
            Self::EndIfKw => "'endif'",
            Self::SwitchKw => "'switch'",
            Self::CaseKw => "'case'",
            Self::OtherwiseKw => "'otherwise'",
            Self::EndSwitchKw => "'endswitch'",
            Self::WhileKw => "'while'",
            Self::EndWhileKw => "'endwhile'",
            Self::DoKw => "'do'",
            Self::UntilKw => "'until'",
            Self::ForKw => "'for'",
            Self::EndForKw => "'endfor'",
            Self::BreakKw => "'break'",
            Self::ContinueKw => "'continue'",
            Self::UnwindProtectKw => "'unwind_protect'",
            Self::UnwindProtectCleanupKw => "'unwind_protect_cleanup'",
            Self::EndUnwindProtectKw => "'end_unwind_protect'",
            Self::TryKw => "'try'",
            Self::CatchKw => "'catch'",
            Self::EndTryKw => "'end_try_catch'",
            Self::EndParForKw => "'endparfor'",
            Self::ParForKw => "'parfor'",
            Self::SpmdKw => "'spmd'",
            Self::EndSpmdKw => "'endspmd'",
            Self::ReturnKw => "'return'",
            Self::GlobalKw => "'global'",
            Self::PersistentKw => "'persistent'",
            Self::ClassdefKw => "'classdef'",
            Self::EndClassdefKw => "'endclassdef'",
            Self::EndPropertiesKw => "'endproperties'",
            Self::EndMethodsKw => "'endmethods'",
            Self::EndEventsKw => "'endevents'",
            Self::EndEnumerationKw => "'endenumeration'",
            Self::EndKw | Self::EndIndex => "'end'",
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use strum::IntoEnumIterator;

    use crate::{Lexer, TokenKind};

    fn check(input: &str, kind: TokenKind) {
        let mut lexer = Lexer::new(input);

        let token = lexer.next().unwrap();
        assert_eq!(token.kind, kind);
        assert_eq!(token.text, input);
    }

    #[test]
    fn lex_spaces() {
        check("   ", TokenKind::Whitespace);
    }

    #[test]
    fn lex_alphabetic_identifier() {
        check("abcd", TokenKind::Identifier);
    }

    #[test]
    fn lex_alphanumeric_identifier() {
        check("ab123cde456", TokenKind::Identifier);
    }

    #[test]
    fn lex_mixed_case_identifier() {
        check("ABCdef", TokenKind::Identifier);
    }

    #[test]
    fn lex_single_char_identifier() {
        check("x", TokenKind::Identifier);
    }

    #[test]
    fn lex_underscore_identifier() {
        // According to the GNU documentation,
        // Names that begin and end with two underscores are understood to be reserved for internal use by Octave. You should not use them in code you write, except to access Octave's documented internal variables and built-in symbolic constants.
        check("__x__", TokenKind::Identifier);
    }

    #[test]
    fn lex_number() {
        check("123456", TokenKind::Number);
    }

    #[test]
    fn lex_float() {
        check("123.456", TokenKind::Number);
    }

    #[test]
    fn lex_float2() {
        check(".456", TokenKind::Number);
    }

    #[test]
    fn lex_float_is_single_token() {
        let lexer = Lexer::new("123.456");
        let tokens: Vec<_> = lexer.collect();
        assert_eq!(tokens.len(), 1, "float should be a single token");
        assert_eq!(tokens[0].kind, TokenKind::Number);
        assert_eq!(tokens[0].text, "123.456");
    }

    #[test]
    fn lex_trailing_dot_float() {
        check("123.", TokenKind::Number);
    }

    #[test]
    fn bare_dot_not_a_number() {
        check(".", TokenKind::Dot);
    }

    #[test]
    fn lex_scientific_integer() {
        check("1e5", TokenKind::Number);
    }

    #[test]
    fn lex_scientific_negative_exponent() {
        check("1e-3", TokenKind::Number);
    }

    #[test]
    fn lex_scientific_float() {
        check("1.5e3", TokenKind::Number);
    }

    #[test]
    fn lex_scientific_float_negative_exponent() {
        check("1.5e-3", TokenKind::Number);
    }

    #[test]
    fn lex_scientific_leading_dot() {
        check(".5e3", TokenKind::Number);
    }

    #[test]
    fn lex_plus() {
        check("+", TokenKind::Plus);
    }

    #[test]
    fn lex_minus() {
        check("-", TokenKind::Minus);
    }

    #[test]
    fn lex_star() {
        check("*", TokenKind::Asterisk);
    }

    #[test]
    fn lex_slash() {
        check("/", TokenKind::Slash);
    }

    #[test]
    fn lex_transpose() {
        let tokens: Vec<_> = Lexer::new("a'").map(|t| t.kind).collect();
        assert_eq!(tokens, [TokenKind::Identifier, TokenKind::Transpose]);
    }

    #[test]
    fn lex_elmt_transpose() {
        check(".'", TokenKind::ElmtTranspose);
    }

    #[test]
    fn lex_equals() {
        check("=", TokenKind::Equals);
    }

    #[test]
    fn lex_tilde() {
        check("~", TokenKind::Tilde);
    }

    #[test]
    fn lex_tilde_equals() {
        check("~=", TokenKind::TildeEquals);
    }

    #[test]
    fn lex_at() {
        check("@", TokenKind::At);
    }

    #[test]
    fn lex_plus_equals() {
        check("+=", TokenKind::PlusEquals);
    }

    #[test]
    fn lex_minus_equals() {
        check("-=", TokenKind::MinusEquals);
    }

    #[test]
    fn lex_asterisk_equals() {
        check("*=", TokenKind::AsteriskEquals);
    }

    #[test]
    fn lex_slash_equals() {
        check("/=", TokenKind::SlashEquals);
    }

    #[test]
    fn lex_elmt_mult_equals() {
        check(".*=", TokenKind::ElmtMultEquals);
    }

    #[test]
    fn lex_elmt_div_equals() {
        check("./=", TokenKind::ElmtDivEquals);
    }

    #[test]
    fn lex_elmt_pow_equals() {
        check(".^=", TokenKind::ElmtPowEquals);
    }

    #[test]
    fn lex_left_brace() {
        check("{", TokenKind::LBrace);
    }

    #[test]
    fn lex_right_brace() {
        check("}", TokenKind::RBrace);
    }

    #[test]
    fn lex_left_parenthesis() {
        check("(", TokenKind::LParen);
    }

    #[test]
    fn lex_right_parenthesis() {
        check(")", TokenKind::RParen);
    }

    #[test]
    fn lex_comma() {
        check(",", TokenKind::Comma);
    }

    #[test]
    fn lex_newlines() {
        check("\n", TokenKind::Newline);
    }

    #[test]
    fn lex_comment_hash() {
        check("# foo", TokenKind::Comment);
    }

    #[test]
    fn lex_comment_percent() {
        check("% foo", TokenKind::Comment);
    }

    // TEST KEYWORDS

    #[test]
    fn lex_fn_keyword() {
        check("function", TokenKind::FnKw);
    }

    #[test]
    fn lex_endfn_keyword() {
        check("endfunction", TokenKind::EndFnKw);
    }

    #[test]
    fn lex_kw_if() {
        check("if", TokenKind::IfKw)
    }

    #[test]
    fn lex_kw_elseif() {
        check("elseif", TokenKind::ElseIfKw)
    }

    #[test]
    fn lex_kw_else() {
        check("else", TokenKind::ElseKw)
    }

    #[test]
    fn lex_kw_endif() {
        check("endif", TokenKind::EndIfKw)
    }
    #[test]
    fn lex_kw_switchkw() {
        check("switch", TokenKind::SwitchKw)
    }
    #[test]
    fn lex_kw_casekw() {
        check("case", TokenKind::CaseKw)
    }
    #[test]
    fn lex_kw_otherwisekw() {
        check("otherwise", TokenKind::OtherwiseKw)
    }
    #[test]
    fn lex_kw_endswitch() {
        check("endswitch", TokenKind::EndSwitchKw)
    }
    #[test]
    fn lex_kw_whilekw() {
        check("while", TokenKind::WhileKw)
    }
    #[test]
    fn lex_kw_endwhilekw() {
        check("endwhile", TokenKind::EndWhileKw)
    }
    #[test]
    fn lex_kw_dokw() {
        check("do", TokenKind::DoKw)
    }
    #[test]
    fn lex_kw_untilkw() {
        check("until", TokenKind::UntilKw)
    }
    #[test]
    fn lex_kw_forkw() {
        check("for", TokenKind::ForKw)
    }
    #[test]
    fn lex_kw_endforkw() {
        check("endfor", TokenKind::EndForKw)
    }
    #[test]
    fn lex_kw_breakkw() {
        check("break", TokenKind::BreakKw)
    }

    #[test]
    fn lex_kw_continuekw() {
        check("continue", TokenKind::ContinueKw)
    }

    #[test]
    fn lex_kw_unwindprotectkw() {
        check("unwind_protect", TokenKind::UnwindProtectKw)
    }

    #[test]
    fn lex_kw_unwindprotectcleanupkw() {
        check("unwind_protect_cleanup", TokenKind::UnwindProtectCleanupKw)
    }

    #[test]
    fn lex_kw_endunwindprotectkw() {
        check("end_unwind_protect", TokenKind::EndUnwindProtectKw)
    }

    #[test]
    fn lex_kw_trykw() {
        check("try", TokenKind::TryKw)
    }

    #[test]
    fn lex_kw_catchkw() {
        check("catch", TokenKind::CatchKw)
    }

    #[test]
    fn lex_kw_endtrykw() {
        check("end_try_catch", TokenKind::EndTryKw)
    }

    #[test]
    fn lex_kw_endkw() {
        check("end", TokenKind::EndKw)
    }

    // Test with full coverage. An error here would be hard to debug
    fn to_kw_or_not_to_kw() -> ([TokenKind; 38], [TokenKind; 61]) {
        use crate::TokenKind::*;
        let keywords = [
            FnKw,
            EndFnKw,
            IfKw,
            ElseIfKw,
            ElseKw,
            EndIfKw,
            SwitchKw,
            CaseKw,
            OtherwiseKw,
            EndSwitchKw,
            WhileKw,
            EndWhileKw,
            DoKw,
            UntilKw,
            ForKw,
            EndForKw,
            BreakKw,
            ContinueKw,
            UnwindProtectKw,
            UnwindProtectCleanupKw,
            EndUnwindProtectKw,
            TryKw,
            CatchKw,
            EndTryKw,
            EndParForKw,
            ParForKw,
            SpmdKw,
            EndSpmdKw,
            ReturnKw,
            GlobalKw,
            PersistentKw,
            ClassdefKw,
            EndClassdefKw,
            EndPropertiesKw,
            EndMethodsKw,
            EndEventsKw,
            EndEnumerationKw,
            EndKw,
        ];

        let non_kw = [
            Whitespace,
            Newline,
            Semicolon,
            Identifier,
            Number,
            Plus,
            Minus,
            Asterisk,
            ElmtMult,
            Slash,
            ElmtDiv,
            LeftDiv,
            ElmtLeftDiv,
            Caret,
            ElmtPow,
            Transpose,
            ElmtTranspose,
            Not,
            TildeEquals,
            Tilde,
            At,
            Question,
            And,
            Or,
            EqualsEquals,
            NotEquals,
            LessThan,
            GreaterThan,
            LessThanEquals,
            GreaterThanEquals,
            Equals,
            PlusEquals,
            MinusEquals,
            AsteriskEquals,
            SlashEquals,
            ElmtMultEquals,
            ElmtDivEquals,
            ElmtPowEquals,
            Colon,
            Comma,
            LParen,
            RParen,
            LBracket,
            RBracket,
            LBrace,
            RBrace,
            Comment,
            BlockComment,
            Continuation,
            EndIndex,
            PlusPlus,
            MinusMinus,
            ElmtAnd,
            ElmtOr,
            PowEquals,
            OrEquals,
            AndEquals,
            Dot,
            String,
            CommandArg,
            Error,
        ];

        let u: HashSet<TokenKind> = keywords.into_iter().chain(non_kw.into_iter()).collect();
        let v: HashSet<TokenKind> = TokenKind::iter().collect();

        let dif: Vec<_> = u.symmetric_difference(&v).collect();
        assert_eq!(dif.len(), 0);

        (keywords, non_kw)
    }

    fn check_trivia(input: TokenKind, expected: bool) {
        assert_eq!(TokenKind::is_trivia(input), expected)
    }

    fn check_is_keyword(input: TokenKind, expected: bool) {
        assert_eq!(TokenKind::is_keyword_statement(&input), expected)
    }

    #[test]
    fn full_coverage() {
        use strum::IntoEnumIterator;
        let (kws, non_kws) = to_kw_or_not_to_kw();
        assert_eq!(kws.len() + non_kws.len(), TokenKind::iter().count())
    }

    #[test]
    fn check_trivias() {
        use strum::IntoEnumIterator;
        for val in TokenKind::iter() {
            check_trivia(
                val,
                [
                    TokenKind::Whitespace,
                    TokenKind::Newline,
                    TokenKind::Comment,
                    TokenKind::BlockComment,
                    TokenKind::Continuation,
                ]
                .contains(&val),
            );
        }
    }

    #[test]
    fn check_yes_keywords() {
        let (keywords, _) = to_kw_or_not_to_kw();
        for val in keywords {
            check_is_keyword(val, true);
        }
    }

    #[test]
    fn check_no_keyword() {
        let (_, non_kws) = to_kw_or_not_to_kw();
        for val in non_kws {
            check_is_keyword(val, false);
        }
    }
}
