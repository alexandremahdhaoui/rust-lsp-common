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

use std::cmp::Ordering;

use crate::types::document::Place;
use crate::types::number::Number;

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub place: Option<Place>,
    pub body: Body,
    pub has_tag: bool,
    pub refusal: Option<Refusal>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Map(Vec<(Node, Node)>),
    List(Vec<Node>),
    Quoted(String),
    Plain(String, PlainKind),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub message: String,
    pub is_about_tag: bool,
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
    pub fn of(body: Body) -> Self {
        Self {
            place: None,
            body,
            has_tag: false,
            refusal: None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match &self.body {
            Body::Quoted(text) | Body::Plain(text, _) => Some(text),
            Body::Map(_) | Body::List(_) => None,
        }
    }

    pub fn text_in_one_line(&self) -> Option<&str> {
        self.place?;
        self.text()
            .filter(|text| !text.is_empty() && !text.contains(['\r', '\n']))
    }

    pub fn number(&self) -> Option<Number> {
        match &self.body {
            Body::Plain(text, PlainKind::Integer | PlainKind::Number) => Number::read(text),
            _ => None,
        }
    }

    pub fn is_same_scalar(&self, other: &Self) -> bool {
        match (self.number(), other.number()) {
            (Some(left), Some(right)) => left.compare(&right) == Ordering::Equal,
            _ => self.text() == other.text() && self.kind() == other.kind(),
        }
    }

    pub fn kind(&self) -> Option<PlainKind> {
        match self.body {
            Body::Quoted(_) => Some(PlainKind::Text),
            Body::Plain(_, kind) => Some(kind),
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
        matches!(self.body, Body::Plain(_, PlainKind::Null))
    }

    pub fn first_place(&self) -> Option<Place> {
        self.place.or_else(|| match &self.body {
            Body::Map(entries) => entries
                .iter()
                .find_map(|(key, value)| key.first_place().or_else(|| value.first_place())),
            Body::List(items) => items.iter().find_map(Node::first_place),
            Body::Quoted(_) | Body::Plain(..) => None,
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
    if Number::read(text).is_none() {
        return PlainKind::Text;
    }
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    let whole = text.starts_with("0x")
        || text.starts_with("0o")
        || unsigned.bytes().all(|byte| byte.is_ascii_digit());
    if whole {
        PlainKind::Integer
    } else {
        PlainKind::Number
    }
}
