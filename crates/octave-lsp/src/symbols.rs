//! The outline of a document: its functions, and its class with the members.

use ast::{ClassBlock, ClassDef, FnDef, TypedSyntaxNode, trimmed_range};
use lsp_types::{DocumentSymbol, SymbolKind};
use syntax::{SyntaxConstruct, SyntaxNode, TokenKind};
use text_size::TextRange;

use crate::position::to_range;

/// Returns the symbols defined in a document, given its syntax tree.
pub fn document_symbols(root: &SyntaxNode) -> Vec<DocumentSymbol> {
    let text = root.text().to_string();
    children(&text, root, SymbolKind::FUNCTION)
}

fn children(text: &str, parent: &SyntaxNode, function_kind: SymbolKind) -> Vec<DocumentSymbol> {
    parent
        .children()
        .filter_map(|node| {
            if let Some(function) = FnDef::cast(node.clone()) {
                function_symbol(text, &function, function_kind)
            } else {
                class_symbol(text, &ClassDef::cast(node)?)
            }
        })
        .collect()
}

fn function_symbol(text: &str, function: &FnDef, kind: SymbolKind) -> Option<DocumentSymbol> {
    let range = trimmed_range(function.syntax());
    let name = trimmed_range(&function.name()?);
    let mut symbol = symbol(text, kind, name, range);
    let params = function.params_text();
    symbol.detail = (!params.is_empty()).then_some(params);
    let nested = children(text, function.syntax(), kind);
    symbol.children = (!nested.is_empty()).then_some(nested);
    Some(symbol)
}

fn class_symbol(text: &str, class: &ClassDef) -> Option<DocumentSymbol> {
    let range = trimmed_range(class.syntax());
    let name = class.name()?.text_range();
    let mut symbol = symbol(text, SymbolKind::CLASS, name, range);
    let members = class.blocks().flat_map(|block| block_symbols(text, &block));
    symbol.children = Some(members.collect());
    Some(symbol)
}

fn block_symbols(text: &str, block: &ClassBlock) -> Vec<DocumentSymbol> {
    let kind = match block.keyword().as_str() {
        "properties" => SymbolKind::PROPERTY,
        "events" => SymbolKind::EVENT,
        "enumeration" => SymbolKind::ENUM_MEMBER,
        _ => return children(text, block.syntax(), SymbolKind::METHOD),
    };
    let members = block.syntax().children();
    members
        .filter(|member| member.kind() != SyntaxConstruct::Error.into())
        .filter_map(|member| {
            // Both `name = value` and `name (value)` start with the name
            let name = member.first_token()?;
            (name.kind() == TokenKind::Identifier.into())
                .then(|| symbol(text, kind, name.text_range(), trimmed_range(&member)))
        })
        .collect()
}

fn symbol(text: &str, kind: SymbolKind, name: TextRange, range: TextRange) -> DocumentSymbol {
    #[allow(deprecated)] // The field `deprecated` has to be filled
    DocumentSymbol {
        name: text[name].to_string(),
        detail: None,
        kind,
        tags: None,
        deprecated: None,
        range: to_range(text, range),
        selection_range: to_range(text, name),
        children: None,
    }
}

#[cfg(test)]
mod tests {
    use super::document_symbols;
    use expect_test::{Expect, expect};
    use lsp_types::DocumentSymbol;
    use std::fmt::Write;

    fn write_symbols(output: &mut String, symbols: &[DocumentSymbol], depth: usize) {
        for symbol in symbols {
            let (range, selection) = (symbol.range, symbol.selection_range);
            assert!(range.start <= selection.start && selection.end <= range.end);
            writeln!(
                output,
                "{:indent$}{:?} {}{} lines {}-{}, name at {}:{}",
                "",
                symbol.kind,
                symbol.name,
                symbol.detail.as_deref().unwrap_or_default(),
                range.start.line,
                range.end.line,
                selection.start.line,
                selection.start.character,
                indent = depth * 2,
            )
            .unwrap();
            write_symbols(output, symbol.children.as_deref().unwrap_or(&[]), depth + 1);
        }
    }

    fn check(text: &str, expected: &Expect) {
        let mut output = String::new();
        write_symbols(
            &mut output,
            &document_symbols(&parser::parse(text).syntax()),
            0,
        );
        expected.assert_eq(&output);
    }

    #[test]
    fn functions() {
        check(
            "1;\nfunction f\n x;\nend\n\n[a, b] = f;\nfunction [r, s] = g (x, y = 2, ~)\nend\n",
            &expect![[r#"
                Function f lines 1-3, name at 1:9
                Function g (x, y = 2, ~) lines 6-7, name at 6:18
            "#]],
        );
    }

    #[test]
    fn functions_without_end() {
        check(
            "function f\n x;\n\nfunction y = g ()\n x;\n",
            &expect![[r#"
                Function f lines 0-1, name at 0:9
                Function g () lines 3-4, name at 3:13
            "#]],
        );
    }

    #[test]
    fn class_members() {
        check(
            "classdef foo < handle
  properties (Constant)
    a = 1;
    b
  end
  methods
    function obj = foo (x)
    end
    function set.b (obj, v)
    end
  end
  events
    changed
  end
  enumeration
    red (1)
  end
end
",
            &expect![[r#"
                Class foo lines 0-17, name at 0:9
                  Property a lines 2-2, name at 2:4
                  Property b lines 3-3, name at 3:4
                  Method foo (x) lines 6-7, name at 6:19
                  Method set.b (obj, v) lines 8-9, name at 8:13
                  Event changed lines 12-12, name at 12:4
                  EnumMember red lines 15-15, name at 15:4
            "#]],
        );
    }

    #[test]
    fn incomplete_code() {
        check("function", &expect![[""]]);
        check("function\n x = 1;", &expect![[""]]);
        check("classdef", &expect![[""]]);
        check("function r = \n", &expect![[""]]);
        check("function (", &expect![[""]]);
    }
}
