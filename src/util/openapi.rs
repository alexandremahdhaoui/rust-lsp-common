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

use std::collections::{BTreeMap, BTreeSet};

use crate::types::document::{Finding, Place};
use crate::types::node::{Body, Node, PlainKind};
use crate::types::number::Number;
use crate::types::schema::{Choice, Kind, OpenApi, Schema};
use crate::util::{pattern, wording, yaml};

const SCHEMAS: &str = "#/components/schemas/";
const IGNORED_WORDS: [&str; 8] = [
    "title",
    "default",
    "example",
    "examples",
    "deprecated",
    "readOnly",
    "writeOnly",
    "externalDocs",
];

struct Link {
    from: String,
    to: String,
    place: Place,
    is_direct: bool,
}

struct Reader<'a> {
    address: &'a str,
    component: String,
    links: Vec<Link>,
    findings: Vec<Finding>,
}

struct Value<'a> {
    key: &'a Node,
    node: &'a Node,
}

pub fn read(address: &str, text: &str) -> Result<OpenApi, Vec<Finding>> {
    let parsed = yaml::parse(text);
    if let Some(error) = parsed.error {
        return Err(vec![Finding::error(
            address,
            error.place,
            "syntax",
            error.message,
        )]);
    }
    let mut reader = Reader {
        address,
        component: String::new(),
        links: Vec::new(),
        findings: Vec::new(),
    };
    let mut schemas = BTreeMap::new();
    let components = parsed.documents[0]
        .get("components")
        .and_then(|node| node.get("schemas"));
    for (key, node) in components.map(Node::entries).unwrap_or_default() {
        let name = key.text().unwrap_or_default().to_string();
        reader.component.clone_from(&name);
        let schema = reader.schema(&Value { key, node }, true);
        schemas.insert(name, schema);
    }
    reader.check_links(&schemas);
    reader.findings.sort();
    if reader.findings.is_empty() {
        Ok(OpenApi { schemas })
    } else {
        Err(reader.findings)
    }
}

