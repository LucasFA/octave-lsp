//! This module contains the lexer for Octave.
//!
//! The lexer is implemented using the [logos](https://crates.io/crates/logos) crate.
//! In general terms, the lexer takes a string as input and produces a stream of tokens as output.
//! Those tokens are represented by the Token struct, which holds the kind of the token and the text that it holds.
//!
//! Octave can't be tokenized without context: `'` is a transpose or starts a string, `end` is a
//! keyword or an index, and `hold on` is a command. Logos matches the context-free part, and
//! [`Lexer`] tracks what is needed to decide the rest. No input is ever dropped: whatever isn't
//! valid becomes a [`TokenKind::Error`] token.

#![warn(clippy::pedantic)]

mod token_kind;
pub use token_kind::TokenKind;

use logos::Logos;
use std::collections::HashSet;
use text_size::{TextRange, TextSize};

/// What encloses the current token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nesting {
    /// `(...)`, or `{...}` used as an index.
    Index,
    /// `[...]`, or `{...}` used as a cell literal. Whitespace separates elements here.
    Matrix,
    /// The body of an anonymous function that is an element of a matrix.
    AnonFnBody,
}

/// What the next token is part of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// The next token is the first of a statement.
    StatementStart,
    Statement,
    /// The arguments of a command, as in `hold on`.
    Command,
    /// Between `function` and the name of the function.
    FunctionHeader,
}

pub struct Lexer<'a> {
    inner: logos::Lexer<'a, TokenKind>,
    source: &'a str,
    /// End of the last token returned.
    position: usize,
    nesting: Vec<Nesting>,
    /// The last token that isn't trivia.
    previous: Option<TokenKind>,
    /// Whether there is trivia between `previous` and the next token.
    after_space: bool,
    state: State,
    /// Length of `nesting` outside the parameter list of the anonymous function being read.
    anon_fn_params: Option<usize>,
    /// Identifiers seen so far, which are unlikely to be commands.
    seen: HashSet<&'a str>,
}

impl<'a> Lexer<'a> {
    #[must_use]
    pub fn new(input: &'a str) -> Self {
        Self {
            inner: TokenKind::lexer(input),
            source: input,
            position: 0,
            nesting: Vec::new(),
            previous: None,
            after_space: false,
            state: State::StatementStart,
            anon_fn_params: None,
            seen: HashSet::new(),
        }
    }

    fn whitespace_separates(&self) -> bool {
        self.nesting.last() == Some(&Nesting::Matrix)
    }

    /// Whether an operand ends right before the next token, so that `'` transposes it and `{`
    /// indexes it.
    fn follows_operand(&self) -> bool {
        let is_operand = matches!(
            self.previous,
            Some(
                TokenKind::Identifier
                    | TokenKind::Number
                    | TokenKind::String
                    | TokenKind::EndIndex
                    | TokenKind::RParen
                    | TokenKind::RBracket
                    | TokenKind::RBrace
                    | TokenKind::Transpose
                    | TokenKind::ElmtTranspose
            )
        );
        is_operand && !(self.after_space && self.whitespace_separates())
    }

    /// Decides the kind of the token logos has just matched, extending the match if needed.
    fn refine(&mut self, kind: TokenKind) -> TokenKind {
        let text = self.inner.slice();
        let rest = self.inner.remainder();

        match kind {
            TokenKind::Transpose if !self.follows_operand() => {
                self.inner.bump(string_end(rest, '\''));
                TokenKind::String
            }
            TokenKind::String => {
                self.inner.bump(string_end(rest, '"'));
                kind
            }
            TokenKind::Number => {
                let end = number_end(&self.source[self.position..]);
                self.inner.bump(end - text.len());
                kind
            }
            TokenKind::Comment => {
                if let Some(end) = block_comment_end(self.source, self.position) {
                    self.inner.bump(end - self.position - text.len());
                    TokenKind::BlockComment
                } else {
                    kind
                }
            }
            // Any keyword can be the name of a field
            _ if kind.is_keyword_statement() && self.previous == Some(TokenKind::Dot) => {
                TokenKind::Identifier
            }
            TokenKind::EndKw if !self.nesting.is_empty() => TokenKind::EndIndex,
            // A class can define a method called `end`
            TokenKind::EndKw if self.state == State::FunctionHeader => TokenKind::Identifier,
            // No other keyword is valid inside brackets, so they must be missing the closing one
            _ if kind.is_keyword_statement() => {
                self.nesting.clear();
                self.anon_fn_params = None;
                kind
            }
            _ => kind,
        }
    }

