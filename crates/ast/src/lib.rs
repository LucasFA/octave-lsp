#![warn(clippy::pedantic)]

use syntax::{SyntaxConstruct, SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken, TokenKind};
use text_size::TextRange;

pub mod validation;

pub trait TypedSyntaxNode {
    fn cast(node: SyntaxNode) -> Option<Self>
    where
        Self: Sized;
}

#[macro_use]
mod macros {
    macro_rules! impl_typed_syntax_node {
        ($struct_name:ident) => {
            #[allow(dead_code)]
            #[derive(Debug)]
            pub struct $struct_name(SyntaxNode);
            #[allow(dead_code)]
            impl $struct_name {
                #[must_use]
                pub fn syntax(&self) -> &SyntaxNode {
                    &self.0
                }
            }
            impl TypedSyntaxNode for $struct_name {
                fn cast(node: SyntaxNode) -> Option<Self>
                where
                    Self: Sized,
                {
                    if let SyntaxKind::SyntaxConstruct(SyntaxConstruct::$struct_name) = node.kind()
                    {
                        Some(Self(node))
                    } else {
                        None
                    }
                }
            }
            const _: () = {
                // Simply a check that struct_name is a variant of SyntaxConstruct
                const _: SyntaxConstruct = SyntaxConstruct::$struct_name;
            };
        };
    }
}

impl_typed_syntax_node!(VariableRef);
impl_typed_syntax_node!(Root);
impl_typed_syntax_node!(MatrixExpr);
impl_typed_syntax_node!(CallExpr);
impl_typed_syntax_node!(PostfixExpr);
impl_typed_syntax_node!(FnDef);
impl_typed_syntax_node!(IfStmt);
impl_typed_syntax_node!(ForLoop);
impl_typed_syntax_node!(WhileLoop);
impl_typed_syntax_node!(BreakStmt);
impl_typed_syntax_node!(ContinueStmt);
impl_typed_syntax_node!(SwitchStmt);
impl_typed_syntax_node!(TryStmt);
impl_typed_syntax_node!(UnwindProtectStmt);
impl_typed_syntax_node!(StringLiteral);
impl_typed_syntax_node!(DoUntilStmt);
impl_typed_syntax_node!(ReturnStmt);
impl_typed_syntax_node!(SpmdStmt);
impl_typed_syntax_node!(MetaclassQuery);
impl_typed_syntax_node!(DeclStmt);
impl_typed_syntax_node!(CommandExpr);
impl_typed_syntax_node!(CellExpr);
impl_typed_syntax_node!(CellIndexExpr);
impl_typed_syntax_node!(FieldExpr);
impl_typed_syntax_node!(AnonFn);
impl_typed_syntax_node!(FnHandle);
impl_typed_syntax_node!(MagicColon);
impl_typed_syntax_node!(MagicEnd);
impl_typed_syntax_node!(Placeholder);
impl_typed_syntax_node!(ClassDef);
impl_typed_syntax_node!(ClassBlock);
impl_typed_syntax_node!(SuperclassRef);

/// Returns the operator of an `InfixExpr`, if it's an assignment.
fn assignment_operator(node: &SyntaxNode) -> Option<TokenKind> {
    if node.kind() != SyntaxConstruct::InfixExpr.into() {
        return None;
    }
    node.children_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .find_map(|token| match token.kind() {
            SyntaxKind::LexToken(kind) if is_assignment(kind) => Some(kind),
            _ => None,
        })
}

fn is_assignment(kind: TokenKind) -> bool {
    matches!(
        kind,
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
            | TokenKind::AndEquals
    )
}

#[derive(Debug)]
pub struct VariableDef(SyntaxNode);

impl VariableDef {
    #[must_use]
    pub fn cast(node: SyntaxNode) -> Option<Self> {
        match node.kind() {
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::InfixExpr) => {
                let is_assign = node
                    .children_with_tokens()
                    .filter_map(SyntaxElement::into_token)
                    .any(|token| token.kind() == SyntaxKind::LexToken(TokenKind::Equals));
                if is_assign { Some(Self(node)) } else { None }
            }
            _ => None,
        }
    }
}

