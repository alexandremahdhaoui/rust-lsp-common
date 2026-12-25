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

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Component, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lsp_server::{
    Connection, ErrorCode, Message, Notification, ProtocolError, Request, RequestId, Response,
};
use serde_json::{json, Value};
use thiserror::Error;

use crate::controller::{LanguageController, LanguageError};
use crate::driver::controller_calls::{Action, ControllerCalls};
use crate::driver::guarded_calls::GuardedCalls;
use crate::driver::position::{Encoding, Ranges};
use crate::driver::transport::{self, ReadError, Threads};
use crate::driver::uri::{path_of, uri_of};
use crate::types::document::{Document, Finding, Offer, Place, Position, Severity, Target};
use crate::util::carry::Carry;
use crate::util::error_chain::error_chain;
use crate::util::lines::Lines;

const DELAY_OF_REPORT: Duration = Duration::from_millis(50);

#[derive(Debug, Error)]
pub enum ServeError {
    #[error("greeting the client")]
    Greeting(#[from] ProtocolError),
    #[error("the client closed the connection without the message exit")]
    ClientGone,
    #[error("the client sent exit without shutdown")]
    ExitWithoutShutdown,
    #[error("reading the next message of the client")]
    Reading(#[source] ReadError),
    #[error("writing to the client")]
    Writing(#[source] std::io::Error),
}

struct Failure {
    code: ErrorCode,
    message: String,
}

impl Failure {
    fn incomplete(method: &str) -> Self {
        Self {
            code: ErrorCode::InvalidParams,
            message: format!("the parameters of {method} are incomplete"),
        }
    }
}

impl From<LanguageError> for Failure {
    fn from(error: LanguageError) -> Self {
        Self {
            code: ErrorCode::RequestFailed,
            message: error_chain(&error),
        }
    }
}

pub struct LspDriver {
    name: String,
    controller: Arc<dyn LanguageController>,
    calls: Arc<dyn ControllerCalls>,
}

enum Input {
    Client(Message),
    ClientGone,
    Checked {
        path: String,
        run: u64,
        text: String,
        answer: Result<Vec<Finding>, String>,
    },
    Acted(Result<Target, String>),
}

enum Kind {
    Known(String),
    Foreign,
    Failed(String),
}

struct OpenText {
    uri: String,
    version: Value,
    kind: Kind,
    document: Document,
    lines: Lines,
    failed_names: Option<String>,
    run: u64,
    saved: Option<(String, Vec<Finding>)>,
    reported: Option<(Value, Vec<Finding>)>,
}

struct Session<'a> {
    driver: &'a LspDriver,
    connection: Connection,
    encoding: Encoding,
    inputs: Sender<Input>,
    waiting: VecDeque<Input>,
    open: BTreeMap<String, OpenText>,
    roots: Vec<String>,
    unread: BTreeSet<String>,
    changed: BTreeSet<String>,
    report_at: Option<Instant>,
    requests: i32,
    runs: u64,
    running: usize,
    is_checking: bool,
    can_show_progress: bool,
    progress: Option<i32>,
    is_shut_down: bool,
}

impl LspDriver {
    pub fn new(
        name: &str,
        controller: Arc<dyn LanguageController>,
        calls: Arc<dyn ControllerCalls>,
    ) -> Self {
        Self {
            name: name.to_string(),
            controller,
            calls: Arc::new(GuardedCalls(calls)),
        }
    }

    pub fn check(&self, root: &str) -> Result<Vec<Finding>, LanguageError> {
        let of_tool = RefCell::new(Vec::new());
        let names = |kind: &str, document: &Document| {
            let mut of_tool = of_tool.borrow_mut();
            for answer in [
                self.calls.check(kind, document),
                self.calls.check_on_save(kind, document),
            ] {
                of_tool.extend(answer.unwrap_or_else(|error| {
                    vec![failed(&document.path, &error_chain(error.as_ref()))]
                }));
            }
            let names = self.calls.names(kind, document);
            names
                .map_err(|error| {
                    of_tool.push(failed(&document.path, &error_chain(error.as_ref())));
                })
                .ok()
        };
        let mut findings = self
            .controller
            .check_project(&start_directory(root)?, &names)?;
        findings.append(&mut of_tool.borrow_mut());
        findings.sort();
        findings.dedup();
        Ok(findings)
    }

    pub fn serve_stdio(&self) -> Result<(), ServeError> {
        let (connection, threads) = transport::stdio();
        let served = self.serve(connection);
        let Threads { reader, writer } = threads;
        joined(writer).map_err(ServeError::Writing)?;
        let is_reader_done = match &served {
            Err(ServeError::ClientGone) => true,
            Err(ServeError::Greeting(error)) => error.channel_is_disconnected(),
            _ => false,
        };
        if is_reader_done {
            joined(reader).map_err(|error| match error {
                ReadError::Answer(error) => ServeError::Writing(error),
                error => ServeError::Reading(error),
            })?;
            return Err(ServeError::ClientGone);
        }
        served
    }

    pub fn serve(&self, connection: Connection) -> Result<(), ServeError> {
        let (id, client) = connection.initialize_start()?;
        let encoding = Encoding::offered_by(&client);
        connection.initialize_finish(id, self.abilities(encoding))?;

        let (inputs, queue) = channel();
        let (messages, forward) = (connection.receiver.clone(), inputs.clone());
        std::thread::spawn(move || {
            for message in messages {
                if forward.send(Input::Client(message)).is_err() {
                    return;
                }
            }
            let _ = forward.send(Input::ClientGone);
        });

        let mut session = Session {
            driver: self,
            connection,
            encoding,
            inputs,
            waiting: VecDeque::new(),
            open: BTreeMap::new(),
            roots: roots_of(&client),
            unread: BTreeSet::new(),
            changed: BTreeSet::new(),
            report_at: None,
            requests: 0,
            runs: 0,
            running: 0,
            is_checking: false,
            can_show_progress: client["capabilities"]["window"]["workDoneProgress"] == true,
            progress: None,
            is_shut_down: false,
        };
        self.controller.set_roots(session.roots.clone());
        session.run(&queue)
    }

    fn abilities(&self, encoding: Encoding) -> Value {
        let commands: Vec<String> = self
            .calls
            .actions()
            .into_iter()
            .map(|action| action.name)
            .collect();
        json!({
            "capabilities": {
                "positionEncoding": encoding.word(),
                "textDocumentSync": { "openClose": true, "change": 1, "save": true },
                "completionProvider": {},
                "definitionProvider": true,
                "codeActionProvider": !commands.is_empty(),
                "executeCommandProvider": { "commands": commands },
                "workspace": { "workspaceFolders": { "supported": true, "changeNotifications": true } },
            },
            "serverInfo": { "name": self.name },
        })
    }
}

impl Session<'_> {
    fn run(&mut self, queue: &Receiver<Input>) -> Result<(), ServeError> {
        loop {
            while let Ok(input) = queue.try_recv() {
                self.accept(input)?;
            }
            let is_due = self.report_at.is_some_and(|at| at <= Instant::now());
            if is_due && !self.has_newer_text() {
                self.report()?;
            }
            self.show_progress()?;
            match self.waiting.pop_front() {
                Some(Input::Client(Message::Notification(note))) if note.method == "exit" => {
                    return if self.is_shut_down {
                        Ok(())
                    } else {
                        Err(ServeError::ExitWithoutShutdown)
                    };
                }
                Some(Input::ClientGone) => return Err(ServeError::ClientGone),
                Some(Input::Client(Message::Request(request))) => self.answer(request)?,
                Some(Input::Client(Message::Notification(note))) => self.note(&note)?,
                Some(Input::Client(Message::Response(_))) => {}
                Some(Input::Checked {
                    path,
                    run,
                    text,
                    answer,
                }) => {
                    self.running -= 1;
                    self.keep(&path, run, text, answer);
                }
                Some(Input::Acted(answer)) => self.show(answer)?,
                None => self.wait(queue)?,
            }
        }
    }

    fn show_progress(&mut self) -> Result<(), ServeError> {
        self.is_checking &= self.running > 0 || self.report_at.is_some();
        match self.progress {
            None if self.is_checking && self.can_show_progress => {
                self.requests += 1;
                let token = self.requests;
                self.progress = Some(token);
                self.send(Request::new(
                    token.into(),
                    "window/workDoneProgress/create".to_string(),
                    json!({ "token": token }),
                ))?;
                self.tell(token, json!({ "kind": "begin", "title": "Checking" }))
            }
            Some(token) if !self.is_checking => {
                self.progress = None;
                self.tell(token, json!({ "kind": "end" }))
            }
            _ => Ok(()),
        }
    }

    fn tell(&self, token: i32, value: Value) -> Result<(), ServeError> {
        let params = json!({ "token": token, "value": value });
        self.send(Notification::new("$/progress".to_string(), params))
    }

    fn has_newer_text(&self) -> bool {
        matches!(
            self.waiting.front(),
            Some(Input::Client(Message::Notification(note))) if note.method == "textDocument/didChange"
        )
    }

    fn wait(&mut self, queue: &Receiver<Input>) -> Result<(), ServeError> {
        let next = match self.report_at {
            Some(at) => queue.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => queue.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(input) => self.accept(input),
            Err(RecvTimeoutError::Timeout) => Ok(()),
            Err(RecvTimeoutError::Disconnected) => Err(ServeError::ClientGone),
        }
    }

    fn accept(&mut self, input: Input) -> Result<(), ServeError> {
        let canceled = match &input {
            Input::Client(Message::Notification(note)) if note.method == "$/cancelRequest" => {
                serde_json::from_value::<RequestId>(note.params["id"].clone()).ok()
            }
            _ => {
                self.waiting.push_back(input);
                return Ok(());
            }
        };
        let is_canceled = |input: &Input| matches!(input, Input::Client(Message::Request(request)) if Some(&request.id) == canceled.as_ref());
        let index = self.waiting.iter().position(is_canceled);
        match (index.and_then(|index| self.waiting.remove(index)), canceled) {
            (Some(_), Some(id)) => self.refuse(
                id,
                ErrorCode::RequestCanceled,
                "the client canceled the request",
            ),
            _ => Ok(()),
        }
    }

    fn send(&self, message: impl Into<Message>) -> Result<(), ServeError> {
        self.connection
            .sender
            .send(message.into())
            .map_err(|_| ServeError::ClientGone)
    }

    fn refuse(&self, id: RequestId, code: ErrorCode, message: &str) -> Result<(), ServeError> {
        self.send(Response::new_err(id, code as i32, message.to_string()))
    }

    fn answer(&mut self, request: Request) -> Result<(), ServeError> {
        let Request { id, method, params } = request;
        if self.is_shut_down {
            return self.refuse(id, ErrorCode::InvalidRequest, "the server is shut down");
        }
        self.read_newest_texts();
        let answer = match method.as_str() {
            "shutdown" => {
                self.is_shut_down = true;
                Ok(Value::Null)
            }
            "textDocument/completion" => self.complete(&params),
            "textDocument/definition" => self.define(&params),
            "textDocument/codeAction" => self.actions(&params),
            "workspace/executeCommand" => self.act(&params),
            _ => Err(Failure {
                code: ErrorCode::MethodNotFound,
                message: format!("unknown method {method:?}"),
            }),
        };
        match answer {
            Ok(answer) => self.send(Response::new_ok(id, answer)),
            Err(failure) => self.refuse(id, failure.code, &failure.message),
        }
    }

    fn opened(&self, params: &Value, method: &str) -> Result<Option<&OpenText>, Failure> {
        let uri = params["textDocument"]["uri"].as_str();
        let uri = uri.ok_or_else(|| Failure::incomplete(method))?;
        Ok(path_of(uri).and_then(|path| self.open.get(&path)))
    }

    fn place(
        &self,
        params: &Value,
        method: &str,
    ) -> Result<Option<(&OpenText, Position)>, Failure> {
        let Some(open) = self.opened(params, method)? else {
            return Ok(None);
        };
        let position = self.encoding.position(&open.lines, &params["position"]);
        let position = position.ok_or_else(|| Failure::incomplete(method))?;
        Ok(Some((open, position)))
    }

    fn complete(&self, params: &Value) -> Result<Value, Failure> {
        let Some((open, position)) = self.place(params, "textDocument/completion")? else {
            return Ok(Value::Null);
        };
        let offers = self
            .driver
            .controller
            .complete(&open.document.path, position)?;
        let item = |offer: &Offer| {
            json!({
                "label": offer.word,
                "detail": offer.description,
                "filterText": offer.word,
                "textEdit": {
                    "range": self.encoding.range(&open.lines, offer.replaces),
                    "newText": offer.inserted,
                },
            })
        };
        Ok(offers.iter().map(item).collect())
    }

    fn define(&self, params: &Value) -> Result<Value, Failure> {
        let Some((open, position)) = self.place(params, "textDocument/definition")? else {
            return Ok(Value::Null);
        };
        let targets = self
            .driver
            .controller
            .define(&open.document.path, position)?;
        let locations = targets.iter().map(|target| self.location(target));
        Ok(locations.collect::<Result<Value, LanguageError>>()?)
    }

    fn location(&self, target: &Target) -> Result<Value, LanguageError> {
        let text = self
            .driver
            .controller
            .text(&target.path)?
            .unwrap_or_default();
        let uri = self
            .open
            .get(&target.path)
            .map_or_else(|| uri_of(&target.path), |open| open.uri.clone());
        Ok(json!({ "uri": uri, "range": self.encoding.range(&Lines::of(&text), target.place) }))
    }

    fn actions(&self, params: &Value) -> Result<Value, Failure> {
        let Some(open) = self.opened(params, "textDocument/codeAction")? else {
            return Ok(Value::Null);
        };
        let actions = self
            .driver
            .calls
            .actions()
            .into_iter()
            .filter(|action| matches!(&open.kind, Kind::Known(kind) if *kind == action.kind));
        let item = |action: Action| {
            let command =
                json!({ "title": action.title, "command": action.name, "arguments": [open.uri] });
            json!({ "title": action.title, "command": command })
        };
        Ok(actions.map(item).collect())
    }

    fn act(&self, params: &Value) -> Result<Value, Failure> {
        let (Some(action), Some(uri)) =
            (params["command"].as_str(), params["arguments"][0].as_str())
        else {
            return Err(Failure::incomplete("workspace/executeCommand"));
        };
        if let Some(open) = path_of(uri).and_then(|path| self.open.get(&path)) {
            let action = action.to_string();
            let (calls, inputs, document) = (
                self.driver.calls.clone(),
                self.inputs.clone(),
                open.document.clone(),
            );
            std::thread::spawn(move || {
                let answer = calls
                    .act(&action, &document)
                    .map_err(|error| error_chain(error.as_ref()));
                let _ = inputs.send(Input::Acted(answer));
            });
        }
        Ok(Value::Null)
    }

    fn show(&mut self, answer: Result<Target, String>) -> Result<(), ServeError> {
        let location =
            answer.and_then(|target| self.location(&target).map_err(|error| error_chain(&error)));
        match location {
            Ok(location) => {
                self.requests += 1;
                let params = json!({ "uri": location["uri"], "takeFocus": true, "selection": location["range"] });
                self.send(Request::new(
                    self.requests.into(),
                    "window/showDocument".to_string(),
                    params,
                ))
            }
            Err(message) => {
                let params = json!({ "type": 1, "message": message });
                self.send(Notification::new("window/showMessage".to_string(), params))
            }
        }
    }

    fn note(&mut self, note: &Notification) -> Result<(), ServeError> {
        let method = note.method.as_str();
        let document = &note.params["textDocument"];
        let uri = document["uri"].as_str();
        let is_complete = match method {
            "workspace/didChangeWorkspaceFolders" => {
                self.change_roots(&note.params["event"]);
                true
            }
            "textDocument/didOpen" => uri
                .zip(document["text"].as_str())
                .map(|(uri, text)| self.open(uri, text, document["version"].clone()))
                .is_some(),
            "textDocument/didChange" => uri
                .zip(last_text(&note.params["contentChanges"]))
                .map(|(uri, text)| self.change(uri, text, document["version"].clone()))
                .is_some(),
            "textDocument/didSave" => uri.map(|uri| self.save(uri)).is_some(),
            "textDocument/didClose" => match uri {
                Some(uri) => {
                    self.close(uri)?;
                    true
                }
                None => false,
            },
            _ => true,
        };
        if is_complete {
            return Ok(());
        }
        let message = format!("the message {method} is incomplete, the server ignores it");
        let params = json!({ "type": 1, "message": message });
        self.send(Notification::new("window/logMessage".to_string(), params))
    }

    fn open(&mut self, uri: &str, text: &str, version: Value) {
        let Some(path) = path_of(uri) else { return };
        let open = OpenText {
            uri: uri.to_string(),
            version,
            kind: Kind::Foreign,
            document: Document {
                path: path.clone(),
                text: text.to_string(),
            },
            lines: Lines::of(text),
            failed_names: None,
            run: 0,
            saved: None,
            reported: None,
        };
        self.open.insert(path.clone(), open);
        self.decide_kind(&path);
        self.check_saved(&path);
    }

    fn change(&mut self, uri: &str, text: &str, version: Value) {
        let Some(path) = path_of(uri) else { return };
        let Some(open) = self.open.get_mut(&path) else {
            return;
        };
        open.document.text = text.to_string();
        open.lines = Lines::of(text);
        open.version = version;
        if matches!(open.kind, Kind::Known(_)) {
            self.unread.insert(path.clone());
            self.report_later(path);
        }
    }

    fn save(&mut self, uri: &str) {
        let Some(path) = path_of(uri) else { return };
        self.decide_kind(&path);
        self.check_saved(&path);
    }

    fn close(&mut self, uri: &str) -> Result<(), ServeError> {
        let closed = path_of(uri).and_then(|path| self.open.remove_entry(&path));
        let Some((path, open)) = closed else {
            return Ok(());
        };
        self.driver.controller.close(&path);
        self.unread.remove(&path);
        if open.reported.is_some() {
            self.publish(&open.uri, &Value::Null, &open.lines, &[])?;
        }
        self.report_later(path);
        Ok(())
    }

    fn decide_kind(&mut self, path: &str) {
        let Some(open) = self.open.get_mut(path) else {
            return;
        };
        open.kind = match self.driver.controller.kind(path) {
            Some(kind) => Kind::Known(kind),
            None => match self.driver.calls.kind(&open.document) {
                Ok(Some(kind)) => Kind::Known(kind),
                Ok(None) => Kind::Foreign,
                Err(error) => Kind::Failed(error_chain(error.as_ref())),
            },
        };
        if matches!(open.kind, Kind::Known(_)) {
            self.unread.insert(path.to_string());
        } else {
            self.unread.remove(path);
            self.driver.controller.close(path);
        }
        self.report_later(path.to_string());
    }

    fn change_roots(&mut self, event: &Value) {
        let removed = paths_of(&event["removed"]);
        self.roots.retain(|root| !removed.contains(root));
        self.roots.extend(paths_of(&event["added"]));
        self.driver.controller.set_roots(self.roots.clone());
        for path in self.open.keys().cloned().collect::<Vec<_>>() {
            self.decide_kind(&path);
        }
    }

    fn read_newest_texts(&mut self) {
        for path in std::mem::take(&mut self.unread) {
            let Some(open) = self.open.get_mut(&path) else {
                continue;
            };
            let Kind::Known(kind) = &open.kind else {
                continue;
            };
            let names = self.driver.calls.names(kind, &open.document);
            open.failed_names = names
                .as_ref()
                .err()
                .map(|error| error_chain(error.as_ref()));
            self.driver
                .controller
                .open(open.document.clone(), kind, names.ok());
        }
    }

    fn report_later(&mut self, path: String) {
        self.changed.insert(path);
        self.report_at
            .get_or_insert_with(|| Instant::now() + DELAY_OF_REPORT);
    }

    fn check_saved(&mut self, path: &str) {
        let Some(open) = self.open.get_mut(path) else {
            return;
        };
        self.runs += 1;
        open.run = self.runs;
        self.is_checking |= open.reported.is_some() || !matches!(open.kind, Kind::Foreign);
        let Kind::Known(kind) = &open.kind else {
            return;
        };
        self.running += 1;
        let (run, kind, document) = (self.runs, kind.clone(), open.document.clone());
        let (calls, inputs) = (self.driver.calls.clone(), self.inputs.clone());
        std::thread::spawn(move || {
            let answer = calls
                .check_on_save(&kind, &document)
                .map_err(|error| error_chain(error.as_ref()));
            let _ = inputs.send(Input::Checked {
                path: document.path,
                run,
                text: document.text,
                answer,
            });
        });
    }

    fn keep(&mut self, path: &str, run: u64, text: String, answer: Result<Vec<Finding>, String>) {
        let Some(open) = self.open.get_mut(path).filter(|open| open.run == run) else {
            return;
        };
        let findings = match answer {
            Ok(findings) => findings
                .into_iter()
                .map(|finding| shown_in(path, finding))
                .collect(),
            Err(reason) => vec![failed(path, &reason)],
        };
        let earlier = open.saved.take();
        let had_findings = earlier.is_some_and(|(_, findings)| !findings.is_empty());
        let is_visible = had_findings || !findings.is_empty();
        open.saved = Some((text, findings));
        if is_visible {
            self.report_later(path.to_string());
        }
    }

    fn report(&mut self) -> Result<(), ServeError> {
        self.report_at = None;
        self.read_newest_texts();
        let mut reports = BTreeMap::new();
        for path in std::mem::take(&mut self.changed) {
            if reports.contains_key(&path) {
                continue;
            }
            match self.open.get(&path).map(|open| &open.kind) {
                Some(Kind::Foreign) => {
                    reports.insert(path, Vec::new());
                }
                Some(Kind::Failed(reason)) => {
                    let finding = failed(&path, reason);
                    reports.insert(path, vec![finding]);
                }
                Some(Kind::Known(_)) | None => match self.driver.controller.check(&path) {
                    Ok(checked) => reports.extend(checked),
                    Err(error) => {
                        let finding = failed(&path, &error_chain(&error));
                        reports.insert(path, vec![finding]);
                    }
                },
            }
        }
        for (path, mut findings) in reports {
            let Some(open) = self.open.get(&path) else {
                continue;
            };
            if let Kind::Known(kind) = &open.kind {
                findings.extend(self.findings_of_tool(kind, open));
            }
            let report = (open.version.clone(), findings);
            let is_known = match &open.reported {
                Some(reported) => *reported == report,
                None => matches!(open.kind, Kind::Foreign),
            };
            if is_known {
                continue;
            }
            self.publish(&open.uri, &report.0, &open.lines, &report.1)?;
            if let Some(open) = self.open.get_mut(&path) {
                open.reported = Some(report);
            }
        }
        Ok(())
    }

    fn findings_of_tool(&self, kind: &str, open: &OpenText) -> Vec<Finding> {
        let path = &open.document.path;
        let names = open.failed_names.iter().map(|reason| failed(path, reason));
        let mut findings: Vec<Finding> = names.collect();
        match self.driver.calls.check(kind, &open.document) {
            Ok(more) => findings.extend(more.into_iter().map(|finding| shown_in(path, finding))),
            Err(error) => findings.push(failed(path, &error_chain(error.as_ref()))),
        }
        if let Some((text, saved)) = &open.saved {
            let carry = Carry::between(text, &open.document.text);
            let moved = |finding: &Finding| {
                Some(Finding {
                    place: carry.place(finding.place)?,
                    ..finding.clone()
                })
            };
            findings.extend(saved.iter().filter_map(moved));
        }
        findings
    }

    fn publish(
        &self,
        uri: &str,
        version: &Value,
        lines: &Lines,
        findings: &[Finding],
    ) -> Result<(), ServeError> {
        let mut ranges = Ranges::new(self.encoding, lines);
        let item = |finding: &Finding| {
            json!({
                "range": ranges.range(finding.place),
                "severity": match finding.severity {
                    Severity::Error => 1,
                    Severity::Warning => 2,
                    Severity::Information => 3,
                },
                "source": self.driver.name,
                "code": finding.rule,
                "message": finding.message,
            })
        };
        let mut params = json!({ "uri": uri });
        params["diagnostics"] = Value::Array(findings.iter().map(item).collect());
        if !version.is_null() {
            params["version"] = version.clone();
        }
        self.send(Notification {
            method: "textDocument/publishDiagnostics".to_string(),
            params,
        })
    }
}

fn roots_of(client: &Value) -> Vec<String> {
    let folders = paths_of(&client["workspaceFolders"]);
    if folders.is_empty() {
        return root_of(&client["rootUri"]).into_iter().collect();
    }
    folders
}

fn paths_of(folders: &Value) -> Vec<String> {
    let folders = folders.as_array().into_iter().flatten();
    folders
        .filter_map(|folder| root_of(&folder["uri"]))
        .collect()
}

fn root_of(uri: &Value) -> Option<String> {
    let path = path_of(uri.as_str()?)?;
    Some(path.trim_end_matches('/').to_string())
}

fn start_directory(written: &str) -> Result<String, LanguageError> {
    let mut path =
        std::path::absolute(written).map_err(|source| LanguageError::StartDirectory {
            written: written.to_string(),
            source,
        })?;
    if path.components().any(|part| part == Component::ParentDir) {
        path = path.canonicalize().unwrap_or(path);
    }
    let without_slash_at_the_end: PathBuf = path.components().collect();
    Ok(without_slash_at_the_end.to_string_lossy().into_owned())
}

fn shown_in(path: &str, finding: Finding) -> Finding {
    if finding.path == path {
        return finding;
    }
    let Place { line, column, .. } = finding.place;
    Finding {
        path: path.to_string(),
        place: Place::START,
        message: format!("{}:{line}:{column}: {}", finding.path, finding.message),
        ..finding
    }
}

fn failed(path: &str, reason: &str) -> Finding {
    Finding::error(
        path,
        Place::START,
        "lint-failed",
        format!("lint failed: {reason}"),
    )
}

fn last_text(changes: &Value) -> Option<&str> {
    changes.as_array()?.last()?["text"].as_str()
}

fn joined<T>(thread: JoinHandle<T>) -> T {
    thread
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}
