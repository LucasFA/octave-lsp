//! Describes what is under the cursor.

use ast::{ClassDef, Expr, FnDef, TryStmt, TypedSyntaxNode, trimmed_range};
use syntax::{SyntaxConstruct, SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken, TokenKind};
use text_size::TextRange;

/// Describes something in Markdown, given the syntax tree of the document that defines it and the
/// range of its name there.
pub fn describe(root: &SyntaxNode, name: TextRange) -> Option<String> {
    let token = root.token_at_offset(name.start()).right_biased()?;

    for ancestor in token.parent_ancestors() {
        if let Some(function) = FnDef::cast(ancestor.clone()) {
            let header = function.header()?;
            if !header.text_range().contains_range(name) {
                break;
            }
            let code = text_between(&ancestor, &header);
            let is_name = function
                .name()
                .is_some_and(|node| trimmed_range(&node) == name);
            let help = is_name.then(|| help(&ancestor, &header.last_token()?));
            return Some(markdown(&code, help.flatten().as_deref()));
        }
        if let Some(class) = ClassDef::cast(ancestor.clone())
            && class.name()?.text_range() == name
        {
            let help = help(&ancestor, &class.name()?);
            return Some(markdown(&first_line(&ancestor), help.as_deref()));
        }
    }

    Some(markdown(&definition_text(&token)?, None))
}

/// Shows code, which may be empty, and its help.
pub fn markdown(code: &str, help: Option<&str>) -> String {
    let mut blocks = Vec::new();
    if !code.is_empty() {
        blocks.push(format!("```octave\n{code}\n```"));
    }
    if let Some(help) = help {
        // The help is usually aligned with spaces
        blocks.push(format!("```text\n{help}\n```"));
    }
    blocks.join("\n")
}

/// Returns the header of the function whose name is in a range of a document.
pub fn function_header(root: &SyntaxNode, name: TextRange) -> Option<String> {
    let token = root.token_at_offset(name.start()).right_biased()?;
    let function = token.parent_ancestors().find_map(FnDef::cast)?;
    if trimmed_range(&function.name()?) != name {
        return None;
    }
    let header = text_between(function.syntax(), &function.header()?);
    Some(header.strip_prefix("function")?.trim_start().to_string())
}

/// Returns the code that defines a variable or property, given its name there.
fn definition_text(name: &SyntaxToken) -> Option<String> {
    let mut definition = name.parent()?;
    while let Some(parent) = definition.parent() {
        if TryStmt::cast(parent.clone()).and_then(|statement| statement.error_variable())
            == Some(name.clone())
        {
            return Some(format!("catch {}", name.text()));
        }
        let is_part = Expr::cast(parent.clone()).is_some()
            || [SyntaxConstruct::ParamList, SyntaxConstruct::DeclStmt]
                .into_iter()
                .any(|construct| parent.kind() == construct.into());
        if !is_part {
            break;
        }
        definition = parent;
    }
    Some(first_line(&definition))
}

fn token_kind(token: &SyntaxToken) -> TokenKind {
    match token.kind() {
        SyntaxKind::LexToken(kind) => kind,
        SyntaxKind::SyntaxConstruct(_) => TokenKind::Error,
    }
}

/// The first line of a node, without comments.
fn first_line(node: &SyntaxNode) -> String {
    let mut line = String::new();
    let tokens = node.descendants_with_tokens();
    for token in tokens.filter_map(SyntaxElement::into_token) {
        if matches!(token_kind(&token), TokenKind::Newline | TokenKind::Comment) {
            break;
        }
        line += token.text().lines().next().unwrap_or_default();
        if token.text().contains('\n') {
            break;
        }
    }
    line.trim_end().to_string()
}

/// The text of a node up to the end of one inside it.
fn text_between(node: &SyntaxNode, last: &SyntaxNode) -> String {
    let start = node.text_range().start();
    let end = trimmed_range(last).end();
    node.text().to_string()[..usize::from(end - start)].to_string()
}

/// Returns the help of a function or class: the comments at the start of its body, or else the
/// ones before it.
fn help(definition: &SyntaxNode, header_end: &SyntaxToken) -> Option<String> {
    // Trivia belongs to the previous node, so the header may have the comments we look for
    let mut last = header_end.clone();
    while token_kind(&last).is_trivia() {
        last = last.prev_token()?;
    }
    // In classes there may be superclasses after the name
    let after = std::iter::successors(last.next_token(), SyntaxToken::next_token);
    let after = after.skip_while(|token| {
        definition.kind() == SyntaxConstruct::ClassDef.into()
            && !matches!(token_kind(token), TokenKind::Newline | TokenKind::Comment)
    });

    let first = definition.first_token()?;
    let before = std::iter::successors(first.prev_token(), SyntaxToken::prev_token);

    let mut lines = comment_block(after);
    if lines.is_empty() {
        lines = comment_block(before);
        lines.reverse();
    }

    let help = lines.join("\n").trim_matches('\n').to_string();
    let is_license = help.starts_with("Copyright") || help.starts_with("Author");
    // It would have to be formatted to be readable
    let is_texinfo = help.contains("-*- texinfo -*-");
    (!help.is_empty() && !is_license && !is_texinfo).then_some(help)
}

