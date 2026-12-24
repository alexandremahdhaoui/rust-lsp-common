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

use regex::Regex;

use crate::types::schema::Pattern;

pub fn read(written: &str) -> Option<Pattern> {
    let regex = Regex::new(&with_ascii_classes(written)).ok()?;
    Some(Pattern {
        written: written.to_string(),
        regex,
    })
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
