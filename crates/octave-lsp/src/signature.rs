//! Shows how to call a function while its arguments are being written.

use ast::{CallExpr, Expr, TypedSyntaxNode};
use lsp_types::{ParameterInformation, ParameterLabel, SignatureHelp, SignatureInformation};
use syntax::{SyntaxElement, SyntaxNode, SyntaxToken, TokenKind};
use text_size::TextSize;

/// A call that isn't necessarily complete.
#[derive(Debug, PartialEq, Eq)]
pub struct Call {
    /// The name of what is called, which may also be a variable.
    pub name: SyntaxToken,
    /// The index of the argument being written.
    pub argument: usize,
}

/// Returns the calls whose arguments contain an offset, starting with the innermost.
pub fn calls_at(root: &SyntaxNode, offset: TextSize) -> Vec<Call> {
    let Some(token) = root.token_at_offset(offset).left_biased() else {
        return Vec::new();
    };
    token
        .parent_ancestors()
        .filter_map(|node| {
            let Expr::VariableRef(function) = CallExpr::cast(node.clone())?.func()? else {
                return None;
            };
            let tokens = node.children_with_tokens();
            let before: Vec<_> = tokens
                .filter_map(SyntaxElement::into_token)
                .filter(|token| token.text_range().end() <= offset)
                .map(|token| token.kind())
                .collect();
            let is_inside = before.contains(&TokenKind::LParen.into())
                && !before.contains(&TokenKind::RParen.into());
            let is_comma = |kind: &&_| **kind == TokenKind::Comma.into();
            is_inside.then_some(Call {
                name: function.name()?,
                argument: before.iter().filter(is_comma).count(),
            })
        })
        .collect()
}

/// Shows the ways to call a function, given the index of the argument being written.
pub fn signature_help(signatures: &[&str], argument: usize) -> Option<SignatureHelp> {
    if signatures.is_empty() {
        return None;
    }

    // The first signature with that argument, and its parameter
    let mut active = (0, argument);
    let mut information = Vec::new();
    for (index, signature) in signatures.iter().enumerate().rev() {
        let parameters = parameters(signature);
        let rest = parameters
            .iter()
            .position(|&(start, end)| ["...", "varargin"].contains(&&signature[start..end]));
        let parameter = rest.map_or(argument, |rest| argument.min(rest));
        if parameter < parameters.len() {
            active = (index, parameter);
        }

        let utf16 = |offset| u32::try_from(signature[..offset].encode_utf16().count()).ok();
        let parameters = parameters.iter().filter_map(|&(start, end)| {
            Some(ParameterInformation {
                label: ParameterLabel::LabelOffsets([utf16(start)?, utf16(end)?]),
                documentation: None,
            })
        });
        information.push(SignatureInformation {
            label: (*signature).to_string(),
            documentation: None,
            parameters: Some(parameters.collect()),
            active_parameter: None,
        });
    }
    information.reverse();

    Some(SignatureHelp {
        signatures: information,
        active_signature: u32::try_from(active.0).ok(),
        // When there isn't one, clients highlight the first parameter unless this is out of range
        active_parameter: u32::try_from(active.1).ok(),
    })
}

/// Returns where the parameters of a signature like `[A, B] = f (X, Y)` are.
fn parameters(signature: &str) -> Vec<(usize, usize)> {
    let mut parameters = Vec::new();
    let mut depth = 0;
    let mut start = None;
    let mut in_string = false;
    for (index, character) in signature.char_indices() {
        match character {
            '"' => in_string = !in_string,
            _ if in_string => {}
            '(' if depth == 0 => {
                start = Some(index + 1);
                depth = 1;
            }
            '(' | '[' | '{' => depth += 1,
            ',' | ')' if depth == 1 => {
                if let Some(start) = start {
                    let parameter = &signature[start..index];
                    let end = start + parameter.trim_end().len();
                    let start = end - parameter.trim().len();
                    if start < end {
                        parameters.push((start, end));
                    }
                }
                if character == ')' {
                    break;
                }
                start = Some(index + 1);
            }
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    parameters
}

#[cfg(test)]
mod tests {
    use super::{calls_at, signature_help};
    use lsp_types::ParameterLabel;

    /// Checks the calls at `|`, as names and arguments.
    #[track_caller]
    fn check_calls(text: &str, expected: &[(&str, usize)]) {
        let offset = text.find('|').unwrap();
        let root = parser::parse(&text.replace('|', "")).syntax();
        let calls = calls_at(&root, offset.try_into().unwrap());
        let calls: Vec<_> = calls
            .iter()
            .map(|call| (call.name.text(), call.argument))
            .collect();
        assert_eq!(calls, expected, "{text}");
    }

    #[test]
    fn calls() {
        check_calls("x = f (|", &[("f", 0)]);
        check_calls("x = f (|)", &[("f", 0)]);
        check_calls("f (a, |", &[("f", 1)]);
        check_calls("f (a|, b)", &[("f", 0)]);
        check_calls("f (a,|\ny = 2;", &[("f", 1)]);
        check_calls("if f (a, |", &[("f", 1)]);
        check_calls("f (1, g (2, 3|))", &[("g", 1), ("f", 1)]);
        check_calls("f ([1, 2|], 3)", &[("f", 0)]);
        check_calls("f| (1)", &[]);
        check_calls("f (1)|", &[]);
        check_calls("f (1);\n|", &[]);
        check_calls("a.f (|)", &[]);
        check_calls("|", &[]);
    }

    /// Checks the signature and parameter that are highlighted for an argument.
    #[track_caller]
    fn check_active(signatures: &[&str], argument: usize, expected: (usize, Option<&str>)) {
        let help = signature_help(signatures, argument).unwrap();
        let signature = &help.signatures[help.active_signature.unwrap() as usize];
        let parameters = signature.parameters.as_ref().unwrap();
        let parameter = help
            .active_parameter
            .and_then(|index| parameters.get(index as usize));
        let parameter = parameter.map(|parameter| {
            let ParameterLabel::LabelOffsets([start, end]) = parameter.label else {
                panic!("expected offsets");
            };
            let units: Vec<_> = signature.label.encode_utf16().collect();
            String::from_utf16(&units[start as usize..end as usize]).unwrap()
        });
        assert_eq!(
            (
                help.active_signature.unwrap() as usize,
                parameter.as_deref()
            ),
            expected
        );
    }

    #[test]
    fn active_parameter() {
        let signatures = [
            "f ()",
            "[XY] = f (X)",
            "[A, B] = f (X, \"a, (b\", {C, D}, Z)",
        ];
        check_active(&signatures, 0, (1, Some("X")));
        check_active(&signatures, 1, (2, Some("\"a, (b\"")));
        check_active(&signatures, 2, (2, Some("{C, D}")));
        check_active(&signatures, 3, (2, Some("Z")));
        check_active(&signatures, 4, (0, None));
        check_active(&["f (x)", "f (é, x)"], 1, (1, Some("x")));
        check_active(&["P = pi"], 0, (0, None));
    }

    #[test]
    fn variable_number_of_arguments() {
        check_active(&["f (X)", "f (X, ...)"], 5, (1, Some("...")));
        check_active(&["f (x, varargin)"], 3, (0, Some("varargin")));
        // The rest of the arguments aren't the last one
        check_active(&["f (X, ..., N)"], 4, (0, Some("...")));
    }

    #[test]
    fn no_signatures() {
        assert_eq!(signature_help(&[], 0), None);
    }
}