impl Reader<'_> {
    fn refuse(&mut self, place: Place, message: String) {
        self.findings
            .push(Finding::error(self.address, place, "document", message));
    }

    fn refuse_kind(&mut self, value: &Value, kind: Kind) {
        let message = wording::wrong_type(value.node, kind);
        self.refuse(value.place(), message);
    }

    fn check_links(&mut self, schemas: &BTreeMap<String, Schema>) {
        for link in std::mem::take(&mut self.links) {
            if !schemas.contains_key(&link.to) {
                let known = schemas.keys().map(String::as_str);
                self.refuse(link.place, wording::unknown("schema", &link.to, known));
            } else if link.is_direct && reaches(schemas, &link.to, &link.from) {
                let name = wording::quoted(&link.from);
                self.refuse(
                    link.place,
                    format!("schema {name} only refers to itself, add a type"),
                );
            }
        }
    }

    fn schema(&mut self, value: &Value, is_direct: bool) -> Schema {
        let mut schema = Schema::default();
        if !matches!(value.node.body, Body::Map(_)) {
            self.refuse_kind(value, Kind::Object);
            return schema;
        }
        for (key, node) in value.node.entries() {
            self.word(&mut schema, &Value { key, node }, is_direct);
        }
        if schema.kind.is_none() && (schema.free.is_some() || !schema.properties.is_empty()) {
            schema.kind = Some(Kind::Object);
        }
        if schema.kind.is_none() && schema.items.is_some() {
            schema.kind = Some(Kind::Array);
        }
        schema
    }

    fn word(&mut self, schema: &mut Schema, value: &Value, is_direct: bool) {
        let word = value.key.text().unwrap_or_default();
        match word {
            "$ref" => schema.reference = self.reference(value, is_direct),
            "type" => {
                let beside_null = kind_beside_null(value);
                schema.nullable |= beside_null.is_some();
                schema.kind = self.kind(beside_null.as_ref().unwrap_or(value));
            }
            "description" => {
                schema.description = value.node.text().unwrap_or_default().trim().to_string()
            }
            "nullable" => schema.nullable |= self.switch(value),
            "properties" => {
                for entry in self.map(value) {
                    let property = self.schema(&entry, false);
                    schema
                        .properties
                        .insert(entry.key.text().unwrap_or_default().to_string(), property);
                }
            }
            "required" => schema.required = self.texts(value),
            "additionalProperties" => schema.free = self.free(value),
            "items" => schema.items = Some(Box::new(self.schema(value, false))),
            "allOf" => schema.parts = self.schemas(value, is_direct),
            "oneOf" => {
                let choices = self.schemas(value, is_direct);
                if schema.choices.is_empty() {
                    schema.choices = choices.into_iter().map(named_by_reference).collect();
                }
            }
            "discriminator" => self.discriminator(schema, value),
            "enum" => {
                let entries = self.list(value).into_iter().map(|entry| entry.node);
                schema.allowed = entries
                    .filter(|node| node.text().is_some())
                    .cloned()
                    .collect();
            }
            "pattern" => schema.pattern = self.pattern(value),
            "minimum" => schema.bounds.minimum = self.number(value),
            "maximum" => schema.bounds.maximum = self.number(value),
            "exclusiveMinimum" => schema.bounds.excludes_minimum = self.switch(value),
            "exclusiveMaximum" => schema.bounds.excludes_maximum = self.switch(value),
            "minLength" => schema.bounds.min_length = self.count(value),
            "maxLength" => schema.bounds.max_length = self.count(value),
            "minItems" => schema.bounds.min_items = self.count(value),
            "maxItems" => schema.bounds.max_items = self.count(value),
            "format" => schema.is_engine = value.node.text() == Some("engine"),
            "x-defines" => schema.defines = self.text(value),
            "x-refers" => schema.refers = self.text(value),
            "x-spec-of" => schema.spec_of = self.text(value),
            _ if word.starts_with("x-") || IGNORED_WORDS.contains(&word) => {}
            _ => {
                let message = format!("unsupported keyword {}", wording::quoted(word));
                self.refuse(value.key.first_place().unwrap_or(Place::START), message);
            }
        }
    }

    fn reference(&mut self, value: &Value, is_direct: bool) -> Option<String> {
        let written = self.text(value)?;
        let to = written
            .strip_prefix(SCHEMAS)
            .unwrap_or(&written)
            .to_string();
        self.links.push(Link {
            from: self.component.clone(),
            to: to.clone(),
            place: value.place(),
            is_direct,
        });
        Some(to)
    }

    fn kind(&mut self, value: &Value) -> Option<Kind> {
        let written = self.text(value)?;
        let known = Kind::ALL.into_iter().find(|kind| kind.word() == written);
        if known.is_none() {
            self.refuse(
                value.place(),
                wording::unknown("type", &written, Kind::ALL.map(Kind::word)),
            );
        }
        known
    }

    fn free(&mut self, value: &Value) -> Option<Box<Schema>> {
        match value.node.text() {
            Some(_) => self.switch(value).then(Box::default),
            None => Some(Box::new(self.schema(value, false))),
        }
    }

    fn discriminator(&mut self, schema: &mut Schema, value: &Value) {
        for entry in self.map(value) {
            match entry.key.text().unwrap_or_default() {
                "propertyName" => schema.discriminator = self.text(&entry),
                "mapping" => {
                    schema.choices.clear();
                    for choice in self.map(&entry) {
                        let name = choice.key.text().unwrap_or_default().to_string();
                        let reference = self.reference(&choice, true);
                        schema.choices.push(Choice {
                            name,
                            schema: Schema {
                                reference,
                                ..Schema::default()
                            },
                        });
                    }
                }
                word => {
                    let place = entry.key.first_place().unwrap_or(Place::START);
                    self.refuse(
                        place,
                        wording::unknown("key", word, ["mapping", "propertyName"]),
                    );
                }
            }
        }
    }

    fn pattern(&mut self, value: &Value) -> Option<crate::types::schema::Pattern> {
        let written = self.text(value)?;
        pattern::read(&written)
            .map_err(|refused| {
                let message = format!(
                    "invalid pattern {} at character {}, {}",
                    wording::quoted(&written),
                    refused.character,
                    refused.reason
                );
                self.refuse(value.place(), message);
            })
            .ok()
    }

    fn map<'n>(&mut self, value: &Value<'n>) -> Vec<Value<'n>> {
        if !matches!(value.node.body, Body::Map(_)) {
            self.refuse_kind(value, Kind::Object);
        }
        value
            .node
            .entries()
            .iter()
            .map(|(key, node)| Value { key, node })
            .collect()
    }

    fn list<'n>(&mut self, value: &Value<'n>) -> Vec<Value<'n>> {
        if !matches!(value.node.body, Body::List(_)) {
            self.refuse_kind(value, Kind::Array);
        }
        value
            .node
            .items()
            .iter()
            .map(|node| Value {
                key: value.key,
                node,
            })
            .collect()
    }

    fn schemas(&mut self, value: &Value, is_direct: bool) -> Vec<Schema> {
        self.list(value)
            .iter()
            .map(|entry| self.schema(entry, is_direct))
            .collect()
    }

    fn texts(&mut self, value: &Value) -> Vec<String> {
        self.list(value)
            .iter()
            .filter_map(|entry| entry.node.text().map(str::to_string))
            .collect()
    }

    fn text(&mut self, value: &Value) -> Option<String> {
        match &value.node.body {
            Body::Quoted(text) | Body::Plain(text, PlainKind::Text) => Some(text.clone()),
            _ => {
                self.refuse_kind(value, Kind::String);
                None
            }
        }
    }

    fn switch(&mut self, value: &Value) -> bool {
        match &value.node.body {
            Body::Plain(text, PlainKind::Boolean) => text.to_lowercase() == "true",
            _ => {
                self.refuse_kind(value, Kind::Boolean);
                false
            }
        }
    }

    fn number(&mut self, value: &Value) -> Option<Number> {
        let number = value.node.number();
        if number.is_none() {
            self.refuse_kind(value, Kind::Number);
        }
        number
    }

    fn count(&mut self, value: &Value) -> Option<usize> {
        let count = match &value.node.body {
            Body::Plain(text, PlainKind::Integer) if !text.starts_with('-') => text
                .parse::<i64>()
                .ok()
                .and_then(|count| usize::try_from(count).ok()),
            _ => None,
        };
        if count.is_none() {
            let found = wording::found(value.node);
            let message = format!(
                "expected an integer from 0 to {} but found {found}",
                i64::MAX
            );
            self.refuse(value.place(), message);
        }
        count
    }
}

