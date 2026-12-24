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

use std::collections::BTreeMap;

use regex::Regex;

use crate::types::node::Node;
use crate::types::number::Number;

#[derive(Debug, Clone, Default)]
pub struct OpenApi {
    pub schemas: BTreeMap<String, Schema>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Array,
    Boolean,
    Integer,
    Number,
    Object,
    String,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Array,
        Kind::Boolean,
        Kind::Integer,
        Kind::Number,
        Kind::Object,
        Kind::String,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Kind::Array => "array",
            Kind::Boolean => "boolean",
            Kind::Integer => "integer",
            Kind::Number => "number",
            Kind::Object => "object",
            Kind::String => "string",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Schema {
    pub reference: Option<String>,
    pub kind: Option<Kind>,
    pub description: String,
    pub nullable: bool,
    pub properties: BTreeMap<String, Schema>,
    pub required: Vec<String>,
    pub free: Option<Box<Schema>>,
    pub items: Option<Box<Schema>>,
    pub parts: Vec<Schema>,
    pub choices: Vec<Choice>,
    pub discriminator: Option<String>,
    pub allowed: Vec<Node>,
    pub pattern: Option<Pattern>,
    pub bounds: Bounds,
    pub is_engine: bool,
    pub defines: Option<String>,
    pub refers: Option<String>,
    pub spec_of: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Choice {
    pub name: String,
    pub schema: Schema,
}

#[derive(Debug, Clone)]
pub struct Pattern {
    pub written: String,
    pub regex: Regex,
}

#[derive(Debug, Clone, Default)]
pub struct Bounds {
    pub minimum: Option<Number>,
    pub maximum: Option<Number>,
    pub excludes_minimum: bool,
    pub excludes_maximum: bool,
    pub min_length: Option<usize>,
    pub max_length: Option<usize>,
    pub min_items: Option<usize>,
    pub max_items: Option<usize>,
}
