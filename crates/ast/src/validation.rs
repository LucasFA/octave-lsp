use crate::{Literal, StringLiteral, TypedSyntaxNode, assignment_operator};
use std::fmt;
use syntax::{SyntaxConstruct, SyntaxKind, SyntaxNode, TokenKind};
use text_size::TextRange;

#[allow(clippy::module_name_repetitions)]
#[derive(Debug, PartialEq)]
pub struct ValidationError {
    kind: ValidationErrorKind,
    range: TextRange,
}

impl ValidationError {
    #[must_use]
    pub fn range(&self) -> TextRange {
        self.range
    }
}

impl fmt::Display for ValidationErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NumberLiteralTooLarge => write!(f, "number literal is too large for its type"),
            Self::InvalidFunctionHeader => write!(
                f,
                "invalid function header, expected 'function [outputs] = name (parameters)'"
            ),
            Self::InvalidParameter => write!(f, "parameters must be names"),
            Self::UnterminatedString => write!(f, "unterminated string"),
            Self::InvalidAssignmentTarget => write!(f, "can't assign to this expression"),
            Self::MisplacedPlaceholder => write!(
                f,
                "'~' can only replace an operand in a list of outputs or parameters"
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ValidationErrorKind {
    NumberLiteralTooLarge,
    UnterminatedString,
    InvalidAssignmentTarget,
    MisplacedPlaceholder,
    InvalidFunctionHeader,
    InvalidParameter,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "error at {}..{}: {}",
            u32::from(self.range.start()),
            u32::from(self.range.end()),
            self.kind,
        )
    }
}

#[must_use]
pub fn validate(node: &SyntaxNode) -> Vec<ValidationError> {
    let mut errors = Vec::new();

    let mut report = |kind, node: &SyntaxNode| {
        errors.push(ValidationError {
            kind,
            range: trimmed_range(node),
        });
    };

    for node in node.descendants() {
        let SyntaxKind::SyntaxConstruct(construct) = node.kind() else {
            continue;
        };
        match construct {
            SyntaxConstruct::Literal => {
                if Literal::cast(node.clone()).is_some_and(|literal| literal.overflows()) {
                    report(ValidationErrorKind::NumberLiteralTooLarge, &node);
                }
            }
            SyntaxConstruct::StringLiteral => {
                if StringLiteral::cast(node.clone()).is_some_and(|string| !string.is_terminated()) {
                    report(ValidationErrorKind::UnterminatedString, &node);
                }
            }
            SyntaxConstruct::InfixExpr => {
                if let Some(operator) = assignment_operator(&node)
                    && let Some(target) = node.first_child()
                    && let Some(invalid) = invalid_target(&target, operator)
                {
                    report(ValidationErrorKind::InvalidAssignmentTarget, &invalid);
                }
            }
            SyntaxConstruct::FnDef => {
                if let Some(header) = node.first_child()
                    && !is_valid_header(&header)
                {
                    report(ValidationErrorKind::InvalidFunctionHeader, &header);
                }
            }
            SyntaxConstruct::ParamList => {
                for param in node.children().filter(|param| !is_valid_param(param)) {
                    report(ValidationErrorKind::InvalidParameter, &param);
                }
            }
            SyntaxConstruct::Placeholder if !is_placeholder_allowed(&node) => {
                report(ValidationErrorKind::MisplacedPlaceholder, &node);
            }
            _ => {}
        }
    }

    errors
}

/// The range of a node without the trivia at its end.
fn trimmed_range(node: &SyntaxNode) -> TextRange {
    let range = node.text_range();
    let mut token = node.last_token();
    while let Some(last) = token {
        if !matches!(last.kind(), SyntaxKind::LexToken(kind) if kind.is_trivia()) {
            let end = last.text_range().end().max(range.start());
            return TextRange::new(range.start(), end);
        }
        token = last.prev_token();
    }
    range
}