impl Root {
    pub fn stmts(&self) -> impl Iterator<Item = Stmt> {
        self.0.children().filter_map(Stmt::cast)
    }

    pub fn get_variable_definitions(&self) -> impl Iterator<Item = VariableDef> {
        self.stmts().filter_map(|stmt| {
            if let Stmt::VariableDef(var_def) = stmt {
                Some(var_def)
            } else {
                None
            }
        })
    }

    #[must_use]
    pub fn get_variable_references(&self) -> Vec<VariableRef> {
        fn inner_get_variable_references(node: SyntaxNode) -> Vec<VariableRef> {
            if node.kind() == SyntaxConstruct::VariableRef.into() {
                vec![VariableRef::cast(node).unwrap()]
            } else {
                node.children()
                    .flat_map(inner_get_variable_references)
                    .collect()
            }
        }
        inner_get_variable_references(self.0.clone())
    }
}

impl VariableDef {
    /// Returns the name of the defined variable, or None if the LHS is not a `VariableRef`.
    pub fn name(&self) -> Option<SyntaxToken> {
        self.0
            .children_with_tokens()
            .filter_map(SyntaxElement::into_node)
            .find(|node| node.kind() == SyntaxConstruct::VariableRef.into())?
            .children_with_tokens()
            .filter_map(SyntaxElement::into_token)
            .find(|token| token.kind() == TokenKind::Identifier.into())
    }

    /// Returns the value of the defined variable.
    ///
    /// If the variable definition does not have a value, returns None.
    pub fn value(&self) -> Option<Expr> {
        self.0
            .children_with_tokens()
            .filter_map(SyntaxElement::into_node)
            .filter_map(Expr::cast)
            .nth(1)
    }
}

impl Expr {
    #[must_use]
    pub fn cast(node: SyntaxNode) -> Option<Self> {
        let result;
        if let SyntaxKind::SyntaxConstruct(inner) = node.kind() {
            result = match inner {
                SyntaxConstruct::InfixExpr => Self::BinaryExpr(BinaryExpr(node)),
                SyntaxConstruct::Literal => Self::Literal(Literal(node)),
                SyntaxConstruct::ParenExpr => Self::ParenExpr(ParenExpr(node)),
                SyntaxConstruct::PrefixExpr => Self::UnaryExpr(UnaryExpr(node)),
                SyntaxConstruct::VariableRef => Self::VariableRef(VariableRef(node)),
                SyntaxConstruct::MatrixExpr => Self::MatrixExpr(MatrixExpr(node)),
                SyntaxConstruct::CallExpr => Self::CallExpr(CallExpr(node)),
                SyntaxConstruct::PostfixExpr => Self::PostfixExpr(PostfixExpr(node)),
                SyntaxConstruct::StringLiteral => Self::StringLiteral(StringLiteral(node)),
                SyntaxConstruct::CommandExpr => Self::CommandExpr(CommandExpr(node)),
                SyntaxConstruct::CellExpr => Self::CellExpr(CellExpr(node)),
                SyntaxConstruct::CellIndexExpr => Self::CellIndexExpr(CellIndexExpr(node)),
                SyntaxConstruct::FieldExpr => Self::FieldExpr(FieldExpr(node)),
                SyntaxConstruct::AnonFn => Self::AnonFn(AnonFn(node)),
                SyntaxConstruct::FnHandle => Self::FnHandle(FnHandle(node)),
                SyntaxConstruct::MetaclassQuery => Self::MetaclassQuery(MetaclassQuery(node)),
                SyntaxConstruct::MagicColon => Self::MagicColon(MagicColon(node)),
                SyntaxConstruct::MagicEnd => Self::MagicEnd(MagicEnd(node)),
                SyntaxConstruct::Placeholder => Self::Placeholder(Placeholder(node)),
                SyntaxConstruct::SuperclassRef => Self::SuperclassRef(SuperclassRef(node)),
                SyntaxConstruct::Root
                | SyntaxConstruct::Error
                | SyntaxConstruct::Block
                | SyntaxConstruct::FnDef
                | SyntaxConstruct::IfStmt
                | SyntaxConstruct::ForLoop
                | SyntaxConstruct::WhileLoop
                | SyntaxConstruct::BreakStmt
                | SyntaxConstruct::ContinueStmt
                | SyntaxConstruct::SwitchStmt
                | SyntaxConstruct::TryStmt
                | SyntaxConstruct::UnwindProtectStmt
                | SyntaxConstruct::DoUntilStmt
                | SyntaxConstruct::ReturnStmt
                | SyntaxConstruct::SpmdStmt
                | SyntaxConstruct::DeclStmt
                | SyntaxConstruct::ParamList
                | SyntaxConstruct::ClassDef
                | SyntaxConstruct::ClassBlock
                | SyntaxConstruct::ClassAttributes => return None,
            };
        } else {
            return None;
        }

        Some(result)
    }
}

