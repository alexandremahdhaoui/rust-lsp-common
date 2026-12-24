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

use serde_json::{json, Value};

use crate::types::document::{Place, Position};
use crate::util::lines::Lines;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16,
}

impl Encoding {
    pub fn offered_by(client: &Value) -> Self {
        let offered = &client["capabilities"]["general"]["positionEncodings"];
        let has_utf8 = offered
            .as_array()
            .is_some_and(|list| list.iter().any(|entry| entry == "utf-8"));
        if has_utf8 {
            Encoding::Utf8
        } else {
            Encoding::Utf16
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Encoding::Utf8 => "utf-8",
            Encoding::Utf16 => "utf-16",
        }
    }

    fn units(self, letter: char) -> usize {
        match self {
            Encoding::Utf8 => letter.len_utf8(),
            Encoding::Utf16 => letter.len_utf16(),
        }
    }

    pub fn range(self, lines: &Lines, place: Place) -> Value {
        Ranges::new(self, lines).range(place)
    }

    pub fn position(self, lines: &Lines, position: &Value) -> Option<Position> {
        let number = |key: &str| u32::try_from(position[key].as_u64()?).ok();
        let (line, character) = (number("line")? as usize + 1, number("character")? as usize);
        let mut units = 0;
        let before = lines.line(line).chars().take_while(|letter| {
            units += self.units(*letter);
            units <= character
        });
        Some(Position {
            line,
            column: before.count() + 1,
        })
    }
}

pub struct Ranges<'a> {
    encoding: Encoding,
    lines: &'a Lines,
    units_before_column: BTreeMap<usize, Vec<usize>>,
}

impl<'a> Ranges<'a> {
    pub fn new(encoding: Encoding, lines: &'a Lines) -> Self {
        Self {
            encoding,
            lines,
            units_before_column: BTreeMap::new(),
        }
    }

    pub fn range(&mut self, place: Place) -> Value {
        let (encoding, lines) = (self.encoding, self.lines);
        let units = self
            .units_before_column
            .entry(place.line)
            .or_insert_with(|| {
                let letters = lines.line(place.line).chars();
                let after_each_letter = letters.scan(0, |units, letter| {
                    *units += encoding.units(letter);
                    Some(*units)
                });
                std::iter::once(0).chain(after_each_letter).collect()
            });
        let character = |column: usize| units[(column - 1).min(units.len() - 1)];
        json!({
            "start": { "line": place.line - 1, "character": character(place.column) },
            "end": { "line": place.line - 1, "character": character(place.end_column) },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "a: b\r\né🥞: x\r\n";

    #[test]
    fn a_column_becomes_the_units_of_the_client() {
        let place = Place {
            line: 2,
            column: 5,
            end_column: 6,
        };
        let characters = |encoding: Encoding| {
            let range = encoding.range(&Lines::of(TEXT), place);
            (
                range["start"]["character"].as_u64(),
                range["end"]["character"].as_u64(),
            )
        };
        assert_eq!(characters(Encoding::Utf8), (Some(8), Some(9)));
        assert_eq!(characters(Encoding::Utf16), (Some(5), Some(6)));
    }

    #[test]
    fn each_line_has_its_own_units() {
        let lines = Lines::of("abc\né🥞c\n🥞éc\n");
        let mut ranges = Ranges::new(Encoding::Utf8, &lines);
        let mut characters = |line: usize| {
            let range = ranges.range(Place {
                line,
                column: 2,
                end_column: 3,
            });
            (
                range["start"]["character"].as_u64(),
                range["end"]["character"].as_u64(),
            )
        };
        assert_eq!(characters(1), (Some(1), Some(2)));
        assert_eq!(characters(2), (Some(2), Some(6)));
        assert_eq!(characters(3), (Some(4), Some(6)));
        assert_eq!(characters(2), (Some(2), Some(6)));
    }

    #[test]
    fn the_units_of_the_client_become_a_column() {
        let column = |encoding: Encoding, character: u64| {
            encoding
                .position(
                    &Lines::of(TEXT),
                    &json!({ "line": 1, "character": character }),
                )
                .map(|position| position.column)
        };
        assert_eq!(column(Encoding::Utf8, 8), Some(5));
        assert_eq!(column(Encoding::Utf16, 5), Some(5));
        assert_eq!(column(Encoding::Utf16, 99), Some(6));
        let lines = Lines::of(TEXT);
        assert_eq!(Encoding::Utf8.position(&lines, &Value::Null), None);
    }
}
