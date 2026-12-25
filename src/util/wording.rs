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

use crate::types::node::{Body, Node};
use crate::types::schema::Kind;
use crate::util::login::without_logins;

pub const MERGE_KEY: &str =
    r#"the merge key "<<" is not supported, copy the keys of the other object here"#;

pub fn unknown<'a>(what: &str, word: &str, allowed: impl IntoIterator<Item = &'a str>) -> String {
    let allowed: Vec<&str> = allowed.into_iter().collect();
    let length = word.chars().count();
    let nearest = allowed
        .iter()
        .map(|name| (distance(word, name), name))
        .min_by_key(|(distance, _)| *distance);
    let repair = match nearest {
        Some((distance @ 1..=2, name)) if distance < length => {
            format!("did you mean {}?", quoted(name))
        }
        _ => format!("expected {}", alternatives(&allowed)),
    };
    format!("unknown {what} {}, {repair}", quoted(word))
}

pub fn no_key_allowed(word: &str) -> String {
    format!("unknown key {}, no keys are allowed here", quoted(word))
}

pub fn nothing_defined(what: &str, word: &str) -> String {
    format!("unknown {what} {}, no {what} is defined", quoted(word))
}

pub fn or_defined_in(message: &str, unread: &str, path: &str) -> String {
    let or = if message.ends_with('?') {
        " Or"
    } else {
        ", or"
    };
    format!("{message}{or} it may be defined in a {unread} that cannot be read: {path}")
}

pub fn no_file<'a>(patterns: impl Iterator<Item = &'a str>) -> String {
    let patterns: Vec<&str> = patterns.collect();
    if patterns.is_empty() {
        return "no file to lint, this tool has no file patterns".to_string();
    }
    format!(
        "no file to lint, no file matches {}",
        alternatives(&patterns)
    )
}

pub fn duplicate_key(name: &str) -> String {
    format!("duplicate key {}", quoted(name))
}

pub fn missing_key(name: &str) -> String {
    format!("missing required key {}", quoted(name))
}

pub fn wrong_type(node: &Node, kind: Kind) -> String {
    let expected = match kind {
        Kind::Array => "a list",
        Kind::Boolean => "true or false",
        Kind::Integer => "an integer",
        Kind::Number => "a number",
        Kind::Object => "an object",
        Kind::String => "a string",
    };
    let repair = match (kind, &node.body, node.text_in_one_line()) {
        (Kind::String, Body::Plain(..), Some(text)) if !node.has_tag => {
            format!(", add quotes: {}", quoted(text))
        }
        _ => String::new(),
    };
    format!("expected {expected} but found {}{repair}", found(node))
}

pub fn found(node: &Node) -> String {
    match (&node.body, node.text_in_one_line()) {
        (Body::Map(_), _) => "an object".to_string(),
        (Body::List(_), _) => "a list".to_string(),
        (Body::Plain(..), Some(text)) => without_logins(text),
        (Body::Quoted(_), Some(text)) => quoted(text),
        (Body::Plain(text, _), None) if text.is_empty() => "no value".to_string(),
        _ => "a string".to_string(),
    }
}

pub fn wrong_count(side: &str, bound: usize, one: &str, many: &str, count: usize) -> String {
    let unit = if bound == 1 { one } else { many };
    format!("expected at {side} {bound} {unit} but found {count}")
}

pub fn quoted(word: &str) -> String {
    format!("\"{}\"", without_logins(word).replace('\n', "\\n"))
}

fn alternatives(allowed: &[&str]) -> String {
    let shown: Vec<String> = allowed.iter().map(|word| without_logins(word)).collect();
    match shown.as_slice() {
        [first @ .., last] if !first.is_empty() => format!("{} or {last}", first.join(", ")),
        _ => shown.concat(),
    }
}

fn distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut row: Vec<usize> = (0..=right.len()).collect();
    for (index, letter) in left.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = index + 1;
        for (at, other) in right.iter().enumerate() {
            let next = (diagonal + usize::from(letter != *other))
                .min(row[at] + 1)
                .min(row[at + 1] + 1);
            diagonal = std::mem::replace(&mut row[at + 1], next);
        }
    }
    row[right.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_near_word_is_suggested_and_every_other_word_gets_the_list() {
        for (word, allowed, expected) in [
            ("nmae", vec!["name"], "did you mean \"name\"?"),
            ("ab", vec!["cd"], "expected cd"),
            ("color", vec!["name", "size"], "expected name or size"),
            ("1", vec!["1", "2", "3"], "expected 1, 2 or 3"),
        ] {
            let message = unknown("key", word, allowed);
            assert_eq!(message, format!("unknown key \"{word}\", {expected}"));
        }
    }

    #[test]
    fn the_warning_about_no_file_shows_the_patterns_of_the_tool() {
        assert_eq!(
            no_file(["a.yaml", "**/b.yaml"].into_iter()),
            "no file to lint, no file matches a.yaml or **/b.yaml"
        );
        assert_eq!(
            no_file(std::iter::empty()),
            "no file to lint, this tool has no file patterns"
        );
    }

    #[test]
    fn the_hint_about_an_unread_file_follows_a_question_as_an_own_sentence() {
        let hint = "it may be defined in a file that cannot be read: a.yaml";
        for (message, joined) in [("expected tea", ", or "), ("did you mean \"tea\"?", " Or ")] {
            assert_eq!(
                or_defined_in(message, "file", "a.yaml"),
                format!("{message}{joined}{hint}")
            );
        }
    }
}