    /// Updates the context with a token that is about to be returned.
    fn advance(&mut self, kind: TokenKind, text: &'a str) {
        // These end the body of an anonymous function inside a matrix
        if matches!(
            kind,
            TokenKind::Newline
                | TokenKind::Comma
                | TokenKind::Semicolon
                | TokenKind::RBracket
                | TokenKind::RBrace
        ) && self.nesting.last() == Some(&Nesting::AnonFnBody)
        {
            self.nesting.pop();
        }

        if kind.is_trivia() {
            self.after_space = true;
            if kind == TokenKind::Newline && self.nesting.is_empty() {
                self.state = State::StatementStart;
                self.previous = None;
            }
            return;
        }

        let mut state = State::Statement;
        let mut previous = Some(kind);
        match kind {
            // Not valid inside parentheses, so they must be missing the closing one
            TokenKind::Semicolon => {
                while self.nesting.last() == Some(&Nesting::Index) {
                    self.nesting.pop();
                }
            }
            TokenKind::LParen => {
                if self.previous == Some(TokenKind::At) {
                    self.anon_fn_params = Some(self.nesting.len());
                }
                self.nesting.push(Nesting::Index);
            }
            TokenKind::LBracket => self.nesting.push(Nesting::Matrix),
            TokenKind::LBrace => self.nesting.push(if self.follows_operand() {
                Nesting::Index
            } else {
                Nesting::Matrix
            }),
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                self.nesting.pop();
                if self.anon_fn_params == Some(self.nesting.len()) {
                    self.anon_fn_params = None;
                    previous = None; // What follows is the body, not an operator
                    if self.whitespace_separates() {
                        self.nesting.push(Nesting::AnonFnBody);
                    }
                }
            }
            TokenKind::Identifier => {
                if self.state == State::StatementStart && self.is_command(text) {
                    state = State::Command;
                } else {
                    self.seen.insert(text);
                }
            }
            _ => {}
        }

        if self.nesting.is_empty() {
            match kind {
                TokenKind::Semicolon
                | TokenKind::Comma
                | TokenKind::ElseKw
                | TokenKind::DoKw
                | TokenKind::TryKw
                | TokenKind::SpmdKw
                | TokenKind::OtherwiseKw
                | TokenKind::UnwindProtectKw
                | TokenKind::UnwindProtectCleanupKw => state = State::StatementStart,
                TokenKind::FnKw => state = State::FunctionHeader,
                TokenKind::CommandArg => state = State::Command,
                // The outputs come before the name
                TokenKind::Identifier | TokenKind::RBracket | TokenKind::Equals
                    if self.state == State::FunctionHeader =>
                {
                    state = State::FunctionHeader;
                }
                _ => {}
            }
        } else if self.state == State::FunctionHeader {
            state = State::FunctionHeader;
        }
        self.state = state;
        self.previous = previous;
        self.after_space = false;
    }

    /// Whether the word at the start of a statement that has just been matched is a command that
    /// takes the rest of the line as its arguments.
    ///
    /// Octave decides this by checking whether the word is a variable, which we approximate.
    fn is_command(&self, word: &str) -> bool {
        const OPERATORS: &[char] = &[
            '+', '-', '*', '/', '\\', '^', '<', '>', '~', '!', '&', '|', ':', '.', '@', '=',
        ];

        let rest = self.inner.remainder();
        let args = rest.trim_start_matches([' ', '\t']);
        if args.len() == rest.len() {
            return false;
        }

        match args.chars().next() {
            Some(c) if c.is_ascii_alphanumeric() || c == '_' => true,
            Some('"') => true,
            // It can only be a transpose if nothing that a string could contain follows
            Some('\'') if !args[1..].starts_with([' ', '\t', '\r', '\n', ';', ',']) => true,
            Some('\'' | '[' | '{') => !self.seen.contains(word),
            Some(c) if OPERATORS.contains(&c) => {
                let after = args.trim_start_matches(OPERATORS);
                let operator = &args[..args.len() - after.len()];
                let spaced = after.is_empty() || after.starts_with([' ', '\t', '\r', '\n']);

                let is_path = operator == "..";
                let is_operand = !spaced
                    && !after.starts_with([';', ','])
                    && !operator.contains('=')
                    && !operator.starts_with("...");
                (is_path || is_operand) && !self.seen.contains(word)
            }
            _ => false,
        }
    }

    /// Matches a token of the arguments of a command, or returns None if there are no more.
    fn command_token(&mut self) -> Option<TokenKind> {
        let rest = self.inner.remainder();
        let spaces = rest.len() - rest.trim_start_matches([' ', '\t', '\r']).len();
        if spaces > 0 {
            self.inner.bump(spaces);
            return Some(TokenKind::Whitespace);
        }

        let end = command_arg_end(rest);
        if end == 0 {
            return None;
        }
        self.inner.bump(end);
        Some(TokenKind::CommandArg)
    }
}

