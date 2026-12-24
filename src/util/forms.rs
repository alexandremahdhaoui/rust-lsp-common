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

use crate::types::node::{plain_kind, PlainKind};
use crate::types::number::Number;

pub fn meaning_in_yaml_1_1(text: &str) -> Option<String> {
    let old = old_boolean(text).or_else(|| old_number(text))?;
    let now = match (plain_kind(text), Number::read(text)) {
        (PlainKind::Integer, Some(number)) => number.shown(),
        _ => "a text".to_string(),
    };
    Some(format!(
        "the value {text} is {old} in YAML 1.1 and {now} in YAML 1.2, write {old} to keep the old meaning or \"{text}\" for a text"
    ))
}

fn old_boolean(text: &str) -> Option<String> {
    let word = match text {
        "y" | "Y" | "yes" | "Yes" | "YES" | "on" | "On" | "ON" => "true",
        "n" | "N" | "no" | "No" | "NO" | "off" | "Off" | "OFF" => "false",
        _ => return None,
    };
    Some(word.to_string())
}

fn old_number(text: &str) -> Option<String> {
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    if !unsigned.starts_with(|first: char| first == '.' || first.is_ascii_digit()) {
        return None;
    }
    let digits = text.replace('_', "");
    if let Some(whole) = old_whole_number(&digits) {
        let old = whole.to_string();
        let is_same = plain_kind(text) == PlainKind::Integer
            && Number::read(text).is_some_and(|number| number.shown() == old);
        return (!is_same).then_some(old);
    }
    (digits != text && plain_kind(&digits) == PlainKind::Number).then_some(digits)
}

fn old_whole_number(digits: &str) -> Option<i64> {
    let (sign, unsigned) = match digits.strip_prefix('-') {
        Some(unsigned) => ("-", unsigned),
        None => ("", digits.strip_prefix('+').unwrap_or(digits)),
    };
    let start = unsigned.get(..2).map(str::to_ascii_lowercase);
    let (rest, radix) = match start.as_deref() {
        Some("0x") => (&unsigned[2..], 16),
        Some("0b") => (&unsigned[2..], 2),
        Some("0o") => (&unsigned[2..], 8),
        Some(start) if start.starts_with('0') => (unsigned, 8),
        _ => (unsigned, 10),
    };
    let is_number = rest.chars().all(|digit| digit.is_digit(radix));
    is_number
        .then(|| i64::from_str_radix(&format!("{sign}{rest}"), radix).ok())
        .flatten()
}
