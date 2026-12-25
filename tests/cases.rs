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

mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use rust_lsp_common::controller::{LanguageController, LanguageControllerImpl};
use rust_lsp_common::types::document::{DescribedBy, Document, FileKind, Position};
use rust_lsp_common::types::node::Node;
use support::{answers, case_files, CaseFiles, EmbeddedDocuments};

fn lines(name: &str) -> Vec<String> {
    let all = answers(&case_files());
    let findings = all
        .get(name)
        .unwrap_or_else(|| panic!("no case has the name {name}"));
    findings
        .iter()
        .map(|finding| {
            let place = finding.place;
            format!(
                "{}:{}:{}-{} {}: {}",
                finding.path,
                place.line,
                place.column,
                place.end_column,
                finding.rule,
                finding.message
            )
        })
        .collect()
}

#[track_caller]
fn expect(name: &str, expected: &[&str]) {
    assert_eq!(lines(name), expected, "case {name}");
}

#[test]
fn a_file_in_the_style_of_json_has_the_same_findings() {
    expect(
        "a_file_in_the_style_of_json_is_read_too",
        &[
            r#"menu.yaml:1:11-15 missing-key: the key "minutes" is missing, add minutes"#,
            r#"menu.yaml:1:19-25 unknown-key: the key "minuts" is unknown, the keys are cook, minutes, write minutes"#,
            "menu.yaml:1:60-63 wrong-type: the value 1 is no integer, write a number without quotes, such as 1",
            "menu.yaml:2:1-5 wrong-type: the value is no object, write keys with values",
            r#"menu.yaml:2:36-42 missing-key: the key "dish" is missing, add dish"#,
        ],
    );
}

#[test]
fn keys_are_refused_by_name() {
    expect("a_correct_file_has_no_finding", &[]);
    expect(
        "a_wrong_key_names_the_nearest_key",
        &[
            r#"menu.yaml:3:5-11 unknown-key: the key "minuts" is unknown, the keys are cook, minutes, write minutes"#,
        ],
    );
    expect(
        "a_wrong_key_without_a_near_key_gets_no_repair",
        &[
            r#"menu.yaml:2:1-6 unknown-key: the key "color" is unknown, the keys are bare, closed, dishes, notes, title, week"#,
        ],
    );
    expect(
        "a_short_wrong_key_gets_no_far_repair",
        &[
            r#"menu.yaml:4:5-7 unknown-key: the key "co" is unknown, the keys are cook, minutes"#,
            r#"menu.yaml:5:5-7 unknown-key: the key "ck" is unknown, the keys are cook, minutes"#,
        ],
    );
    expect(
        "a_wrong_key_in_quotes_is_marked_with_its_quotes",
        &[
            r#"menu.yaml:2:1-8 unknown-key: the key "titel" is unknown, the keys are bare, closed, dishes, notes, title, week, write title"#,
        ],
    );
    expect(
        "a_wrong_key_after_a_wide_character_counts_characters",
        &[
            r#"menu.yaml:1:33-38 unknown-key: the key "coock" is unknown, the keys are cook, minutes, write cook"#,
        ],
    );
    expect(
        "a_key_in_a_closed_object_is_refused",
        &[
            r#"menu.yaml:3:3-4 unknown-key: the key "a" is unknown, no key is allowed here, remove a"#,
            r#"menu.yaml:5:3-4 unknown-key: the key "b" is unknown, no key is allowed here, remove b"#,
        ],
    );
}