impl BinaryExpr {
    pub fn lhs(&self) -> Option<Expr> {
        self.0.children().find_map(Expr::cast)
    }

    pub fn rhs(&self) -> Option<Expr> {
        self.0.children().filter_map(Expr::cast).nth(1)
    }

    pub fn op(&self) -> Option<SyntaxToken> {
        self.0
            .children_with_tokens()
            .filter_map(SyntaxElement::into_token)
            .find(|token| {
                if let SyntaxKind::LexToken(inner) = token.kind() {
                    is_assignment(inner)
                        || matches!(
                            inner,
                            TokenKind::Plus
                                | TokenKind::Minus
                                | TokenKind::Asterisk
                                | TokenKind::Slash
                                | TokenKind::ElmtMult
                                | TokenKind::ElmtDiv
                                | TokenKind::LeftDiv
                                | TokenKind::ElmtLeftDiv
                                | TokenKind::Caret
                                | TokenKind::ElmtPow
                                | TokenKind::Colon
                                | TokenKind::EqualsEquals
                                | TokenKind::NotEquals
                                | TokenKind::LessThan
                                | TokenKind::GreaterThan
                                | TokenKind::LessThanEquals
                                | TokenKind::GreaterThanEquals
                                | TokenKind::TildeEquals
                                | TokenKind::And
                                | TokenKind::Or
                                | TokenKind::ElmtAnd
                                | TokenKind::ElmtOr
                        )
                } else {
                    false
                }
            })
    }
}

impl UnaryExpr {
    pub fn expr(&self) -> Option<Expr> {
        self.0.children().find_map(Expr::cast)
    }

    pub fn op(&self) -> Option<SyntaxToken> {
        self.0
            .children_with_tokens()
            .filter_map(SyntaxElement::into_token)
            .find(|token| {
                matches!(
                    token.kind(),
                    SyntaxKind::LexToken(
                        TokenKind::Minus
                            | TokenKind::Plus
                            | TokenKind::Not
                            | TokenKind::Tilde
                            | TokenKind::PlusPlus
                            | TokenKind::MinusMinus
                    )
                )
            })
    }
}

impl ParenExpr {
    pub fn expr(&self) -> Option<Expr> {
        self.0.children().find_map(Expr::cast)
    }
}

impl Literal {
    /// Returns the value of the literal as a u64
    ///
    /// # Panics
    ///
    /// Panics if there are no more tokens left
    ///
    /// # Errors
    ///
    /// Returns None if the token is not a valid u64
    #[must_use]
    pub fn parse(&self) -> Option<u64> {
        self.0.first_token().unwrap().text().parse().ok()
    }

