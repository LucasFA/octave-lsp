use super::serve;
use crate::files::{tests::TemporaryDirectory, to_uri};
use lsp_server::{Connection, Message, Notification, Request, Response};
use serde_json::{Value, json};
use std::thread::JoinHandle;
use std::time::Duration;

const URI: &str = "file:///test.m";

/// A client connected to a server in another thread.
struct Client {
    connection: Connection,
    server: JoinHandle<()>,
    next_id: i32,
}

impl Client {
    fn start() -> Self {
        let (server, client) = Connection::memory();
        let mut client = Self {
            connection: client,
            server: std::thread::spawn(move || serve(&server).unwrap()),
            next_id: 0,
        };
        client.request("initialize", json!({"capabilities": {}}));
        client.notify("initialized", json!({}));
        client
    }

    fn receive(&self) -> Message {
        let timeout = Duration::from_secs(5);
        self.connection.receiver.recv_timeout(timeout).unwrap()
    }

    fn request(&mut self, method: &str, params: Value) -> Response {
        self.next_id += 1;
        let request = Request::new(self.next_id.into(), method.to_string(), params);
        self.connection.sender.send(request.into()).unwrap();
        match self.receive() {
            Message::Response(response) => response,
            other => panic!("expected a response, got {other:?}"),
        }
    }

    fn notify(&self, method: &str, params: Value) {
        let notification = Notification::new(method.to_string(), params);
        self.connection.sender.send(notification.into()).unwrap();
    }

    /// Opens a document and returns its diagnostics.
    fn open(&self, text: &str) -> Value {
        self.open_uri(URI, text)
    }

    fn open_uri(&self, uri: &str, text: &str) -> Value {
        self.notify(
            "textDocument/didOpen",
            json!({"textDocument": {
                "uri": uri, "languageId": "octave", "version": 1, "text": text
            }}),
        );
        self.diagnostics()
    }

    fn diagnostics(&self) -> Value {
        match self.receive() {
            Message::Notification(notification) => {
                assert_eq!(notification.method, "textDocument/publishDiagnostics");
                notification.params["diagnostics"].clone()
            }
            other => panic!("expected diagnostics, got {other:?}"),
        }
    }

    fn stop(mut self) {
        self.request("shutdown", Value::Null);
        self.notify("exit", Value::Null);
        self.server.join().unwrap();
    }
}

#[test]
fn publishes_diagnostics() {
    let client = Client::start();
    assert_eq!(client.open("x = 1;"), json!([]));

    client.notify(
        "textDocument/didChange",
        json!({
            "textDocument": {"uri": URI, "version": 2},
            "contentChanges": [{"text": "x = 1;\ny = );"}]
        }),
    );
    let diagnostics = client.diagnostics();
    assert_eq!(
        diagnostics[0]["range"],
        json!({"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 5}})
    );
    client.stop();
}

#[test]
fn columns_are_utf16_code_units() {
    let client = Client::start();
    let diagnostics = client.open("x = '\u{1F600}'; y = );");
    assert_eq!(diagnostics[0]["range"]["start"]["character"], 14);
    client.stop();
}

#[test]
fn diagnostics_do_not_repeat_their_position() {
    let client = Client::start();
    let diagnostics = client.open("y = );");
    assert_eq!(
        diagnostics[0]["message"],
        "expected expression, but found ')'"
    );
    client.stop();
}

#[test]
fn clears_diagnostics_on_close() {
    let client = Client::start();
    assert_ne!(client.open("y = );"), json!([]));
    client.notify(
        "textDocument/didClose",
        json!({"textDocument": {"uri": URI}}),
    );
    assert_eq!(client.diagnostics(), json!([]));
    client.stop();
}

#[test]
fn answers_unknown_requests() {
    let mut client = Client::start();
    let response = client.request("textDocument/unknown", json!({}));
    assert_eq!(response.error.unwrap().code, -32601);
    client.stop();
}

#[test]
fn survives_malformed_messages() {
    let client = Client::start();
    client.notify("textDocument/didOpen", json!({"wrong": true}));
    assert_eq!(client.open("x = 1;"), json!([]));
    client.stop();
}

#[test]
fn document_symbols() {
    let mut client = Client::start();
    client.open("function f (x)\nend");
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": URI}}),
    );
    assert_eq!(symbols.result.unwrap()[0]["name"], "f");
    client.stop();
}

#[test]
fn go_to_definition() {
    let mut client = Client::start();
    client.open("x = 1;\ny = x;");
    let definition = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": URI}, "position": {"line": 1, "character": 4}}),
    );
    let definition = definition.result.unwrap();
    assert_eq!(definition["uri"], URI);
    assert_eq!(definition["range"]["start"]["line"], 0);
    client.stop();
}

