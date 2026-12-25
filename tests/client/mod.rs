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

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const PATIENCE: Duration = Duration::from_secs(60);
static PROJECTS: AtomicUsize = AtomicUsize::new(0);

pub fn program() -> PathBuf {
    let test = std::env::current_exe().expect("the path of the test");
    test.ancestors()
        .map(|directory| directory.join("examples/menu"))
        .find(|program| program.is_file())
        .expect("cargo builds the example menu before the tests")
}

pub struct Project {
    root: PathBuf,
}

impl Project {
    pub fn new(files: &[(&str, &str)]) -> Self {
        let number = PROJECTS.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("rust-lsp-common-{}-{number}", std::process::id()));
        let project = Self { root };
        std::fs::create_dir_all(&project.root).expect("creating the project");
        for (path, text) in files {
            let path = project.root.join(path);
            std::fs::create_dir_all(path.parent().expect("a directory"))
                .expect("creating a directory");
            std::fs::write(path, text).expect("writing a file");
        }
        project
    }

    pub fn path(&self, file: &str) -> String {
        self.root
            .join(file)
            .to_string_lossy()
            .trim_end_matches('/')
            .to_string()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub struct Client {
    root: String,
    server: Child,
    input: Option<ChildStdin>,
    output: Receiver<Value>,
    reading: Option<JoinHandle<()>>,
    unread: Vec<Value>,
    requests: i64,
}

impl Client {
    pub fn start(project: &Project, encodings: &Value) -> Self {
        Self::start_with_roots(project, encodings, &[""])
    }

    pub fn start_with_roots(project: &Project, encodings: &Value, roots: &[&str]) -> Self {
        let capabilities = json!({ "general": { "positionEncodings": encodings } });
        Self::start_with(project, &capabilities, roots)
    }

    pub fn start_with(project: &Project, capabilities: &Value, roots: &[&str]) -> Self {
        let mut server = Command::new(program())
            .arg("lsp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("starting the example menu");
        let mut reader = BufReader::new(server.stdout.take().expect("the output of the server"));
        let (sender, output) = channel();
        let reading = std::thread::spawn(move || {
            while let Some(message) = read(&mut reader) {
                if sender.send(message).is_err() {
                    return;
                }
            }
        });
        let input = server.stdin.take();
        let mut client = Self {
            root: project.path(""),
            server,
            input,
            output,
            reading: Some(reading),
            unread: Vec::new(),
            requests: 0,
        };
        let folders: Vec<Value> = roots
            .iter()
            .map(|root| json!({ "uri": client.uri(root), "name": root }))
            .collect();
        let id = client.send_request(
            "initialize",
            json!({ "capabilities": capabilities, "workspaceFolders": folders }),
        );
        client.response(id);
        client.notify("initialized", json!({}));
        client
    }

    pub fn uri(&self, file: &str) -> String {
        format!("file://{}/{file}", self.root)
            .trim_end_matches('/')
            .replace(' ', "%20")
    }

    pub fn at(&self, file: &str, line: u64, character: u64) -> Value {
        json!({ "textDocument": { "uri": self.uri(file) }, "position": { "line": line, "character": character } })
    }

    fn send(&mut self, mut message: Value) {
        message["jsonrpc"] = "2.0".into();
        self.send_text(&message.to_string());
    }

    pub fn send_text(&mut self, text: &str) {
        self.send_raw(&format!("Content-Length: {}\r\n\r\n{text}", text.len()));
    }

    pub fn send_raw(&mut self, bytes: &str) {
        let input = self.input.as_mut().expect("the server listens");
        input
            .write_all(bytes.as_bytes())
            .expect("writing to the server");
        input.flush().expect("writing to the server");
    }

    pub fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({ "method": method, "params": params }));
    }

    pub fn send_request(&mut self, method: &str, params: Value) -> i64 {
        self.requests += 1;
        self.send(json!({ "id": self.requests, "method": method, "params": params }));
        self.requests
    }

    pub fn ask(&mut self, method: &str, file: &str, line: u64, character: u64) -> Value {
        let id = self.send_request(method, self.at(file, line, character));
        self.response(id)["result"].clone()
    }

    pub fn open(&mut self, file: &str, text: &str) {
        let document =
            json!({ "uri": self.uri(file), "languageId": "yaml", "version": 1, "text": text });
        self.notify("textDocument/didOpen", json!({ "textDocument": document }));
    }

    pub fn change(&mut self, file: &str, version: i64, text: &str) {
        let document = json!({ "uri": self.uri(file), "version": version });
        self.notify(
            "textDocument/didChange",
            json!({ "textDocument": document, "contentChanges": [{ "text": text }] }),
        );
    }

    pub fn save(&mut self, file: &str) {
        self.notify(
            "textDocument/didSave",
            json!({ "textDocument": { "uri": self.uri(file) } }),
        );
    }

    pub fn close(&mut self, file: &str) {
        self.notify(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": self.uri(file) } }),
        );
    }

    pub fn wait(&mut self, is_wanted: impl Fn(&Value) -> bool) -> Value {
        let end = Instant::now() + PATIENCE;
        loop {
            if let Some(index) = self.unread.iter().position(&is_wanted) {
                return self.unread.remove(index);
            }
            let left = end.saturating_duration_since(Instant::now());
            match self.output.recv_timeout(left) {
                Ok(message) => self.unread.push(message),
                Err(error) => panic!(
                    "the server sent no such message, {error}, unread: {:?}",
                    self.unread
                ),
            }
        }
    }

    pub fn response(&mut self, id: i64) -> Value {
        self.wait(|message| message["id"] == id && message.get("method").is_none())
    }

    pub fn report(&mut self, file: &str) -> Value {
        let uri = self.uri(file);
        let is_report = |message: &Value| {
            message["method"] == "textDocument/publishDiagnostics"
                && message["params"]["uri"] == uri.as_str()
        };
        self.wait(is_report)["params"].clone()
    }

    pub fn messages(&mut self, file: &str) -> Vec<String> {
        lines(&self.report(file))
    }

    pub fn wait_until(&mut self, file: &str, expected: &[&str]) {
        let end = Instant::now() + PATIENCE;
        while Instant::now() < end {
            if self.messages(file) == expected {
                return;
            }
        }
        panic!("the server never reported {expected:?}");
    }

    pub fn quiet_for(&mut self, time: Duration) -> Vec<Value> {
        std::thread::sleep(time);
        self.unread.extend(self.output.try_iter());
        std::mem::take(&mut self.unread)
    }

    pub fn messages_before_the_end_of_the_progress(&mut self) -> Vec<Value> {
        self.wait(|message| message["params"]["value"]["kind"] == "end");
        std::mem::take(&mut self.unread)
    }

    pub fn end(mut self) {
        let id = self.send_request("shutdown", Value::Null);
        self.response(id);
        self.notify("exit", Value::Null);
        assert_eq!(self.exit_code(), Some(0));
    }

    pub fn last_words(&mut self) -> String {
        assert_eq!(self.exit_code(), Some(1));
        let mut words = String::new();
        let mut errors = self.server.stderr.take().expect("the errors of the server");
        errors
            .read_to_string(&mut words)
            .expect("reading the errors of the server");
        words
    }

    pub fn close_output(&mut self) {
        self.output = channel().1;
        self.send_request("the last answer that the client reads", Value::Null);
        let reading = self.reading.take().expect("the client reads the output");
        reading.join().expect("closing the output of the server");
    }

    pub fn repeat_until_the_server_ends(&mut self, text: &str) {
        let end = Instant::now() + PATIENCE;
        let mut input = self.input.take().expect("the server listens");
        while Instant::now() < end && matches!(self.server.try_wait(), Ok(None)) {
            let _ = write!(input, "Content-Length: {}\r\n\r\n{text}", text.len());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn hang_up(&mut self) {
        self.input = None;
    }

    pub fn exit_code(&mut self) -> Option<i32> {
        let end = Instant::now() + PATIENCE;
        while Instant::now() < end {
            if let Some(status) = self
                .server
                .try_wait()
                .expect("asking for the state of the server")
            {
                return status.code();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the server never ended");
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

fn lines(report: &Value) -> Vec<String> {
    let findings = report["diagnostics"].as_array().into_iter().flatten();
    findings
        .map(|finding| {
            let (start, end) = (&finding["range"]["start"], &finding["range"]["end"]);
            let message = finding["message"].as_str().unwrap_or_default();
            format!(
                "{}:{}-{} {message}",
                start["line"], start["character"], end["character"]
            )
        })
        .collect()
}

fn read(reader: &mut impl BufRead) -> Option<Value> {
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line.trim().is_empty() {
            break;
        }
        if let Some(number) = line.strip_prefix("Content-Length: ") {
            length = number.trim().parse().ok()?;
        }
    }
    let mut text = vec![0; length];
    reader.read_exact(&mut text).ok()?;
    serde_json::from_slice(&text).ok()
}