    /// Whether this is a hexadecimal or binary number that doesn't fit in its type, which is an
    /// error. Decimal numbers are floating point, so they always fit.
    fn overflows(&self) -> bool {
        let Some(token) = self.0.first_token() else {
            return false;
        };
        let text = token.text().to_ascii_lowercase().replace('_', "");
        let (digits, radix) = if let Some(digits) = text.strip_prefix("0x") {
            (digits, 16)
        } else if let Some(digits) = text.strip_prefix("0b") {
            (digits, 2)
        } else {
            return false;
        };
        let (digits, bits) = match digits.split_once(['u', 's']) {
            Some((digits, bits)) => (digits, bits.parse().unwrap_or(64)),
            None => (digits, 64),
        };
        let digits = digits.trim_start_matches('0');
        !digits.is_empty()
            && u64::from_str_radix(digits, radix).map_or(true, |value| {
                value.checked_shr(bits).is_some_and(|rest| rest != 0)
            })
    }

    #[must_use]
    pub fn cast(node: SyntaxNode) -> Option<Self> {
        if node.kind() == SyntaxConstruct::Literal.into() {
            Some(Self(node))
        } else {
            None
        }
    }
}

impl VariableRef {
    /// Returns the name of the variable
    ///
    /// # Errors
    ///
    /// Returns None if erronously called on a node that is not a variable reference
    #[must_use]
    pub fn name(&self) -> Option<SyntaxToken> {
        self.0.first_token()
    }
}

impl CallExpr {
    #[must_use]
    pub fn func(&self) -> Option<Expr> {
        self.0.children().find_map(Expr::cast)
    }

    pub fn args(&self) -> impl Iterator<Item = Expr> {
        self.0.children().filter_map(Expr::cast).skip(1)
    }
}

impl PostfixExpr {
    #[must_use]
    pub fn expr(&self) -> Option<Expr> {
        self.0.children().find_map(Expr::cast)
    }

    #[must_use]
    pub fn op(&self) -> Option<SyntaxToken> {
        self.0
            .children_with_tokens()
            .filter_map(SyntaxElement::into_token)
            .find(|token| {
                matches!(
                    token.kind(),
                    SyntaxKind::LexToken(
                        TokenKind::Transpose
                            | TokenKind::ElmtTranspose
                            | TokenKind::PlusPlus
                            | TokenKind::MinusMinus
                    )
                )
            })
    }
}

impl StringLiteral {
    /// Returns the string value, handling repeated quotes and escape sequences.
    #[must_use]
    pub fn value(&self) -> String {
        self.decode().0
    }

    /// Whether the string has its closing quote.
    fn is_terminated(&self) -> bool {
        self.decode().1
    }

    fn decode(&self) -> (String, bool) {
        let token = self.0.first_token();
        let mut chars = token.as_ref().map_or("", |t| t.text()).chars().peekable();
        let quote = chars.next();
        let mut value = String::new();

        while let Some(c) = chars.next() {
            if Some(c) == quote {
                if chars.next_if_eq(&c).is_none() {
                    return (value, true);
                }
                value.push(c);
            } else if c == '\\' && quote == Some('"') {
                match chars.next() {
                    Some('n') => value.push('\n'),
                    Some('t') => value.push('\t'),
                    Some('r') => value.push('\r'),
                    Some('0') => value.push('\0'),
                    Some('\n') | None => {} // the string continues in the next line
                    Some(c @ ('\\' | '"' | '\'')) => value.push(c),
                    // Less common escape sequences are left as they are
                    Some(c) => value.extend(['\\', c]),
                }
            } else {
                value.push(c);
            }
        }
        (value, false)
    }
}

/// The text of the tokens of a node that are of the given kinds, in order.
fn texts(node: &SyntaxNode, kinds: &'static [TokenKind]) -> impl Iterator<Item = String> {
    node.children_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .filter(|token| matches!(token.kind(), SyntaxKind::LexToken(kind) if kinds.contains(&kind)))
        .map(|token| token.text().to_owned())
}

impl CommandExpr {
    #[must_use]
    pub fn name(&self) -> Option<String> {
        texts(&self.0, &[TokenKind::Identifier]).next()
    }

