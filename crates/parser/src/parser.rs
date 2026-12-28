pub(crate) mod marker;

mod parse_error;
pub(crate) use parse_error::Expected;
pub use parse_error::ParseError;

use crate::event::Event;
use crate::grammar;
use crate::source::Source;
use lexer::{Token, TokenKind};
use marker::Marker;
use std::mem;
use syntax::SyntaxConstruct;

/// Nesting allowed before giving up, so that no input can overflow the stack.
const MAX_DEPTH: usize = 128;

/// Limit to the height of the tree. Without it, chains of operators like `1 + 1 + ...` would create
/// trees too tall to be traversed recursively.
const MAX_HEIGHT: usize = 1000;

/// Decides what whitespace and newlines mean, which depends on the enclosing brackets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Context {
    /// Newlines end statements.
    Statement,
    /// Inside parentheses, or braces used as an index. Newlines are ignored.
    Index,
    /// Inside `[]` or `{}`. Newlines separate rows, and whitespace separates elements.
    Matrix,
}

pub(crate) struct Parser<'t, 'input> {
    source: Source<'t, 'input>,
    events: Vec<Event>,
    expected: Vec<Expected>,
    context: Context,
    depth: usize,
    /// Height of the tallest node completed so far inside the one being parsed.
    height: usize,
    functions_are_closed: bool,
    in_open_function: bool,
    /// Position of the last token skipped, or where the last error was reported.
    last_error: Option<usize>,
    /// Position of the first token of the current statement or matrix element.
    line_start: Option<usize>,
}

impl<'t, 'input> Parser<'t, 'input> {
    pub(crate) fn new(source: Source<'t, 'input>) -> Self {
        Self {
            functions_are_closed: source.functions_are_closed(),
            source,
            events: Vec::new(),
            expected: Vec::new(),
            context: Context::Statement,
            depth: 0,
            height: 0,
            in_open_function: false,
            last_error: None,
            line_start: None,
        }
    }

    pub(crate) fn start(&mut self) -> Marker {
        let pos = self.events.len();
        self.events.push(Event::Placeholder);

        Marker::new(pos, mem::take(&mut self.height))
    }

    pub(crate) fn parse(mut self) -> Vec<Event> {
        grammar::root(&mut self);
        self.events
    }

    pub(crate) fn functions_are_closed(&self) -> bool {
        self.functions_are_closed
    }

    /// Whether the current function has no `end`, and thus is closed by the next one.
    pub(crate) fn in_open_function(&self) -> bool {
        self.in_open_function
    }

    /// Runs `f`, which parses the body of a function that has no `end`.
    pub(crate) fn open_function(&mut self, f: impl FnOnce(&mut Self)) {
        let previous = mem::replace(&mut self.in_open_function, true);
        f(self);
        self.in_open_function = previous;
    }

    pub(crate) fn context(&self) -> Context {
        self.context
    }

    /// Runs `f` with another context, going back to the current one afterwards.
    pub(crate) fn with_context<T>(
        &mut self,
        context: Context,
        f: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = mem::replace(&mut self.context, context);
        let result = f(self);
        self.context = previous;
        result
    }

