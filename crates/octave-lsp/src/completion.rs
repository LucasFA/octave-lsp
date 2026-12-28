//! Suggests names to complete the one being written.

use ast::{ClassDef, Expr, FieldExpr, FnDef, TypedSyntaxNode, trimmed_range};
use lsp_types::{CompletionItem, CompletionItemKind};
use std::collections::HashSet;
use syntax::{SyntaxConstruct, SyntaxKind, SyntaxNode, SyntaxToken, TokenKind};
use text_size::TextSize;

use crate::definition::{functions, member_names, visible_variables};

/// The functions that come with Octave 8.4.
const BUILTINS: &str = include_str!("builtins.txt");

const KEYWORDS: &[&str] = &[
    "break",
    "case",
    "catch",
    "classdef",
    "continue",
    "do",
    "else",
    "elseif",
    "end",
    "end_try_catch",
    "end_unwind_protect",
    "endclassdef",
    "endenumeration",
    "endevents",
    "endfor",
    "endfunction",
    "endif",
    "endmethods",
    "endparfor",
    "endproperties",
    "endspmd",
    "endswitch",
    "endwhile",
    "for",
    "function",
    "global",
    "if",
    "otherwise",
    "parfor",
    "persistent",
    "return",
    "spmd",
    "switch",
    "try",
    "until",
    "unwind_protect",
    "unwind_protect_cleanup",
    "while",
];

/// Names to suggest, without repetitions. The first kind given to a name is the one that is kept.
struct Completions<'a> {
    prefix: &'a str,
    names: HashSet<String>,
    items: Vec<CompletionItem>,
}

impl Completions<'_> {
    fn add(&mut self, kind: CompletionItemKind, name: &str) {
        if name.starts_with(self.prefix) && self.names.insert(name.to_string()) {
            self.items.push(CompletionItem {
                label: name.to_string(),
                kind: Some(kind),
                ..CompletionItem::default()
            });
        }
    }
}

/// Returns the names that can be written at an offset of a document, given its syntax tree and the
/// functions defined in other files.
pub fn completions(
    root: &SyntaxNode,
    offset: TextSize,
    external_functions: &[String],
) -> Vec<CompletionItem> {
    let token = root.token_at_offset(offset).left_biased();
    let before = token.as_ref().map_or("", |token| {
        let length = offset - token.text_range().start();
        &token.text()[..usize::from(length)]
    });
    let kind = token.as_ref().map(SyntaxToken::kind);
    let is_name = matches!(
        kind,
        Some(SyntaxKind::LexToken(kind))
            if kind == TokenKind::Identifier || kind.is_keyword_statement()
    );
    let mut completions = Completions {
        prefix: if is_name { before } else { "" },
        names: HashSet::new(),
        items: Vec::new(),
    };

    let Some(token) = &token else {
        add_functions(&mut completions, root, external_functions);
        add_keywords(&mut completions);
        return completions.items;
    };
    let Some(parent) = token.parent() else {
        return Vec::new();
    };

    match kind {
        Some(SyntaxKind::LexToken(
            TokenKind::Comment
            | TokenKind::BlockComment
            | TokenKind::String
            | TokenKind::CommandArg
            | TokenKind::Number,
        )) => return Vec::new(),
        Some(SyntaxKind::LexToken(TokenKind::Continuation)) if !before.ends_with('\n') => {
            return Vec::new();
        }
        Some(SyntaxKind::LexToken(TokenKind::Dot | TokenKind::Identifier))
            if parent.kind() == SyntaxConstruct::FieldExpr.into() =>
        {
            add_fields(&mut completions, root, &parent);
            return completions.items;
        }
        _ => {}
    }

    // A name for a new function
    if parent
        .ancestors()
        .find_map(FnDef::cast)
        .is_some_and(|function| is_name && function.name().as_ref() == Some(&parent))
    {
        return Vec::new();
    }

    let is_handle = parent.kind() == SyntaxConstruct::FnHandle.into();
    if !is_handle {
        for variable in visible_variables(&enclosing_node(&parent, offset)) {
            // The one being written isn't defined by that
            if variable != *token {
                completions.add(CompletionItemKind::VARIABLE, variable.text());
            }
        }
    }
    add_functions(&mut completions, root, external_functions);
    if !is_handle {
        add_keywords(&mut completions);
    }
    completions.items
}

fn add_functions(completions: &mut Completions, root: &SyntaxNode, external: &[String]) {
    let local = functions(root).map(|(name, _)| name);
    let builtins = BUILTINS.lines().map(str::to_string);
    for name in local.chain(external.iter().cloned()).chain(builtins) {
        completions.add(CompletionItemKind::FUNCTION, &name);
    }
}

fn add_keywords(completions: &mut Completions) {
    for keyword in KEYWORDS {
        completions.add(CompletionItemKind::KEYWORD, keyword);
    }
}

/// Adds the fields used elsewhere with the same variable, and the members of the class.
fn add_fields(completions: &mut Completions, root: &SyntaxNode, field: &SyntaxNode) {
    let base_path = |node: &SyntaxNode| path(&FieldExpr::cast(node.clone())?.base()?);
    let Some(base) = base_path(field) else {
        return;
    };

    for class in root.children().filter_map(ClassDef::cast) {
        for block in class.blocks() {
            let kind = match block.keyword().as_str() {
                "methods" => CompletionItemKind::METHOD,
                _ => CompletionItemKind::FIELD,
            };
            for member in member_names(&block) {
                completions.add(kind, member.text());
            }
        }
    }

    for node in root.descendants().filter(|node| node != field) {
        if let Some(name) = FieldExpr::cast(node.clone()).and_then(|field| field.name())
            && base_path(&node).as_ref() == Some(&base)
        {
            completions.add(CompletionItemKind::FIELD, &name);
        }
    }
}