/// Returns where a string ends, given the text after its opening quote.
/// A string that isn't closed ends with its line.
fn string_end(text: &str, quote: char) -> usize {
    let mut chars = text.char_indices().peekable();
    while let Some((idx, c)) = chars.next() {
        if c == quote {
            // A repeated quote stands for the quote itself
            if chars.next_if(|(_, next)| *next == quote).is_none() {
                return idx + c.len_utf8();
            }
        } else if c == '\n' {
            return idx;
        } else if c == '\\' && quote == '"' {
            chars.next();
        }
    }
    text.len()
}

/// Returns where the number at the start of the text ends.
fn number_end(text: &str) -> usize {
    let skip_digits = |from: usize, is_digit: fn(char) -> bool| {
        let digits = text[from..].trim_start_matches(|c| is_digit(c) || c == '_');
        text.len() - digits.len()
    };
    let is_decimal = |c: char| c.is_ascii_digit();

    let radix_digit: Option<fn(char) -> bool> = match text.as_bytes() {
        [b'0', b'x' | b'X', c, ..] if c.is_ascii_hexdigit() => Some(|c| c.is_ascii_hexdigit()),
        [b'0', b'b' | b'B', b'0' | b'1', ..] => Some(|c| matches!(c, '0' | '1')),
        _ => None,
    };
    if let Some(is_digit) = radix_digit {
        let end = skip_digits(2, is_digit);
        let suffix = ["s8", "s16", "s32", "s64", "u8", "u16", "u32", "u64"]
            .into_iter()
            .find(|suffix| text[end..].starts_with(suffix));
        return end + suffix.map_or(0, str::len);
    }

    let mut end = skip_digits(0, is_decimal);
    if let Some(after) = text[end..].strip_prefix('.') {
        // The dot may belong to an operator or a continuation instead
        if !after.starts_with(['*', '/', '\\', '^', '\'']) && !after.starts_with("..") {
            end = skip_digits(end + 1, is_decimal);
        }
    }
    if text[end..].starts_with(['e', 'E', 'd', 'D']) {
        let digits = text[end + 1..]
            .strip_prefix(['+', '-'])
            .unwrap_or(&text[end + 1..]);
        if digits.starts_with(is_decimal) {
            end = skip_digits(text.len() - digits.len(), is_decimal);
        }
    }
    if text[end..].starts_with(['i', 'I', 'j', 'J']) {
        end += 1;
    }
    end
}