    /// Runs `f`, which parses something that can be nested, unless there is too much nesting.
    pub(crate) fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth >= MAX_DEPTH {
            self.expecting(Expected::LessNesting);
            self.error();
            return None;
        }
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }

    /// Whether the last node completed is so tall that nothing else should contain it.
    pub(crate) fn is_too_tall(&self) -> bool {
        self.height >= MAX_HEIGHT
    }

    /// Records that `kind` is valid here, and returns whether it is the next token.
    pub(crate) fn at(&mut self, kind: TokenKind) -> bool {
        self.expecting(kind);
        self.peek() == Some(kind)
    }

    pub(crate) fn expecting(&mut self, expected: impl Into<Expected>) {
        let expected = expected.into();
        if !self.expected.contains(&expected) {
            self.expected.push(expected);
        }
    }

    pub(crate) fn peek(&mut self) -> Option<TokenKind> {
        // Note this doesn't add to the list of expected tokens
        self.source.peek_kind()
    }

    pub(crate) fn peek_text(&mut self) -> Option<&str> {
        self.source.peek_token().map(|token| token.text)
    }

    /// Whether there is anything between the previous token and the next one.
    pub(crate) fn space_before(&mut self) -> bool {
        self.source.space_before()
    }

    pub(crate) fn peek_second(&mut self) -> Option<TokenKind> {
        self.source.peek_second_kind()
    }

    pub(crate) fn position(&mut self) -> usize {
        self.source.position()
    }

    /// Marks the start of a statement or matrix element, so that a newline before it isn't taken as
    /// its end.
    pub(crate) fn start_line(&mut self) {
        self.line_start = Some(self.position());
    }

    /// Whether a newline ends the current statement or matrix row before the next token.
    pub(crate) fn at_line_end(&mut self) -> bool {
        self.context != Context::Index
            && self.line_start != Some(self.source.position())
            && self.source.newline_before()
    }

    /// Whether whitespace makes the next token start another element of a matrix, although it could
    /// continue the current one. For example, `[a -b]` has two elements and `[a - b]` has one.
    pub(crate) fn at_new_element(&mut self) -> bool {
        self.context == Context::Matrix
            && self.source.space_before()
            && match self.peek() {
                Some(TokenKind::LParen | TokenKind::LBrace) => true,
                Some(
                    TokenKind::Plus
                    | TokenKind::Minus
                    | TokenKind::PlusPlus
                    | TokenKind::MinusMinus,
                ) => !self.source.space_after(),
                _ => false,
            }
    }

    pub(crate) fn bump(&mut self) {
        self.expected.clear();
        self.source.next_token().unwrap();
        self.events.push(Event::AddToken);
    }

    pub(crate) fn expect(&mut self, kind: TokenKind) {
        if self.at(kind) {
            self.bump();
        } else {
            self.error();
        }
    }

    /// Reports an error at the next token, and skips it unless it's likely to be part of what
    /// follows. Callers that loop must check that they make progress.
    pub(crate) fn error(&mut self) {
        let at_line_end = self.at_line_end();
        let previous = self.source.previous_token_range();
        let (found, range) = match self.source.peek_token() {
            Some(Token { kind, range, .. }) if !at_line_end => (Some(*kind), *range),
            // The error is in the previous line
            Some(token) => (Some(TokenKind::Newline), previous.unwrap_or(token.range)),
            None => (None, previous.unwrap_or_default()),
        };

        // Being unable to continue at the same place again is a consequence of the same mistake
        let expected = mem::take(&mut self.expected);
        let position = self.position();
        if self.last_error.replace(position) != Some(position) {
            self.events.push(Event::Error(ParseError {
                expected,
                found,
                range,
            }));
        }

        let is_recovery_point = self.peek().is_none_or(|kind| {
            kind.is_keyword_statement()
                || matches!(
                    kind,
                    TokenKind::Semicolon
                        | TokenKind::Comma
                        | TokenKind::RParen
                        | TokenKind::RBracket
                        | TokenKind::RBrace
                )
        });
        if !at_line_end && !is_recovery_point {
            self.skip();
        }
    }

    /// Skips the next token, for error recovery.
    pub(crate) fn skip(&mut self) {
        let m = self.start();
        self.bump();
        self.last_error = Some(self.position());
        m.complete(self, SyntaxConstruct::Error.into());
    }

    pub(crate) fn at_end(&mut self) -> bool {
        self.peek().is_none()
    }
}

#[cfg(test)]
mod tests {
    use crate::check;
    use expect_test::expect;

    #[test]
    fn parse_nothing() {
        check("", expect![[r#"Root@0..0"#]]);
    }

    #[test]
    fn parse_whitespace() {
        check(
            "   ",
            expect![[r#"
Root@0..3
  Whitespace@0..3 "   ""#]],
        );
    }

    #[test]
    fn parse_comment() {
        check(
            "# hello!",
            expect![[r##"
Root@0..8
  Comment@0..8 "# hello!""##]],
        );
    }

    #[test]
    fn parse_block_comment() {
        check(
            "#{\nhello!\n%}",
            expect![[r##"
            Root@0..12
              BlockComment@0..12 "#{\nhello!\n%}""##]],
        );
    }
}
