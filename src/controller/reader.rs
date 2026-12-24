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

use crate::port::Documents;
use crate::types::document::{Finding, Name, Place, Target};
use crate::types::node::{Body, Node, PlainKind};
use crate::types::number::Number;
use crate::types::schema::{Kind, OpenApi, Schema};
use crate::util::wording;

pub const CURSOR: &str = "\u{E000}";

#[derive(Debug, Clone, Default)]
pub struct Reading {
    pub findings: Vec<Finding>,
    pub defined: Vec<Name>,
    pub referred: Vec<Name>,
    pub offers: BTreeMap<String, String>,
    pub offers_keys: bool,
    pub offered_set: Option<String>,
}

pub fn read(
    path: &str,
    nodes: &[Node],
    api: &OpenApi,
    schema: &Schema,
    documents: &dyn Documents,
) -> Reading {
    let mut reader = Reader {
        documents,
        path,
        owners: Vec::new(),
        reading: Reading::default(),
    };
    let spots = nodes.iter().map(|node| Spot {
        node,
        key: None,
        above: Place::START,
        parent: None,
    });
    let spots: Vec<Spot> = spots.collect();
    for spot in &spots {
        reader.value(spot, expanded(schema, api), 0, api);
    }
    let findings = &reader.reading.findings;
    let mut marked = findings
        .iter()
        .map(|finding| start(finding.place))
        .collect();
    for spot in &spots {
        reader.forms(spot, &mut marked);
    }
    reader.reading.tidy();
    reader.reading
}

impl Reading {
    fn tidy(&mut self) {
        self.findings.sort();
        self.findings.dedup();
    }

    fn join(&mut self, other: Reading) {
        self.findings.extend(other.findings);
        self.defined.extend(other.defined);
        self.referred.extend(other.referred);
        self.offers.extend(other.offers);
        self.offers_keys |= other.offers_keys;
        self.offered_set = other.offered_set.or(self.offered_set.take());
    }
}

type Marked = BTreeSet<(usize, usize)>;

struct Reader<'a> {
    documents: &'a dyn Documents,
    path: &'a str,
    owners: Vec<(String, String)>,
    reading: Reading,
}

struct Spot<'n> {
    node: &'n Node,
    key: Option<Place>,
    above: Place,
    parent: Option<&'n Node>,
}

impl Spot<'_> {
    fn place(&self) -> Place {
        self.node
            .place
            .or(self.key)
            .or_else(|| self.node.first_place())
            .unwrap_or(self.above)
    }

    fn below<'n>(&self, node: &'n Node, key: Option<Place>, parent: Option<&'n Node>) -> Spot<'n> {
        Spot {
            node,
            key,
            above: key.or(self.key).unwrap_or(self.above),
            parent,
        }
    }
}

fn expanded<'d>(schema: &'d Schema, api: &'d OpenApi) -> Vec<&'d Schema> {
    let mut parts = Vec::new();
    expand(schema, api, &mut parts);
    parts
}

fn expand<'d>(schema: &'d Schema, api: &'d OpenApi, parts: &mut Vec<&'d Schema>) {
    parts.push(schema);
    if let Some(target) = schema
        .reference
        .as_ref()
        .and_then(|name| api.schemas.get(name))
    {
        expand(target, api, parts);
    }
    for part in &schema.parts {
        expand(part, api, parts);
    }
}

fn fits(node: &Node, kind: Kind) -> bool {
    match (&node.body, kind) {
        (Body::Map(_), kind) => kind == Kind::Object,
        (Body::List(_), kind) => kind == Kind::Array,
        (Body::Quoted(_), kind) => kind == Kind::String,
        (Body::Plain(text, _), Kind::Boolean | Kind::Integer | Kind::Number | Kind::String)
            if text == CURSOR =>
        {
            true
        }
        (Body::Plain(_, plain), kind) => match plain {
            PlainKind::Null => false,
            PlainKind::Boolean => kind == Kind::Boolean,
            PlainKind::Integer => matches!(kind, Kind::Integer | Kind::Number),
            PlainKind::Number => kind == Kind::Number,
            PlainKind::Text => kind == Kind::String,
        },
    }
}

