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

use granit_parser::{Event, Parser, ScalarStyle, Span};

use crate::types::document::Place;
use crate::types::node::{Body, Node};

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
    let error = tree.fill(text).err();
    while !tree.open.is_empty() {
        tree.close();
    }
    let mut documents: Vec<Node> = tree
        .documents
        .into_iter()
        .filter(|node| !node.is_null())
        .collect();
    if documents.is_empty() {
        documents.push(Node::empty_map());
    }
    Parsed { documents, error }
}

impl Tree {
    fn fill(&mut self, text: &str) -> Result<(), SyntaxError> {
        for step in Parser::new_from_str(text) {
            let (event, span) = step.map_err(|error| {
                let marker = error.marker();
                syntax_error(marker.line(), marker.col(), error.info().to_string())
            })?;
            let refused =
                |message: String| syntax_error(span.start.line(), span.start.col(), message);
            match event {
                Event::MappingStart { anchor_id, .. } => {
                    self.start(Body::Map(Vec::new()), anchor_id)
                        .map_err(refused)?;
                }
                Event::SequenceStart { anchor_id, .. } => {
                    self.start(Body::List(Vec::new()), anchor_id)
                        .map_err(refused)?;
                }
                Event::MappingEnd { .. } | Event::SequenceEnd { .. } => self.close(),
                Event::Scalar {
                    value,
                    style,
                    anchor_id,
                    ..
                } => {
                    self.add(scalar(value.into_owned(), &style, &span), anchor_id);
                }
                Event::Alias { anchor_id, .. } => self.copy(anchor_id).map_err(refused)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn start(&mut self, body: Body, anchor: usize) -> Result<(), String> {
        if self.open.len() == DEEPEST_NODE {
            return Err(format!(
                "the value stands deeper than {DEEPEST_NODE} levels"
            ));
        }
        self.open.push(Open {
            node: Node { place: None, body },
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
            entries.push((
                key,
                Node {
                    place: None,
                    body: Body::Plain(String::new()),
                },
            ));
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
        let Some(node) = self.anchors.get(&anchor).cloned() else {
            return Err("the alias stands inside the value that it names".to_string());
        };
        self.copied += size(&node);
        if self.copied > MOST_COPIED_NODES {
            return Err(format!(
                "the aliases of the file copy more than {MOST_COPIED_NODES} values"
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
        Body::Quoted(_) | Body::Plain(_) => 0,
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
    let body = if matches!(style, ScalarStyle::Plain { .. }) {
        Body::Plain(value)
    } else {
        Body::Quoted(value)
    };
    Node { place, body }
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
        assert!(error.message.contains("copy more than"), "{error:?}");
    }

    #[test]
    fn a_very_deep_list_stops_with_an_error() {
        assert!(parse(&"[".repeat(100_000)).error.is_some());
        assert!(parse(&"- ".repeat(10_000)).error.is_some());
    }

    #[test]
    fn a_broken_file_keeps_the_values_before_the_broken_place() {
        let parsed = parse("a: { b: 1 }\nc: { d: 2, e\nf: [ }\n");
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
