//! Finds where names are defined.

use ast::{
    AnonFn, ClassBlock, ClassDef, DeclStmt, FnDef, TryStmt, TypedSyntaxNode, VariableRef,
    assigned_variables, trimmed_range,
};
use syntax::{SyntaxConstruct, SyntaxKind, SyntaxNode, SyntaxToken, TokenKind};
use text_size::{TextRange, TextSize};

/// What a name refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Definition {
    /// Something defined in the same document, whose name is in this range.
    Local(TextRange),
    /// A function that isn't in the document, which may be in another file.
    External(String),
}

/// Finds the definition of the name at an offset of a document, given its syntax tree.
pub fn definition(root: &SyntaxNode, offset: TextSize) -> Option<Definition> {
    let name = name_at(root, offset)?;
    let parent = name.parent()?;
    let SyntaxKind::SyntaxConstruct(construct) = parent.kind() else {
        return None;
    };

    match construct {
        SyntaxConstruct::VariableRef => {
            if let Some(variable) = find_variable(&name) {
                return Some(Definition::Local(variable.text_range()));
            }
        }
        // These can't refer to variables
        SyntaxConstruct::CommandExpr | SyntaxConstruct::FnHandle => {}
        SyntaxConstruct::FieldExpr => {
            return find_member(root, name.text()).map(Definition::Local);
        }
        SyntaxConstruct::ClassDef => return Some(Definition::Local(name.text_range())),
        _ => return None,
    }

    let function = functions(root).find(|(function, _)| function == name.text());
    Some(match function {
        Some((_, range)) => Definition::Local(range),
        None => Definition::External(name.text().to_string()),
    })
}

/// Returns the identifier at an offset, or right before it.
pub fn name_at(root: &SyntaxNode, offset: TextSize) -> Option<SyntaxToken> {
    root.token_at_offset(offset)
        .find(|token| token.kind() == TokenKind::Identifier.into())
}

/// Finds where the variable that a token refers to is first defined.
fn find_variable(name: &SyntaxToken) -> Option<SyntaxToken> {
    visible_variables(&name.parent()?)
        .into_iter()
        .find(|variable| variable.text() == name.text())
}

/// Returns every definition of the variables that can be used in a node, starting with the
/// innermost scope.
pub fn visible_variables(node: &SyntaxNode) -> Vec<SyntaxToken> {
    let mut variables = Vec::new();
    for ancestor in node.ancestors() {
        if let Some(function) = AnonFn::cast(ancestor.clone()) {
            variables.extend(function.param_names());
        } else if let Some(function) = FnDef::cast(ancestor.clone()) {
            // The name of the function is out of its scope
            if function.name().as_ref() == Some(node) {
                return Vec::new();
            }
            variables.extend(function.outputs());
            variables.extend(function.params());
            collect_variables(&ancestor, &mut variables);
            break;
        } else if ancestor.parent().is_none() {
            collect_variables(&ancestor, &mut variables);
        }
    }
    variables
}

/// Collects the variables defined in a node, leaving out the ones in other scopes inside it.
fn collect_variables(node: &SyntaxNode, variables: &mut Vec<SyntaxToken>) {
    for child in node.children() {
        let is_scope = [
            SyntaxConstruct::FnDef,
            SyntaxConstruct::ClassDef,
            SyntaxConstruct::ParamList,
        ]
        .into_iter()
        .any(|construct| child.kind() == construct.into());
        if is_scope {
            continue;
        }

        if DeclStmt::cast(child.clone()).is_some() {
            let declared = child.children().filter_map(VariableRef::cast);
            variables.extend(declared.filter_map(|variable| variable.name()));
        } else if let Some(statement) = TryStmt::cast(child.clone()) {
            variables.extend(statement.error_variable());
        }
        variables.extend(assigned_variables(&child));
        collect_variables(&child, variables);
    }
}

/// Returns the names of the functions of a document, and where they are.
pub fn functions(root: &SyntaxNode) -> impl Iterator<Item = (String, TextRange)> {
    root.children()
        .filter_map(FnDef::cast)
        .filter_map(|function| function.name())
        .map(|name| {
            let text = name.text().to_string().trim_end().to_string();
            (text, trimmed_range(&name))
        })
}

/// Returns the name of the function or class that other files see: the first one.
pub fn main_name(root: &SyntaxNode) -> Option<TextRange> {
    let first = root.children().next()?;
    match ClassDef::cast(first.clone()) {
        Some(class) => Some(class.name()?.text_range()),
        None => Some(trimmed_range(&FnDef::cast(first)?.name()?)),
    }
}

/// Finds a method or property of the class in the document.
fn find_member(root: &SyntaxNode, name: &str) -> Option<TextRange> {
    let classes = root.children().filter_map(ClassDef::cast);
    let blocks = classes.flat_map(|class| class.blocks().collect::<Vec<_>>());
    blocks
        .flat_map(|block| member_names(&block))
        .find(|member| member.text() == name)
        .map(|member| member.text_range())
}

