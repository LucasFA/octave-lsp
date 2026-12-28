use lexer::TokenKind;
use std::fmt;
use text_size::TextRange;

/// Something that would have been valid where an error was found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Expected {
    Token(TokenKind),
    Expression,
    EndOfStatement,
    LessNesting,
    ClassBlock,
}

impl From<TokenKind> for Expected {
    fn from(kind: TokenKind) -> Self {
        Self::Token(kind)
    }
}

impl fmt::Display for Expected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Token(kind) => write!(f, "{kind}"),
            Self::Expression => f.write_str("expression"),
            Self::EndOfStatement => f.write_str("end of statement"),
            Self::LessNesting => f.write_str("less nesting"),
            Self::ClassBlock => f.write_str("'properties', 'methods', 'events', 'enumeration'"),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct ParseError {
    pub(super) expected: Vec<Expected>,
    pub(super) found: Option<TokenKind>,
    pub range: TextRange,
}

impl ParseError {
    /// Describes the error, without saying where it is.
    #[must_use]
    pub fn message(&self) -> String {
        let mut message = String::from("expected");
        let last = self.expected.len().saturating_sub(1);
        for (idx, expected) in self.expected.iter().enumerate() {
            let separator = match idx {
                0 => " ",
                _ if idx == last => " or ",
                _ => ", ",
            };
            message += separator;
            message += &expected.to_string();
        }
        if let Some(found) = self.found {
            message += ", but found ";
            message += &found.to_string();
        }
        message
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "error at {}..{}: {}",
            u32::from(self.range.start()),
            u32::from(self.range.end()),
            self.message(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use expect_test::expect;
    use std::ops::Range as StdRange;

    fn check(
        expected: Vec<TokenKind>,
        found: Option<TokenKind>,
        range: StdRange<u32>,
        output: expect_test::Expect,
    ) {
        let error = ParseError {
            expected: expected.into_iter().map(Expected::from).collect(),
            found,
            range: {
                let start = range.start.into();
                let end = range.end.into();
                TextRange::new(start, end)
            },
        };

        output.assert_eq(format!("{error}").as_str());
        // assert_eq!(format!("{}", error), output);
    }

    #[test]
    fn one_expected_did_find() {
        check(
            vec![TokenKind::Equals],
            Some(TokenKind::Identifier),
            10..20,
            expect!["error at 10..20: expected '=', but found identifier"],
        );
    }

    #[test]
    fn one_expected_did_not_find() {
        check(
            vec![TokenKind::RParen],
            None,
            5..6,
            expect!["error at 5..6: expected ')'"],
        );
    }

    #[test]
    fn multiple_expected_did_find() {
        check(
            vec![
                TokenKind::Number,
                TokenKind::Identifier,
                TokenKind::Minus,
                TokenKind::LParen,
            ],
            Some(TokenKind::Semicolon),
            100..105,
            expect![r#"error at 100..105: expected number, identifier, '-' or '(', but found ';'"#],
        );
    }

    #[test]
    fn two_expected_did_find() {
        check(
            vec![TokenKind::Plus, TokenKind::Minus],
            Some(TokenKind::Equals),
            0..1,
            expect!["error at 0..1: expected '+' or '-', but found '='"],
        );
    }
}