impl Value<'_> {
    fn place(&self) -> Place {
        self.node
            .place
            .or_else(|| self.key.first_place())
            .unwrap_or(Place::START)
    }
}

fn kind_beside_null<'n>(value: &Value<'n>) -> Option<Value<'n>> {
    let is_null = |node: &Node| node.body == Body::Quoted("null".to_string());
    let node = match value.node.items() {
        [null, node] | [node, null] if is_null(null) && !is_null(node) => node,
        _ => return None,
    };
    Some(Value {
        key: value.key,
        node,
    })
}

fn named_by_reference(schema: Schema) -> Choice {
    Choice {
        name: schema.reference.clone().unwrap_or_default(),
        schema,
    }
}

fn reaches(schemas: &BTreeMap<String, Schema>, start: &str, goal: &str) -> bool {
    let mut seen = BTreeSet::new();
    let mut waiting = vec![start];
    while let Some(name) = waiting.pop() {
        if name == goal {
            return true;
        }
        if seen.insert(name) {
            if let Some(schema) = schemas.get(name) {
                direct_references(schema, &mut waiting);
            }
        }
    }
    false
}

fn direct_references<'a>(schema: &'a Schema, found: &mut Vec<&'a str>) {
    found.extend(schema.reference.as_deref());
    for part in schema
        .parts
        .iter()
        .chain(schema.choices.iter().map(|choice| &choice.schema))
    {
        direct_references(part, found);
    }
}
