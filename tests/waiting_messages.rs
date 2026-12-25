// Copyright 2026 Alexandre Mahdhaoui
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use std::sync::Arc;
use std::time::Duration;

use lsp_server::{Connection, Message, Notification, Request};
use rust_lsp_common::controller::LanguageControllerImpl;
use rust_lsp_common::driver::{CallError, ControllerCalls, LspDriver};
use rust_lsp_common::port::{
    DocumentError, Documents, FoundFiles, ProjectFiles, ProjectFilesError,
};
use rust_lsp_common::types::document::{Document, FileKind, Name};
use rust_lsp_common::types::schema::OpenApi;
use serde_json::{json, Value};

const LONGER_THAN_THE_DELAY_OF_A_REPORT: Duration = Duration::from_millis(60);

struct NoFiles;

impl ProjectFiles for NoFiles {
    fn files(&self, _root: &str, _patterns: &[&str]) -> Result<FoundFiles, ProjectFilesError> {
        Ok(FoundFiles::default())
    }
}

struct NoDocuments;

impl Documents for NoDocuments {
    fn describe(&self, address: &str, _path: &str) -> Result<Arc<OpenApi>, DocumentError> {
        Err(DocumentError::Unknown(address.to_string()))
    }
}

struct SlowCalls {
    client: Arc<Connection>,
}

impl ControllerCalls for SlowCalls {
    fn kind(&self, _document: &Document) -> Result<Option<String>, CallError> {
        while !self.client.sender.is_empty() {
            std::thread::yield_now();
        }
        Ok(Some("note".to_string()))
    }

    fn names(&self, _kind: &str, _document: &Document) -> Result<Vec<Name>, CallError> {
        std::thread::sleep(LONGER_THAN_THE_DELAY_OF_A_REPORT);
        Ok(Vec::new())
    }
}

fn note(method: &str, params: Value) -> Message {
    let method = method.to_string();
    Notification { method, params }.into()
}

fn request(id: i32, method: &str, params: Value) -> Message {
    Request::new(id.into(), method.to_string(), params).into()
}

#[test]
fn an_old_version_is_never_reported_while_a_newer_one_waits() {
    let (server, client) = Connection::memory();
    let client = Arc::new(client);
    let file = json!({ "uri": "file:///notes/a.note" });
    let opened = json!({ "uri": "file:///notes/a.note", "version": 1, "text": "a: 1\n" });
    let start = json!({ "line": 0, "character": 0 });
    let mut messages = vec![
        request(1, "initialize", json!({ "capabilities": {} })),
        note("initialized", json!({})),
        note("textDocument/didOpen", json!({ "textDocument": opened })),
        request(
            2,
            "textDocument/completion",
            json!({ "textDocument": file, "position": start }),
        ),
    ];
    for version in 2..=4 {
        let document = json!({ "uri": "file:///notes/a.note", "version": version });
        let changes = json!([{ "text": format!("a: {version}\n") }]);
        messages.push(note(
            "textDocument/didChange",
            json!({ "textDocument": document, "contentChanges": changes }),
        ));
    }
    messages.push(request(3, "shutdown", Value::Null));
    messages.push(note("exit", Value::Null));
    for message in messages {
        client
            .sender
            .send(message)
            .expect("the server is not started");
    }

    let kind = FileKind {
        name: "note".to_string(),
        files: Vec::new(),
        described_by: None,
    };
    let controller =
        LanguageControllerImpl::new(vec![kind], Arc::new(NoFiles), Arc::new(NoDocuments));
    let calls = SlowCalls {
        client: client.clone(),
    };
    LspDriver::new("notes", Arc::new(controller), Arc::new(calls))
        .serve(server)
        .expect("the client says shutdown and exit");

    let versions: Vec<Value> = client
        .receiver
        .try_iter()
        .filter_map(|message| match message {
            Message::Notification(note) => Some(note.params["version"].clone()),
            _ => None,
        })
        .collect();
    assert_eq!(versions, [4]);
}