/// Returns where the block comment that starts at `start` ends, if there is one.
///
/// The delimiters must be alone on their line, and block comments nest.
fn block_comment_end(source: &str, start: usize) -> Option<usize> {
    let line_start = source[..start].rfind('\n').map_or(0, |idx| idx + 1);
    if !source[line_start..start].trim().is_empty() {
        return None;
    }

    let mut depth = 0;
    let mut position = start;
    for line in source[start..].split_inclusive('\n') {
        match line.trim() {
            "%{" | "#{" => depth += 1,
            "%}" | "#}" => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            // The comment is not closed at the first line if it isn't a delimiter
            let end = position + line.trim_end().len();
            return (position > start).then_some(end);
        }
        position += line.len();
    }
    Some(source.len())
}

/// Returns where the first argument in the text ends.
fn command_arg_end(text: &str) -> usize {
    let mut depth = 0_usize;
    let mut chars = text.char_indices();
    while let Some((idx, c)) = chars.next() {
        match c {
            '\n' | '\r' | '%' | '#' => return idx,
            ' ' | '\t' | ',' | ';' if depth == 0 => return idx,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            '\'' | '"' => {
                let string = &text[idx + 1..];
                let end = idx + 1 + string_end(string, c);
                while chars.offset() < end {
                    chars.next();
                }
            }
            _ => {}
        }
    }
    text.len()
}

/// The output of the lexer. It contains the kind of the token and the text associated.
#[derive(Debug, PartialEq)]
pub struct Token<'a> {
    pub kind: TokenKind,
    pub text: &'a str,
    pub range: TextRange,
}

impl<'a> Iterator for Lexer<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let command_token = if self.state == State::Command {
            self.command_token()
        } else {
            None
        };

        let kind = if let Some(kind) = command_token {
            kind
        } else {
            if self.state == State::Command {
                self.state = State::Statement;
            }
            match self.inner.next()? {
                Ok(kind) => self.refine(kind),
                Err(()) => TokenKind::Error,
            }
        };

        let start = self.position;
        let end = self.source.len() - self.inner.remainder().len();
        let text = &self.source[start..end];
        self.advance(kind, text);
        self.position = end;

        let range = TextRange::new(
            TextSize::try_from(start).unwrap(),
            TextSize::try_from(end).unwrap(),
        );
        Some(Self::Item { kind, text, range })
    }
}

#[cfg(test)]
mod tests {
    use super::{Lexer, TokenKind};
    use TokenKind::{
        At, BlockComment, Caret, Comma, CommandArg, Comment, Continuation, Dot, ElmtDiv, ElmtMult,
        EndIndex, EndKw, Equals, Error, Identifier, IfKw, LBrace, LBracket, LParen, Minus, Newline,
        Number, Plus, RBrace, RBracket, RParen, Semicolon, String, Transpose,
    };

    /// Checks the kinds of the tokens, leaving whitespace out, and that no text is lost.
    fn check(input: &str, expected: &[TokenKind]) {
        let tokens: Vec<_> = Lexer::new(input).collect();
        let text: std::string::String = tokens.iter().map(|t| t.text).collect();
        assert_eq!(text, input);

        let kinds: Vec<_> = tokens
            .iter()
            .map(|t| t.kind)
            .filter(|kind| *kind != TokenKind::Whitespace)
            .collect();
        assert_eq!(kinds, expected, "{input:?}");
    }

    #[test]
    fn invalid_characters_do_not_stop_the_lexer() {
        check("a $ b", &[Identifier, Error, Identifier]);
        check("a é b", &[Identifier, Error, Identifier]);
    }

    #[test]
    fn single_quoted_strings() {
        check("'it''s % #'", &[String]);
        check("x = 'a';", &[Identifier, Equals, String, Semicolon]);
        check("f('a')", &[Identifier, LParen, String, RParen]);
        check("if 'a'", &[IfKw, String]);
    }

