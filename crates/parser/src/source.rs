use lexer::{Token, TokenKind};
use rowan::TextRange;

/// A wrapper around a list of tokens that provides a cursor and some convenience methods.
//TODO: turn this all into an iterator? Would reduce dependence on bound checks and other error checking
pub(crate) struct Source<'t, 'input> {
    tokens: &'t [Token<'input>],
    cursor: usize,
}

impl<'t, 'input> Source<'t, 'input> {
    pub(crate) fn new(tokens: &'t [Token<'input>]) -> Self {
        Self { tokens, cursor: 0 }
    }

    pub(crate) fn next_token(&mut self) -> Option<&'t Token<'input>> {
        self.eat_trivia();

        let token = self.tokens.get(self.cursor)?;
        self.cursor += 1;

        Some(token)
    }

    pub(crate) fn peek_token(&mut self) -> Option<&Token<'_>> {
        self.eat_trivia();
        self.peek_token_raw()
    }

    fn eat_trivia(&mut self) {
        while self.at_trivia() {
            self.cursor += 1;
        }
    }

    fn at_trivia(&self) -> bool {
        self.peek_kind_raw().is_some_and(TokenKind::is_trivia)
    }

    pub(crate) fn peek_kind(&mut self) -> Option<TokenKind> {
        self.eat_trivia();
        self.peek_kind_raw()
    }

    fn peek_kind_raw(&self) -> Option<TokenKind> {
        self.peek_token_raw().map(|Token { kind, .. }| *kind)
    }

    fn peek_token_raw(&self) -> Option<&Token<'_>> {
        self.tokens.get(self.cursor)
    }

    /// The trivia between the previous token and the next one.
    fn trivia_before(&mut self) -> impl Iterator<Item = TokenKind> {
        self.eat_trivia();
        self.tokens[..self.cursor]
            .iter()
            .rev()
            .map(|token| token.kind)
            .take_while(|kind| kind.is_trivia())
    }

    pub(crate) fn newline_before(&mut self) -> bool {
        self.trivia_before().any(|kind| kind == TokenKind::Newline)
    }

    pub(crate) fn space_before(&mut self) -> bool {
        self.trivia_before().next().is_some()
    }

    /// Whether there is trivia right after the next token.
    pub(crate) fn space_after(&mut self) -> bool {
        self.eat_trivia();
        self.tokens
            .get(self.cursor + 1)
            .is_none_or(|token| token.kind.is_trivia())
    }

    /// The kind of the token after the next one.
    pub(crate) fn peek_second_kind(&mut self) -> Option<TokenKind> {
        self.eat_trivia();
        self.tokens
            .iter()
            .skip(self.cursor + 1)
            .map(|token| token.kind)
            .find(|kind| !kind.is_trivia())
    }

    pub(crate) fn position(&mut self) -> usize {
        self.eat_trivia();
        self.cursor
    }

    /// The range of the last token before the cursor that isn't trivia.
    pub(crate) fn previous_token_range(&self) -> Option<TextRange> {
        self.tokens[..self.cursor]
            .iter()
            .rev()
            .find(|token| !token.kind.is_trivia())
            .map(|token| token.range)
    }

    /// Whether functions are closed with `end` or `endfunction`. In a file where they are not,
    /// each function extends up to the next one.
    pub(crate) fn functions_are_closed(&self) -> bool {
        let count = |kinds: &[TokenKind]| {
            let tokens = self.tokens.iter();
            tokens.filter(|token| kinds.contains(&token.kind)).count()
        };
        let functions = count(&[TokenKind::FnKw]);
        let blocks = count(&[
            TokenKind::IfKw,
            TokenKind::ForKw,
            TokenKind::ParForKw,
            TokenKind::WhileKw,
            TokenKind::SwitchKw,
            TokenKind::TryKw,
            TokenKind::UnwindProtectKw,
            TokenKind::SpmdKw,
        ]);
        let ends = count(&[
            TokenKind::EndKw,
            TokenKind::EndIfKw,
            TokenKind::EndForKw,
            TokenKind::EndParForKw,
            TokenKind::EndWhileKw,
            TokenKind::EndSwitchKw,
            TokenKind::EndTryKw,
            TokenKind::EndUnwindProtectKw,
            TokenKind::EndSpmdKw,
        ]);
        count(&[TokenKind::EndFnKw, TokenKind::ClassdefKw]) > 0 || (functions > 0 && ends > blocks)
    }
}
