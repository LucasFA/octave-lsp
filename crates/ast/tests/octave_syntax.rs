//! Checks which code is reported as invalid. GNU Octave 8.4 agrees with every case in here.
#![warn(clippy::pedantic)]

fn errors(input: &str) -> Vec<String> {
    let parse = parser::parse(input);
    let syntax = parse.syntax();
    assert_eq!(syntax.text(), input, "the tree must contain all the text");

    let parse_errors = parse.errors().iter().map(ToString::to_string);
    let validation_errors = ast::validation::validate(&syntax);
    parse_errors
        .chain(validation_errors.iter().map(ToString::to_string))
        .collect()
}

#[track_caller]
fn check_valid(inputs: &[&str]) {
    let failures: Vec<_> = inputs
        .iter()
        .map(|input| (input, errors(input)))
        .filter(|(_, errors)| !errors.is_empty())
        .collect();
    assert!(failures.is_empty(), "errors in valid code: {failures:#?}");
}

#[track_caller]
fn check_invalid(inputs: &[&str]) {
    let failures: Vec<_> = inputs.iter().filter(|i| errors(i).is_empty()).collect();
    assert!(failures.is_empty(), "no errors in: {failures:#?}");
}

#[test]
fn numbers() {
    check_valid(&[
        "x = 0:0.1:1;",
        "x = 99999999999999999999;",
        "x = 1_000 + 0x1Fu8 + 0b101 + 1e3i;",
        "x = 0xFFFFFFFFFFFFFFFF;",
        "x = 0xFFu8;",
        "x = 1./y; x = 1.';",
    ]);
    check_invalid(&["x = 0x1FFFFFFFFFFFFFFFF;", "x = 0x1FFu8;", "x = 0b2;"]);
}

#[test]
fn strings() {
    check_valid(&[
        r#"x = "a""b\"c";"#,
        "x = 'a''b';",
        r#"printf ("50%% of %d\n", 3); # comment"#,
        "x = 'é';",
        "x = \"a\\\nb\";",
    ]);
    check_invalid(&["x = \"abc", "x = 'abc", "x = 'abc\ny = 1;"]);
}

#[test]
fn assignments() {
    check_valid(&[
        "x = y = 3;",
        "x = (y = 3) + 1;",
        "(x) = 3;",
        "f() = 3;",
        "x.y(end).z{end + 1} = 3;",
        "x.(\"a\") = 1;",
        "[a b] = f; [a.b, c{1}] = g;",
        "[~, a] = f;",
        "[a](1) = 2;",
        "x ^= 2; x |= 1; x &= 2; x++; --x; x.y ++;",
        "if (a = 3) b, end",
    ]);
    check_invalid(&[
        "3 = x;",
        "x = 3 = 4;",
        "1 + x = 4;",
        "x' = 3;",
        "-x = 3;",
        "a:b = 3;",
        "{a} = 3;",
        "[a, 1] = f;",
        "[a, b + 1] = f;",
        "[a, b] += 3;",
        "x + 1 += 3;",
        "x = 3 += 2;",
        "a++b;",
    ]);
}

#[test]
fn placeholders() {
    check_valid(&["f = @(~, x) x;", "function f(~, x)\nend"]);
    check_invalid(&[
        "[!, a] = f;",
        "f = @(!, x) x;",
        "f(~, 1);",
        "f(~);",
        "x = [1, ~];",
        "x = [a, ~, b];",
    ]);
}

#[test]
fn matrices() {
    check_valid(&[
        "x = [1 2\n3 4];",
        "x = [\n];",
        "x = [1, 2,\n3];",
        "x = [1; 2;; 3];",
        "x = [,1];",
        "x = [a ...\n b];",
        "x = [1 % foo\n2 # bar\n];",
        "x = [f(1,\n2), 3];",
        "x = {1 2; 'a' \"b\"};",
        "x = {@(x) x +1, 2};",
        "x = [a']; y = [a ']'];",
        "x = [a, b](1)';",
        "x = [a - b, a -b, a-b];",
        "x = [a .b];",
        "x = [a, 'b' ; \"c\"'];",
        "x = {:}; x = [:, 1];",
        "x = {{1}{2}};",
        "x = ['a'(1)];",
    ]);
    check_invalid(&[
        "x = [1 +\n2];",
        "x = [1,,2];",
        "x = [1, 2;",
        "x = [1, 2);",
        "x = [\"a\"'b'];",
        "x = [a'b];",
        "x = [(1)b];",
        "x = [[1][2]];",
    ]);
}

#[test]
fn calls_and_indexing() {
    check_valid(&[
        "x(:, end);",
        "x = c{:};",
        "f (a = 1);",
        "x = ifelse (a, b) (1);",
        "x = a.b'.c;",
        "x = (a\n+ b);",
        "a.if = 3;",
        "x = a(:)(1:end-1);",
        "x = y.(\"a b\");",
        "x = a';b = c';",
        "a ' b '",
        "x(1) -1\nx -1",
    ]);
    check_invalid(&["f(1; 2);", "f(1,)", "f(a, , b);", "x = 1:end;", "f(1"]);
}

#[test]
fn function_handles() {
    check_valid(&[
        "x = @sin;  y = @(varargin) 1; z = @() disp (\"a\");",
        "x = @(varargin) numel (varargin){:};",
        "cellfun (@(x) x.^2 + 1, c);",
        "x = ?foo;",
    ]);
    check_invalid(&["f = @();", "f = @;"]);
}

