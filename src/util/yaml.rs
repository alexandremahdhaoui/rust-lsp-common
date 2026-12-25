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

use std::collections::HashMap;

use granit_parser::{Event, Parser, ScalarStyle, Span, Tag};

use crate::types::document::Place;
use crate::types::node::{plain_kind, Body, Node, PlainKind, Refusal};
use crate::types::schema::Kind;
use crate::util::lines::Lines;
use crate::util::login::without_logins;
use crate::util::{forms, wording};

const DEEPEST_NODE: usize = 128;
const MOST_COPIED_NODES: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub place: Place,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub documents: Vec<Node>,
    pub error: Option<SyntaxError>,
}

struct Open {
    node: Node,
    key: Option<Node>,
    anchor: usize,
}

#[derive(Default)]
struct Tree {
    open: Vec<Open>,
    documents: Vec<Node>,
    anchors: HashMap<usize, Node>,
    copied: usize,
}

pub fn parse(text: &str) -> Parsed {
    let mut tree = Tree::default();
    let broken = tree.fill(text).err();
    while !tree.open.is_empty() {
        tree.close();
    }
    let error = old_line_break(text).or(broken);
    let mut documents: Vec<Node> = tree
        .documents
        .into_iter()
        .filter(|node| !node.is_null())
        .collect();
    if documents.is_empty() {
        documents.push(Node::of(Body::Map(Vec::new())));
    }
    Parsed { documents, error }
}

