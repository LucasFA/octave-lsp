# octave-lsp
An (in progress!) implementation of the [LSP protocol](https://microsoft.github.io/language-server-protocol/) for the Octave language.

## Description

This is a language server for the Octave language, written in Rust. It is in development and there are no releases yet, but it can be built from source.

It is intended to be used as an extension to your editor of choice in order to provide IDE features.

## Features

- [x] Diagnostics: syntax errors, following GNU Octave 8.4
- [x] Document symbols
- [x] Go to definition: in the document, and functions in the same directory or its `private` directory
- [x] Hover: headers and help of functions, and definitions of variables
- [x] Signature help
- [x] Completion
- [ ] Rename

Hover and signature help for the functions of Octave use the documentation of the version you have installed. If `octave-cli` isn't in your `PATH`, set `octave-lsp.octave.path` in VS Code, or `octavePath` in the initialization options for other editors.

## Installation

### From the marketplace

The extension is not yet published to the marketplace.

### From source

1. Clone the repository
2. Install Rust
3. Run `cargo build --release` in the root directory

The server is `target/release/octave-lsp`. It communicates through stdin and stdout, and needs no arguments, so any editor that supports the LSP can be configured to run it for Octave files.

To try the VS Code extension:

1. Install Node.js 22
2. Run `npm install` in the `editors/code` directory
3. Open the `editors/code` directory in VS Code and press F5
4. In the new window, set `octave-lsp.server.path` to the path of the server

## Contributing

Pull requests and issues are welcome. For major changes, please open an issue to discuss what you would like to change. For information on how to contribute or the state of the project, see [CONTRIBUTING.md](CONTRIBUTING.md).