    /// The arguments as written, including quotes.
    pub fn args(&self) -> impl Iterator<Item = String> {
        texts(&self.0, &[TokenKind::CommandArg])
    }
}

impl CellExpr {
    pub fn elements(&self) -> impl Iterator<Item = Expr> {
        self.0.children().filter_map(Expr::cast)
    }
}

impl CellIndexExpr {
    #[must_use]
    pub fn cell(&self) -> Option<Expr> {
        self.0.children().find_map(Expr::cast)
    }

    pub fn args(&self) -> impl Iterator<Item = Expr> {
        self.0.children().filter_map(Expr::cast).skip(1)
    }
}

impl FieldExpr {
    #[must_use]
    pub fn base(&self) -> Option<Expr> {
        self.0.children().find_map(Expr::cast)
    }

    /// The name of the field in `s.name`.
    #[must_use]
    pub fn name(&self) -> Option<String> {
        texts(&self.0, &[TokenKind::Identifier]).next()
    }

    /// The expression that gives the name of the field in `s.(expr)`.
    #[must_use]
    pub fn dynamic_name(&self) -> Option<Expr> {
        self.0.children().filter_map(Expr::cast).nth(1)
    }
}

impl AnonFn {
    /// The names of the parameters.
    pub fn param_names(&self) -> impl Iterator<Item = SyntaxToken> {
        self.0
            .children()
            .filter(|node| node.kind() == SyntaxConstruct::ParamList.into())
            .flat_map(|list| list.children())
            .filter_map(|param| param_name(&param))
    }

    pub fn params(&self) -> impl Iterator<Item = Expr> {
        self.0
            .children()
            .filter(|node| node.kind() == SyntaxConstruct::ParamList.into())
            .flat_map(|list| list.children())
            .filter_map(Expr::cast)
    }

    #[must_use]
    pub fn body(&self) -> Option<Expr> {
        self.0.children().find_map(Expr::cast)
    }
}

impl FnHandle {
    /// The name of the function, which may include packages: `package.name`.
    #[must_use]
    pub fn name(&self) -> String {
        texts(&self.0, &[TokenKind::Identifier, TokenKind::Dot]).collect()
    }
}

impl ClassDef {
    /// The name, which comes after the attributes if there are any.
    #[must_use]
    pub fn name(&self) -> Option<SyntaxToken> {
        self.0
            .children_with_tokens()
            .filter_map(SyntaxElement::into_token)
            .find(|token| token.kind() == TokenKind::Identifier.into())
    }

    pub fn blocks(&self) -> impl Iterator<Item = ClassBlock> {
        self.0.children().filter_map(ClassBlock::cast)
    }
}

impl ClassBlock {
    /// What the block contains: `properties`, `methods`, `events` or `enumeration`.
    #[must_use]
    pub fn keyword(&self) -> String {
        texts(&self.0, &[TokenKind::Identifier])
            .next()
            .unwrap_or_default()
    }

    pub fn body(&self) -> impl Iterator<Item = Stmt> {
        self.0.children().filter_map(Stmt::cast)
    }
}

impl SuperclassRef {
    /// The method or object before the `@`.
    #[must_use]
    pub fn expr(&self) -> Option<Expr> {
        self.0.children().find_map(Expr::cast)
    }

    #[must_use]
    pub fn superclass(&self) -> String {
        texts(&self.0, &[TokenKind::Identifier, TokenKind::Dot]).collect()
    }
}

impl SpmdStmt {
    pub fn body(&self) -> impl Iterator<Item = Stmt> {
        self.0.children().filter_map(Stmt::cast)
    }
}

impl MetaclassQuery {
    /// The name of the class, which may include packages.
    #[must_use]
    pub fn name(&self) -> String {
        texts(&self.0, &[TokenKind::Identifier, TokenKind::Dot]).collect()
    }
}

impl DoUntilStmt {
    pub fn body(&self) -> impl Iterator<Item = Stmt> {
        self.children_around_until(true).filter_map(Stmt::cast)
    }

