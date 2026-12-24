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

use crate::types::document::Place;

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub place: Option<Place>,
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Map(Vec<(Node, Node)>),
    List(Vec<Node>),
    Quoted(String),
    Plain(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlainKind {
    Null,
    Boolean,
    Integer,
    Number,
    Text,
}

impl Node {
    pub fn empty_map() -> Self {
        Self {
            place: None,
            body: Body::Map(Vec::new()),
        }
    }

    pub fn text(&self) -> Option<&str> {
        match &self.body {
            Body::Quoted(text) | Body::Plain(text) => Some(text),
            Body::Map(_) | Body::List(_) => None,
        }
    }

    pub fn entries(&self) -> &[(Node, Node)] {
        match &self.body {
            Body::Map(entries) => entries,
            _ => &[],
        }
    }

    pub fn items(&self) -> &[Node] {
        match &self.body {
            Body::List(items) => items,
            _ => &[],
        }
    }

    pub fn get(&self, key: &str) -> Option<&Node> {
        self.entries()
            .iter()
            .find(|(name, _)| name.text() == Some(key))
            .map(|(_, value)| value)
    }

    pub fn is_null(&self) -> bool {
        matches!(&self.body, Body::Plain(text) if plain_kind(text) == PlainKind::Null)
    }

    pub fn first_place(&self) -> Option<Place> {
        self.place.or_else(|| match &self.body {
            Body::Map(entries) => entries
                .iter()
                .find_map(|(key, value)| key.first_place().or_else(|| value.first_place())),
            Body::List(items) => items.iter().find_map(Node::first_place),
            Body::Quoted(_) | Body::Plain(_) => None,
        })
    }
}

pub fn plain_kind(text: &str) -> PlainKind {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return PlainKind::Null,
        "true" | "True" | "TRUE" | "false" | "False" | "FALSE" => return PlainKind::Boolean,
        ".nan" | ".NaN" | ".NAN" => return PlainKind::Number,
        _ => {}
    }
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    if matches!(unsigned, ".inf" | ".Inf" | ".INF") {
        return PlainKind::Number;
    }
    if number_of(text).is_none() {
        return PlainKind::Text;
    }
    let whole = text.starts_with("0x")
        || text.starts_with("0o")
        || unsigned.bytes().all(|byte| byte.is_ascii_digit());
    if whole {
        PlainKind::Integer
    } else {
        PlainKind::Number
    }
}

pub fn number_of(text: &str) -> Option<f64> {
    let radix = |prefix: &str, radix: u32| {
        let digits = text
            .strip_prefix(prefix)
            .filter(|digits| !digits.is_empty())?;
        digits.chars().try_fold(0.0, |sum, digit| {
            Some(sum * f64::from(radix) + f64::from(digit.to_digit(radix)?))
        })
    };
    let decimal = || {
        let known =
            |byte: u8| byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-');
        text.bytes().all(known).then(|| text.parse().ok()).flatten()
    };
    radix("0x", 16).or_else(|| radix("0o", 8)).or_else(decimal)
}