fn start(place: Place) -> (usize, usize) {
    (place.line, place.column)
}

impl Reader<'_> {
    fn add(&mut self, place: Place, rule: &str, message: String) {
        self.reading
            .findings
            .push(Finding::error(self.path, place, rule, message));
    }

    fn add_form(&mut self, marked: &mut Marked, place: Place, rule: &str, message: String) {
        if marked.insert(start(place)) {
            self.add(place, rule, message);
        }
    }

    fn forms(&mut self, spot: &Spot, marked: &mut Marked) {
        if let Some(refusal) = &spot.node.refusal {
            self.add_form(marked, spot.place(), "wrong-type", refusal.message.clone());
        }
        for item in spot.node.items() {
            self.forms(&spot.below(item, None, None), marked);
        }
        let mut seen = BTreeSet::new();
        for (key, value) in spot.node.entries() {
            let place = key.first_place().unwrap_or(spot.above);
            let tag = key.refusal.as_ref().filter(|refusal| refusal.is_about_tag);
            if let Some(refusal) = tag {
                self.add_form(marked, place, "wrong-type", refusal.message.clone());
            }
            let Some(word) = key.text() else {
                let message = wording::wrong_type(None, Kind::String);
                self.add_form(marked, place, "wrong-type", message);
                continue;
            };
            if !seen.insert(word) {
                self.add_form(marked, place, "duplicate-key", wording::duplicate_key(word));
            }
            if word == "<<" && matches!(key.body, Body::Plain(..)) {
                let message = wording::MERGE_KEY.to_string();
                self.add_form(marked, place, "unknown-key", message);
                continue;
            }
            self.forms(&spot.below(value, Some(place), None), marked);
        }
    }

    fn value<'d>(
        &mut self,
        spot: &Spot,
        mut parts: Vec<&'d Schema>,
        from: usize,
        api: &'d OpenApi,
    ) {
        if let Some(sibling) = parts.iter().find_map(|part| part.spec_of.as_ref()) {
            self.settings(spot, sibling);
            return;
        }
        if spot.node.is_null() && parts.iter().any(|part| part.nullable) {
            return;
        }
        let mut index = from;
        while index < parts.len() {
            let part = parts[index];
            index += 1;
            if part.choices.is_empty() {
                continue;
            }
            let Some(property) = &part.discriminator else {
                self.nearest_choice(spot, part, &parts, index, api);
                return;
            };
            let Some(chosen) = self.choice(spot, part, property) else {
                return;
            };
            expand(chosen, api, &mut parts);
        }
        self.joined(spot, &parts, api);
    }

    fn settings(&mut self, spot: &Spot, sibling: &str) {
        let Some(address) = spot
            .parent
            .and_then(|parent| parent.get(sibling))
            .and_then(Node::text)
        else {
            return;
        };
        let Ok(api) = self.documents.describe(address, self.path) else {
            return;
        };
        if let Some(schema) = api.schemas.get("Spec") {
            self.value(spot, expanded(schema, &api), 0, &api);
        }
    }

    fn nearest_choice<'d>(
        &mut self,
        spot: &Spot,
        part: &'d Schema,
        parts: &[&'d Schema],
        next: usize,
        api: &'d OpenApi,
    ) {
        let readings = part.choices.iter().map(|choice| {
            let mut parts = parts.to_vec();
            let known = parts.len();
            expand(&choice.schema, api, &mut parts);
            let is_other_kind = parts[known..]
                .iter()
                .filter_map(|part| part.kind)
                .any(|kind| !fits(spot.node, kind));
            let mut reader = Reader {
                documents: self.documents,
                path: self.path,
                owners: self.owners.clone(),
                reading: Reading::default(),
            };
            reader.value(spot, parts, next, api);
            reader.reading.tidy();
            (is_other_kind, reader.reading)
        });
        let distance =
            |(is_other_kind, reading): &(bool, Reading)| (*is_other_kind, reading.findings.len());
        if let Some((_, nearest)) = readings.min_by_key(distance) {
            self.reading.join(nearest);
        }
    }

    fn choice<'d>(&mut self, spot: &Spot, part: &'d Schema, property: &str) -> Option<&'d Schema> {
        if !matches!(spot.node.body, Body::Map(_)) {
            self.add(
                spot.place(),
                "wrong-type",
                wording::wrong_type(spot.node.text_in_one_line(), Kind::Object),
            );
            return None;
        }
        let Some((key, node)) = spot
            .node
            .entries()
            .iter()
            .find(|(key, _)| key.text() == Some(property))
        else {
            if spot
                .node
                .entries()
                .iter()
                .any(|(key, _)| key.text() == Some(CURSOR))
            {
                self.reading.offers_keys = true;
                self.reading
                    .offers
                    .insert(property.to_string(), String::new());
            }
            self.add(spot.place(), "missing-key", wording::missing_key(property));
            return None;
        };
        let below = spot.below(node, key.place, None);
        if !fits(node, Kind::String) {
            self.add(
                below.place(),
                "wrong-type",
                wording::wrong_type(below.node.text_in_one_line(), Kind::String),
            );
            return None;
        }
        let word = node.text().unwrap_or_default();
        if word == CURSOR {
            self.reading.offers.extend(
                part.choices
                    .iter()
                    .map(|choice| (choice.name.clone(), String::new())),
            );
        }
        let known = part.choices.iter().find(|choice| choice.name == word);
        if known.is_none() {
            let names = part.choices.iter().map(|choice| choice.name.as_str());
            self.add(
                below.place(),
                "unknown-value",
                wording::unknown(property, word, names),
            );
        }
        known.map(|choice| &choice.schema)
    }

    fn joined<'d>(&mut self, spot: &Spot, parts: &[&'d Schema], api: &'d OpenApi) {
        let accepts_empty = |part: &&Schema| part.kind.is_none() && part.allowed.is_empty();
        if spot.node.is_null()
            && (parts.iter().all(accepts_empty) || parts.iter().any(|part| part.nullable))
        {
            return;
        }
        let wrong: BTreeSet<&str> = parts
            .iter()
            .filter_map(|part| part.kind)
            .filter(|kind| !fits(spot.node, *kind))
            .map(Kind::word)
            .collect();
        for kind in Kind::ALL
            .into_iter()
            .filter(|kind| wrong.contains(kind.word()))
        {
            self.add(
                spot.place(),
                "wrong-type",
                wording::wrong_type(spot.node.text_in_one_line(), kind),
            );
        }
        if !wrong.is_empty() {
            return;
        }
        match &spot.node.body {
            Body::Map(entries) => self.map(spot, entries, parts, api),
            Body::List(items) => self.list(spot, items, parts, api),
            Body::Quoted(text) | Body::Plain(text, _) => self.scalar(spot, text, parts),
        }
    }

    fn map<'d>(
        &mut self,
        spot: &Spot,
        entries: &[(Node, Node)],
        parts: &[&'d Schema],
        api: &'d OpenApi,
    ) {
        let names: BTreeSet<&str> = parts
            .iter()
            .flat_map(|part| part.properties.keys())
            .map(String::as_str)
            .collect();
        let is_described = parts.iter().any(|part| part.kind.is_some());
        let mut seen = BTreeSet::new();
        for (key, value) in entries {
            let below = spot.below(value, key.first_place(), Some(spot.node));
            let key_place = key.first_place().unwrap_or(spot.above);
            let Some(word) = key.text() else {
                self.add(
                    key_place,
                    "wrong-type",
                    wording::wrong_type(None, Kind::String),
                );
                continue;
            };
            if !seen.insert(word) {
                self.add(key_place, "duplicate-key", wording::duplicate_key(word));
            }
            if word == CURSOR {
                self.offer_keys(spot.node, parts, api);
            }
            let known: Vec<&Schema> = parts
                .iter()
                .filter_map(|part| part.properties.get(word))
                .collect();
            if !known.is_empty() {
                self.below(&below, &known, api);
                continue;
            }
            let free: Vec<&Schema> = parts
                .iter()
                .filter_map(|part| part.free.as_deref())
                .collect();
            if !free.is_empty() {
                self.free_key(&below, word, key_place, parts, &free, api);
            } else if is_described {
                let message = if names.is_empty() {
                    wording::no_key_allowed(word)
                } else {
                    wording::unknown("key", word, names.iter().copied())
                };
                self.add(key_place, "unknown-key", message);
            }
        }
        for name in parts
            .iter()
            .flat_map(|part| &part.required)
            .filter(|name| !seen.contains(name.as_str()))
        {
            self.add(spot.place(), "missing-key", wording::missing_key(name));
        }
    }

    fn below<'d>(&mut self, spot: &Spot, schemas: &[&'d Schema], api: &'d OpenApi) {
        let mut parts = Vec::new();
        for schema in schemas {
            expand(schema, api, &mut parts);
        }
        self.value(spot, parts, 0, api);
    }

    fn free_key<'d>(
        &mut self,
        spot: &Spot,
        word: &str,
        place: Place,
        parts: &[&'d Schema],
        free: &[&'d Schema],
        api: &'d OpenApi,
    ) {
        let owners = self.owners.len();
        for set in parts.iter().filter_map(|part| part.defines.as_ref()) {
            let name = self.define(set, word, place);
            self.owners.push((set.clone(), name));
        }
        for set in parts.iter().filter_map(|part| part.refers.as_ref()) {
            self.refer(set, word, place);
        }
        self.below(spot, free, api);
        self.owners.truncate(owners);
    }

    fn list<'d>(&mut self, spot: &Spot, items: &[Node], parts: &[&'d Schema], api: &'d OpenApi) {
        let schemas: Vec<&Schema> = parts
            .iter()
            .filter_map(|part| part.items.as_deref())
            .collect();
        for item in items {
            self.below(&spot.below(item, None, None), &schemas, api);
        }
        for bounds in parts.iter().map(|part| &part.bounds) {
            let count = wording::counted(items.len(), "entry", "entries");
            if let Some(least) = bounds.min_items.filter(|least| items.len() < *least) {
                let least = wording::counted(least, "entry", "entries");
                self.add(
                    spot.place(),
                    "bounds",
                    format!("the list has {count}, write at least {least}"),
                );
            }
            if let Some(most) = bounds.max_items.filter(|most| items.len() > *most) {
                let most = wording::counted(most, "entry", "entries");
                self.add(
                    spot.place(),
                    "bounds",
                    format!("the list has {count}, write at most {most}"),
                );
            }
        }
    }

    fn scalar(&mut self, spot: &Spot, text: &str, parts: &[&Schema]) {
        for part in parts {
            if text == CURSOR {
                self.offer_values(part);
            }
            let is_allowed = |entry: &Node| entry.is_same_scalar(spot.node);
            if !part.allowed.is_empty() && !part.allowed.iter().any(is_allowed) {
                let allowed = part.allowed.iter().filter_map(Node::text);
                self.add(
                    spot.place(),
                    "unknown-value",
                    wording::unknown("value", text, allowed),
                );
            }
            if fits(spot.node, Kind::String) {
                self.text_bounds(spot, text, part);
            } else if fits(spot.node, Kind::Number) {
                self.number_bounds(spot, text, part);
            }
            if let Some(set) = &part.defines {
                self.define(set, text, spot.place());
            }
            if let Some(set) = &part.refers {
                self.refer(set, text, spot.place());
            }
            if part.is_engine && text != CURSOR {
                self.engine(spot, text);
            }
        }
    }

    fn text_bounds(&mut self, spot: &Spot, text: &str, part: &Schema) {
        let length = text.chars().count();
        let count = wording::counted(length, "character", "characters");
        if let Some(least) = part.bounds.min_length.filter(|least| length < *least) {
            let least = wording::counted(least, "character", "characters");
            self.add(
                spot.place(),
                "bounds",
                format!("the text has {count}, write at least {least}"),
            );
        }
        if let Some(most) = part.bounds.max_length.filter(|most| length > *most) {
            let most = wording::counted(most, "character", "characters");
            self.add(
                spot.place(),
                "bounds",
                format!("the text has {count}, write at most {most}"),
            );
        }
        if let Some(pattern) = part
            .pattern
            .as_ref()
            .filter(|pattern| !pattern.regex.is_match(text))
        {
            let shown = spot.node.text_in_one_line().map(wording::quoted);
            let value = wording::value(shown.as_deref());
            let message = format!(
                "{value} does not match the pattern {}, write a text that matches the pattern",
                pattern.written
            );
            self.add(spot.place(), "pattern", message);
        }
    }

    fn number_bounds(&mut self, spot: &Spot, text: &str, part: &Schema) {
        let Some(number) = Number::read(text) else {
            return;
        };
        let bounds = &part.bounds;
        if let Some(minimum) = &bounds.minimum {
            let (order, least) = (number.compare(minimum), minimum.shown());
            if bounds.excludes_minimum && order.is_le() {
                self.add(
                    spot.place(),
                    "bounds",
                    format!("the value {text} is too small, write more than {least}"),
                );
            } else if order.is_lt() {
                let message =
                    format!("the value {text} is too small, the smallest value is {least}, write {least} or more");
                self.add(spot.place(), "bounds", message);
            }
        }
        if let Some(maximum) = &bounds.maximum {
            let (order, most) = (number.compare(maximum), maximum.shown());
            if bounds.excludes_maximum && order.is_ge() {
                self.add(
                    spot.place(),
                    "bounds",
                    format!("the value {text} is too large, write less than {most}"),
                );
            } else if order.is_gt() {
                let message =
                    format!("the value {text} is too large, the largest value is {most}, write {most} or less");
                self.add(spot.place(), "bounds", message);
            }
        }
    }

    fn engine(&mut self, spot: &Spot, address: &str) {
        let message = match self.documents.describe(address, self.path) {
            Ok(api) if api.schemas.contains_key("Spec") => return,
            Ok(_) => format!(
                "the document of the engine {} has no schema Spec",
                wording::quoted(address)
            ),
            Err(error) => error.to_string(),
        };
        self.add(spot.place(), "unknown-engine", message);
    }

    fn define(&mut self, set: &str, word: &str, place: Place) -> String {
        let owner = set.rsplit_once('.').and_then(|(parent, _)| {
            self.owners
                .iter()
                .rev()
                .find(|(known, _)| known == parent)
                .map(|(_, owner)| owner)
        });
        let name = owner.map_or(word.to_string(), |owner| format!("{owner}.{word}"));
        if word != CURSOR {
            self.reading
                .defined
                .push(self.name(set, name.clone(), place));
        }
        name
    }

    fn refer(&mut self, set: &str, word: &str, place: Place) {
        if word == CURSOR {
            self.reading.offered_set = Some(set.to_string());
        } else {
            let name = self.name(set, word.to_string(), place);
            self.reading.referred.push(name);
        }
    }

    fn name(&self, set: &str, name: String, place: Place) -> Name {
        Name {
            set: set.to_string(),
            name,
            target: Target {
                path: self.path.to_string(),
                place,
            },
        }
    }

    fn offer_keys(&mut self, node: &Node, parts: &[&Schema], api: &OpenApi) {
        self.reading.offers_keys = true;
        for (name, schema) in parts
            .iter()
            .flat_map(|part| &part.properties)
            .filter(|(name, _)| node.get(name).is_none())
        {
            let described = expanded(schema, api)
                .into_iter()
                .find(|part| !part.description.is_empty());
            let description = described
                .map(|part| part.description.clone())
                .unwrap_or_default();
            self.reading.offers.insert(name.clone(), description);
        }
    }

    fn offer_values(&mut self, part: &Schema) {
        let words: Vec<&str> = match part.kind {
            Some(Kind::Boolean) => vec!["false", "true"],
            _ => part.allowed.iter().filter_map(Node::text).collect(),
        };
        self.reading.offers.extend(
            words
                .into_iter()
                .map(|word| (word.to_string(), String::new())),
        );
    }
}