    #[must_use]
    pub fn condition(&self) -> Option<Expr> {
        self.children_around_until(false).find_map(Expr::cast)
    }

    fn children_around_until(&self, before: bool) -> impl Iterator<Item = SyntaxNode> {
        let until = self
            .0
            .children_with_tokens()
            .find(|element| element.kind() == TokenKind::UntilKw.into())
            .map_or(self.0.text_range().end(), |token| {
                token.text_range().start()
            });
        self.0
            .children()
            .filter(move |node| (node.text_range().start() < until) == before)
    }
}

impl DeclStmt {
    #[must_use]
    pub fn is_persistent(&self) -> bool {
        texts(&self.0, &[TokenKind::PersistentKw]).next().is_some()
    }

    /// The variables declared, which are assignments if they have an initial value.
    pub fn variables(&self) -> impl Iterator<Item = Stmt> {
        self.0.children().filter_map(Stmt::cast)
    }
}

impl FnDef {
    /// The part between `function` and the body: `[outputs] = name (parameters)`.
    #[must_use]
    pub fn header(&self) -> Option<SyntaxNode> {
        same_line_node_after(&self.0, TokenKind::FnKw)
    }

    /// The header without the outputs: `name (parameters)`.
    fn signature(&self) -> Option<SyntaxNode> {
        let header = self.header()?;
        if assignment_operator(&header).is_some() {
            header.children().nth(1)
        } else {
            Some(header)
        }
    }

    /// The node with the name of the function. It isn't a single token in methods like `set.a`.
    #[must_use]
    pub fn name(&self) -> Option<SyntaxNode> {
        let signature = self.signature()?;
        let name = if signature.kind() == SyntaxConstruct::CallExpr.into() {
            signature.first_child()?
        } else {
            signature
        };
        let is_name = [SyntaxConstruct::VariableRef, SyntaxConstruct::FieldExpr]
            .into_iter()
            .any(|construct| name.kind() == construct.into());
        is_name.then_some(name)
    }

    /// The names of the outputs.
    #[must_use]
    pub fn outputs(&self) -> Vec<SyntaxToken> {
        self.header()
            .map_or_else(Vec::new, |header| assigned_variables(&header))
    }

    /// The names of the parameters.
    pub fn params(&self) -> impl Iterator<Item = SyntaxToken> {
        let signature = self
            .signature()
            .filter(|signature| signature.kind() == SyntaxConstruct::CallExpr.into());
        let params = signature
            .into_iter()
            .flat_map(|call| call.children().skip(1));
        params.filter_map(|param| param_name(&param))
    }

    /// The parameters along with their default values and parentheses, as they are written.
    #[must_use]
    pub fn params_text(&self) -> String {
        let (Some(signature), Some(name)) = (self.signature(), self.name()) else {
            return String::new();
        };
        let name_end = trimmed_range(&name).end();
        let end = trimmed_range(&signature).end();
        let start = signature.text_range().start();
        signature.text().to_string()[usize::from(name_end - start)..usize::from(end - start)]
            .to_owned()
    }

    /// Whether it ends with `end` or `endfunction`.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        let mut tokens = self
            .0
            .children_with_tokens()
            .filter_map(SyntaxElement::into_token);
        tokens.any(|token| {
            token.kind() == TokenKind::EndKw.into() || token.kind() == TokenKind::EndFnKw.into()
        })
    }

    pub fn body(&self) -> impl Iterator<Item = Stmt> {
        let header = self.header();
        self.0
            .children()
            .filter(move |node| Some(node) != header.as_ref())
            .filter_map(Stmt::cast)
    }
}

/// Returns the name of a parameter, which may have a default value.
fn param_name(param: &SyntaxNode) -> Option<SyntaxToken> {
    let name = if assignment_operator(param).is_some() {
        param.first_child()?
    } else {
        param.clone()
    };
    VariableRef::cast(name)?.name()
}