impl Tree {
    fn fill(&mut self, text: &str) -> Result<(), SyntaxError> {
        let mut is_first = true;
        for step in Parser::new_from_str(text) {
            let (event, span) = step.map_err(|error| {
                let marker = error.marker();
                syntax_error(marker.line(), marker.col(), error.info().to_string())
            })?;
            let refused =
                |message: String| syntax_error(span.start.line(), span.start.col(), message);
            match event {
                Event::DocumentStart { explicit, .. } => {
                    if !explicit && !is_first {
                        let message = "missing --- before the next document";
                        return Err(refused(message.to_string()));
                    }
                    is_first = false;
                }
                Event::MappingStart { anchor_id, tag, .. } => {
                    let node = tagged(Node::of(Body::Map(Vec::new())), tag.as_deref());
                    self.start(node, anchor_id).map_err(refused)?;
                }
                Event::SequenceStart { anchor_id, tag, .. } => {
                    let node = tagged(Node::of(Body::List(Vec::new())), tag.as_deref());
                    self.start(node, anchor_id).map_err(refused)?;
                }
                Event::MappingEnd { .. } | Event::SequenceEnd { .. } => self.close(),
                Event::Scalar {
                    value,
                    style,
                    anchor_id,
                    tag,
                    ..
                } => {
                    let node = scalar(value.into_owned(), &style, &span);
                    let is_empty = matches!(&node.body, Body::Plain(text, _) if text.is_empty());
                    if is_empty && tag.is_none() && self.expects_key() {
                        let message = "missing key before the colon";
                        return Err(refused(message.to_string()));
                    }
                    self.add(tagged(node, tag.as_deref()), anchor_id);
                }
                Event::Alias { anchor_id, .. } => self.copy(anchor_id).map_err(refused)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn expects_key(&self) -> bool {
        let is_map_without_key =
            |open: &Open| matches!(open.node.body, Body::Map(_)) && open.key.is_none();
        self.open.last().is_some_and(is_map_without_key)
    }

    fn start(&mut self, node: Node, anchor: usize) -> Result<(), String> {
        if self.open.len() == DEEPEST_NODE {
            return Err(format!(
                "objects and lists are nested too deeply, the maximum is {DEEPEST_NODE} levels"
            ));
        }
        self.open.push(Open {
            node,
            key: None,
            anchor,
        });
        Ok(())
    }

    fn close(&mut self) {
        let Some(mut done) = self.open.pop() else {
            return;
        };
        if let (Some(key), Body::Map(entries)) = (done.key.take(), &mut done.node.body) {
            entries.push((key, Node::of(Body::Plain(String::new(), PlainKind::Null))));
        }
        self.add(done.node, done.anchor);
    }

    fn add(&mut self, node: Node, anchor: usize) {
        if anchor > 0 {
            self.anchors.insert(anchor, node.clone());
        }
        let Some(parent) = self.open.last_mut() else {
            self.documents.push(node);
            return;
        };
        match (&mut parent.node.body, parent.key.take()) {
            (Body::Map(entries), Some(key)) => entries.push((key, node)),
            (Body::List(items), _) => items.push(node),
            _ => parent.key = Some(node),
        }
    }

    fn copy(&mut self, anchor: usize) -> Result<(), String> {
        let Some(mut node) = self.anchors.get(&anchor).cloned() else {
            return Err("an alias cannot be used inside its own value".to_string());
        };
        self.copied += size(&node);
        node.refusal = None;
        if self.copied > MOST_COPIED_NODES {
            return Err(format!(
                "the aliases in this file expand to more than {MOST_COPIED_NODES} values"
            ));
        }
        self.add(node, 0);
        Ok(())
    }
}

fn size(node: &Node) -> usize {
    let below: usize = match &node.body {
        Body::Map(entries) => entries
            .iter()
            .map(|(key, value)| size(key) + size(value))
            .sum(),
        Body::List(items) => items.iter().map(size).sum(),
        Body::Quoted(_) | Body::Plain(..) => 0,
    };
    below + 1
}

fn scalar(value: String, style: &ScalarStyle, span: &Span) -> Node {
    let (start, end) = (&span.start, &span.end);
    let written = match style {
        ScalarStyle::Plain { implicit, .. } => !implicit,
        ScalarStyle::SingleQuoted { .. } | ScalarStyle::DoubleQuoted { .. } => true,
        _ => false,
    };
    let place = (written && start.line() == end.line()).then(|| Place {
        line: start.line(),
        column: start.col() + 1,
        end_column: end.col() + 1,
    });
    let body = match style {
        ScalarStyle::Plain { implicit: true, .. } => Body::Plain(String::new(), PlainKind::Null),
        ScalarStyle::Plain { .. } => {
            let kind = plain_kind(&value);
            Body::Plain(value, kind)
        }
        _ => Body::Quoted(value),
    };
    Node {
        place,
        ..Node::of(body)
    }
}

fn tagged(mut node: Node, tag: Option<&Tag>) -> Node {
    let Some(tag) = tag else {
        node.refusal = match &node.body {
            Body::Plain(text, _) => forms::meaning_in_yaml_1_1(text),
            _ => None,
        }
        .map(|message| Refusal {
            message,
            is_about_tag: false,
        });
        return node;
    };
    node.has_tag = true;
    let fitting = node.text().map(str::to_string).and_then(|text| {
        let kind = plain_kind(&text);
        match (tag.core_suffix()?, kind) {
            ("str", _) => Some(Body::Quoted(text)),
            ("null", PlainKind::Null)
            | ("bool", PlainKind::Boolean)
            | ("int", PlainKind::Integer) => Some(Body::Plain(text, kind)),
            ("float", PlainKind::Integer | PlainKind::Number) => {
                Some(Body::Plain(text, PlainKind::Number))
            }
            _ => None,
        }
    });
    if let Some(body) = fitting {
        node.body = body;
        return node;
    }
    let expected = match tag.core_suffix() {
        Some("map") if matches!(node.body, Body::Map(_)) => return node,
        Some("seq") if matches!(node.body, Body::List(_)) => return node,
        Some("map") => Some(Kind::Object),
        Some("seq") => Some(Kind::Array),
        Some("str") => Some(Kind::String),
        Some("bool") => Some(Kind::Boolean),
        Some("int") => Some(Kind::Integer),
        Some("float") => Some(Kind::Number),
        _ => None,
    };
    let message = match (expected, tag.core_suffix()) {
        (Some(kind), _) => wording::wrong_type(&node, kind),
        (None, Some(_)) => {
            format!(
                "expected no value after !!null but found {}",
                wording::found(&node)
            )
        }
        (None, None) => {
            let tag = match tag.suffix_in_namespace("tag:yaml.org,2002:") {
                Some(name) => format!("!!{name}"),
                None => format!("{}{}", tag.handle(), tag.suffix()),
            };
            format!("unsupported tag {}", without_logins(&tag))
        }
    };
    node.refusal = Some(Refusal {
        message,
        is_about_tag: true,
    });
    node.body = match node.body {
        Body::Plain(text, kind) if kind != PlainKind::Text => Body::Quoted(text),
        body => body,
    };
    node
}

fn old_line_break(text: &str) -> Option<SyntaxError> {
    let is_old = |letter: char| matches!(letter, '\u{85}' | '\u{2028}' | '\u{2029}');
    let at = text.find(is_old)?;
    let lines = Lines::of(&text[..at]);
    let before = lines.line(lines.count()).trim_start_matches('\u{feff}');
    let code = format!("{:04X}", u32::from(text[at..].chars().next()?));
    let message = format!(
        "the character U+{code} is a line break in YAML 1.1 but not in YAML 1.2, remove it or write \"\\u{code}\" in double quotes"
    );
    Some(syntax_error(lines.count(), before.chars().count(), message))
}

fn syntax_error(line: usize, column: usize, message: String) -> SyntaxError {
    SyntaxError {
        place: Place {
            line,
            column: column + 1,
            end_column: column + 2,
        },
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_nested_aliases_stop_with_an_error() {
        let mut text = "a0: &a0 [x, x, x, x, x, x, x, x, x]\n".to_string();
        for level in 1..12 {
            let below = format!("*a{} ", level - 1);
            text += &format!("a{level}: &a{level} [{}]\n", vec![below; 9].join(", "));
        }
        let error = parse(&text).error.expect("the copies end with an error");
        assert!(error.message.contains("expand to more than"), "{error:?}");
    }

    #[test]
    fn a_very_deep_list_stops_with_an_error() {
        assert!(parse(&"[".repeat(100_000)).error.is_some());
        assert!(parse(&"- ".repeat(10_000)).error.is_some());
    }

    #[test]
    fn a_broken_file_keeps_the_values_before_the_broken_place() {
        let parsed = parse("a:\n  b: 1\nc: { d: 2, e\nf: [ }\n");
        assert!(parsed.error.is_some());
        assert_eq!(
            parsed.documents[0]
                .get("a")
                .and_then(|node| node.get("b"))
                .and_then(Node::text),
            Some("1")
        );
    }

    #[test]
    fn a_place_ignores_the_ends_of_windows_lines() {
        let parsed = parse("a: b\r\nc: 'd e'\r\n");
        let place = parsed.documents[0].get("c").and_then(|node| node.place);
        assert_eq!(
            place,
            Some(Place {
                line: 2,
                column: 4,
                end_column: 9
            })
        );
    }
}