/// Returns the names of what is defined in a block of a class.
pub fn member_names(block: &ClassBlock) -> Vec<SyntaxToken> {
    let is_attributes = |node: &SyntaxNode| node.kind() == SyntaxConstruct::ClassAttributes.into();
    let members = block
        .syntax()
        .children()
        .filter(|node| !is_attributes(node));
    members
        .filter_map(|member| match FnDef::cast(member.clone()) {
            Some(function) => VariableRef::cast(function.name()?)?.name(),
            None => member.first_token(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Definition, definition};
    use text_size::{TextRange, TextSize};

    fn find(text: &str) -> Option<Definition> {
        let offset = TextSize::try_from(text.find("$0").unwrap()).unwrap();
        let root = parser::parse(&text.replace("$0", "")).syntax();
        definition(&root, offset)
    }

    /// Checks that the definition of the name at `$0` is the one between `«` and `»`.
    #[track_caller]
    fn check(text: &str) {
        let without_cursor = text.replace("$0", "");
        let start = without_cursor.find('«').unwrap();
        let end = without_cursor.replace('«', "").find('»').unwrap();
        let expected = TextRange::new(start.try_into().unwrap(), end.try_into().unwrap());

        let definition = find(&text.replace(['«', '»'], ""));
        assert_eq!(definition, Some(Definition::Local(expected)), "{text}");
    }

    #[track_caller]
    fn check_external(text: &str, name: &str) {
        let expected = Definition::External(name.to_string());
        assert_eq!(find(text), Some(expected), "{text}");
    }

    #[test]
    fn variables() {
        check("«x» = 1;\ny = x$0;");
        check("«x» = 1;\ny = $0x;");
        check("«x»$0 = 1;");
        check("«x» = 1;\nx = 2;\ny = $0x;");
        check("[a, «x»] = f ();\ny = $0x;");
        check("«x»(3).a{2} = 1;\ny = $0x;");
        check("[a.b, «x»{1}] = f ();\ny = $0x;");
        check("if y\n «x» = 1;\nend\n$0x");
        check("y = («x» = 1);\n$0x");
        check("a = «x» = 1;\n$0x");
    }

    #[test]
    fn variables_defined_by_statements() {
        check("for «k» = 1:3\n $0k\nend");
        check("for («k» = 1:3)\n $0k\nend");
        check("global «g» h\n$0g");
        check("persistent h = 1 «g» = 2\n$0g");
        check("try\n f;\ncatch «err»\n $0err\nend");
    }

    #[test]
    fn parameters_and_outputs() {
        check("function y = f («x», z)\n y = $0x;\nend");
        check("function y = f (z, «x» = 2)\n y = $0x;\nend");
        check("function [a, «y»] = f (x)\n y$0 = x;\nend");
    }

    #[test]
    fn functions_have_their_own_variables() {
        check("x = 1;\nfunction f («x»)\n $0x\nend");
        check("function f\n x = 1;\nend\nfunction g\n «x» = 1;\n $0x\nend");
        check_external("function f\n x = 1;\nend\nfunction g\n $0x\nend", "x");
    }

    #[test]
    fn anonymous_function_parameters() {
        check("x = 1;\nf = @(«x») $0x + 1;");
        check("«x» = 1;\nf = @(y) $0x + y;");
        check("f = @(«x») @(y) $0x + y;");
        check_external("f = @(x) 1;\n$0x", "x");
    }

    #[test]
    fn functions() {
        check("function «f» (x)\nend\nfunction g\n $0f (1);\nend");
        check("function «f» (x)\nend\ng = @$0f;");
        check("function «f» (x)\nend\n$0f on");
        check("function «f»$0 (x)\nend");
        // Variables take precedence
        check("function f\nend\n«f» = 1;\n$0f");
    }

    #[test]
    fn functions_in_other_files() {
        check_external("y = $0foo (1);", "foo");
        check_external("y = @$0foo;", "foo");
        check_external("$0hold on", "hold");
    }

    #[test]
    fn class_members() {
        check(
            "classdef c\n methods\n function «m» (o)\n end\n function n (o)\n o.$0m ();\n end\n end\nend",
        );
        check(
            "classdef c\n properties\n «p» = 1;\n end\n methods\n function n (o)\n o.$0p\n end\n end\nend",
        );
    }

    #[test]
    fn not_names() {
        for text in [
            "x = 1;\ny.$0x",
            "x = 1;\n'$0x'",
            "x = 1; % $0x",
            "x = 1;\nhold $0x",
            "i$0f x, end",
            "$0",
            "x(e$0nd)",
        ] {
            assert_eq!(find(text), None, "{text}");
        }
    }
}
