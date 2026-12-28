//! Octave LSP server: handles LSP protocol over stdio.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use anyhow::Result;
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, Response};
use lsp_types::notification::{
    DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, Notification as _,
    PublishDiagnostics,
};
use lsp_types::request::{
    Completion, DocumentSymbolRequest, GotoDefinition, HoverRequest, Request as _,
    SignatureHelpRequest,
};
use lsp_types::{
    CompletionOptions, CompletionParams, CompletionResponse, Diagnostic, DiagnosticSeverity,
    DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
    DocumentSymbolParams, DocumentSymbolResponse, GotoDefinitionParams, GotoDefinitionResponse,
    Hover, HoverContents, HoverParams, HoverProviderCapability, Location, MarkupContent,
    MarkupKind, OneOf, PublishDiagnosticsParams, ServerCapabilities, SignatureHelp,
    SignatureHelpOptions, SignatureHelpParams, TextDocumentIdentifier, TextDocumentPositionParams,
    TextDocumentSyncCapability, TextDocumentSyncKind, Uri,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use syntax::SyntaxNode;
use text_size::{TextRange, TextSize};

use crate::completion::completions;
use crate::definition::{Definition, definition, main_name, name_at};
use crate::files;
use crate::hover;
use crate::manual::Manual;
use crate::position::{to_offset, to_range};
use crate::signature::{Call, calls_at, signature_help};
use crate::symbols;

#[cfg(test)]
mod tests;

/// Runs the LSP server on stdin/stdout.
pub fn run() -> Result<()> {
    let (connection, io_threads) = Connection::stdio();
    serve(&connection)?;
    // The writer thread ends when the connection is dropped
    drop(connection);
    io_threads.join()?;
    Ok(())
}

/// Handles the messages of a client until it asks to exit.
fn serve(connection: &Connection) -> Result<()> {
    let capabilities = ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        document_symbol_provider: Some(OneOf::Left(true)),
        definition_provider: Some(OneOf::Left(true)),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some(vec![".".to_string()]),
            ..CompletionOptions::default()
        }),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        signature_help_provider: Some(SignatureHelpOptions {
            trigger_characters: Some(vec!["(".to_string(), ",".to_string()]),
            ..SignatureHelpOptions::default()
        }),
        ..ServerCapabilities::default()
    };
    let params = connection.initialize(serde_json::to_value(capabilities)?)?;
    let octave = params["initializationOptions"]["octavePath"].as_str();

    let mut server = Server {
        connection,
        documents: HashMap::new(),
        manual: load_manual(octave.filter(|path| !path.is_empty())),
    };
    for message in &connection.receiver {
        match message {
            Message::Request(request) => {
                if connection.handle_shutdown(&request)? {
                    break;
                }
                let response = server.handle_request(request);
                connection.sender.send(response.into())?;
            }
            Message::Notification(notification) => {
                // There is no way to answer a notification, and stopping wouldn't help
                if let Err(error) = server.handle_notification(notification) {
                    eprintln!("octave-lsp: {error:#}");
                }
            }
            Message::Response(_) => {}
        }
    }
    Ok(())
}

/// The definition of a name.
struct Target {
    uri: Uri,
    /// The text of the document with the definition.
    text: String,
    /// The range of the name in that text. Scripts don't have any.
    name: Option<TextRange>,
}

struct Server<'a> {
    connection: &'a Connection,
    /// The text of the open documents, by URI.
    documents: HashMap<String, String>,
    /// The documentation of Octave, once it has been read.
    manual: Arc<OnceLock<Manual>>,
}

/// Reads the documentation of Octave in the background, since it can take seconds to start.
fn load_manual(octave: Option<&str>) -> Arc<OnceLock<Manual>> {
    let manual = Arc::new(OnceLock::new());
    let octave = octave.map(str::to_string);
    let loaded = Arc::clone(&manual);
    std::thread::spawn(move || match Manual::load(octave.as_deref()) {
        Ok(manual) => {
            let _ = loaded.set(manual);
        }
        Err(error) => eprintln!("octave-lsp: no documentation of Octave: {error:#}"),
    });
    manual
}

