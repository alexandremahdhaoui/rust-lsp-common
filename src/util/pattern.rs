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

use std::sync::LazyLock;

use regex::{escape, Regex, RegexBuilder};

use crate::types::schema::Pattern;

const MOST_CHARACTERS: usize = 1000;
const MOST_ENTRIES_OF_A_CLASS: usize = 100;
const DEEPEST_GROUP: usize = 100;
const DIGITS_OF_A_REPETITION: usize = 4;
const LARGEST_PROGRAM: usize = 1 << 28;
const ESCAPED_MARKS: &str = "!\"#$%&'()*+,-./:;=?@[\\]^_`{|}~";

static REPETITION: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^\{(0|[1-9][0-9]*)(?:(,)(0|[1-9][0-9]*)?)?\}"));
static START_OF_A_GROUP: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^\((?:\?:|\?P<([A-Za-z_][0-9A-Za-z_]*)>)?"));

#[derive(Debug, PartialEq, Eq)]
pub struct Refused {
    pub character: usize,
    pub reason: String,
}

#[derive(Default)]
struct Reader {
    letters: Vec<char>,
    at: usize,
    names: Vec<String>,
    translated: String,
}

pub(super) fn fixed(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a fixed pattern is right")
}

pub fn read(written: &str) -> Result<Pattern, Refused> {
    let mut reader = Reader {
        letters: written.chars().collect(),
        ..Reader::default()
    };
    reader.branches(0)?;
    if reader.next(0).is_some() {
        return Err(reader.escape_of(reader.at));
    }
    let regex = RegexBuilder::new(&reader.translated)
        .size_limit(LARGEST_PROGRAM)
        .build()
        .map_err(|_| refused(0, "the library of Rust cannot read the pattern"))?;
    Ok(Pattern {
        written: written.to_string(),
        regex,
    })
}

fn refused(at: usize, reason: impl Into<String>) -> Refused {
    Refused {
        character: at + 1,
        reason: reason.into(),
    }
}

fn too_long(at: usize) -> Refused {
    refused(
        at,
        format!("the pattern expands to more than {MOST_CHARACTERS} characters"),
    )
}

impl Reader {
    fn next(&self, after: usize) -> Option<char> {
        self.letters.get(self.at + after).copied()
    }

    fn rest(&self) -> String {
        self.letters[self.at..].iter().collect()
    }

    fn escape_of(&self, at: usize) -> Refused {
        let letter = self.letters[at];
        refused(at, format!("escape {letter} as \\{letter}"))
    }

    fn branches(&mut self, depth: usize) -> Result<usize, Refused> {
        let mut characters = 0;
        let mut repeatable = 0;
        loop {
            let start = self.at;
            match self.next(0) {
                None | Some(')') => return Ok(characters),
                Some(mark @ ('|' | '^' | '$')) => {
                    self.at += 1;
                    self.translated.push(mark);
                    characters += 1;
                    repeatable = 0;
                }
                Some(mark @ ('*' | '+' | '?' | '{')) => {
                    let times = self.repetition(mark, repeatable > 0)?;
                    characters += repeatable * (times - 1);
                    repeatable = 0;
                }
                Some(letter) => {
                    repeatable = self.value(letter, depth)?;
                    characters += repeatable;
                }
            }
            if characters > MOST_CHARACTERS {
                return Err(too_long(start));
            }
        }
    }

    fn repetition(&mut self, mark: char, has_value: bool) -> Result<usize, Refused> {
        if mark != '{' {
            if !has_value {
                let reason = format!("{mark} has nothing to repeat");
                return Err(refused(self.at, reason));
            }
            self.at += 1;
            self.translated.push(mark);
            return Ok(1);
        }
        let rest = self.rest();
        let Some(found) = REPETITION.captures(&rest).filter(|_| has_value) else {
            return Err(refused(
                self.at,
                r"escape { as \{, or write a repetition such as a{2}, a{2,} or a{2,5}",
            ));
        };
        let least = &found[1];
        let most = found.get(3).map_or(least, |most| most.as_str());
        if least.len() > DIGITS_OF_A_REPETITION || most.len() > DIGITS_OF_A_REPETITION {
            return Err(too_long(self.at));
        }
        let from: usize = least.parse().unwrap_or_default();
        let to: usize = most.parse().unwrap_or_default();
        if to < from {
            let reason = format!("the maximum in {} is below the minimum", &found[0]);
            return Err(refused(self.at, reason));
        }
        self.at += found[0].len();
        self.translated.push_str(&found[0]);
        Ok(to.max(1))
    }

    fn value(&mut self, letter: char, depth: usize) -> Result<usize, Refused> {
        match letter {
            '(' => return self.group(depth),
            '[' => self.class()?,
            ']' | '}' => return Err(self.escape_of(self.at)),
            '.' => {
                self.at += 1;
                self.translated.push('.');
            }
            _ => match self.class_letter() {
                Some(class) => self.translated.push_str(class),
                None => {
                    let character = self.character()?;
                    self.push(character);
                }
            },
        }
        Ok(1)
    }

    fn group(&mut self, depth: usize) -> Result<usize, Refused> {
        let start = self.at;
        let rest = self.rest();
        let found = START_OF_A_GROUP.captures(&rest);
        let written = found.as_ref().map_or("(", |found| {
            found.get(0).map_or("(", |written| written.as_str())
        });
        if written == "(" && self.next(1) == Some('?') {
            return Err(refused(
                start,
                "a group must start with (, (?: or (?P<name>",
            ));
        }
        if depth == DEEPEST_GROUP {
            let reason =
                format!("groups are nested too deeply, the maximum is {DEEPEST_GROUP} levels");
            return Err(refused(start, reason));
        }
        if let Some(name) = found.as_ref().and_then(|found| found.get(1)) {
            let name = name.as_str().to_string();
            if self.names.contains(&name) {
                let reason = format!("duplicate group name \"{name}\"");
                return Err(refused(start, reason));
            }
            self.names.push(name);
        }
        self.at += written.len();
        self.translated.push_str("(?:");
        let characters = self.branches(depth + 1)?;
        if self.next(0) != Some(')') {
            return Err(refused(start, "missing ) at the end of the group"));
        }
        self.at += 1;
        self.translated.push(')');
        Ok(characters.max(1))
    }

    fn class(&mut self) -> Result<(), Refused> {
        let start = self.at;
        self.at += 1;
        self.translated.push('[');
        if self.next(0) == Some('^') {
            self.at += 1;
            self.translated.push('^');
        }
        let mut entries = 0;
        loop {
            let is_last = self.next(1) == Some(']');
            match self.next(0) {
                None => return Err(refused(start, "missing ] at the end of the brackets")),
                Some(']') if entries > 0 => {
                    self.at += 1;
                    self.translated.push(']');
                    return Ok(());
                }
                Some(']' | '[') => return Err(self.escape_of(self.at)),
                Some('-') if entries > 0 && !is_last => return Err(self.escape_of(self.at)),
                Some(_) if entries == MOST_ENTRIES_OF_A_CLASS => {
                    return Err(refused(
                        self.at,
                        format!("the brackets contain more than {MOST_ENTRIES_OF_A_CLASS} entries"),
                    ));
                }
                Some('-') => {
                    self.at += 1;
                    self.push('-');
                }
                Some(_) => self.entry_of_class()?,
            }
            entries += 1;
        }
    }

    fn entry_of_class(&mut self) -> Result<(), Refused> {
        const NO_CHARACTER: &str = "a range must start and end with a single character";
        let start = self.at;
        let first = match self.class_letter() {
            Some(class) => {
                self.translated.push_str(class);
                None
            }
            None => {
                let first = self.character()?;
                self.push(first);
                Some(first)
            }
        };
        if self.next(0) != Some('-') || matches!(self.next(1), None | Some(']')) {
            return Ok(());
        }
        self.at += 1;
        if matches!(self.next(0), Some('[' | '-')) {
            return Err(self.escape_of(self.at));
        }
        let Some(first) = first.filter(|_| self.class_letter().is_none()) else {
            return Err(refused(start, NO_CHARACTER));
        };
        let last = self.character()?;
        if last < first {
            let range: String = self.letters[start..self.at].iter().collect();
            let reason = format!("the end of the range {range} is before its start");
            return Err(refused(start, reason));
        }
        self.translated.push('-');
        self.push(last);
        Ok(())
    }

    fn class_letter(&mut self) -> Option<&'static str> {
        let class = match (self.next(0)?, self.next(1)?) {
            ('\\', 'd') => "[0-9]",
            ('\\', 'D') => "[^0-9]",
            ('\\', 'w') => "[0-9A-Za-z_]",
            ('\\', 'W') => "[^0-9A-Za-z_]",
            ('\\', 's') => r"[\t\n\f\r ]",
            ('\\', 'S') => r"[^\t\n\f\r ]",
            _ => return None,
        };
        self.at += 2;
        Some(class)
    }

    fn character(&mut self) -> Result<char, Refused> {
        let start = self.at;
        let letter = self.letters[start];
        self.at += 1;
        if letter != '\\' {
            return Ok(letter);
        }
        let escaped = self.next(0);
        self.at += 1;
        match escaped {
            None => Err(self.escape_of(start)),
            Some('t') => Ok('\t'),
            Some('n') => Ok('\n'),
            Some('r') => Ok('\r'),
            Some(mark) if ESCAPED_MARKS.contains(mark) => Ok(mark),
            Some(other) => {
                let reason = format!("unsupported escape \\{other}");
                Err(refused(start, reason))
            }
        }
    }

    fn push(&mut self, character: char) {
        self.translated
            .push_str(&escape(character.encode_utf8(&mut [0; 4])));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fits(pattern: &str, text: &str) -> bool {
        read(pattern)
            .expect("the pattern is right")
            .regex
            .is_match(text)
    }

    #[test]
    fn a_class_of_letters_means_the_same_as_in_go() {
        assert!(fits(r"^[\d-]+$", "1-2"));
        assert!(!fits(r"^\w+$", "é"));
        assert!(fits(r"^[^\s]+$", "é"));
        assert!(fits(r"^[\[a]+$", "[a"));
        assert!(fits("^[a&&b]+$", "&"));
        assert!(!fits("^[a&&b]+$", "c"));
        assert!(fits("^.$", "é"));
    }

    #[test]
    fn a_form_outside_of_the_grammar_is_refused_with_its_place() {
        for (pattern, character, reason) in [
            ("(?=a)", 1, "a group must start with (, (?: or (?P<name>"),
            (r"(a)\1", 4, r"unsupported escape \1"),
            ("b[a", 2, "missing ] at the end of the brackets"),
            ("é+*", 3, "* has nothing to repeat"),
        ] {
            let expected = refused(character - 1, reason);
            assert_eq!(read(pattern).err(), Some(expected), "{pattern}");
        }
    }

    #[test]
    fn the_largest_allowed_pattern_can_be_read() {
        let class: String = (0..100)
            .map(|entry| char::from_u32(0x3400 + entry * 7).expect("a character"))
            .collect();
        for pattern in [format!("[{class}]{{1000}}"), r"[^a]{1000}".to_string()] {
            assert!(read(&pattern).is_ok());
        }
        assert!(read(&format!("{}a{}", "(".repeat(100), ")*".repeat(100))).is_ok());
    }
}