#[test]
fn statements() {
    check_valid(&[
        "x = 1\ny = 2",
        "x = 3;;",
        "x = 3,,",
        "x = 1; # there",
        "%{\nabc '(\n%}\nx = 1;",
        "x = 1 + ...\n 2;",
        "hold on; cd ..",
        "error (\"a\"); error \"b c\"; error 'b c';",
        "global a = 1 b = 2; persistent c;",
    ]);
    check_invalid(&[
        "x = 1 2;",
        "x = 1; y = 2 z = 3;",
        "x if y, end",
        "x = \ny = 2;",
        "x = )",
        "global )",
        "global",
    ]);
}

#[test]
fn control_flow() {
    check_valid(&[
        "if x y, end",
        "if (x) y end",
        "if a, elseif b, else c, end",
        "while (x) y; z, endwhile",
        "for i=1:3 y; end",
        "for (i = 1:3) y; endfor",
        "do x++; until x > 3",
        "switch x case 1 y; end",
        "switch (x)\n case {1, 'a'}\n y;\n otherwise\n z;\n endswitch",
        "try, x; catch err, y; end",
        "try\n x;\ncatch err\n y;\nend_try_catch",
        "unwind_protect x; unwind_protect_cleanup y; end",
        "spmd\n x = 1;\nend",
        "spmd, x; endspmd",
    ]);
    check_invalid(&[
        "if x",
        "if x, y, endwhile",
        "if x, y, end z",
        "if x, y, end end",
        "if x, else, else, end",
        "if x, else, y; elseif z, end",
        "switch x, otherwise, y; case 1, z; end",
        "end",
        "do x; until y z;",
        "else",
    ]);
}

#[test]
fn functions() {
    check_valid(&[
        "function f\n x = 1;\nend",
        "function r = f (a, b = 2, varargin)\n r = a;\nendfunction",
        "function [a, b] = f ()\n a = b = 1;\nend",
        "function f\n x;\nfunction g\n if y, z; end\n",
        "function f\n x;\nend\nfunction g\n y;\nend",
        "1;\nfunction f\n x;\nend\nf",
        "function [] = f (), end",
        "function [a varargout] = f, end",
        "f = @(x = 1) x;",
    ]);
    check_invalid(&[
        "function f\n if x\n y;\nendfunction",
        "function f (x.y), end",
        "function f (1), end",
        "function f (~ = 1), end",
        "function f (x += 1), end",
        "function f (x)', end",
        "function @f, end",
        "function !f, end",
        "function y == f, end",
        "function r = f = g, end",
        "function a.b.c (x), end",
        "function a.b = f, end",
        "function (a) = f, end",
        "function [a.b] = f, end",
        "function [~, b] = f, end",
        "function [a, b = 1] = f, end",
        "f = @(1) x;",
        "f = @(x.y) x;",
        "f = @([a]) x;",
    ]);
}

#[test]
fn classes() {
    check_valid(&[
        "classdef foo\nend",
        "classdef foo < bar & pkg.baz\nendclassdef",
        "classdef (Sealed = true) foo\n properties\n a = 1\n c;\n endproperties\nend",
        "classdef foo\n properties (Constant, Access = private)\n a = pi;\n end\nend",
        "classdef foo\n events\n changed;\n endevents\nend",
        "classdef foo\n enumeration\n red (1);\n blue (2);\n endenumeration\nend",
        "classdef foo < bar\n methods\n function obj = foo (x)\n obj@bar (x);\n end\n \
         function set.a (obj, v)\n obj.a = v;\n end\n endmethods\nend",
        "classdef foo\n methods (Static)\n function r = f ()\n r = obj.f@bar (1);\n end\n end\nend",
        "methods = 1; properties = methods; events (1);",
    ]);
    check_invalid(&[
        "classdef foo\n x = 1;\nend",
        "classdef foo\n properties\n a = 1 b\n end\nend",
        "classdef foo\n methods\n end",
        "classdef\nend",
    ]);
}

#[test]
fn function_named_end() {
    check_valid(&["function r = end (x, k, n)\n r = 1;\nend"]);
}

#[test]
fn one_error_per_mistake() {
    for input in [
        "y = );\nx = 1;",
        "y = 1 +;",
        "f(1, ;\nx = 1;",
        "x = [1, 2);\ny = 1;",
        "if x\n y = (1;\nend\nz = 2;",
        "x = $;",
        "x = [1,,2];",
        "end\nx = 1;",
    ] {
        let errors = errors(input);
        assert_eq!(errors.len(), 1, "{input:?}: {errors:#?}");
    }
}

/// Run with `OCTAVE_CORPUS=/usr/share/octave cargo test -p ast -- --ignored corpus`
#[test]
#[ignore = "needs a directory with valid .m files"]
fn corpus() {
    fn visit(directory: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(&path, files);
            } else if path.extension().is_some_and(|extension| extension == "m") {
                files.push(path);
            }
        }
    }

    let mut files = Vec::new();
    visit(std::env::var("OCTAVE_CORPUS").unwrap().as_ref(), &mut files);
    // Octave has it to test that it's invalid
    files.retain(|file| !file.ends_with("classdef/plist_t1.m"));
    let mut failures = 0;
    for file in &files {
        let text = String::from_utf8_lossy(&std::fs::read(file).unwrap()).into_owned();
        if let Some(error) = errors(&text).first() {
            failures += 1;
            println!("{}: {error}", file.display());
        }
    }
    assert_eq!(failures, 0, "of {} files", files.len());
}