/// Returns the variables that an expression assigns to, if it's an assignment. This includes the
/// ones where only a part is assigned: `x` in `x.a(1) = 2`.
#[must_use]
pub fn assigned_variables(expr: &SyntaxNode) -> Vec<SyntaxToken> {
    fn collect(target: &SyntaxNode, variables: &mut Vec<SyntaxToken>) {
        if let Some(variable) = VariableRef::cast(target.clone()) {
            variables.extend(variable.name());
        } else if target.kind() == SyntaxConstruct::MatrixExpr.into() {
            for element in target.children() {
                collect(&element, variables);
            }
        } else if let Some(base) = target.first_child() {
            collect(&base, variables);
        }
    }

    let mut variables = Vec::new();
    if assignment_operator(expr) == Some(TokenKind::Equals)
        && let Some(target) = expr.first_child()
    {
        collect(&target, &mut variables);
    }
    variables
}

/// Returns the node after a keyword, if there is one in the same line.
fn same_line_node_after(parent: &SyntaxNode, keyword: TokenKind) -> Option<SyntaxNode> {
    parent
        .children_with_tokens()
        .skip_while(|element| element.kind() != keyword.into())
        .skip(1)
        .take_while(|element| element.kind() != TokenKind::Newline.into())
        .find_map(SyntaxElement::into_node)
}

/// The range of a node without the trivia at its end.
#[must_use]
pub fn trimmed_range(node: &SyntaxNode) -> TextRange {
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

impl IfStmt {
    #[must_use]
    pub fn condition(&self) -> Option<Expr> {
        self.0.children().find_map(Expr::cast)
    }

    pub fn body(&self) -> impl Iterator<Item = Stmt> {
        self.0.children().filter_map(Stmt::cast).skip(1)
    }
}

impl WhileLoop {
    #[must_use]
    pub fn condition(&self) -> Option<Expr> {
        self.0.children().find_map(Expr::cast)
    }

    pub fn body(&self) -> impl Iterator<Item = Stmt> {
        self.0.children().filter_map(Stmt::cast).skip(1)
    }
}

impl ForLoop {
    pub fn body(&self) -> impl Iterator<Item = Stmt> {
        self.0.children().filter_map(Stmt::cast).skip(1)
    }
}

impl SwitchStmt {
    #[must_use]
    pub fn condition(&self) -> Option<Expr> {
        self.0.children().find_map(Expr::cast)
    }

    pub fn body(&self) -> impl Iterator<Item = Stmt> {
        self.0.children().filter_map(Stmt::cast).skip(1)
    }
}

impl TryStmt {
    /// The variable where the error is stored: `err` in `catch err`.
    #[must_use]
    pub fn error_variable(&self) -> Option<SyntaxToken> {
        VariableRef::cast(same_line_node_after(&self.0, TokenKind::CatchKw)?)?.name()
    }

    pub fn body(&self) -> impl Iterator<Item = Stmt> {
        self.0.children().filter_map(Stmt::cast)
    }
}

impl UnwindProtectStmt {
    pub fn body(&self) -> impl Iterator<Item = Stmt> {
        self.0.children().filter_map(Stmt::cast)
    }
}

impl MatrixExpr {
    pub fn elements(&self) -> impl Iterator<Item = Expr> {
        self.0.children().filter_map(Expr::cast)
    }
}

#[derive(Debug)]
pub enum Stmt {
    VariableDef(VariableDef),
    FnDef(FnDef),
    IfStmt(IfStmt),
    ForLoop(ForLoop),
    WhileLoop(WhileLoop),
    BreakStmt(BreakStmt),
    ContinueStmt(ContinueStmt),
    SwitchStmt(SwitchStmt),
    TryStmt(TryStmt),
    UnwindProtectStmt(UnwindProtectStmt),
    DoUntilStmt(DoUntilStmt),
    ReturnStmt(ReturnStmt),
    SpmdStmt(SpmdStmt),
    DeclStmt(DeclStmt),
    ClassDef(ClassDef),
    Expr(Expr),
}

impl Stmt {
    #[must_use]
    pub fn cast(node: SyntaxNode) -> Option<Self> {
        if let Some(var_def) = VariableDef::cast(node.clone()) {
            return Some(Self::VariableDef(var_def));
        }
        let result = match node.kind() {
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::FnDef) => Self::FnDef(FnDef(node)),
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::IfStmt) => Self::IfStmt(IfStmt(node)),
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::ForLoop) => Self::ForLoop(ForLoop(node)),
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::WhileLoop) => {
                Self::WhileLoop(WhileLoop(node))
            }
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::BreakStmt) => {
                Self::BreakStmt(BreakStmt(node))
            }
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::ContinueStmt) => {
                Self::ContinueStmt(ContinueStmt(node))
            }
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::SwitchStmt) => {
                Self::SwitchStmt(SwitchStmt(node))
            }
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::TryStmt) => Self::TryStmt(TryStmt(node)),
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::UnwindProtectStmt) => {
                Self::UnwindProtectStmt(UnwindProtectStmt(node))
            }
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::DoUntilStmt) => {
                Self::DoUntilStmt(DoUntilStmt(node))
            }
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::ReturnStmt) => {
                Self::ReturnStmt(ReturnStmt(node))
            }
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::DeclStmt) => {
                Self::DeclStmt(DeclStmt(node))
            }
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::SpmdStmt) => {
                Self::SpmdStmt(SpmdStmt(node))
            }
            SyntaxKind::SyntaxConstruct(SyntaxConstruct::ClassDef) => {
                Self::ClassDef(ClassDef(node))
            }
            _ => Self::Expr(Expr::cast(node)?),
        };
        Some(result)
    }
}