    #[test]
    fn double_quoted_strings() {
        check(r#""50% \" off""#, &[String]);
        check(r#""a""b" + 1"#, &[String, Plus, Number]);
        check(r#""\\" 1"#, &[String, Number]);
    }

    #[test]
    fn unterminated_strings_end_with_the_line() {
        check("'abc\nx", &[String, Newline, Identifier]);
        check("\"abc\nx", &[String, Newline, Identifier]);
    }

    #[test]
    fn transpose_after_operand() {
        check("x'", &[Identifier, Transpose]);
        check("(x)''", &[LParen, Identifier, RParen, Transpose, Transpose]);
        check("y = x '", &[Identifier, Equals, Identifier, Transpose]);
    }

    #[test]
    fn whitespace_starts_string_in_matrix() {
        check("[a']", &[LBracket, Identifier, Transpose, RBracket]);
        check("[a 'b']", &[LBracket, Identifier, String, RBracket]);
        check("{a 'b'}", &[LBrace, Identifier, String, RBrace]);
        check(
            "[f(a ')]",
            &[
                LBracket, Identifier, LParen, Identifier, Transpose, RParen, RBracket,
            ],
        );
    }

    #[test]
    fn string_as_anonymous_function_body() {
        check("@() 'a'", &[At, LParen, RParen, String]);
        check("{@() 'a'}", &[LBrace, At, LParen, RParen, String, RBrace]);
    }

    #[test]
    fn dot_after_number() {
        check("1.", &[Number]);
        check("1./x", &[Number, ElmtDiv, Identifier]);
        check("1.*x", &[Number, ElmtMult, Identifier]);
        check("1.5.*x", &[Number, ElmtMult, Identifier]);
    }

    #[test]
    fn number_formats() {
        for number in [
            "0x1Fu8", "0b101", "1_000", "3i", "1.5e3j", "1.e3", "2d-3", ".5",
        ] {
            check(number, &[Number]);
        }
    }

    #[test]
    fn double_asterisk_is_power() {
        check("2**3", &[Number, Caret, Number]);
    }

    #[test]
    fn end_as_index_or_keyword() {
        check("x(end)", &[Identifier, LParen, EndIndex, RParen]);
        check("x{end}", &[Identifier, LBrace, EndIndex, RBrace]);
        check("x\nend", &[Identifier, Newline, EndKw]);
    }

    #[test]
    fn keyword_closes_brackets() {
        check(
            "f(1\nif x\nend",
            &[
                Identifier, LParen, Number, Newline, IfKw, Identifier, Newline, EndKw,
            ],
        );
    }

    #[test]
    fn keyword_as_field_name() {
        check("x.end", &[Identifier, Dot, Identifier]);
        check("x.if", &[Identifier, Dot, Identifier]);
    }

    #[test]
    fn continuation() {
        check("1 + ... c\n2", &[Number, Plus, Continuation, Number]);
    }

    #[test]
    fn block_comments() {
        check("%{\n'a (\n%}\nx", &[BlockComment, Newline, Identifier]);
        check("#{\n%{\n%}\n#}\nx", &[BlockComment, Newline, Identifier]);
        check("%{ a\nx", &[Comment, Newline, Identifier]);
        check("x %{\ny", &[Identifier, Comment, Newline, Identifier]);
        check("%{\nabc", &[BlockComment]);
    }

    #[test]
    fn command_syntax() {
        check("hold on", &[Identifier, CommandArg]);
        check(
            "hold on; x",
            &[Identifier, CommandArg, Semicolon, Identifier],
        );
        check(
            "warning off 'a b' % c",
            &[Identifier, CommandArg, CommandArg, Comment],
        );
        check("clear -all", &[Identifier, CommandArg]);
        check("cd ..", &[Identifier, CommandArg]);
        check(
            "close all\nx",
            &[Identifier, CommandArg, Newline, Identifier],
        );
    }

    #[test]
    fn not_command_syntax() {
        check("a - b", &[Identifier, Minus, Identifier]);
        check("a = b", &[Identifier, Equals, Identifier]);
        check("a =b", &[Identifier, Equals, Identifier]);
        check("a (1)", &[Identifier, LParen, Number, RParen]);
        check("a, b", &[Identifier, Comma, Identifier]);
        check(
            "a = 1; a -b",
            &[
                Identifier, Equals, Number, Semicolon, Identifier, Minus, Identifier,
            ],
        );
    }
}
