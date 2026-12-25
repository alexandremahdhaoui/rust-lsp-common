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

use std::io::{self, BufRead, Read, Write};
use std::thread::JoinHandle;

use lsp_server::{Connection, ErrorCode, Message, RequestId};
use serde_json::{json, Value};
use thiserror::Error;

const LONGEST_HEADER: u64 = 8 * 1024;
const LONGEST_MESSAGE: u64 = 64 * 1024 * 1024;
const MOST_VALUES: usize = 1_000_000;

#[derive(Debug, Error)]
pub enum ReadError {
    #[error("invalid header {0:?}, expected Content-Length: NUMBER")]
    Header(String),
    #[error("the message has no header Content-Length")]
    NoLength,
    #[error("the message has {length} bytes, the server reads at most {most} bytes")]
    TooLong { length: u64, most: u64 },
    #[error("the input ended inside a message")]
    EndInside,
    #[error("reading the input")]
    Input(#[from] io::Error),
    #[error("answering a broken message")]
    Answer(#[source] io::Error),
}

pub struct Threads {
    pub reader: JoinHandle<Result<(), ReadError>>,
    pub writer: JoinHandle<io::Result<()>>,
}

pub fn stdio() -> (Connection, Threads) {
    let (server, client) = Connection::memory();
    let Connection { sender, receiver } = client;
    let reader = std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Some(body) = read_body(&mut input)? {
            match message_of(&body) {
                Ok(message) => {
                    let is_exit =
                        matches!(&message, Message::Notification(note) if note.method == "exit");
                    if sender.send(message).is_err() || is_exit {
                        break;
                    }
                }
                Err(refusal) => write_body(&refusal.to_string()).map_err(ReadError::Answer)?,
            }
        }
        Ok(())
    });
    let writer = std::thread::spawn(move || {
        for message in receiver {
            let mut frame = Vec::new();
            message.write(&mut frame)?;
            write_frame(&frame)?;
        }
        Ok(())
    });
    (server, Threads { reader, writer })
}

fn read_body(input: &mut impl BufRead) -> Result<Option<Vec<u8>>, ReadError> {
    let mut length = None;
    let mut is_first = true;
    loop {
        let mut line = String::new();
        input.by_ref().take(LONGEST_HEADER).read_line(&mut line)?;
        if line.is_empty() && is_first {
            return Ok(None);
        }
        if !line.ends_with('\n') {
            return Err(if line.len() as u64 == LONGEST_HEADER {
                ReadError::Header(line.chars().take(80).collect())
            } else {
                ReadError::EndInside
            });
        }
        is_first = false;
        let header = line.trim_end();
        if header.is_empty() {
            break;
        }
        let broken = || ReadError::Header(header.to_string());
        let (name, value) = header.split_once(':').ok_or_else(broken)?;
        if name.eq_ignore_ascii_case("Content-Length") {
            length = Some(value.trim().parse::<u64>().map_err(|_| broken())?);
        }
    }
    let length = length.ok_or(ReadError::NoLength)?;
    if length > LONGEST_MESSAGE {
        return Err(ReadError::TooLong {
            length,
            most: LONGEST_MESSAGE,
        });
    }
    let mut body = Vec::new();
    input.by_ref().take(length).read_to_end(&mut body)?;
    if (body.len() as u64) < length {
        return Err(ReadError::EndInside);
    }
    Ok(Some(body))
}

fn message_of(body: &[u8]) -> Result<Message, Value> {
    let refusal = |id: Value, code: ErrorCode, message: String| json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code as i32, "message": message } });
    let separators = signs(body).filter(|(_, sign)| matches!(sign, b',' | b':'));
    if separators.count() > MOST_VALUES {
        let message = format!("the message has more than {MOST_VALUES} values");
        return Err(refusal(id_in(body), ErrorCode::InvalidRequest, message));
    }
    let value: Value = serde_json::from_slice(body).map_err(|error| {
        let message = format!("the message is not valid JSON: {error}");
        refusal(Value::Null, ErrorCode::ParseError, message)
    })?;
    let written_id = &value["id"];
    let id = id_to_repeat(written_id);
    let is_id = |id: &Value| serde_json::from_value::<RequestId>(id.clone()).is_ok();
    if !written_id.is_null() && !is_id(written_id) {
        let message = format!(
            "invalid id {written_id}, expected a string or an integer from {} to {}",
            i32::MIN,
            i32::MAX
        );
        return Err(refusal(id, ErrorCode::InvalidRequest, message));
    }
    serde_json::from_value(value).map_err(|_| {
        let message = "invalid message, expected a request, a response or a notification";
        refusal(id, ErrorCode::InvalidRequest, message.to_string())
    })
}

