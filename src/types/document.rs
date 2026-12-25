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

use std::fmt::{Display, Formatter};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub line: usize,
    pub column: usize,
    pub end_column: usize,
}

impl Place {
    pub const START: Place = Place {
        line: 1,
        column: 1,
        end_column: 1,
    };

    pub fn holds(&self, position: Position) -> bool {
        self.line == position.line && (self.column..=self.end_column).contains(&position.column)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    pub path: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Information,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    pub path: String,
    pub place: Place,
    pub rule: String,
    pub message: String,
    pub severity: Severity,
}

impl Finding {
    pub fn error(path: &str, place: Place, rule: &str, message: String) -> Self {
        Self {
            path: path.to_string(),
            place,
            rule: rule.to_string(),
            message,
            severity: Severity::Error,
        }
    }
}

impl Display for Finding {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        let severity = match self.severity {
            Severity::Error => "",
            Severity::Warning => "warning: ",
            Severity::Information => "info: ",
        };
        write!(
            formatter,
            "{}:{}:{}: {severity}{}",
            self.path, self.place.line, self.place.column, self.message
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub set: String,
    pub name: String,
    pub target: Target,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub path: String,
    pub place: Place,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub word: String,
    pub inserted: String,
    pub description: String,
    pub replaces: Place,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileKind {
    pub name: String,
    pub files: Vec<String>,
    pub described_by: Option<DescribedBy>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescribedBy {
    pub document: String,
    pub schema: String,
}