/// Returns the lines of the first comments among some tokens, up to an empty line.
fn comment_block(tokens: impl Iterator<Item = SyntaxToken>) -> Vec<String> {
    let mut lines = Vec::new();
    let mut newlines = 0;
    for token in tokens {
        match token_kind(&token) {
            TokenKind::Newline => newlines += 1,
            TokenKind::Comment => {
                let line = token.text().trim_start_matches(['%', '#']);
                lines.push(
                    line.strip_prefix(' ')
                        .unwrap_or(line)
                        .trim_end()
                        .to_string(),
                );
                newlines = 0;
            }
            TokenKind::BlockComment if lines.is_empty() => {
                // The first and last lines are the delimiters
                let contents: Vec<_> = token.text().lines().skip(1).collect();
                let contents = contents.split_last().map_or(&[][..], |(_, lines)| lines);
                return vec![contents.join("\n")];
            }
            TokenKind::Whitespace => {}
            _ => break,
        }
        if newlines > 1 && !lines.is_empty() {
            break;
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::describe;
    use expect_test::{Expect, expect};
    use text_size::TextRange;

    /// Checks the description of the name between `«` and `»`.
    fn check(text: &str, expected: &Expect) {
        let start = text.find('«').unwrap();
        let end = text.replace('«', "").find('»').unwrap();
        let range = TextRange::new(start.try_into().unwrap(), end.try_into().unwrap());
        let root = parser::parse(&text.replace(['«', '»'], "")).syntax();
        expected.assert_eq(&describe(&root, range).unwrap_or_default());
    }

    #[test]
    fn function() {
        check(
            "function [a, b] = «f» (x, y = 2) x;\nend",
            &expect![[r#"
            ```octave
            function [a, b] = f (x, y = 2)
            ```"#]],
        );
    }

    #[test]
    fn function_with_help_inside() {
        check(
            "% Not this\n\nfunction «f» (x)\n  % Does something.\n  %   indented\n  %\n  % More.\n\n  % Not this\n  x;\nend",
            &expect![[r#"
            ```octave
            function f (x)
            ```
            ```text
            Does something.
              indented

            More.
            ```"#]],
        );
    }

    #[test]
    fn function_with_help_before() {
        check(
            "## Copyright (C) someone\n\n## Does something.\nfunction «f» (x)\n  x;\nend",
            &expect![[r#"
            ```octave
            function f (x)
            ```
            ```text
            Does something.
            ```"#]],
        );
    }

    #[test]
    fn license_is_not_help() {
        check(
            "## Copyright (C) someone\n\nfunction «f» (x)\nend",
            &expect![[r#"
            ```octave
            function f (x)
            ```"#]],
        );
    }

    #[test]
    fn help_in_block_comment() {
        check(
            "function «f» (x)\n%{\nDoes something.\n%}\nend",
            &expect![[r#"
            ```octave
            function f (x)
            ```
            ```text
            Does something.
            ```"#]],
        );
    }

    #[test]
    fn help_in_texinfo_is_left_out() {
        check(
            "## -*- texinfo -*-\n## @deftypefn\nfunction «f» (x)\nend",
            &expect![[r#"
            ```octave
            function f (x)
            ```"#]],
        );
    }

    #[test]
    fn variable() {
        check(
            "if y\n  «x»  = foo (1, ...\n 2); % comment\nend",
            &expect![[r#"
            ```octave
            x  = foo (1, ...
            ```"#]],
        );
        check(
            "[a, «x»] = foo (1);",
            &expect![[r#"
            ```octave
            [a, x] = foo (1)
            ```"#]],
        );
        check(
            "for «k» = 1:3\n k;\nend",
            &expect![[r#"
            ```octave
            k = 1:3
            ```"#]],
        );
        check(
            "global «g»",
            &expect![[r#"
            ```octave
            global g
            ```"#]],
        );
        check(
            "try, x; catch «err»\n end",
            &expect![[r#"
            ```octave
            catch err
            ```"#]],
        );
    }

    #[test]
    fn parameter() {
        check(
            "function f («x», y)\n % Help\nend",
            &expect![[r#"
            ```octave
            function f (x, y)
            ```"#]],
        );
        check(
            "function «y» = f (x)\nend",
            &expect![[r#"
            ```octave
            function y = f (x)
            ```"#]],
        );
        check(
            "f = @(«x») x + 1;",
            &expect![[r#"
            ```octave
            f = @(x) x + 1
            ```"#]],
        );
    }

    #[test]
    fn class() {
        check(
            "classdef «c» < handle\n % Help\nend",
            &expect![[r#"
            ```octave
            classdef c < handle
            ```
            ```text
            Help
            ```"#]],
        );
        check(
            "classdef c\n properties\n «p» = 1;\n end\nend",
            &expect![[r#"
            ```octave
            p = 1
            ```"#]],
        );
    }
}