fn signs(body: &[u8]) -> impl Iterator<Item = (usize, u8)> + '_ {
    let mut is_text = false;
    let mut is_escaped = false;
    body.iter().copied().enumerate().filter(move |(_, byte)| {
        if is_escaped {
            is_escaped = false;
            return false;
        }
        is_escaped = is_text && *byte == b'\\';
        if *byte == b'"' {
            is_text = !is_text;
            return true;
        }
        !is_text
    })
}

fn id_in(body: &[u8]) -> Value {
    let mut depth = 0;
    let mut quotes = (0, 0);
    let mut start = None;
    for (at, sign) in signs(body) {
        match sign {
            b'"' => quotes = (quotes.1, at),
            b':' if depth == 1 && body[quotes.0..=quotes.1] == *b"\"id\"" => start = Some(at + 1),
            b'{' | b'[' => depth += 1,
            b',' | b'}' if depth == 1 => {
                if let Some(start) = start {
                    return scalar_id(&body[start..at]);
                }
                depth -= i32::from(sign == b'}');
            }
            b'}' | b']' => depth -= 1,
            _ => {}
        }
    }
    Value::Null
}

fn scalar_id(written: &[u8]) -> Value {
    if written.trim_ascii_start().starts_with(b"[") || written.trim_ascii_start().starts_with(b"{")
    {
        return Value::Null;
    }
    id_to_repeat(&serde_json::from_slice(written).unwrap_or_default())
}

fn id_to_repeat(id: &Value) -> Value {
    match id {
        Value::Number(_) | Value::String(_) => id.clone(),
        _ => Value::Null,
    }
}

fn write_body(body: &str) -> io::Result<()> {
    write_frame(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes())
}

fn write_frame(frame: &[u8]) -> io::Result<()> {
    let mut output = io::stdout().lock();
    output.write_all(frame)?;
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_without_an_end_is_refused() {
        let mut input = io::repeat(b'a').take(1 << 20);
        let error = read_body(&mut io::BufReader::new(&mut input)).expect_err("no end of line");
        assert!(matches!(error, ReadError::Header(start) if start.len() == 80));
    }

    #[test]
    fn a_separator_inside_a_text_does_not_count() {
        let signs: Vec<u8> = signs(br#"{"a\",:":"b,\\","c":[1,2]}"#)
            .map(|(_, sign)| sign)
            .collect();
        assert_eq!(signs, br#"{"":"","":[1,2]}"#);
    }

    #[test]
    fn the_id_of_a_long_message_stands_beside_its_method() {
        for (body, id) in [
            (r#"{"id":7,"params":{"id":8}}"#, json!(7)),
            (r#"{"params":{"id":8},"id" : "a,}"}"#, json!("a,}")),
            (r#"{"params":[{"id":8}]}"#, Value::Null),
            (r#"{"method":"id","params":1}"#, Value::Null),
            (r#"{"id":[1,2]}"#, Value::Null),
            (r#"{"id":{"a":1}}"#, Value::Null),
            (r#"{"id":true}"#, Value::Null),
            (r#"[{"id":7}]"#, Value::Null),
            (r#"{"id":"#, Value::Null),
        ] {
            assert_eq!(id_in(body.as_bytes()), id, "{body}");
        }
    }

    #[test]
    fn two_messages_follow_each_other() {
        let mut input =
            &b"content-length: 2\r\nContent-Type: a\r\n\r\n{}Content-Length: 1\r\n\r\n1"[..];
        let bodies: Vec<_> =
            std::iter::from_fn(|| read_body(&mut input).expect("a body")).collect();
        assert_eq!(bodies, [b"{}".to_vec(), b"1".to_vec()]);
    }
}