#[test]
fn go_to_definition_in_another_file() {
    let foo = "% Help\nfunction y = foo (x)\nend";
    let directory = TemporaryDirectory::new("definition", &[("foo.m", foo), ("script.m", "1;\n")]);
    let uri = |file| to_uri(&directory.0.join(file)).unwrap().to_string();
    let mut client = Client::start();
    client.open_uri(&uri("a.m"), "foo (1);\nscript");
    let mut definition = |line| {
        let params = json!({
            "textDocument": {"uri": uri("a.m")}, "position": {"line": line, "character": 0}
        });
        client
            .request("textDocument/definition", params)
            .result
            .unwrap()
    };

    let foo = definition(0);
    assert_eq!(foo["uri"], uri("foo.m"));
    assert_eq!(foo["range"]["start"], json!({"line": 1, "character": 13}));
    // Scripts don't have a name inside
    let script = definition(1);
    assert_eq!(script["uri"], uri("script.m"));
    assert_eq!(script["range"]["start"], json!({"line": 0, "character": 0}));
    client.stop();
}

#[test]
fn hover() {
    let mut client = Client::start();
    client.open("function f (x)\n % Help\nend\nf (1);");
    let mut hover = |line, character| {
        let params = json!({
            "textDocument": {"uri": URI}, "position": {"line": line, "character": character}
        });
        client.request("textDocument/hover", params).result.unwrap()
    };
    let help = hover(3, 0);
    assert_eq!(
        help["contents"]["value"],
        "```octave\nfunction f (x)\n```\n```text\nHelp\n```"
    );
    assert_eq!(help["range"]["end"], json!({"line": 3, "character": 1}));
    assert_eq!(hover(3, 3), Value::Null);
    client.stop();
}

#[test]
fn completion() {
    let directory = TemporaryDirectory::new(
        "completion",
        &[("zz_a.m", ""), ("private/zz_b.m", ""), ("zz_c.txt", "")],
    );
    let uri = to_uri(&directory.0.join("main.m")).unwrap().to_string();
    let mut client = Client::start();
    client.open_uri(&uri, "x = zz");
    let params = json!({
        "textDocument": {"uri": uri}, "position": {"line": 0, "character": 6}
    });
    let completions = client.request("textDocument/completion", params);
    let mut labels: Vec<_> = completions
        .result
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["label"].as_str().unwrap().to_string())
        .collect();
    labels.sort();
    assert_eq!(labels, ["zz_a", "zz_b"]);
    client.stop();
}

/// Everything has to work in the middle of writing any code.
#[test]
fn incomplete_code_does_not_panic() {
    const TEXT: &str = "classdef c < h\n properties (A)\n p = 1;\n end\n methods\n \
        function [o, ~] = set.p (o, v = 2)\n % é\n o.p(end) = @(x) x.a.(v) + \"s\";\n end\n end\nend\n\
        function f\n try\n global g = {1, 'a' ; g'};\n catch e\n hold on\n end\n\
        for k = 1:3, [a.b, c{2}] = @f; end\n";

    let offsets = || (0..=TEXT.len()).filter(|offset| TEXT.is_char_boundary(*offset));
    for length in offsets() {
        let text = &TEXT[..length];
        let root = parser::parse(text).syntax();
        let _ = super::diagnostics(text);
        let _ = crate::symbols::document_symbols(&root);
        // While writing, the cursor is at the end
        let first = if length == TEXT.len() { 0 } else { length };
        for offset in offsets().filter(|offset| (first..=length).contains(offset)) {
            let offset = u32::try_from(offset).unwrap().into();
            let _ = crate::completion::completions(&root, offset, &[]);
            if let Some(crate::definition::Definition::Local(name)) =
                crate::definition::definition(&root, offset)
            {
                assert!(crate::hover::describe(&root, name).is_some());
            }
        }
    }
}
