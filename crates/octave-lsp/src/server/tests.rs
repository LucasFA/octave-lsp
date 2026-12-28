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