/// Identifies where a value is stored, regardless of indices: `a.b` for `a(1).b{2}`.
fn path(expr: &Expr) -> Option<String> {
    match expr {
        Expr::VariableRef(variable) => Some(variable.name()?.text().to_string()),
        Expr::CallExpr(call) => path(&call.func()?),
        Expr::CellIndexExpr(index) => path(&index.cell()?),
        Expr::FieldExpr(field) => Some(format!("{}.{}", path(&field.base()?)?, field.name()?)),
        _ => None,
    }
}

/// Returns the innermost node that contains an offset, given the one with the token before it.
/// Nodes include the trivia after them, so the offset may be past the end of a function.
fn enclosing_node(node: &SyntaxNode, offset: TextSize) -> SyntaxNode {
    let mut enclosing = node.clone();
    for ancestor in node.ancestors() {
        let is_closed_function = FnDef::cast(ancestor.clone()).is_some_and(|f| f.is_closed());
        if is_closed_function
            && offset > trimmed_range(&ancestor).end()
            && let Some(parent) = ancestor.parent()
        {
            enclosing = parent;
        }
    }
    enclosing
}

#[cfg(test)]
mod tests {
    use super::completions;
    use text_size::TextSize;

    /// Returns the completions at `$0` as `Kind name`, in alphabetical order.
    fn complete(text: &str) -> Vec<String> {
        let offset = TextSize::try_from(text.find("$0").unwrap()).unwrap();
        let root = parser::parse(&text.replace("$0", "")).syntax();
        let mut items: Vec<_> = completions(&root, offset, &["zz_external".to_string()])
            .into_iter()
            .map(|item| format!("{:?} {}", item.kind.unwrap(), item.label))
            .collect();
        items.sort();
        items
    }

    #[track_caller]
    fn check(text: &str, expected: &[&str]) {
        assert_eq!(complete(text), expected, "{text}");
    }

    #[test]
    fn variables_in_scope() {
        check(
            "zz_a = 1;\nzz_a = 2;\nzz$0",
            &["Function zz_external", "Variable zz_a"],
        );
        check(
            "zz_a = 1;\nfunction zz_f (zz_b)\n x = zz$0;\nend",
            &["Function zz_external", "Function zz_f", "Variable zz_b"],
        );
        check(
            "f = @(zz_a) zz$0;",
            &["Function zz_external", "Variable zz_a"],
        );
    }

    #[test]
    fn variables_around_functions() {
        check(
            "function zz_f (zz_a)\n x;\nend\nzz$0",
            &["Function zz_external", "Function zz_f"],
        );
        let has_param = |text| complete(text).contains(&"Variable zz_a".to_string());
        assert!(has_param("function f (zz_a)\n $0\nend"));
        assert!(!has_param("function f (zz_a)\n x;\nend\n$0"));
        // There is no `end`, so everything is inside
        assert!(has_param("function f (zz_a)\n x;\n$0"));
    }

    #[test]
    fn keywords() {
        check("endwh$0", &["Keyword endwhile"]);
        check("unwind_protect_$0", &["Keyword unwind_protect_cleanup"]);
    }

    #[test]
    fn builtin_functions() {
        check("x = strspl$0", &["Function strsplit"]);
        // Defining a variable or function with the same name hides it
        check("strsplit = 1;\nstrspl$0", &["Variable strsplit"]);
    }

    #[test]
    fn without_prefix() {
        let items = complete("zz_a = 1;\nx = $0");
        for item in ["Variable zz_a", "Function zz_external", "Function sin"] {
            assert!(items.contains(&item.to_string()), "{item}");
        }
    }

    #[test]
    fn fields() {
        check(
            "s.aa = 1; s.ab.c = 2; t.ad = 3;\ns.a$0",
            &["Field aa", "Field ab"],
        );
        check("s.aa = 1; s.ab.c = 2;\ns.$0", &["Field aa", "Field ab"]);
        check("s.a.b = 1; s.c = 1;\ns.a.$0", &["Field b"]);
        check("s(1).aa = 1;\ns(2).$0", &["Field aa"]);
        check("s.aa = 1;\ns.$0\nx = 1;", &["Field aa"]);
    }

    #[test]
    fn class_members() {
        check(
            "classdef c\n properties\n aa;\n end\n methods\n function ab (self)\n self.a$0\n end\n end\nend",
            &["Field aa", "Method ab"],
        );
    }

    #[test]
    fn handles_and_function_names() {
        check("zz_a = 1;\nf = @zz$0", &["Function zz_external"]);
        check("function zz$0", &[]);
    }

    #[test]
    fn nowhere_else() {
        for text in [
            "zz_a = 1;\n% zz$0",
            "zz_a = 1;\n'zz$0'",
            "zz_a = 1;\n'zz$0",
            "zz_a = 1;\n\"zz$0",
            "zz_a = 1;\nhold zz$0",
            "%{\nzz$0\n%}",
            "x = 12$0",
            "x = 1.$0",
            "x ...$0",
        ] {
            check(text, &[]);
        }
    }
}