/// Returns the part of the left side of an assignment that can't be assigned to, if any.
fn invalid_target(target: &SyntaxNode, operator: TokenKind) -> Option<SyntaxNode> {
    let SyntaxKind::SyntaxConstruct(construct) = target.kind() else {
        return None;
    };
    match construct {
        SyntaxConstruct::VariableRef
        | SyntaxConstruct::CallExpr
        | SyntaxConstruct::CellIndexExpr
        | SyntaxConstruct::FieldExpr
        | SyntaxConstruct::Placeholder
        // Already reported by the parser
        | SyntaxConstruct::Error => None,
        SyntaxConstruct::ParenExpr => target
            .first_child()
            .and_then(|inner| invalid_target(&inner, operator)),
        SyntaxConstruct::MatrixExpr if operator == TokenKind::Equals => target
            .children()
            .find_map(|element| invalid_target(&element, operator)),
        _ => Some(target.clone()),
    }
}

fn is(node: &SyntaxNode, construct: SyntaxConstruct) -> bool {
    node.kind() == construct.into()
}

/// Whether a function header, which is parsed as an expression, has the right form:
/// `name`, optionally with parameters after it and outputs before it.
fn is_valid_header(header: &SyntaxNode) -> bool {
    let mut signature = header.clone();
    if assignment_operator(header) == Some(TokenKind::Equals) {
        let mut children = header.children();
        let (Some(outputs), Some(rhs)) = (children.next(), children.next()) else {
            return true; // Already reported by the parser
        };
        let are_outputs_valid = is(&outputs, SyntaxConstruct::VariableRef)
            || is(&outputs, SyntaxConstruct::MatrixExpr)
                && outputs
                    .children()
                    .all(|output| is(&output, SyntaxConstruct::VariableRef));
        if !are_outputs_valid {
            return false;
        }
        signature = rhs;
    }

    if is(&signature, SyntaxConstruct::CallExpr) {
        let mut children = signature.children();
        let name = children.next();
        return name.is_some_and(|name| is_valid_function_name(&name))
            && children.all(|param| is_valid_param(&param));
    }
    is_valid_function_name(&signature)
}

/// Whether it's a name, or `get.property` or `set.property`, which are used in classes.
fn is_valid_function_name(name: &SyntaxNode) -> bool {
    is(name, SyntaxConstruct::VariableRef)
        || is(name, SyntaxConstruct::FieldExpr)
            && name
                .children()
                .all(|base| is(&base, SyntaxConstruct::VariableRef))
}

/// Whether it's a name, which may have a default value, or a placeholder.
fn is_valid_param(param: &SyntaxNode) -> bool {
    is(param, SyntaxConstruct::VariableRef)
        || is(param, SyntaxConstruct::Placeholder)
        || is(param, SyntaxConstruct::Error)
        || assignment_operator(param) == Some(TokenKind::Equals)
            && param
                .first_child()
                .is_some_and(|name| is(&name, SyntaxConstruct::VariableRef))
}

/// Placeholders stand for the outputs of an assignment, or for parameters.
fn is_placeholder_allowed(placeholder: &SyntaxNode) -> bool {
    let is_first_child = |node: &SyntaxNode| node.prev_sibling().is_none();
    let Some(list) = placeholder.parent() else {
        return false;
    };
    let Some(parent) = list.parent() else {
        return false;
    };

    if is(&list, SyntaxConstruct::ParamList) {
        true
    } else if is(&list, SyntaxConstruct::MatrixExpr) {
        assignment_operator(&parent).is_some() && is_first_child(&list)
    } else if is(&list, SyntaxConstruct::CallExpr) {
        // The header of a function: `f(~)`, or `y = f(~)`
        let header = if assignment_operator(&parent).is_some() {
            parent
        } else {
            list
        };
        is_first_child(&header)
            && header
                .parent()
                .is_some_and(|node| is(&node, SyntaxConstruct::FnDef))
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ops::Range as StdRange;

    fn check(input: &str, expected_errors: &[(ValidationErrorKind, StdRange<u32>)]) {
        let parse = parser::parse(input);

        let expected_errors: Vec<_> = expected_errors
            .iter()
            .map(|(kind, range)| ValidationError {
                kind: *kind,
                range: {
                    let start = range.start.into();
                    let end = range.end.into();
                    TextRange::new(start, end)
                },
            })
            .collect();

        assert_eq!(validate(&parse.syntax()), expected_errors);
    }

    #[test]
    fn validate_ok_literal() {
        check("123", &[]);
    }

    #[test]
    fn validate_too_large_literal() {
        check(
            "0x1FFFFFFFFFFFFFFFF ",
            &[(ValidationErrorKind::NumberLiteralTooLarge, (0..19))],
        );
    }
}
