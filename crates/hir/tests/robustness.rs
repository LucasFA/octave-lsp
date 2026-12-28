//! Checks that no input makes the analysis panic, or lose text.
#![warn(clippy::pedantic)]

use ast::TypedSyntaxNode;

fn analyze(input: &str) {
    let parse = parser::parse(input);
    let syntax = parse.syntax();
    assert_eq!(syntax.text(), input);
    let _ = ast::validation::validate(&syntax);
    let _ = hir::lower(&ast::Root::cast(syntax).unwrap());
}

#[test]
fn random_tokens() {
    const TOKENS: &[&str] = &[
        " ",
        " ",
        " ",
        "\n",
        "\n",
        "x",
        "y",
        "f",
        "1",
        "1.",
        ".5",
        "0x1F",
        "'",
        "\"",
        "'a'",
        "...",
        "%",
        "%{\n",
        "%}\n",
        "é",
        "$",
        "(",
        ")",
        "[",
        "]",
        "{",
        "}",
        ",",
        ";",
        ":",
        ".",
        "@",
        "~",
        "!",
        "=",
        "+=",
        "==",
        "+",
        "-",
        "++",
        "--",
        "*",
        ".^",
        "&&",
        "|",
        ".'",
        "function",
        "end",
        "endfunction",
        "if",
        "else",
        "elseif",
        "for",
        "while",
        "do",
        "until",
        "switch",
        "case",
        "otherwise",
        "try",
        "catch",
        "unwind_protect",
        "unwind_protect_cleanup",
        "global",
        "return",
        "break",
        "parfor",
        "spmd",
        "?",
    ];

    let mut state = 1_u64;
    let mut random = |bound: usize| {
        // xorshift
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % bound as u64).unwrap()
    };
    for _ in 0..20_000 {
        let input: String = (0..=random(24))
            .map(|_| TOKENS[random(TOKENS.len())])
            .collect();
        if let Err(error) = std::panic::catch_unwind(|| analyze(&input)) {
            eprintln!("input: {input:?}");
            std::panic::resume_unwind(error);
        }
    }
}

#[test]
fn deep_nesting() {
    for repeated in [
        "(",
        "[",
        "{",
        "-",
        "x = ",
        "f(",
        "x{",
        "@() ",
        "if x, ",
        "do ",
        "x'",
        "1 + ",
        "2 ^ ",
        "s.",
        "function f\n",
        "[a; ",
        "f(1, ",
        "a' ",
        "x.(",
    ] {
        println!("{repeated:?}");
        analyze(&repeated.repeat(10_000));
    }
}
