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

use regex::Regex;

use crate::types::schema::Pattern;

const MOST_REPETITIONS: u64 = 1000;

static PART: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"(?s)\\[pPx]\{[^}]*\}|\\.|\[\^?\]?(?:\\.|\[:\^?[0-9A-Za-z_]+:\]|[^\]\\])*\]|\(\?P?<[^>]*>|\(\?[a-zA-Z-]*[:)]|\{[^}]*\}|.",
    )
});
static ESCAPE: LazyLock<Regex> = LazyLock::new(|| fixed(r"(?s)\\(?:[pP]\{[^}]*\}|.)"));
static NAMED_CLASS: LazyLock<Regex> = LazyLock::new(|| fixed(r"\[:\^?([0-9A-Za-z_]+):\]"));
static KNOWN_CLASS: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        "^(?:alnum|alpha|ascii|blank|cntrl|digit|graph|lower|print|punct|space|upper|word|xdigit)$",
    )
});
static ESCAPE_OF_ONE_LANGUAGE: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^\\(?:[0-9BQEuU<>]|[pP]\{(?:\^|[^}]*[=:]))"));
static REPETITION: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^\{(0|[1-9][0-9]*)(?:(,)(0|[1-9][0-9]*)?)?\}$"));
static CHANGE_OF_FLAGS: LazyLock<Regex> = LazyLock::new(|| fixed(r"^\(\?([a-zA-Z-]+)[:)]$"));
static NAME_OF_A_GROUP: LazyLock<Regex> = LazyLock::new(|| fixed("^[A-Za-z_][0-9A-Za-z_]*$"));

fn fixed(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a fixed pattern is right")
}

pub fn read(written: &str) -> Option<Pattern> {
    let regex = Regex::new(&with_ascii_classes(written)).ok()?;
    let has_known_names = regex
        .capture_names()
        .flatten()
        .all(|name| NAME_OF_A_GROUP.is_match(name));
    (has_known_names && go_reads(written)).then(|| Pattern {
        written: written.to_string(),
        regex,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Before {
    Value,
    Repetition,
    ShortestRepetition,
    Flags,
}

fn go_reads(written: &str) -> bool {
    let mut before = Before::Value;
    let mut repeated = 1;
    let mut most_in_open_groups = vec![1];
    for part in PART.find_iter(written).map(|part| part.as_str()) {
        let times = match part.chars().next() {
            Some('*' | '+' | '?') => Some(1),
            Some('{') => match times_of(part) {
                Some(times) => Some(times),
                None => return false,
            },
            _ => None,
        };
        if let Some(times) = times {
            before = match before {
                Before::Value => Before::Repetition,
                Before::Repetition if part == "?" => Before::ShortestRepetition,
                _ => return false,
            };
            repeated *= times.max(1);
        } else {
            if !part_means_the_same(part) {
                return false;
            }
            let changes_flags = part.starts_with("(?") && part.ends_with(')');
            before = if changes_flags {
                Before::Flags
            } else {
                Before::Value
            };
            repeated = 1;
            if part == ")" {
                repeated = most_in_open_groups.pop().unwrap_or(1);
            } else if part.starts_with('(') && !changes_flags {
                most_in_open_groups.push(1);
            }
        }
        if repeated > MOST_REPETITIONS {
            return false;
        }
        if let Some(most) = most_in_open_groups.last_mut() {
            *most = repeated.max(*most);
        }
    }
    true
}

fn times_of(repetition: &str) -> Option<u64> {
    let numbers = REPETITION.captures(repetition)?;
    let most = numbers.get(3).or_else(|| numbers.get(1))?;
    most.as_str().parse().ok()
}

fn part_means_the_same(part: &str) -> bool {
    let has_one_meaning = ESCAPE
        .find_iter(part)
        .all(|escape| !ESCAPE_OF_ONE_LANGUAGE.is_match(escape.as_str()));
    let class_is_known = !part.starts_with('[')
        || !ESCAPE.replace_all(part, "a").contains("--")
            && NAMED_CLASS
                .captures_iter(&part[1..])
                .all(|name| KNOWN_CLASS.is_match(&name[1]));
    let flags_are_known = CHANGE_OF_FLAGS
        .captures(part)
        .is_none_or(|flags| flags[1].chars().all(|flag| "imsU-".contains(flag)));
    has_one_meaning && class_is_known && flags_are_known
}

fn with_ascii_classes(written: &str) -> String {
    let mut result = String::new();
    let mut in_class = false;
    let mut in_named_class = false;
    let mut letters = written.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => match letters.next() {
                Some('d') => result.push_str("[0-9]"),
                Some('D') => result.push_str("[^0-9]"),
                Some('w') => result.push_str("[0-9A-Za-z_]"),
                Some('W') => result.push_str("[^0-9A-Za-z_]"),
                Some('s') => result.push_str("[\\t\\n\\f\\r ]"),
                Some('S') => result.push_str("[^\\t\\n\\f\\r ]"),
                Some('b') if !in_class => result.push_str("(?-u:\\b)"),
                Some(other) => result.extend(['\\', other]),
                None => result.push('\\'),
            },
            '[' if in_class && letters.peek() == Some(&':') => {
                in_named_class = true;
                result.push('[');
            }
            '[' | '&' | '~' if in_class => result.extend(['\\', letter]),
            '[' => {
                in_class = true;
                result.push('[');
                result.extend(letters.next_if_eq(&'^'));
                if letters.next_if_eq(&']').is_some() {
                    result.push_str("\\]");
                }
            }
            ']' => {
                in_class = in_named_class;
                in_named_class = false;
                result.push(']');
            }
            _ => result.push(letter),
        }
    }
    result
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
        assert!(fits("^[\\d-]+$", "1-2"));
        assert!(!fits("^\\w+$", "é"));
        assert!(fits("^[^\\s]+$", "é"));
        assert!(fits("^[[a]+$", "[a"));
        assert!(fits("^[a&&b]+$", "&"));
        assert!(fits("^[[:alpha:]_]+$", "a_"));
        assert!(fits("^[]a]+$", "]"));
        assert!(fits("^.$", "é"));
    }

    #[test]
    fn a_pattern_that_go_cannot_read_is_refused() {
        for pattern in ["(?=a)", "(?<!a)b", "(a)\\1", "[a"] {
            assert!(read(pattern).is_none(), "{pattern}");
        }
    }
}
