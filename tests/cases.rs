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
            r#"menu.yaml:1:11-15 missing-key: missing required key "minutes""#,
            r#"menu.yaml:1:19-25 unknown-key: unknown key "minuts", did you mean "minutes"?"#,
            r#"menu.yaml:1:60-63 wrong-type: expected an integer but found "1""#,
            "menu.yaml:2:1-5 wrong-type: expected an object but found a list",
            r#"menu.yaml:2:36-42 missing-key: missing required key "dish""#,
        ],
    );
}

#[test]
fn keys_are_refused_by_name() {
    expect("a_correct_file_has_no_finding", &[]);
    expect(
        "a_wrong_key_names_the_nearest_key",
        &[r#"menu.yaml:3:5-11 unknown-key: unknown key "minuts", did you mean "minutes"?"#],
    );
    expect(
        "a_wrong_key_without_a_near_key_gets_no_repair",
        &[
            r#"menu.yaml:2:1-6 unknown-key: unknown key "color", expected bare, closed, dishes, notes, title or week"#,
        ],
    );
    expect(
        "a_short_wrong_key_gets_no_far_repair",
        &[
            r#"menu.yaml:4:5-7 unknown-key: unknown key "co", expected cook or minutes"#,
            r#"menu.yaml:5:5-7 unknown-key: unknown key "ck", expected cook or minutes"#,
        ],
    );
    expect(
        "a_wrong_key_in_quotes_is_marked_with_its_quotes",
        &[r#"menu.yaml:2:1-8 unknown-key: unknown key "titel", did you mean "title"?"#],
    );
    expect(
        "a_wrong_key_after_a_wide_character_counts_characters",
        &[r#"menu.yaml:1:33-38 unknown-key: unknown key "coock", did you mean "cook"?"#],
    );
    expect(
        "a_key_in_a_closed_object_is_refused",
        &[
            r#"menu.yaml:3:3-4 unknown-key: unknown key "a", no keys are allowed here"#,
            r#"menu.yaml:5:3-4 unknown-key: unknown key "b", no keys are allowed here"#,
        ],
    );
}

#[test]
fn a_key_twice_is_refused() {
    expect(
        "a_key_twice_marks_the_second_key",
        &[r#"menu.yaml:3:1-6 duplicate-key: duplicate key "title""#],
    );
    expect(
        "a_key_that_is_no_text",
        &["menu.yaml:2:5-6 wrong-type: expected a string but found an object"],
    );
    expect(
        "a_free_key_twice_marks_the_second_key",
        &[
            r#"menu.yaml:4:3-7 duplicate-key: duplicate key "soup""#,
            r#"menu.yaml:4:3-7 missing-key: missing required key "minutes""#,
            r#"menu.yaml:5:5-11 unknown-key: unknown key "minuts", did you mean "minutes"?"#,
        ],
    );
}

#[test]
fn a_missing_key_marks_the_nearest_word() {
    expect(
        "a_missing_key_marks_the_key_above",
        &[
            r#"menu.yaml:2:3-7 missing-key: missing required key "minutes""#,
            r#"menu.yaml:4:3-7 missing-key: missing required key "minutes""#,
            r#"menu.yaml:6:3-6 missing-key: missing required key "minutes""#,
        ],
    );
    expect(
        "a_missing_key_in_a_list_marks_the_first_word_of_the_entry",
        &[
            r#"menu.yaml:2:1-5 missing-key: missing required key "dish""#,
            r#"menu.yaml:4:5-11 missing-key: missing required key "dish""#,
        ],
    );
    expect(
        "a_missing_key_of_the_file_marks_its_first_key",
        &[r#"menu.yaml:2:1-6 missing-key: missing required key "dishes""#],
    );
    expect(
        "an_empty_file_misses_its_keys",
        &[r#"menu.yaml:1:1-1 missing-key: missing required key "dishes""#],
    );
}

#[test]
fn the_form_of_the_file_decides_what_is_checked() {
    expect(
        "every_document_of_a_file_is_checked",
        &[
            r#"menu.yaml:3:1-6 missing-key: missing required key "dishes""#,
            r#"menu.yaml:6:1-6 unknown-key: unknown key "titel", did you mean "title"?"#,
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
        &[r#"menu.yaml:4:5-10 unknown-key: unknown key "coook", did you mean "cook"?"#],
    );
    expect(
        "a_merge_key_is_unknown",
        &[r#"menu.yaml:5:5-7 unknown-key: unknown key "<<", expected cook or minutes"#],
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
        &["wrong.yaml:1:8-12 wrong-type: expected an integer but found many"],
    );
    let no_text = |line: usize, columns: &str, word: &str| {
        format!(
            r#"setup.yaml:{line}:{columns} wrong-type: expected a string but found {word}, add quotes: "{word}""#
        )
    };
    assert_eq!(
        lines("texts_that_look_like_other_types"),
        [
            r#"setup.yaml:2:5-8 wrong-type: ambiguous value yes, it means true in YAML 1.1 but a string in YAML 1.2, write true or "yes""#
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
        &[r#"setup.yaml:1:7-8 wrong-type: expected a string but found 5, add quotes: "5""#],
    );
    expect(
        "a_text_in_place_of_a_number",
        &[
            r#"setup.yaml:1:8-11 wrong-type: expected an integer but found "5""#,
            "setup.yaml:2:10-14 wrong-type: expected a number but found many",
        ],
    );
    expect(
        "a_decimal_number_in_place_of_a_whole_number",
        &["setup.yaml:1:8-11 wrong-type: expected an integer but found 1.5"],
    );
    expect(
        "a_whole_number_with_a_dot_is_no_integer",
        &["setup.yaml:1:8-11 wrong-type: expected an integer but found 1.0"],
    );
    expect(
        "a_text_in_place_of_a_switch",
        &["setup.yaml:1:9-12 wrong-type: expected true or false but found yes"],
    );
    expect(
        "a_text_in_place_of_a_list_or_a_map",
        &[
            "setup.yaml:1:7-8 wrong-type: expected a list but found a",
            "setup.yaml:2:6-7 wrong-type: expected an object but found b",
        ],
    );
    expect(
        "a_map_or_a_list_in_place_of_a_text_marks_the_key",
        &[
            "setup.yaml:1:1-5 wrong-type: expected a string but found an object",
            "setup.yaml:3:1-5 wrong-type: expected a string but found a list",
            "setup.yaml:5:1-6 wrong-type: expected an integer but found a list",
        ],
    );
    expect(
        "an_empty_value_marks_the_key",
        &[
            "setup.yaml:1:1-5 wrong-type: expected a string but found no value",
            "setup.yaml:2:1-5 wrong-type: expected a list but found no value",
            "setup.yaml:3:6-7 wrong-type: expected an object but found ~",
        ],
    );
    expect(
        "a_wrong_type_reports_no_second_finding_for_the_same_value",
        &[
            r#"setup.yaml:1:8-9 wrong-type: expected a string but found 5, add quotes: "5""#,
            "setup.yaml:2:7-11 wrong-type: expected an integer but found high",
            r#"setup.yaml:3:7-8 wrong-type: expected a string but found 1, add quotes: "1""#,
            r#"setup.yaml:4:7-8 wrong-type: expected a string but found 1, add quotes: "1""#,
        ],
    );
}

#[test]
fn a_text_over_several_lines_marks_its_key() {
    expect(
        "a_text_over_several_lines_marks_the_key",
        &[
            "setup.yaml:1:1-6 wrong-type: expected an integer but found a string",
            "setup.yaml:4:1-5 pattern: the value does not match the pattern ^[a-z]+$",
        ],
    );
}

#[test]
fn a_value_outside_of_its_bounds_names_the_bound() {
    expect(
        "an_unknown_value_names_the_allowed_values_in_their_order",
        &[
            r#"setup.yaml:1:8-11 unknown-value: unknown value "rad", did you mean "red"?"#,
            r#"setup.yaml:2:7-8 unknown-value: unknown value "3", expected 1, 2 or 4"#,
        ],
    );
    expect(
        "numbers_outside_of_their_bounds",
        &[
            "more.yaml:1:7-12 bounds: 70000 is too large, the maximum is 65535",
            "more.yaml:2:8-11 bounds: 1.0 is too large, it must be less than 1",
            "setup.yaml:1:7-8 bounds: 0 is too small, the minimum is 1",
            "setup.yaml:2:8-9 bounds: 0 is too small, it must be greater than 0",
        ],
    );
    expect(
        "texts_outside_of_their_bounds_count_characters",
        &[
            "more.yaml:1:7-12 bounds: expected at most 4 characters but found 5",
            "setup.yaml:1:7-8 bounds: expected at least 2 characters but found 1",
        ],
    );
    expect(
        "lists_outside_of_their_bounds",
        &[
            "more.yaml:1:1-5 bounds: expected at most 2 entries but found 3",
            "setup.yaml:1:1-5 bounds: expected at least 1 entry but found 0",
        ],
    );
}

#[test]
fn a_pattern_means_the_same_as_in_go() {
    expect(
        "a_pattern_searches_inside_the_text",
        &[
            r#"setup.yaml:1:7-9 pattern: "Ab" does not match the pattern ^[a-z]+$"#,
            r#"setup.yaml:2:7-11 pattern: "a1b2" does not match the pattern [0-9]{2}"#,
            r#"setup.yaml:4:6-8 pattern: "A1" does not match the pattern ^[a-z]+$"#,
        ],
    );
    expect(
        "a_digit_in_a_pattern_is_an_ascii_digit",
        &[r#"setup.yaml:1:9-13 pattern: "٤٢" does not match the pattern ^\d+$"#],
    );
}

#[test]
fn a_kind_chooses_the_schema() {
    expect(
        "the_kind_chooses_the_allowed_keys",
        &[
            r#"scripts.yaml:1:1-9 missing-key: missing required key "scripts""#,
            r#"scripts.yaml:3:1-5 unknown-key: unknown key "refs", expected kind, metadata or scripts"#,
        ],
    );
    expect(
        "a_wrong_kind_names_the_kinds_and_stops",
        &[r#"profile.yaml:1:7-13 unknown-value: unknown kind "Profil", did you mean "Profile"?"#],
    );
    expect(
        "a_missing_kind_is_a_missing_key",
        &[r#"profile.yaml:1:1-9 missing-key: missing required key "kind""#],
    );
    expect(
        "a_kind_that_is_no_text",
        &[
            "list.yaml:1:3-7 wrong-type: expected an object but found a list",
            "profile.yaml:1:1-5 wrong-type: expected a string but found a list",
        ],
    );
    expect(
        "a_mapping_replaces_the_names_of_the_schemas",
        &[
            r#"save.yaml:2:1-5 unknown-key: unknown key "path", expected do"#,
            r#"wrong.yaml:1:5-9 unknown-value: unknown do "Open", did you mean "open"?"#,
        ],
    );
    expect(
        "a_choice_without_a_kind_takes_the_schema_with_the_fewest_findings",
        &[
            "c.yaml:3:8-12 wrong-type: expected an integer but found many",
            "d.yaml:1:8-12 wrong-type: expected an integer but found wide",
        ],
    );
}

#[test]
fn all_parts_of_a_schema_count() {
    expect(
        "a_key_in_two_parts_must_fit_both_parts",
        &[
            "large.yaml:1:7-8 bounds: 9 is too large, the maximum is 5",
            r#"large.yaml:2:7-8 unknown-value: unknown value "c", expected a or b"#,
            r#"missing.yaml:1:1-5 missing-key: missing required key "size""#,
            "small.yaml:1:7-8 bounds: 0 is too small, the minimum is 1",
            r#"small.yaml:3:1-7 unknown-key: unknown key "colour", did you mean "color"?"#,
            "type.yaml:1:7-11 wrong-type: expected an integer but found many",
            r#"type.yaml:2:7-8 wrong-type: expected a string but found 1, add quotes: "1""#,
        ],
    );
    expect(
        "keys_beside_a_choice_join_each_choice",
        &[r#"small.yaml:4:1-5 unknown-key: unknown key "pots", did you mean "note"?"#],
    );
    expect(
        "words_beside_a_reference_count",
        &[
            "a.yaml:1:7-11 bounds: expected at most 3 characters but found 4",
            r#"b.yaml:1:7-8 pattern: "A" does not match the pattern ^[a-z]+$"#,
        ],
    );
    expect(
        "a_text_must_fit_one_choice_of_every_part",
        &[
            r#"wrong.yaml:1:8-10 pattern: "cc" does not match the pattern ^a"#,
            r#"wrong.yaml:1:8-10 pattern: "cc" does not match the pattern b$"#,
        ],
    );
}

#[test]
fn an_empty_value_needs_the_word_nullable_or_a_schema_without_rules() {
    expect("an_empty_value_passes_where_a_choice_is_nullable", &[]);
    expect(
        "an_empty_value_is_no_allowed_word",
        &[r#"empty.yaml:1:1-5 unknown-value: unknown value "", expected x"#],
    );
}

#[test]
fn a_name_is_searched_in_every_file_of_the_project() {
    expect("a_name_of_another_file_is_known", &[]);
    expect(
        "a_wrong_name_names_all_names_in_order",
        &[
            r#"week.yaml:1:9-12 unknown-name: unknown dish "sup", did you mean "soup"?"#,
            r#"week.yaml:3:3-6 unknown-name: unknown dish "stw", did you mean "stew"?"#,
        ],
    );
    expect(
        "a_name_that_nobody_defines",
        &[
            r#"week.yaml:1:6-7 unknown-name: unknown box "a", no box is defined"#,
            r#"week.yaml:2:7-8 unknown-name: unknown city "b", no city is defined"#,
            r#"week.yaml:3:7-8 unknown-name: unknown guest "c", no guest is defined"#,
        ],
    );
    expect(
        "a_name_with_an_owner_is_written_with_its_owner",
        &[
            r#"short.yaml:1:8-14 unknown-name: unknown controller.method "guests", expected Menu.checkDocument, Menu.guests or Week.guests"#,
            r#"wrong.yaml:1:8-25 unknown-name: unknown controller.method "Menu.checkDocumnt", did you mean "Menu.checkDocument"?"#,
        ],
    );
}

#[test]
fn an_engine_describes_its_own_settings() {
    expect("the_engine_describes_its_settings", &[]);
    expect(
        "a_wrong_key_in_the_settings_of_an_engine",
        &[
            r#"forge.yaml:2:5-9 missing-key: missing required key "command""#,
            r#"forge.yaml:3:7-13 unknown-key: unknown key "comand", did you mean "command"?"#,
            r#"forge.yaml:5:9-15 unknown-key: unknown key "comand", did you mean "command"?"#,
            r#"forge.yaml:10:7-8 unknown-key: unknown key "a", no keys are allowed here"#,
        ],
    );
    expect(
        "an_engine_inside_an_engine",
        &[
            r#"forge.yaml:7:22-23 wrong-type: expected a string but found 5, add quotes: "5""#,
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
            "forge.yaml:2:13-28 unknown-engine: the document of engine \"forge://nothing\" has no schema \"Spec\"",
        ],
    );
    expect(
        "settings_without_an_engine",
        &[r#"forge.yaml:2:5-9 missing-key: missing required key "engine""#],
    );
    expect(
        "empty_settings_of_an_engine",
        &[
            "forge.yaml:3:5-9 wrong-type: expected an object but found no value",
            r#"forge.yaml:5:5-9 missing-key: missing required key "command""#,
        ],
    );
}

#[test]
fn no_message_shows_a_login_and_an_address_without_a_login_stays_complete() {
    let hidden = lines("no_message_shows_the_login_of_an_address");
    assert_eq!(hidden.len(), 34);
    for line in &hidden {
        assert!(!line.contains("SEC"), "{line}");
    }
    assert_eq!(
        hidden[22],
        "numbers.yaml:23:3-66 wrong-type: expected an integer but found see https://evil.com/a and http://evil.com/b"
    );
    assert_eq!(
        hidden[23..],
        [
            "numbers.yaml:24:3-30 wrong-type: expected an integer but found redis://redis",
            "numbers.yaml:25:3-27 wrong-type: expected an integer but found https://gitserver",
            "numbers.yaml:26:3-36 wrong-type: expected an integer but found https://gitserver",
            "numbers.yaml:27:3-36 wrong-type: expected an integer but found https://evil.com/x",
            "numbers.yaml:28:3-36 wrong-type: expected an integer but found https://evil.com/x",
            r#"numbers.yaml:29:3-29 wrong-type: expected an integer but found "alias://*#//!.@)""#,
            r#"places.yaml:1:10-41 unknown-value: unknown value "https://b.example/x", expected https://a.example"#,
            r#"places.yaml:2:7-38 pattern: "https://b.example/x" does not match the pattern ^/"#,
            r#"places.yaml:3:8-39 unknown-name: unknown place "https://b.example/x", no place is defined"#,
            r#"places.yaml:4:9-42 wrong-type: expected an integer but found "https://b.example/x""#,
            r#"places.yaml:5:1-32 unknown-key: unknown key "https://b.example/x", expected allowed, path, place or quoted"#,
        ]
    );
    expect(
        "no_message_shows_the_login_of_a_name_or_a_tag",
        &[
            r#"names.yaml:4:7-8 unknown-name: unknown place "q", expected b or https://evil.com/x"#,
            "tag.yaml:3:41-42 wrong-type: unsupported tag https://evil.com/x",
        ],
    );
    expect(
        "a_message_shows_an_address_without_a_login_as_written",
        &[
            "numbers.yaml:1:3-39 wrong-type: expected an integer but found forge://evil.com/a/b/cmd/tool@v1.0.0",
            "numbers.yaml:2:3-32 wrong-type: expected an integer but found https://evil.com:8443/a/b.git",
            "numbers.yaml:3:3-29 wrong-type: expected an integer but found ssh://git@evil.com/a/b.git",
            "numbers.yaml:4:3-44 wrong-type: expected an integer but found forge://evil.com:8443/a/b/cmd/tool@v1.0.0",
            "numbers.yaml:5:3-26 wrong-type: expected an integer but found forge://go-build@v1.0.0",
            "numbers.yaml:6:3-24 wrong-type: expected an integer but found forge://go-build@main",
            "numbers.yaml:7:3-44 wrong-type: expected an integer but found forge://github.com/a/b/cmd/x@release/v1.2",
            "numbers.yaml:8:3-23 wrong-type: expected an integer but found file:///home/ada/a@b",
            "numbers.yaml:9:3-15 wrong-type: expected an integer but found alias://both",
            "numbers.yaml:10:3-18 wrong-type: expected an integer but found ada@example.com",
            "numbers.yaml:11:3-30 wrong-type: expected an integer but found https://evil.com/a/b@v1.0.0",
            "numbers.yaml:12:3-37 wrong-type: expected an integer but found ssh://git@gitserver/a/b.git@v1.0.0",
            r#"numbers.yaml:13:3-50 wrong-type: expected an integer but found "'https://evil.com/a' and 'https://evil.com/b'""#,
        ],
    );
}

#[test]
fn every_word_with_a_wrong_value_is_refused_once() {
    let text = "expected a string but found 5, add quotes: \"5\"";
    let empty = "expected at least 1 character but found 0";
    let expected = [
        ("8:19-20", text),
        ("9:24-25", text),
        ("11:26-27", "expected an object but found 5"),
        ("14:27-28", text),
        ("16:33-34", "expected an object but found 5"),
        ("18:11-31", "expected an object but found no value"),
        ("20:21-23", empty),
        ("21:22-24", empty),
        ("22:22-24", empty),
        (
            "24:17-19",
            "unknown type \"\", expected array, boolean, integer, number, object or string",
        ),
        ("27:15-16", text),
        ("28:15-16", "expected a string but found an object"),
        ("30:11-24", "missing required key \"propertyName\""),
        ("34:21-22", text),
        ("35:20-21", text),
        ("36:21-27", "expected true or false but found \"true\""),
        ("37:20-23", "expected a number but found \"1\""),
        ("38:17-18", "expected a list but found a"),
        ("41:27-29", empty),
        (
            "45:15-19",
            "a choice with a discriminator needs a name, write its schema below components.schemas and refer to it",
        ),
        ("51:15-16", "expected a string but found an object"),
    ];
    assert_eq!(
        lines("every_word_with_a_value_of_the_wrong_type_is_refused"),
        expected.map(|(place, message)| format!("values:{place} document: {message}"))
    );
}

#[test]
fn a_part_of_a_document_that_nobody_checks_is_refused() {
    expect(
        "a_reference_without_a_target",
        &[r#"target:8:17-43 document: unknown schema "Dsh", did you mean "Dish"?"#],
    );
    expect(
        "a_pattern_that_one_language_cannot_read",
        &[
            r#"pattern:9:20-31 document: invalid pattern "^(?!soup)" at character 2, a group must start with (, (?: or (?P<name>"#,
        ],
    );
    expect(
        "a_count_below_zero_or_too_large",
        &[
            "counts:6:18-20 document: expected an integer from 0 to 9223372036854775807 but found -1",
            "counts:7:18-20 document: expected an integer from 0 to 9223372036854775807 but found -0",
            "counts:9:17-36 document: expected an integer from 0 to 9223372036854775807 but found 9223372036854775808",
        ],
    );
    assert_eq!(lines("a_pattern_outside_of_the_grammar").len(), 71);
    assert_eq!(lines("a_pattern_at_its_limits").len(), 10);
    let allowed = lines("a_pattern_of_the_grammar");
    assert_eq!(allowed.len(), 1);
    assert!(allowed[0].starts_with("menu.yaml:1:1-5 unknown-key"));
    expect(
        "a_word_that_no_reader_checks",
        &[r#"word:9:11-14 document: unsupported keyword "not""#],
    );
    expect(
        "a_type_that_openapi_does_not_have",
        &[
            r#"type:8:17-21 document: unknown type "text", expected array, boolean, integer, number, object or string"#,
        ],
    );
    expect(
        "a_list_of_two_types",
        &["types:8:11-15 document: expected a string but found a list"],
    );
    expect(
        "a_mapping_that_leads_to_its_own_schema",
        &[r#"mapping:11:14-18 document: schema "Menu" only refers to itself, add a type"#],
    );
    expect(
        "an_unknown_word_inside_a_discriminator",
        &[
            r#"discriminator:8:9-16 document: unknown key "unknown", expected mapping or propertyName"#,
        ],
    );
    expect(
        "references_in_a_circle",
        &[
            r#"circle:5:13-40 document: schema "Menu" only refers to itself, add a type"#,
            r#"circle:7:13-40 document: schema "Week" only refers to itself, add a type"#,
        ],
    );
    expect(
        "a_circle_through_parts_and_choices",
        &[
            r#"parts:6:17-44 document: schema "Menu" only refers to itself, add a type"#,
            r#"parts:10:17-44 document: schema "Week" only refers to itself, add a type"#,
        ],
    );
    expect(
        "a_word_with_a_value_of_the_wrong_type",
        &[
            "required:6:17-21 document: expected a list but found dish",
            "required:10:22-26 document: expected an integer from 0 to 9223372036854775807 but found many",
        ],
    );
    expect(
        "a_schema_inside_itself_is_allowed",
        &[r#"menu.yaml:3:9-13 unknown-key: unknown key "menu", did you mean "menus"?"#],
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
            r#"wrong.yaml:1:13-14 wrong-type: expected a string but found 5"#,
            r#"wrong.yaml:2:16-17 wrong-type: expected an integer but found 5"#,
            r#"wrong.yaml:3:16-17 wrong-type: expected a number but found "5""#,
            r#"wrong.yaml:4:15-19 wrong-type: expected true or false but found "true""#,
            r#"wrong.yaml:5:1-5 wrong-type: expected a list but found an object"#,
            r#"wrong.yaml:6:1-4 wrong-type: expected an object but found a list"#,
        ],
    );
    expect(
        "a_message_shows_only_a_value_with_the_tag_of_a_string_between_quotes",
        &[
            r#"first.yaml:1:13-16 wrong-type: expected a string but found 5"#,
            r#"first.yaml:2:14-18 wrong-type: expected an integer but found "many""#,
            r#"first.yaml:3:17-23 wrong-type: expected a number but found true"#,
            r#"first.yaml:4:16-18 wrong-type: expected true or false but found no value"#,
            r#"first.yaml:6:13-15 wrong-type: expected a string but found no value"#,
            r#"second.yaml:1:15-20 wrong-type: expected a string but found 0.5"#,
            r#"second.yaml:2:15-21 wrong-type: expected an integer but found true"#,
            r#"second.yaml:3:17-18 wrong-type: expected a number but found ~"#,
            r#"second.yaml:4:15-20 wrong-type: expected true or false but found "a b""#,
            r#"second.yaml:6:13-17 wrong-type: expected a string but found true"#,
        ],
    );
    expect(
        "a_verbatim_tag_means_the_same_as_its_short_form",
        &[r#"texts.yaml:2:33-34 wrong-type: expected an integer but found x"#],
    );
    expect(
        "an_unknown_tag_is_refused_everywhere",
        &[
            r#"texts.yaml:1:12-13 wrong-type: unsupported tag !foo"#,
            r#"texts.yaml:2:10-11 wrong-type: expected an integer but found "5""#,
            r#"texts.yaml:3:1-5 wrong-type: unsupported tag !set"#,
            r#"texts.yaml:6:11-12 wrong-type: unsupported tag !foo"#,
            r#"texts.yaml:7:8-9 wrong-type: unsupported tag !foo"#,
            r#"texts.yaml:9:10-11 wrong-type: unsupported tag !foo"#,
            r#"texts.yaml:10:14-18 wrong-type: unsupported tag !!binary"#,
            r#"texts.yaml:11:5-6 wrong-type: unsupported tag !foo"#,
            r#"texts.yaml:14:7-8 wrong-type: unsupported tag !foo"#,
        ],
    );
    expect(
        "a_tag_that_does_not_fit_a_list_or_a_map_is_refused_in_a_free_place",
        &[
            r#"texts.yaml:2:3-4 wrong-type: expected a string but found an object"#,
            r#"texts.yaml:4:3-4 wrong-type: expected a list but found an object"#,
            r#"texts.yaml:6:3-4 wrong-type: expected an object but found a list"#,
            r#"texts.yaml:8:12-13 wrong-type: expected an object but found j"#,
            r#"texts.yaml:9:3-4 wrong-type: expected no value after !!null but found a list"#,
        ],
    );
    expect(
        "a_tag_that_does_not_fit_its_text_is_refused",
        &[
            r#"empty.yaml:1:16-18 wrong-type: expected true or false but found a string"#,
            r#"free.yaml:2:13-18 wrong-type: expected true or false but found "yes""#,
            r#"free.yaml:3:12-13 wrong-type: expected an integer but found x"#,
            r#"free.yaml:4:14-15 wrong-type: expected a number but found x"#,
            r#"free.yaml:5:13-14 wrong-type: expected no value after !!null but found x"#,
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
            r#"{place}-{end} wrong-type: ambiguous value {text}, it means {old} in YAML 1.1 but {new} in YAML 1.2, write {old} or "{text}""#
        )
    };
    let mut expected = vec![refused("booleans.yaml:1:7", "yes", "true", "a string")];
    let words = [
        ("true", ["y", "Y", "yes", "Yes", "YES", "on", "On", "ON"]),
        ("false", ["n", "N", "no", "No", "NO", "off", "Off", "OFF"]),
    ];
    let words = words
        .iter()
        .flat_map(|(old, words)| words.map(|word| (old, word)));
    for (index, (old, word)) in words.enumerate() {
        let place = format!("booleans.yaml:{}:5", index + 3);
        expected.push(refused(&place, word, old, "a string"));
    }
    expected.push(refused("numbers.yaml:1:8", "0755", "493", "755"));
    for (index, (text, old, new)) in [
        ("0755", "493", "755"),
        ("-017", "-15", "-17"),
        ("+0755", "493", "755"),
        ("1_000", "1000", "a string"),
        ("1_0.5", "10.5", "a string"),
        ("0b101", "5", "a string"),
        ("-0b11", "-3", "a string"),
        ("0x1_F", "31", "a string"),
        ("0X1F", "31", "a string"),
        ("-0x1F", "-31", "a string"),
        ("1_", "1", "a string"),
        ("0_7", "7", "a string"),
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
            r#"setup.yaml:4:20-24 wrong-type: ambiguous value 0440, it means 288 in YAML 1.1 but 440 in YAML 1.2, write 288 or "0440""#,
        ],
    );
}

#[test]
fn a_form_with_two_meanings_is_refused_everywhere() {
    expect(
        "an_alias_repeats_no_refused_form",
        &[
            "texts.yaml:2:3-4 wrong-type: unsupported tag !foo",
            "texts.yaml:6:5-6 wrong-type: unsupported tag !foo",
            r#"texts.yaml:7:10-14 wrong-type: ambiguous value 0755, it means 493 in YAML 1.1 but 755 in YAML 1.2, write 493 or "0755""#,
        ],
    );
    expect(
        "a_key_twice_is_refused_in_a_free_place",
        &[
            r#"texts.yaml:3:3-4 duplicate-key: duplicate key "a""#,
            r#"texts.yaml:6:5-6 duplicate-key: duplicate key "c""#,
            r#"texts.yaml:7:5-8 duplicate-key: duplicate key "c""#,
            r#"texts.yaml:10:7-8 duplicate-key: duplicate key "e""#,
            r#"texts.yaml:13:3-4 duplicate-key: duplicate key "f""#,
            r#"texts.yaml:14:1-6 unknown-key: unknown key "wrong", expected anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text or whole"#,
            r#"texts.yaml:16:3-4 duplicate-key: duplicate key "i""#,
        ],
    );
    expect(
        "a_merge_key_is_refused_in_a_free_place",
        &[
            r#"setup.yaml:5:5-7 unknown-key: the merge key "<<" is not supported, copy the keys of the other object here"#,
        ],
    );
    expect(
        "a_list_as_a_key_is_refused_in_a_free_place",
        &[
            r#"setup.yaml:2:3-4 wrong-type: expected a string but found an object"#,
            r#"setup.yaml:3:9-10 wrong-type: expected a string but found a list"#,
        ],
    );
    expect(
        "a_boolean_in_quotes_names_the_quotes",
        &[r#"setup.yaml:1:9-15 wrong-type: expected true or false but found "true""#],
    );
}

#[test]
fn lines_and_characters_follow_yaml_1_2() {
    expect(
        "a_line_ends_with_each_line_break_of_yaml_1_2",
        &[
            r#"cr.yaml:2:1-6 unknown-key: unknown key "wrong", expected anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text or whole"#,
            r#"crlf.yaml:2:1-6 unknown-key: unknown key "wrong", expected anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text or whole"#,
            r#"mixed.yaml:5:1-6 unknown-key: unknown key "wrong", expected anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text or whole"#,
        ],
    );
    expect(
        "a_character_that_ended_a_line_only_in_yaml_1_1_is_refused",
        &[
            r#"comment.yaml:2:4-5 syntax: the character U+2028 is a line break in YAML 1.1 but not in YAML 1.2, remove it or write "\u2028" in double quotes"#,
            r#"first.yaml:1:8-9 syntax: the character U+2028 is a line break in YAML 1.1 but not in YAML 1.2, remove it or write "\u2028" in double quotes"#,
            r#"plain.yaml:1:8-9 syntax: the character U+2029 is a line break in YAML 1.1 but not in YAML 1.2, remove it or write "\u2029" in double quotes"#,
            r#"quoted.yaml:1:9-10 syntax: the character U+0085 is a line break in YAML 1.1 but not in YAML 1.2, remove it or write "\u0085" in double quotes"#,
            r#"written.yaml:2:1-6 unknown-key: unknown key "wrong", expected anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text or whole"#,
        ],
    );
    expect(
        "a_byte_order_mark_is_no_column",
        &[
            r#"texts.yaml:1:1-6 unknown-key: unknown key "wrong", expected anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text or whole"#,
            r#"texts.yaml:2:8-9 wrong-type: expected an integer but found a"#,
        ],
    );
    expect(
        "a_message_shows_only_a_value_in_one_line",
        &[
            r#"empty.yaml:1:7-9 pattern: the value does not match the pattern ^[a-z]+/[a-z]+$"#,
            r#"escaped.yaml:1:9-15 wrong-type: expected true or false but found a string"#,
            r#"escaped.yaml:2:7-13 pattern: the value does not match the pattern ^[a-z]+/[a-z]+$"#,
            r#"escaped.yaml:3:8-14 wrong-type: expected an integer but found a string"#,
            r#"folded.yaml:1:1-7 wrong-type: expected true or false but found a string"#,
            r#"folded.yaml:3:1-5 pattern: the value does not match the pattern ^[a-z]+/[a-z]+$"#,
            r#"folded.yaml:5:8-10 wrong-type: expected an integer but found a string"#,
        ],
    );
    expect(
        "a_text_after_the_end_of_a_document_needs_three_dashes",
        &[
            r#"right.yaml:4:1-6 unknown-key: unknown key "wrong", expected anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text or whole"#,
            r#"wrong.yaml:3:1-2 syntax: missing --- before the next document"#,
        ],
    );
    expect(
        "a_key_without_any_text_is_refused",
        &[
            r#"block.yaml:2:1-2 syntax: missing key before the colon"#,
            r#"flow.yaml:1:8-9 syntax: missing key before the colon"#,
            r#"null.yaml:1:1-2 unknown-key: unknown key "~", expected anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text or whole"#,
            r#"quoted.yaml:1:1-3 unknown-key: unknown key "", expected anything, both, chosen, decimal, huge, level, list, map, narrow, open, pair, path, switch, text or whole"#,
        ],
    );
}

#[test]
fn numbers_compare_without_rounding() {
    expect(
        "a_bound_is_compared_and_shown_without_rounding",
        &[
            r#"hexlarge.yaml:1:8-26 bounds: 0x8000000000000000 is too large, the maximum is 9223372036854775807"#,
            r#"large.yaml:1:8-27 bounds: 9223372036854775808 is too large, the maximum is 9223372036854775807"#,
            r#"large.yaml:2:10-101 bounds: 1.50000000000000000000000000000000000000000000000000000000000000000000000000000000000000001 is too large, the maximum is 1.5"#,
            r#"large.yaml:3:7-38 bounds: 1000000000000000000000000000001 is too large, the maximum is 1000000000000000000000000000000"#,
            r#"large.yaml:4:7-9 bounds: -0 is too small, it must be greater than 0"#,
            r#"small.yaml:1:8-10 bounds: -3 is too small, the minimum is -2"#,
            r#"small.yaml:2:10-32 bounds: -1.5000000000000000001 is too small, the minimum is -1.5"#,
            r#"small.yaml:3:7-14 bounds: -1.1e50 is too small, the minimum is -1e50"#,
            r#"small.yaml:4:7-10 bounds: 0e9 is too small, it must be greater than 0"#,
        ],
    );
    expect(
        "a_number_without_an_end_breaks_a_bound",
        &[
            r#"exponent.yaml:1:10-18 bounds: 1e999999 is too large, the maximum is 1.5"#,
            r#"exponent.yaml:2:7-30 bounds: -1e99999999999999999999 is too small, the minimum is -1e50"#,
            r#"large.yaml:1:10-14 bounds: .inf is too large, the maximum is 1.5"#,
            r#"large.yaml:2:7-12 bounds: +.INF is too large, the maximum is 1000000000000000000000000000000"#,
            r#"small.yaml:1:10-15 bounds: -.inf is too small, the minimum is -1.5"#,
            r#"small.yaml:2:7-12 bounds: -.Inf is too small, the minimum is -1e50"#,
        ],
    );
    expect(
        "an_allowed_number_has_many_forms",
        &[
            r#"f.yaml:1:8-9 unknown-value: unknown value "3", expected 1, 2.5, 3 or true"#,
            r#"g.yaml:1:8-11 unknown-value: unknown value "1", expected 1, 2.5, 3 or true"#,
            r#"h.yaml:1:8-14 unknown-value: unknown value "true", expected 1, 2.5, 3 or true"#,
        ],
    );
    expect(
        "a_document_reads_tags_and_exact_bounds",
        &[
            r#"a.yaml:1:4-24 bounds: 18446744073709551616 is too large, the maximum is 18446744073709551615"#,
            r#"a.yaml:2:4-8 bounds: 0.12 is too large, the maximum is 0.11"#,
            r#"a.yaml:3:4-5 bounds: 1 is too small, the minimum is .inf"#,
        ],
    );
    expect(
        "a_tag_can_stand_one_line_above_its_text",
        &[r#"texts.yaml:2:3-4 wrong-type: expected an integer but found "5""#],
    );
}

#[test]
fn every_part_of_all_of_counts() {
    expect(
        "a_value_fits_every_part_of_all_of",
        &[
            r#"first.yaml:1:7-9 bounds: expected at least 3 characters but found 2"#,
            r#"first.yaml:1:7-9 pattern: "xb" does not match the pattern ^a"#,
            r#"first.yaml:2:9-10 bounds: 4 is too small, the minimum is 5"#,
            r#"first.yaml:3:9-10 unknown-value: unknown value "r", expected s or t"#,
            r#"first.yaml:4:1-5 bounds: expected at least 2 entries but found 1"#,
            r#"second.yaml:1:7-12 bounds: expected at most 4 characters but found 5"#,
            r#"second.yaml:1:7-12 pattern: "axxxx" does not match the pattern b$"#,
            r#"second.yaml:2:9-11 bounds: 10 is too large, the maximum is 7"#,
            r#"second.yaml:2:9-11 bounds: 10 is too large, the maximum is 9"#,
            r#"second.yaml:3:9-10 unknown-value: unknown value "t", expected r or s"#,
            r#"second.yaml:4:1-5 bounds: expected at most 3 entries but found 4"#,
        ],
    );
}
