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

use crate::types::schema::Kind;

pub const MERGE_KEY: &str =
    r#"the key "<<" is unknown, no reader merges keys, write the keys of the other object here"#;

pub fn unknown<'a>(what: &str, word: &str, allowed: impl IntoIterator<Item = &'a str>) -> String {
    let allowed: Vec<&str> = allowed.into_iter().collect();
    let length = word.chars().count();
    let nearest = allowed
        .iter()
        .map(|name| (distance(word, name), name))
        .min_by_key(|(distance, _)| *distance);
    let repair = match nearest {
        Some((distance, name)) if distance <= 2 && distance < length => format!(", write {name}"),
        _ => String::new(),
    };
    format!(
        "the {what} {} is unknown, the {} are {}{repair}",
        quoted(word),
        plural(what),
        allowed.join(", ")
    )
}

pub fn no_key_allowed(word: &str) -> String {
    format!(
        "the key {} is unknown, no key is allowed here, remove {word}",
        quoted(word)
    )
}

pub fn nothing_defined(what: &str, word: &str) -> String {
    format!(
        "the {what} {} is unknown, no {what} is defined",
        quoted(word)
    )
}

pub fn or_defined_in(message: &str, unread: &str, path: &str) -> String {
    format!("{message}, or it may be defined in a {unread} that cannot be read: {path}")
}

pub fn duplicate_key(name: &str) -> String {
    format!("the key {} stands twice, remove one of them", quoted(name))
}

pub fn missing_key(name: &str) -> String {
    format!("the key {} is missing, add {name}", quoted(name))
}

pub fn value(written: Option<&str>) -> String {
    written.map_or("the value".to_string(), |text| format!("the value {text}"))
}

pub fn wrong_type(written: Option<&str>, kind: Kind) -> String {
    let value = value(written);
    let form = match kind {
        Kind::Array => "a list, each entry starts with a dash",
        Kind::Boolean => "true or false without quotes",
        Kind::Integer => "a number without quotes, such as 1",
        Kind::Number => "a number without quotes, such as 1.5",
        Kind::Object => "keys with values",
        Kind::String => "a text, in quotes when it looks like a number",
    };
    format!("{value} is no {}, write {form}", kind.word())
}

pub fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

pub fn quoted(word: &str) -> String {
    format!("\"{}\"", word.replace('\n', "\\n"))
}

fn plural(what: &str) -> String {
    let ends = |ending: &str| what.ends_with(ending);
    if ends("s") || ends("x") || ends("ch") || ends("sh") {
        return format!("{what}es");
    }
    match what.strip_suffix('y') {
        Some(stem) if !stem.is_empty() && !stem.ends_with(['a', 'e', 'i', 'o', 'u']) => {
            format!("{stem}ies")
        }
        _ => format!("{what}s"),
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
    fn a_plural_follows_the_ending_of_the_word() {
        for (word, expected) in [
            ("dish", "dishes"),
            ("box", "boxes"),
            ("alias", "aliases"),
            ("city", "cities"),
            ("key", "keys"),
            ("y", "ys"),
        ] {
            assert_eq!(plural(word), expected);
        }
    }

    #[test]
    fn a_repair_needs_a_near_word() {
        assert!(unknown("key", "nmae", ["name"]).ends_with(", write name"));
        assert!(!unknown("key", "ab", ["cd"]).contains("write"));
        assert!(!unknown("key", "color", ["name"]).contains("write"));
    }
}
