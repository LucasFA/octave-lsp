# octave-lsp — agent instructions

## Workspace

Rust workspace (`resolver = "3"`), members in `crates/*`. Edition **2024**.

## Crate architecture (dependency order)

```
lexer → syntax → parser → ast → hir → octave-lsp (binary)
```

- **lexer** — logos-based tokenizer. Logos matches what is context-free, and `Lexer` tracks the context (brackets, statement starts, previous token) that decides the rest: strings or transposes, command syntax, `end` as an index. It never drops text: invalid characters are `Error` tokens.
- **syntax** — rowan `SyntaxKind` + `SyntaxConstruct` enum, `OctaveLanguage` type.
- **parser** — Pratt parser with event/sink architecture (see: Rust Analyzer style). `parser::parse(&str) -> Parse`. Trivia reattached by `Sink`. `drop_bomb` ensures markers complete. `Context` decides whether newlines and whitespace are significant.
- **ast** — typed AST wrappers (`TypedSyntaxNode` trait) + `validation` module, for errors that don't depend on the grammar alone (assignment targets, function headers...).
- **hir** — arena-based lowering (`la_arena`, `smol_str`), `Database` for expression nodes. It has no positions, so the server doesn't use it.
- **octave-lsp** — the language server. `server.rs` handles the protocol; `symbols.rs`, `definition.rs`, `hover.rs` and `completion.rs` work on syntax trees. `--repl` starts a REPL that shows the syntax tree instead.

## Key commands

```sh
cargo build                    # all crates
cargo test                     # all tests
cargo test -p <crate>          # single crate
cargo clippy -- -D warnings    # lint (CI gates on this)
cargo fmt --all -- --check     # formatting check
cargo deny check               # advisory/license/bans
cargo depgraph --all-deps | dot -Tsvg > docs/graph.svg  # dep graph
```

## Testing

Snapshot tests via `expect_test` (`expect!` macro / `expect![[r#"..."#]]`).  
Inline in `#[cfg(test)] mod tests` beside the code. No external test framework.

```rust
// pattern used in parser, ast, hir crates:
fn check(input: &str, expected_tree: expect_test::Expect) {
    let parse = parse(input);
    expected_tree.assert_eq(&parse.debug_tree());
}
```

GNU Octave is the reference for what is valid. `crates/ast/tests/octave_syntax.rs` has tables of
valid and invalid code: check with Octave before adding to them, for example with
`octave-cli --eval "__parse_file__ ('/full/path/file.m')"`. This checks the files that come with it:

```sh
OCTAVE_CORPUS=/usr/share/octave cargo test -p ast -- --ignored corpus
```

`crates/hir/tests/robustness.rs` checks that random and deeply nested input doesn't panic or hang.

## Fuzz

Uses `cargo-fuzz` + `libfuzzer-sys`. Target: `parser → ast::validate → hir::lower`.

```sh
cargo fuzz run main -- -max_len=64
```

## CI pipeline (`.github/workflows/rust.yml`)

1. `cargo fmt --all -- --check`
2. `cargo clippy -- -D warnings`
3. `cargo build --verbose`
4. `cargo test --verbose`

## VS Code extension

`editors/code/` — TypeScript LSP client. Not yet published. The Rust binary
(`octave-lsp`) is the server; the extension is the client that wires it into VS Code.

### Current state

- **LSP server**: full text sync, diagnostics, document symbols, go to definition, hover, completion.
  Other files are only searched in the directory of the document and its `private` directory, not in
  the load path of Octave.
- **Parser** covers the syntax of Octave 8.4, including `classdef`.
- **HIR** doesn't separate the bodies of `catch` and `unwind_protect_cleanup` from the main one.
- **VS Code extension** in `editors/code/` isn't published. See the work plan above.

## Test-first workflow

Write a test that fails, check that it does, and then make it pass.

```sh
cargo test -p <crate> -- <test_name>        # single test
UPDATE_EXPECT=1 cargo test -p <crate> -- ... # update snapshots
```

## Pipeline overview (conceptual location of each concept)

| Concept | Crate | Notes |
|---|---|---|
| `+` token exists | `lexer` | `TokenKind::Plus` |
| `+` in expression tree | `parser` | Emitted as `InfixExpr` with `Plus` child token |
| `+` in CST node type | `syntax` | `SyntaxConstruct::InfixExpr` |
| `a + b` as typed node | `ast` | `Expr::BinaryExpr` |
| `a + b` as owned data | `hir` | `Expr::Binary { op: BinaryOp::Add, ... }` |

## `InfixExpr` policy

All binary operators share `SyntaxConstruct::InfixExpr`. The `ast` layer
inspects the operator token kind to classify (`Expr::BinaryExpr` vs future
`Expr::CompareExpr` vs `Expr::LogicExpr`). This avoids exploding the
`SyntaxConstruct` enum without losing semantic precision.

## Notable gotchas

- `ast::Stmt::VariableDef` still exists as a wrapper, but it's only constructed
  for `InfixExpr`-with-`=` nodes that have a `VariableRef` LHS. Assignments with
  a non-`VariableRef` LHS (e.g. `1 = 2`) return `None` from `VariableDef::name()`
  to avoid panics. The parser never emits a dedicated `SyntaxConstruct::VariableDef`.