#[derive(Debug)]
pub enum Expr {
    BinaryExpr(BinaryExpr),
    Literal(Literal),
    ParenExpr(ParenExpr),
    UnaryExpr(UnaryExpr),
    VariableRef(VariableRef),
    MatrixExpr(MatrixExpr),
    CallExpr(CallExpr),
    PostfixExpr(PostfixExpr),
    StringLiteral(StringLiteral),
    CommandExpr(CommandExpr),
    CellExpr(CellExpr),
    CellIndexExpr(CellIndexExpr),
    FieldExpr(FieldExpr),
    AnonFn(AnonFn),
    FnHandle(FnHandle),
    MetaclassQuery(MetaclassQuery),
    MagicColon(MagicColon),
    MagicEnd(MagicEnd),
    Placeholder(Placeholder),
    SuperclassRef(SuperclassRef),
}

#[derive(Debug)]
pub struct BinaryExpr(SyntaxNode);

#[derive(Debug)]
pub struct Literal(SyntaxNode);

#[derive(Debug)]
pub struct ParenExpr(SyntaxNode);

#[derive(Debug)]
pub struct UnaryExpr(SyntaxNode);

#[cfg(test)]
mod tests {
    use super::*;
    use expect_test::expect;
    use parser::parse;

    fn get_root(input: &str) -> Root {
        let parse = parse(input);
        Root::cast(parse.syntax()).unwrap()
    }

    #[test]
    fn get_variable_defs() {
        let input = r#"a = 12;
b = a - 1
c = a * b"#;
        let root = get_root(input);
        let v: Vec<_> = root.get_variable_definitions().collect();
        let output = format!("{v:?}");
        let expected_output = expect![
            "[VariableDef(InfixExpr@0..6), VariableDef(InfixExpr@8..18), VariableDef(InfixExpr@18..27)]"
        ];

        expected_output.assert_eq(&output);
    }

    #[test]
    fn get_variable_refs() {
        let input = r#"a = 12;
a + 3
b = a - 1"#;
        let root = get_root(input);
        let v = root.get_variable_references();

        let output = format!("{v:?}");
        let expected_output = expect![[
            "[VariableRef(VariableRef@0..2), VariableRef(VariableRef@8..10), VariableRef(VariableRef@14..16), VariableRef(VariableRef@18..20)]"
        ]];

        expected_output.assert_eq(&output);
    }
}
