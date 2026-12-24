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

use crate::types::document::{Finding, Name};
use crate::util::wording;

pub fn unknown_names(referred: &[Name], defined: &[&Name]) -> Vec<Finding> {
    let mut sets: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    referred
        .iter()
        .filter_map(|place| {
            let known = sets
                .entry(&place.set)
                .or_insert_with(|| names_of(&place.set, defined));
            if known.contains(place.name.as_str()) {
                return None;
            }
            let message = if known.is_empty() {
                wording::nothing_defined(&place.set, &place.name)
            } else {
                wording::unknown(&place.set, &place.name, known.iter().copied())
            };
            Some(Finding::error(
                &place.target.path,
                place.target.place,
                "unknown-name",
                message,
            ))
        })
        .collect()
}

pub fn names_of<'a>(set: &str, defined: &[&'a Name]) -> BTreeSet<&'a str> {
    defined
        .iter()
        .filter(|name| name.set == set)
        .map(|name| name.name.as_str())
        .collect()
}