impl Server<'_> {
    fn handle_request(&self, request: Request) -> Response {
        let params = request.params;
        let result = match request.method.as_str() {
            DocumentSymbolRequest::METHOD => {
                answer(params, |params| self.document_symbols(&params))
            }
            GotoDefinition::METHOD => answer(params, |params: GotoDefinitionParams| {
                self.definition(&params.text_document_position_params)
            }),
            HoverRequest::METHOD => answer(params, |params: HoverParams| {
                self.hover(&params.text_document_position_params)
            }),
            Completion::METHOD => answer(params, |params: CompletionParams| {
                self.completions(&params.text_document_position)
            }),
            SignatureHelpRequest::METHOD => answer(params, |params: SignatureHelpParams| {
                self.signature_help(&params.text_document_position_params)
            }),
            method => {
                let message = format!("unknown method: {method}");
                let code = ErrorCode::MethodNotFound as i32;
                return Response::new_err(request.id, code, message);
            }
        };
        match result {
            Ok(result) => Response::new_ok(request.id, result),
            Err(error) => {
                let code = ErrorCode::InvalidParams as i32;
                Response::new_err(request.id, code, error.to_string())
            }
        }
    }

    fn document_symbols(&self, params: &DocumentSymbolParams) -> Option<DocumentSymbolResponse> {
        let root = self.syntax(&params.text_document.uri)?;
        Some(symbols::document_symbols(&root).into())
    }

    fn definition(&self, params: &TextDocumentPositionParams) -> Option<GotoDefinitionResponse> {
        let target = self.target(params)?;
        let range = target.name.unwrap_or_default();
        Some(Location::new(target.uri, to_range(&target.text, range)).into())
    }

    fn hover(&self, params: &TextDocumentPositionParams) -> Option<Hover> {
        let uri = &params.text_document.uri;
        let text = self.documents.get(uri.as_str())?;
        let name = name_at(&self.syntax(uri)?, to_offset(text, params.position))?;

        let description = if let Some(target) = self.target(params) {
            hover::describe(&parser::parse(&target.text).syntax(), target.name?)?
        } else {
            let offset = name.text_range().start();
            self.manual
                .get()?
                .describe(&external_function(&self.syntax(uri)?, offset)?)?
        };
        Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value: description,
            }),
            range: Some(to_range(text, name.text_range())),
        })
    }

    fn completions(&self, params: &TextDocumentPositionParams) -> Option<CompletionResponse> {
        let uri = &params.text_document.uri;
        let text = self.documents.get(uri.as_str())?;
        let offset = to_offset(text, params.position);
        let external = files::to_path(uri).map(|path| files::visible_functions(&path));
        let external = external.unwrap_or_default();
        Some(completions(&self.syntax(uri)?, offset, &external).into())
    }

    fn signature_help(&self, params: &TextDocumentPositionParams) -> Option<SignatureHelp> {
        let uri = &params.text_document.uri;
        let text = self.documents.get(uri.as_str())?;
        let root = self.syntax(uri)?;
        // Indexing a variable looks like a call, and may be an argument of one
        calls_at(&root, to_offset(text, params.position))
            .iter()
            .find_map(|call| self.call_signatures(uri, text, &root, call))
    }

    fn call_signatures(
        &self,
        uri: &Uri,
        text: &str,
        root: &SyntaxNode,
        call: &Call,
    ) -> Option<SignatureHelp> {
        let offset = call.name.text_range().start();
        let position = to_range(text, call.name.text_range()).start;
        let document = TextDocumentIdentifier::new(uri.clone());
        let params = TextDocumentPositionParams::new(document, position);
        if let Some(target) = self.target(&params) {
            let root = parser::parse(&target.text).syntax();
            let header = hover::function_header(&root, target.name?)?;
            signature_help(&[&header], call.argument)
        } else {
            let function = external_function(root, offset)?;
            signature_help(&self.manual.get()?.signatures(&function), call.argument)
        }
    }

    /// Finds what the name at a position of a document refers to.
    fn target(&self, params: &TextDocumentPositionParams) -> Option<Target> {
        let uri = &params.text_document.uri;
        let text = self.documents.get(uri.as_str())?;
        let root = self.syntax(uri)?;
        match definition(&root, to_offset(text, params.position))? {
            Definition::Local(name) => Some(Target {
                uri: uri.clone(),
                text: text.clone(),
                name: Some(name),
            }),
            Definition::External(name) => {
                let path = files::find_function(&files::to_path(uri)?, &name)?;
                let (uri, text) = self.read(&path)?;
                let name = main_name(&parser::parse(&text).syntax());
                Some(Target { uri, text, name })
            }
        }
    }

    /// Returns the URI and text of a file, which may be open and have unsaved changes.
    fn read(&self, path: &Path) -> Option<(Uri, String)> {
        for (uri, text) in &self.documents {
            // Clients don't all encode the same characters, so the URIs can't be compared
            let uri: Uri = uri.parse().ok()?;
            if files::to_path(&uri).as_deref() == Some(path) {
                return Some((uri, text.clone()));
            }
        }
        let contents = std::fs::read(path).ok()?;
        let text = String::from_utf8_lossy(&contents).into_owned();
        Some((files::to_uri(path)?, text))
    }

    /// Returns the syntax tree of an open document.
    fn syntax(&self, uri: &Uri) -> Option<SyntaxNode> {
        let text = self.documents.get(uri.as_str())?;
        Some(parser::parse(text).syntax())
    }

    fn handle_notification(&mut self, notification: Notification) -> Result<()> {
        let params = notification.params;
        match notification.method.as_str() {
            DidOpenTextDocument::METHOD => {
                let params: DidOpenTextDocumentParams = serde_json::from_value(params)?;
                self.update(params.text_document.uri, params.text_document.text)?;
            }
            DidChangeTextDocument::METHOD => {
                let params: DidChangeTextDocumentParams = serde_json::from_value(params)?;
                // Each change has the full text, since that's the kind of sync we ask for
                if let Some(change) = params.content_changes.into_iter().next_back() {
                    self.update(params.text_document.uri, change.text)?;
                }
            }
            DidCloseTextDocument::METHOD => {
                let params: DidCloseTextDocumentParams = serde_json::from_value(params)?;
                let uri = params.text_document.uri;
                self.documents.remove(uri.as_str());
                self.publish_diagnostics(uri, Vec::new())?;
            }
            _ => {}
        }
        Ok(())
    }

    fn update(&mut self, uri: Uri, text: String) -> Result<()> {
        let diagnostics = diagnostics(&text);
        self.documents.insert(uri.to_string(), text);
        self.publish_diagnostics(uri, diagnostics)
    }

    fn publish_diagnostics(&self, uri: Uri, diagnostics: Vec<Diagnostic>) -> Result<()> {
        let params = PublishDiagnosticsParams {
            uri,
            diagnostics,
            version: None,
        };
        let notification = Notification::new(PublishDiagnostics::METHOD.to_string(), params);
        self.connection.sender.send(notification.into())?;
        Ok(())
    }
}

/// Returns the name of the function that is used at an offset, if the document doesn't define it.
fn external_function(root: &SyntaxNode, offset: TextSize) -> Option<String> {
    match definition(root, offset)? {
        Definition::External(name) => Some(name),
        Definition::Local(_) => None,
    }
}

/// Answers a request with what `handler` returns, given its parameters.
fn answer<P: DeserializeOwned, R: Serialize>(
    params: serde_json::Value,
    handler: impl FnOnce(P) -> R,
) -> serde_json::Result<serde_json::Value> {
    serde_json::to_value(handler(serde_json::from_value(params)?))
}

fn diagnostics(text: &str) -> Vec<Diagnostic> {
    let diagnostic = |range: TextRange, message: String| Diagnostic {
        range: to_range(text, range),
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some("octave-lsp".to_string()),
        message,
        ..Diagnostic::default()
    };

    let parse = parser::parse(text);
    let validation_errors = ast::validation::validate(&parse.syntax());
    let parse_errors = parse.errors().iter();
    parse_errors
        .map(|error| diagnostic(error.range, error.message()))
        .chain(
            validation_errors
                .iter()
                .map(|error| diagnostic(error.range(), error.message())),
        )
        .collect()
}