#[test]
fn a_key_twice_is_refused() {
    expect(
        "a_key_twice_marks_the_second_key",
        &[r#"menu.yaml:3:1-6 duplicate-key: the key "title" stands twice, remove one of them"#],
    );
    expect(
        "a_key_that_is_no_text",
        &[
            "menu.yaml:2:5-6 wrong-type: the value is no string, write a text, in quotes when it looks like a number",
        ],
    );
    expect(
        "a_free_key_twice_marks_the_second_key",
        &[
            r#"menu.yaml:4:3-7 duplicate-key: the key "soup" stands twice, remove one of them"#,
            r#"menu.yaml:4:3-7 missing-key: the key "minutes" is missing, add minutes"#,
            r#"menu.yaml:5:5-11 unknown-key: the key "minuts" is unknown, the keys are cook, minutes, write minutes"#,
        ],
    );
}

#[test]
fn a_missing_key_marks_the_nearest_word() {
    expect(
        "a_missing_key_marks_the_key_above",
        &[
            r#"menu.yaml:2:3-7 missing-key: the key "minutes" is missing, add minutes"#,
            r#"menu.yaml:4:3-7 missing-key: the key "minutes" is missing, add minutes"#,
            r#"menu.yaml:6:3-6 missing-key: the key "minutes" is missing, add minutes"#,
        ],
    );
    expect(
        "a_missing_key_in_a_list_marks_the_first_word_of_the_entry",
        &[
            r#"menu.yaml:2:1-5 missing-key: the key "dish" is missing, add dish"#,
            r#"menu.yaml:4:5-11 missing-key: the key "dish" is missing, add dish"#,
        ],
    );
    expect(
        "a_missing_key_of_the_file_marks_its_first_key",
        &[r#"menu.yaml:2:1-6 missing-key: the key "dishes" is missing, add dishes"#],
    );
    expect(
        "an_empty_file_misses_its_keys",
        &[r#"menu.yaml:1:1-1 missing-key: the key "dishes" is missing, add dishes"#],
    );
}

#[test]
fn the_form_of_the_file_decides_what_is_checked() {
    expect(
        "every_document_of_a_file_is_checked",
        &[
            r#"menu.yaml:3:1-6 missing-key: the key "dishes" is missing, add dishes"#,
            r#"menu.yaml:6:1-6 unknown-key: the key "titel" is unknown, the keys are bare, closed, dishes, notes, title, week, write title"#,
        ],
    );
    let broken = lines("a_broken_file_reports_only_the_broken_place");
    assert_eq!(broken.len(), 1, "{broken:?}");
    assert!(
        broken[0].starts_with("menu.yaml:2:") && broken[0].contains(" syntax: "),
        "{broken:?}"
    );
    expect("an_anchor_is_checked_at_the_place_of_its_text", &[]);
    expect(
        "an_anchor_and_its_aliases_give_one_finding",
        &[
            r#"menu.yaml:4:5-10 unknown-key: the key "coook" is unknown, the keys are cook, minutes, write cook"#,
        ],
    );
    expect(
        "a_merge_key_is_unknown",
        &[r#"menu.yaml:5:5-7 unknown-key: the key "<<" is unknown, the keys are cook, minutes"#],
    );
    let itself = lines("an_anchor_that_contains_itself");
    assert!(
        itself.len() == 1 && itself[0].contains(" syntax: "),
        "{itself:?}"
    );
}

#[test]
fn a_plain_value_follows_the_core_schema_of_yaml() {
    expect("every_value_with_the_right_type", &[]);
    expect(
        "a_type_with_null_accepts_an_empty_value",
        &["wrong.yaml:1:8-12 wrong-type: the value many is no integer, write a number without quotes, such as 1"],
    );
    let no_text = |line: usize, columns: &str, word: &str| {
        format!(
            "setup.yaml:{line}:{columns} wrong-type: the value {word} is no string, write a text, in quotes when it looks like a number"
        )
    };
    assert_eq!(
        lines("texts_that_look_like_other_types"),
        [
            r#"setup.yaml:2:5-8 wrong-type: the value yes is true in YAML 1.1 and a text in YAML 1.2, write true to keep the old meaning or "yes" for a text"#
                .to_string(),
            no_text(5, "5-8", "1e3"),
            no_text(6, "5-9", "0x1F"),
            no_text(7, "5-9", ".inf"),
            no_text(8, "5-9", "true"),
            no_text(9, "5-6", "~"),
            no_text(10, "5-9", "null"),
            no_text(11, "5-7", "08"),
        ]
    );
}

#[test]
fn a_wrong_type_names_the_right_form() {
    expect(
        "a_number_in_place_of_a_text",
        &["setup.yaml:1:7-8 wrong-type: the value 5 is no string, write a text, in quotes when it looks like a number"],
    );
    expect(
        "a_text_in_place_of_a_number",
        &[
            "setup.yaml:1:8-11 wrong-type: the value 5 is no integer, write a number without quotes, such as 1",
            "setup.yaml:2:10-14 wrong-type: the value many is no number, write a number without quotes, such as 1.5",
        ],
    );
    expect(
        "a_decimal_number_in_place_of_a_whole_number",
        &["setup.yaml:1:8-11 wrong-type: the value 1.5 is no integer, write a number without quotes, such as 1"],
    );
    expect(
        "a_whole_number_with_a_dot_is_no_integer",
        &["setup.yaml:1:8-11 wrong-type: the value 1.0 is no integer, write a number without quotes, such as 1"],
    );
    expect(
        "a_text_in_place_of_a_switch",
        &["setup.yaml:1:9-12 wrong-type: the value yes is no boolean, write true or false without quotes"],
    );
    expect(
        "a_text_in_place_of_a_list_or_a_map",
        &[
            "setup.yaml:1:7-8 wrong-type: the value a is no array, write a list, each entry starts with a dash",
            "setup.yaml:2:6-7 wrong-type: the value b is no object, write keys with values",
        ],
    );
    expect(
        "a_map_or_a_list_in_place_of_a_text_marks_the_key",
        &[
            "setup.yaml:1:1-5 wrong-type: the value is no string, write a text, in quotes when it looks like a number",
            "setup.yaml:3:1-5 wrong-type: the value is no string, write a text, in quotes when it looks like a number",
            "setup.yaml:5:1-6 wrong-type: the value is no integer, write a number without quotes, such as 1",
        ],
    );
    expect(
        "an_empty_value_marks_the_key",
        &[
            "setup.yaml:1:1-5 wrong-type: the value is no string, write a text, in quotes when it looks like a number",
            "setup.yaml:2:1-5 wrong-type: the value is no array, write a list, each entry starts with a dash",
            "setup.yaml:3:6-7 wrong-type: the value ~ is no object, write keys with values",
        ],
    );
    expect(
        "a_wrong_type_reports_no_second_finding_for_the_same_value",
        &[
            "setup.yaml:1:8-9 wrong-type: the value 5 is no string, write a text, in quotes when it looks like a number",
            "setup.yaml:2:7-11 wrong-type: the value high is no integer, write a number without quotes, such as 1",
            "setup.yaml:3:7-8 wrong-type: the value 1 is no string, write a text, in quotes when it looks like a number",
            "setup.yaml:4:7-8 wrong-type: the value 1 is no string, write a text, in quotes when it looks like a number",
        ],
    );
}

#[test]
fn a_text_over_several_lines_marks_its_key() {
    expect(
        "a_text_over_several_lines_marks_the_key",
        &[
            "setup.yaml:1:1-6 wrong-type: the value is no integer, write a number without quotes, such as 1",
            "setup.yaml:4:1-5 pattern: the value does not match the pattern ^[a-z]+$, write a text that matches the pattern",
        ],
    );
}

#[test]
fn a_value_outside_of_its_bounds_names_the_bound() {
    expect(
        "an_unknown_value_names_the_allowed_values_in_their_order",
        &[
            r#"setup.yaml:1:8-11 unknown-value: the value "rad" is unknown, the values are red, blue, 1, write red"#,
            r#"setup.yaml:2:7-8 unknown-value: the value "3" is unknown, the values are 1, 2, 4"#,
        ],
    );
    expect(
        "numbers_outside_of_their_bounds",
        &[
            "more.yaml:1:7-12 bounds: the value 70000 is too large, the largest value is 65535, write 65535 or less",
            "more.yaml:2:8-11 bounds: the value 1.0 is too large, write less than 1",
            "setup.yaml:1:7-8 bounds: the value 0 is too small, the smallest value is 1, write 1 or more",
            "setup.yaml:2:8-9 bounds: the value 0 is too small, write more than 0",
        ],
    );
    expect(
        "texts_outside_of_their_bounds_count_characters",
        &[
            "more.yaml:1:7-12 bounds: the text has 5 characters, write at most 4 characters",
            "setup.yaml:1:7-8 bounds: the text has 1 character, write at least 2 characters",
        ],
    );
    expect(
        "lists_outside_of_their_bounds",
        &[
            "more.yaml:1:1-5 bounds: the list has 3 entries, write at most 2 entries",
            "setup.yaml:1:1-5 bounds: the list has 0 entries, write at least 1 entry",
        ],
    );
}

#[test]
fn a_pattern_means_the_same_as_in_go() {
    expect(
        "a_pattern_searches_inside_the_text",
        &[
            r#"setup.yaml:1:7-9 pattern: the value "Ab" does not match the pattern ^[a-z]+$, write a text that matches the pattern"#,
            r#"setup.yaml:2:7-11 pattern: the value "a1b2" does not match the pattern [0-9]{2}, write a text that matches the pattern"#,
            r#"setup.yaml:4:6-8 pattern: the value "A1" does not match the pattern ^[a-z]+$, write a text that matches the pattern"#,
        ],
    );
    expect(
        "a_digit_in_a_pattern_is_an_ascii_digit",
        &[
            r#"setup.yaml:1:9-13 pattern: the value "٤٢" does not match the pattern ^\d+$, write a text that matches the pattern"#,
        ],
    );
}

#[test]
fn a_kind_chooses_the_schema() {
    expect(
        "the_kind_chooses_the_allowed_keys",
        &[
            r#"scripts.yaml:1:1-9 missing-key: the key "scripts" is missing, add scripts"#,
            r#"scripts.yaml:3:1-5 unknown-key: the key "refs" is unknown, the keys are kind, metadata, scripts"#,
        ],
    );
    expect(
        "a_wrong_kind_names_the_kinds_and_stops",
        &[
            r#"profile.yaml:1:7-13 unknown-value: the kind "Profil" is unknown, the kinds are Profile, ScriptSet, write Profile"#,
        ],
    );
    expect(
        "a_missing_kind_is_a_missing_key",
        &[r#"profile.yaml:1:1-9 missing-key: the key "kind" is missing, add kind"#],
    );
    expect(
        "a_kind_that_is_no_text",
        &[
            "list.yaml:1:3-7 wrong-type: the value is no object, write keys with values",
            "profile.yaml:1:1-5 wrong-type: the value is no string, write a text, in quotes when it looks like a number",
        ],
    );
    expect(
        "a_mapping_replaces_the_names_of_the_schemas",
        &[
            r#"save.yaml:2:1-5 unknown-key: the key "path" is unknown, the keys are do"#,
            r#"wrong.yaml:1:5-9 unknown-value: the do "Open" is unknown, the dos are open, save, write open"#,
        ],
    );
    expect(
        "a_choice_without_a_kind_takes_the_schema_with_the_fewest_findings",
        &[
            "c.yaml:3:8-12 wrong-type: the value many is no integer, write a number without quotes, such as 1",
            "d.yaml:1:8-12 wrong-type: the value wide is no integer, write a number without quotes, such as 1",
        ],
    );
}

#[test]
fn all_parts_of_a_schema_count() {
    expect(
        "a_key_in_two_parts_must_fit_both_parts",
        &[
            "large.yaml:1:7-8 bounds: the value 9 is too large, the largest value is 5, write 5 or less",
            r#"large.yaml:2:7-8 unknown-value: the value "c" is unknown, the values are a, b"#,
            r#"missing.yaml:1:1-5 missing-key: the key "size" is missing, add size"#,
            "small.yaml:1:7-8 bounds: the value 0 is too small, the smallest value is 1, write 1 or more",
            r#"small.yaml:3:1-7 unknown-key: the key "colour" is unknown, the keys are color, name, size, write color"#,
            "type.yaml:1:7-11 wrong-type: the value many is no integer, write a number without quotes, such as 1",
            "type.yaml:2:7-8 wrong-type: the value 1 is no string, write a text, in quotes when it looks like a number",
        ],
    );
    expect(
        "keys_beside_a_choice_join_each_choice",
        &[
            r#"small.yaml:4:1-5 unknown-key: the key "pots" is unknown, the keys are cups, kind, note, write note"#,
        ],
    );
    expect(
        "words_beside_a_reference_count",
        &[
            "a.yaml:1:7-11 bounds: the text has 4 characters, write at most 3 characters",
            r#"b.yaml:1:7-8 pattern: the value "A" does not match the pattern ^[a-z]+$, write a text that matches the pattern"#,
        ],
    );
    expect(
        "a_text_must_fit_one_choice_of_every_part",
        &[
            r#"wrong.yaml:1:8-10 pattern: the value "cc" does not match the pattern ^a, write a text that matches the pattern"#,
            r#"wrong.yaml:1:8-10 pattern: the value "cc" does not match the pattern b$, write a text that matches the pattern"#,
        ],
    );
}

#[test]
fn an_empty_value_needs_the_word_nullable_or_a_schema_without_rules() {
    expect("an_empty_value_passes_where_a_choice_is_nullable", &[]);
    expect(
        "an_empty_value_is_no_allowed_word",
        &[r#"empty.yaml:1:1-5 unknown-value: the value "" is unknown, the values are x"#],
    );
}

#[test]
fn a_name_is_searched_in_every_file_of_the_project() {
    expect("a_name_of_another_file_is_known", &[]);
    expect(
        "a_wrong_name_names_all_names_in_order",
        &[
            r#"week.yaml:1:9-12 unknown-name: the dish "sup" is unknown, the dishes are bread, soup, stew, write soup"#,
            r#"week.yaml:3:3-6 unknown-name: the dish "stw" is unknown, the dishes are bread, soup, stew, write stew"#,
        ],
    );
    expect(
        "a_name_that_nobody_defines",
        &[
            r#"week.yaml:1:6-7 unknown-name: the box "a" is unknown, no box is defined"#,
            r#"week.yaml:2:7-8 unknown-name: the city "b" is unknown, no city is defined"#,
            r#"week.yaml:3:7-8 unknown-name: the guest "c" is unknown, no guest is defined"#,
        ],
    );
    expect(
        "a_name_with_an_owner_is_written_with_its_owner",
        &[
            r#"short.yaml:1:8-14 unknown-name: the controller.method "guests" is unknown, the controller.methods are Menu.checkDocument, Menu.guests, Week.guests"#,
            r#"wrong.yaml:1:8-25 unknown-name: the controller.method "Menu.checkDocumnt" is unknown, the controller.methods are Menu.checkDocument, Menu.guests, Week.guests, write Menu.checkDocument"#,
        ],
    );
}

#[test]
fn an_engine_describes_its_own_settings() {
    expect("the_engine_describes_its_settings", &[]);
    expect(
        "a_wrong_key_in_the_settings_of_an_engine",
        &[
            r#"forge.yaml:2:5-9 missing-key: the key "command" is missing, add command"#,
            r#"forge.yaml:3:7-13 unknown-key: the key "comand" is unknown, the keys are before, command, env, write command"#,
            r#"forge.yaml:5:9-15 unknown-key: the key "comand" is unknown, the keys are command, write command"#,
            r#"forge.yaml:10:7-8 unknown-key: the key "a" is unknown, no key is allowed here, remove a"#,
        ],
    );
    expect(
        "an_engine_inside_an_engine",
        &[
            "forge.yaml:7:22-23 wrong-type: the value 5 is no string, write a text, in quotes when it looks like a number",
            "forge.yaml:8:19-35 unknown-engine: no engine has the address \"forge://nobody\"",
        ],
    );
    expect(
        "an_unknown_engine_is_marked_once",
        &["forge.yaml:2:13-27 unknown-engine: no engine has the address \"forge://nobody\""],
    );
    expect(
        "an_engine_without_a_schema_for_its_settings",
        &[
            "forge.yaml:2:13-28 unknown-engine: the document of the engine \"forge://nothing\" has no schema Spec",
        ],
    );
    expect(
        "settings_without_an_engine",
        &[r#"forge.yaml:2:5-9 missing-key: the key "engine" is missing, add engine"#],
    );
    expect(
        "empty_settings_of_an_engine",
        &[
            "forge.yaml:3:5-9 wrong-type: the value is no object, write keys with values",
            r#"forge.yaml:5:5-9 missing-key: the key "command" is missing, add command"#,
        ],
    );
}

#[test]
fn a_part_of_a_document_that_nobody_checks_is_refused() {
    expect(
        "a_reference_without_a_target",
        &[
            r#"target:8:17-43 document: the schema "Dsh" is unknown, the schemas are Dish, Menu, write Dish"#,
        ],
    );
    expect(
        "a_pattern_that_one_language_cannot_read",
        &[
            r#"pattern:9:20-31 document: Go and Rust cannot both read the pattern "^(?!soup)", write \{ for a plain brace and use no look ahead, look behind and back reference"#,
        ],
    );
    expect(
        "a_count_below_zero_or_too_large",
        &[
            "counts:6:18-20 document: the value -1 is no integer, write a number without quotes, such as 1",
            "counts:7:18-20 document: the value -0 is no integer, write a number without quotes, such as 1",
            "counts:9:17-36 document: the value 9223372036854775808 is no integer, write a number without quotes, such as 1",
        ],
    );
    assert_eq!(lines("a_pattern_that_only_go_can_read").len(), 20);
    assert_eq!(lines("a_pattern_that_only_rust_can_read").len(), 16);
    expect(
        "a_pattern_that_both_languages_can_read",
        &[
            r#"menu.yaml:1:1-5 unknown-key: the key "kind" is unknown, the keys are p00, p01, p02, p03, p04, p05, p06, p07, p08, p09, p10, p11, p12, p13, p14, p15, p16, p17"#,
        ],
    );
    expect(
        "a_word_that_no_reader_checks",
        &[r#"word:9:11-14 document: no reader checks the word "not", remove not"#],
    );
    expect(
        "a_type_that_openapi_does_not_have",
        &[
            r#"type:8:17-21 document: the type "text" is unknown, the types are array, boolean, integer, number, object, string"#,
        ],
    );
    expect(
        "a_list_of_two_types",
        &["types:8:11-15 document: the value is no string, write a text, in quotes when it looks like a number"],
    );
    expect(
        "a_mapping_that_leads_to_its_own_schema",
        &[r#"mapping:11:14-18 document: the schema "Menu" refers only to itself, write its type"#],
    );
    expect(
        "an_unknown_word_inside_a_discriminator",
        &[
            r#"discriminator:8:9-16 document: the key "unknown" is unknown, the keys are mapping, propertyName"#,
        ],
    );
    expect(
        "references_in_a_circle",
        &[
            r#"circle:5:13-40 document: the schema "Menu" refers only to itself, write its type"#,
            r#"circle:7:13-40 document: the schema "Week" refers only to itself, write its type"#,
        ],
    );
    expect(
        "a_circle_through_parts_and_choices",
        &[
            r#"parts:6:17-44 document: the schema "Menu" refers only to itself, write its type"#,
            r#"parts:10:17-44 document: the schema "Week" refers only to itself, write its type"#,
        ],
    );
    expect(
        "a_word_with_a_value_of_the_wrong_type",
        &[
            "required:6:17-21 document: the value dish is no array, write a list, each entry starts with a dash",
            "required:10:22-26 document: the value many is no integer, write a number without quotes, such as 1",
        ],
    );
    expect(
        "a_schema_inside_itself_is_allowed",
        &[
            r#"menu.yaml:3:9-13 unknown-key: the key "menu" is unknown, the keys are menus, write menus"#,
        ],
    );
}

#[test]
fn the_answers_of_all_cases_are_written_for_the_comparison_with_go() {
    let all: BTreeMap<String, Vec<serde_json::Value>> = answers(&case_files())
        .into_iter()
        .map(|(name, findings)| (name, findings.iter().map(support::json).collect()))
        .collect();
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    std::fs::create_dir_all(&directory).expect("creating the directory target");
    let text = serde_json::to_string_pretty(&all).expect("writing JSON");
    std::fs::write(directory.join("answers.json"), text).expect("writing the answers");
}

#[test]
fn every_unfinished_text_gets_an_answer_at_every_position() {
    for file in case_files() {
        let texts = file
            .get("documents")
            .expect("a case file has documents")
            .entries();
        let texts = texts
            .iter()
            .filter_map(|(address, text)| Some((address.text()?, text.text()?)));
        let documents = Arc::new(EmbeddedDocuments::new(texts));
        for case in file.get("cases").expect("a case file has cases").items() {
            for described in case.get("files").expect("a case has files").items() {
                let word = |key: &str| {
                    described
                        .get(key)
                        .and_then(Node::text)
                        .unwrap_or_default()
                        .to_string()
                };
                let kind = FileKind {
                    name: "file".to_string(),
                    files: vec!["file.yaml".to_string()],
                    described_by: Some(DescribedBy {
                        document: word("document"),
                        schema: word("schema"),
                    }),
                };
                let controller = LanguageControllerImpl::new(
                    vec![kind],
                    Arc::new(CaseFiles(Vec::new())),
                    documents.clone(),
                );
                type_letter_by_letter(&controller, &word("text"));
            }
        }
    }
}

fn type_letter_by_letter(controller: &dyn LanguageController, text: &str) {
    let path = "/no/such/project/file.yaml";
    let mut typed = String::new();
    for letter in text.chars() {
        typed.push(letter);
        controller.open(
            Document {
                path: path.to_string(),
                text: typed.clone(),
            },
            "file",
            Some(Vec::new()),
        );
        let checked = controller
            .check(path)
            .expect("the project has no other file");
        assert!(checked.contains_key(path));
        let line = typed.split('\n').count();
        let column = typed
            .split('\n')
            .next_back()
            .unwrap_or_default()
            .chars()
            .count()
            + 1;
        let position = Position { line, column };
        controller
            .complete(path, position)
            .expect("the project has no other file");
        controller
            .define(path, position)
            .expect("the project has no other file");
    }
}

#[test]
fn a_tag_decides_the_type_and_an_unknown_tag_is_refused() {
    expect(
        "a_tag_decides_the_type_of_a_value",
        &[
            r#"wrong.yaml:1:13-14 wrong-type: the value 5 is no string, write a text, in quotes when it looks like a number"#,
            r#"wrong.yaml:2:16-17 wrong-type: the value 5 is no integer, write a number without quotes, such as 1"#,
            r#"wrong.yaml:3:16-17 wrong-type: the value 5 is no number, write a number without quotes, such as 1.5"#,
            r#"wrong.yaml:4:15-19 wrong-type: the value true is no boolean, write true or false without quotes"#,
            r#"wrong.yaml:5:1-5 wrong-type: the value is no array, write a list, each entry starts with a dash"#,
            r#"wrong.yaml:6:1-4 wrong-type: the value is no object, write keys with values"#,
        ],
    );
    expect(
        "a_verbatim_tag_means_the_same_as_its_short_form",
        &[
            r#"texts.yaml:2:33-34 wrong-type: the value x is no integer, write a number without quotes, such as 1"#,
        ],
    );
    expect(
        "an_unknown_tag_is_refused_everywhere",
        &[
            r#"texts.yaml:1:12-13 wrong-type: the tag !foo is unknown, remove !foo"#,
            r#"texts.yaml:2:10-11 wrong-type: the value 5 is no integer, write a number without quotes, such as 1"#,
            r#"texts.yaml:3:1-5 wrong-type: the tag !set is unknown, remove !set"#,
            r#"texts.yaml:6:11-12 wrong-type: the tag !foo is unknown, remove !foo"#,
            r#"texts.yaml:7:8-9 wrong-type: the tag !foo is unknown, remove !foo"#,
            r#"texts.yaml:9:10-11 wrong-type: the tag !foo is unknown, remove !foo"#,
            r#"texts.yaml:10:14-18 wrong-type: the tag !!binary is unknown, remove !!binary"#,
            r#"texts.yaml:11:5-6 wrong-type: the tag !foo is unknown, remove !foo"#,
            r#"texts.yaml:14:7-8 wrong-type: the tag !foo is unknown, remove !foo"#,
        ],
    );
    expect(
        "a_tag_that_does_not_fit_a_list_or_a_map_is_refused_in_a_free_place",
        &[
            r#"texts.yaml:2:3-4 wrong-type: the value is no string, write a text, in quotes when it looks like a number"#,
            r#"texts.yaml:4:3-4 wrong-type: the value is no array, write a list, each entry starts with a dash"#,
            r#"texts.yaml:6:3-4 wrong-type: the value is no object, write keys with values"#,
            r#"texts.yaml:8:12-13 wrong-type: the value j is no object, write keys with values"#,
            r#"texts.yaml:9:3-4 wrong-type: the value is not empty, remove !!null"#,
        ],
    );
    expect(
        "a_tag_that_does_not_fit_its_text_is_refused",
        &[
            r#"empty.yaml:1:16-18 wrong-type: the value is no boolean, write true or false without quotes"#,
            r#"free.yaml:2:13-18 wrong-type: the value yes is no boolean, write true or false without quotes"#,
            r#"free.yaml:3:12-13 wrong-type: the value x is no integer, write a number without quotes, such as 1"#,
            r#"free.yaml:4:14-15 wrong-type: the value x is no number, write a number without quotes, such as 1.5"#,
            r#"free.yaml:5:13-14 wrong-type: the value x is not empty, remove !!null"#,
        ],
    );
}

#[test]
fn a_value_with_another_meaning_in_yaml_1_1_names_both_meanings() {
    let refused = |place: &str, text: &str, old: &str, new: &str| {
        let end = place
            .rsplit(':')
            .next()
            .and_then(|start| start.parse().ok());
        let end = end.unwrap_or(0) + text.len();
        format!(
            r#"{place}-{end} wrong-type: the value {text} is {old} in YAML 1.1 and {new} in YAML 1.2, write {old} to keep the old meaning or "{text}" for a text"#
        )
    };
    let mut expected = vec![refused("booleans.yaml:1:7", "yes", "true", "a text")];
    let words = [
        ("true", ["y", "Y", "yes", "Yes", "YES", "on", "On", "ON"]),
        ("false", ["n", "N", "no", "No", "NO", "off", "Off", "OFF"]),
    ];
    let words = words
        .iter()
        .flat_map(|(old, words)| words.map(|word| (old, word)));
    for (index, (old, word)) in words.enumerate() {
        let place = format!("booleans.yaml:{}:5", index + 3);
        expected.push(refused(&place, word, old, "a text"));
    }
    expected.push(refused("numbers.yaml:1:8", "0755", "493", "755"));
    for (index, (text, old, new)) in [
        ("0755", "493", "755"),
        ("-017", "-15", "-17"),
        ("+0755", "493", "755"),
        ("1_000", "1000", "a text"),
        ("1_0.5", "10.5", "a text"),
        ("0b101", "5", "a text"),
        ("-0b11", "-3", "a text"),
        ("0x1_F", "31", "a text"),
        ("0X1F", "31", "a text"),
        ("-0x1F", "-31", "a text"),
        ("1_", "1", "a text"),
        ("0_7", "7", "a text"),
    ]
    .iter()
    .enumerate()
    {
        let place = format!("numbers.yaml:{}:5", index + 3);
        expected.push(refused(&place, text, old, new));
    }
    assert_eq!(
        lines("a_value_that_changed_its_meaning_after_yaml_1_1_is_refused"),
        expected
    );
}

#[test]
fn a_file_mode_names_the_number_that_keeps_its_meaning() {
    expect(
        "a_file_mode_with_a_leading_zero_names_its_decimal_number",
        &[
            r#"setup.yaml:4:20-24 wrong-type: the value 0440 is 288 in YAML 1.1 and 440 in YAML 1.2, write 288 to keep the old meaning or "0440" for a text"#,
        ],
    );
}

#[test]
fn a_form_with_two_meanings_is_refused_everywhere() {
    expect(
        "an_alias_repeats_no_refused_form",
        &[
            "texts.yaml:2:3-4 wrong-type: the tag !foo is unknown, remove !foo",
            "texts.yaml:6:5-6 wrong-type: the tag !foo is unknown, remove !foo",
            r#"texts.yaml:7:10-14 wrong-type: the value 0755 is 493 in YAML 1.1 and 755 in YAML 1.2, write 493 to keep the old meaning or "0755" for a text"#,
        ],
    );
    expect(
        "a_key_twice_is_refused_in_a_free_place",
        &[
            r#"texts.yaml:3:3-4 duplicate-key: the key "a" stands twice, remove one of them"#,
            r#"texts.yaml:6:5-6 duplicate-key: the key "c" stands twice, remove one of them"#,
            r#"texts.yaml:7:5-8 duplicate-key: the key "c" stands twice, remove one of them"#,
            r#"texts.yaml:10:7-8 duplicate-key: the key "e" stands twice, remove one of them"#,
            r#"texts.yaml:13:3-4 duplicate-key: the key "f" stands twice, remove one of them"#,
            r#"texts.yaml:14:1-6 unknown-key: the key "wrong" is unknown, the keys are anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text, whole"#,
            r#"texts.yaml:16:3-4 duplicate-key: the key "i" stands twice, remove one of them"#,
        ],
    );
    expect(
        "a_merge_key_is_refused_in_a_free_place",
        &[
            r#"setup.yaml:5:5-7 unknown-key: the key "<<" is unknown, no reader merges keys, write the keys of the other object here"#,
        ],
    );
    expect(
        "a_list_as_a_key_is_refused_in_a_free_place",
        &[
            r#"setup.yaml:2:3-4 wrong-type: the value is no string, write a text, in quotes when it looks like a number"#,
            r#"setup.yaml:3:9-10 wrong-type: the value is no string, write a text, in quotes when it looks like a number"#,
        ],
    );
    expect(
        "a_boolean_in_quotes_names_the_quotes",
        &[
            r#"setup.yaml:1:9-15 wrong-type: the value true is no boolean, write true or false without quotes"#,
        ],
    );
}

#[test]
fn lines_and_characters_follow_yaml_1_2() {
    expect(
        "a_line_ends_with_each_line_break_of_yaml_1_2",
        &[
            r#"cr.yaml:2:1-6 unknown-key: the key "wrong" is unknown, the keys are anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text, whole"#,
            r#"crlf.yaml:2:1-6 unknown-key: the key "wrong" is unknown, the keys are anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text, whole"#,
            r#"mixed.yaml:5:1-6 unknown-key: the key "wrong" is unknown, the keys are anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text, whole"#,
        ],
    );
    expect(
        "a_character_that_ended_a_line_only_in_yaml_1_1_is_refused",
        &[
            r#"comment.yaml:2:4-5 syntax: the character U+2028 ends a line in YAML 1.1 and not in YAML 1.2, remove it or write "\u2028" in double quotes"#,
            r#"first.yaml:1:8-9 syntax: the character U+2028 ends a line in YAML 1.1 and not in YAML 1.2, remove it or write "\u2028" in double quotes"#,
            r#"plain.yaml:1:8-9 syntax: the character U+2029 ends a line in YAML 1.1 and not in YAML 1.2, remove it or write "\u2029" in double quotes"#,
            r#"quoted.yaml:1:9-10 syntax: the character U+0085 ends a line in YAML 1.1 and not in YAML 1.2, remove it or write "\u0085" in double quotes"#,
            r#"written.yaml:2:1-6 unknown-key: the key "wrong" is unknown, the keys are anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text, whole"#,
        ],
    );
    expect(
        "a_byte_order_mark_is_no_column",
        &[
            r#"texts.yaml:1:1-6 unknown-key: the key "wrong" is unknown, the keys are anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text, whole"#,
            r#"texts.yaml:2:8-9 wrong-type: the value a is no integer, write a number without quotes, such as 1"#,
        ],
    );
    expect(
        "a_message_shows_only_a_value_in_one_line",
        &[
            r#"empty.yaml:1:7-9 pattern: the value does not match the pattern ^[a-z]+/[a-z]+$, write a text that matches the pattern"#,
            r#"escaped.yaml:1:9-15 wrong-type: the value is no boolean, write true or false without quotes"#,
            r#"escaped.yaml:2:7-13 pattern: the value does not match the pattern ^[a-z]+/[a-z]+$, write a text that matches the pattern"#,
            r#"escaped.yaml:3:8-14 wrong-type: the value is no integer, write a number without quotes, such as 1"#,
            r#"folded.yaml:1:1-7 wrong-type: the value is no boolean, write true or false without quotes"#,
            r#"folded.yaml:3:1-5 pattern: the value does not match the pattern ^[a-z]+/[a-z]+$, write a text that matches the pattern"#,
            r#"folded.yaml:5:8-10 wrong-type: the value is no integer, write a number without quotes, such as 1"#,
        ],
    );
    expect(
        "a_text_after_the_end_of_a_document_needs_three_dashes",
        &[
            r#"right.yaml:4:1-6 unknown-key: the key "wrong" is unknown, the keys are anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text, whole"#,
            r#"wrong.yaml:3:1-2 syntax: write --- before the text of the next document"#,
        ],
    );
    expect(
        "a_key_without_any_text_is_refused",
        &[
            r#"block.yaml:2:1-2 syntax: the key has no text, write a key before the colon"#,
            r#"flow.yaml:1:8-9 syntax: the key has no text, write a key before the colon"#,
            r#"null.yaml:1:1-2 unknown-key: the key "~" is unknown, the keys are anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text, whole"#,
            r#"quoted.yaml:1:1-3 unknown-key: the key "" is unknown, the keys are anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text, whole"#,
        ],
    );
}

#[test]
fn numbers_compare_without_rounding() {
    expect(
        "a_bound_is_compared_and_shown_without_rounding",
        &[
            r#"hexlarge.yaml:1:8-26 bounds: the value 0x8000000000000000 is too large, the largest value is 9223372036854775807, write 9223372036854775807 or less"#,
            r#"large.yaml:1:8-27 bounds: the value 9223372036854775808 is too large, the largest value is 9223372036854775807, write 9223372036854775807 or less"#,
            r#"large.yaml:2:10-101 bounds: the value 1.50000000000000000000000000000000000000000000000000000000000000000000000000000000000000001 is too large, the largest value is 1.5, write 1.5 or less"#,
            r#"large.yaml:3:7-38 bounds: the value 1000000000000000000000000000001 is too large, the largest value is 1000000000000000000000000000000, write 1000000000000000000000000000000 or less"#,
            r#"large.yaml:4:7-9 bounds: the value -0 is too small, write more than 0"#,
            r#"small.yaml:1:8-10 bounds: the value -3 is too small, the smallest value is -2, write -2 or more"#,
            r#"small.yaml:2:10-32 bounds: the value -1.5000000000000000001 is too small, the smallest value is -1.5, write -1.5 or more"#,
            r#"small.yaml:3:7-14 bounds: the value -1.1e50 is too small, the smallest value is -1e50, write -1e50 or more"#,
            r#"small.yaml:4:7-10 bounds: the value 0e9 is too small, write more than 0"#,
        ],
    );
    expect(
        "a_number_without_an_end_breaks_a_bound",
        &[
            r#"exponent.yaml:1:10-18 bounds: the value 1e999999 is too large, the largest value is 1.5, write 1.5 or less"#,
            r#"exponent.yaml:2:7-30 bounds: the value -1e99999999999999999999 is too small, the smallest value is -1e50, write -1e50 or more"#,
            r#"large.yaml:1:10-14 bounds: the value .inf is too large, the largest value is 1.5, write 1.5 or less"#,
            r#"large.yaml:2:7-12 bounds: the value +.INF is too large, the largest value is 1000000000000000000000000000000, write 1000000000000000000000000000000 or less"#,
            r#"small.yaml:1:10-15 bounds: the value -.inf is too small, the smallest value is -1.5, write -1.5 or more"#,
            r#"small.yaml:2:7-12 bounds: the value -.Inf is too small, the smallest value is -1e50, write -1e50 or more"#,
        ],
    );
    expect(
        "an_allowed_number_has_many_forms",
        &[
            r#"f.yaml:1:8-9 unknown-value: the value "3" is unknown, the values are 1, 2.5, 3, true, write 3"#,
            r#"g.yaml:1:8-11 unknown-value: the value "1" is unknown, the values are 1, 2.5, 3, true, write 1"#,
            r#"h.yaml:1:8-14 unknown-value: the value "true" is unknown, the values are 1, 2.5, 3, true, write true"#,
        ],
    );
    expect(
        "a_document_reads_tags_and_exact_bounds",
        &[
            r#"a.yaml:1:4-24 bounds: the value 18446744073709551616 is too large, the largest value is 18446744073709551615, write 18446744073709551615 or less"#,
            r#"a.yaml:2:4-8 bounds: the value 0.12 is too large, the largest value is 0.11, write 0.11 or less"#,
            r#"a.yaml:3:4-5 bounds: the value 1 is too small, the smallest value is .inf, write .inf or more"#,
        ],
    );
    expect(
        "a_tag_can_stand_one_line_above_its_text",
        &["texts.yaml:2:3-4 wrong-type: the value 5 is no integer, write a number without quotes, such as 1"],
    );
}

#[test]
fn every_part_of_all_of_counts() {
    expect(
        "a_value_fits_every_part_of_all_of",
        &[
            r#"first.yaml:1:7-9 bounds: the text has 2 characters, write at least 3 characters"#,
            r#"first.yaml:1:7-9 pattern: the value "xb" does not match the pattern ^a, write a text that matches the pattern"#,
            r#"first.yaml:2:9-10 bounds: the value 4 is too small, the smallest value is 5, write 5 or more"#,
            r#"first.yaml:3:9-10 unknown-value: the value "r" is unknown, the values are s, t"#,
            r#"first.yaml:4:1-5 bounds: the list has 1 entry, write at least 2 entries"#,
            r#"second.yaml:1:7-12 bounds: the text has 5 characters, write at most 4 characters"#,
            r#"second.yaml:1:7-12 pattern: the value "axxxx" does not match the pattern b$, write a text that matches the pattern"#,
            r#"second.yaml:2:9-11 bounds: the value 10 is too large, the largest value is 7, write 7 or less"#,
            r#"second.yaml:2:9-11 bounds: the value 10 is too large, the largest value is 9, write 9 or less"#,
            r#"second.yaml:3:9-10 unknown-value: the value "t" is unknown, the values are r, s"#,
            r#"second.yaml:4:1-5 bounds: the list has 4 entries, write at most 3 entries"#,
        ],
    );
}
