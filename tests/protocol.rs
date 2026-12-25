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

mod client;

use std::time::Duration;

use client::{Client, Project};
use serde_json::{json, Value};

const MENU: &str = "dishes:\n  soup:\n    minutes: 20\n  stew:\n    hot: true\n";

#[test]
fn a_wrong_key_is_marked_in_the_units_of_the_client() {
    let project = Project::new(&[]);
    for (encodings, start) in [
        (json!(["utf-8", "utf-16"]), 20),
        (json!(["utf-16"]), 17),
        (Value::Null, 17),
    ] {
        let mut client = Client::start(&project, &encodings);
        client.open("menu.yaml", "dishes: { é🥞: { minuts: 20 } }\n");
        let report = client.report("menu.yaml");
        let found = &report["diagnostics"][0];
        assert_eq!(
            found["range"]["start"],
            json!({ "line": 0, "character": start }),
            "{encodings}"
        );
        assert_eq!(
            found["range"]["end"],
            json!({ "line": 0, "character": start + 6 }),
            "{encodings}"
        );
        assert_eq!(found["code"], "unknown-key");
        assert_eq!(found["source"], "menu");
        assert_eq!(found["severity"], 1);
        assert_eq!(report["version"], 1);
        client.end();
    }
}

#[test]
fn a_repaired_file_loses_its_finding() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("menu.yaml", "dishs: {}\n");
    assert_eq!(client.messages("menu.yaml").len(), 2);
    client.change("menu.yaml", 2, "dishes:\n  soup:\n    minuts: 1\n");
    client.change("menu.yaml", 3, MENU);
    let report = client.report("menu.yaml");
    assert_eq!(
        (&report["version"], &report["diagnostics"]),
        (&json!(3), &json!([]))
    );
    client.end();
}

#[test]
fn a_change_in_one_file_is_reported_in_the_other_open_files() {
    let project = Project::new(&[
        ("menu.yaml", MENU),
        ("weeks/one.yaml", ""),
        ("weeks/two words.yaml", ""),
    ]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("weeks/two words.yaml", "monday: stew\ncook: Ada\n");
    assert_eq!(
        client.messages("weeks/two words.yaml"),
        Vec::<String>::new()
    );

    client.open("menu.yaml", "dishes:\n  soup: {}\n");
    assert_eq!(client.messages("menu.yaml"), Vec::<String>::new());
    assert_eq!(
        client.messages("weeks/two words.yaml"),
        [r#"0:8-12 unknown dish "stew", expected soup"#]
    );

    client.close("menu.yaml");
    assert_eq!(client.messages("menu.yaml"), Vec::<String>::new());
    assert_eq!(
        client.messages("weeks/two words.yaml"),
        Vec::<String>::new()
    );
    client.end();
}

#[test]
fn two_projects_keep_their_names_apart() {
    let project = Project::new(&[
        ("a/menu.yaml", MENU),
        ("b/menu.yaml", "dishes:\n  tea: {}\n"),
    ]);
    let mut client = Client::start_with_roots(&project, &json!(["utf-8"]), &["a"]);
    client.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "removed": [], "added": [{ "uri": client.uri("b"), "name": "b" }] } }),
    );
    client.open("b/weeks/one.yaml", "monday: soup\n");
    assert_eq!(
        client.messages("b/weeks/one.yaml"),
        [r#"0:8-12 unknown dish "soup", expected tea"#]
    );
    client.open("a/weeks/one.yaml", "monday: soup\n");
    assert_eq!(client.messages("a/weeks/one.yaml"), Vec::<String>::new());
    client.end();
}

#[test]
fn a_broken_file_keeps_its_older_findings_and_names() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("menu.yaml", "dishes:\n  soup:\n    hot: yes\n  stew: {}\n");
    assert_eq!(client.messages("menu.yaml").len(), 1);
    client.open("weeks/one.yaml", "monday: soup\n");
    assert_eq!(client.messages("weeks/one.yaml"), Vec::<String>::new());
    client.change(
        "menu.yaml",
        2,
        "dishes:\n  tea: { hot: tr\n  soup:\n    hot: yes\n  stew: {}\n",
    );
    let messages = client.messages("menu.yaml");
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert_eq!(messages[1], "3:9-12 expected true or false but found yes");
    assert_eq!(
        client.quiet_for(Duration::from_millis(200)),
        Vec::<Value>::new()
    );
    client.end();
}

#[test]
fn a_completion_offers_keys_values_and_names_without_braces() {
    let project = Project::new(&[("menu.yaml", MENU)]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    let mut offers = |file: &str, text: &str, line: u64, character: u64| {
        client.open(file, text);
        let answer = client.ask("textDocument/completion", file, line, character);
        client.close(file);
        let items = answer.as_array().expect("a list of offers").clone();
        items
            .iter()
            .map(|item| {
                let range = &item["textEdit"]["range"];
                let inserted = item["textEdit"]["newText"].to_string();
                assert!(!inserted.contains(['{', '[']), "{inserted}");
                format!(
                    "{}-{} {:?} {}",
                    range["start"]["character"],
                    range["end"]["character"],
                    item["textEdit"]["newText"].as_str().unwrap_or_default(),
                    item["detail"].as_str().unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        offers(
            "menu.yaml",
            "dishes:\n  soup:\n    minutes: 1\n    co\n",
            3,
            6
        ),
        [
            "4-6 \"course: \" Place in the meal",
            "4-6 \"hot: \" Served hot"
        ]
    );
    assert_eq!(
        offers(
            "menu.yaml",
            "dishes:\n  soup:\n    hott: true\n    minutes: 1\n",
            2,
            5
        ),
        ["4-8 \"course\" Place in the meal", "4-8 \"hot\" Served hot"]
    );
    assert_eq!(
        offers(
            "menu.yaml",
            "dishes: { soup: { course: s } }\nbroken: [ }\n",
            0,
            27
        ),
        [
            "26-27 \"dessert\" ",
            "26-27 \"main\" ",
            "26-27 \"starter\" "
        ]
    );
    assert_eq!(
        offers("menu.yaml", "dishes: { soup: { hot:  } }\n", 0, 23),
        ["23-23 \"false\" ", "23-23 \"true\" "]
    );
    assert_eq!(
        offers("weeks/one.yaml", "monday: \n", 0, 8),
        ["8-8 \"soup\" ", "8-8 \"stew\" "]
    );
    assert_eq!(offers("weeks/one.yaml", "cook: \n", 0, 6), ["6-6 \"Ada\" "]);
    assert_eq!(offers("weeks/one.yaml", "\n", 0, 0).len(), 2);
    assert_eq!(
        offers("menu.yaml", "\n", 0, 0),
        ["0-0 \"dishes: \" All dishes by their name"]
    );
    client.end();
}

#[test]
fn a_jump_reaches_the_definition_in_another_file() {
    let project = Project::new(&[("menu.yaml", MENU)]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("weeks/one.yaml", "monday: stew\n");
    let answer = client.ask("textDocument/definition", "weeks/one.yaml", 0, 9);
    let range =
        json!({ "start": { "line": 3, "character": 2 }, "end": { "line": 3, "character": 6 } });
    assert_eq!(
        answer,
        json!([{ "uri": client.uri("menu.yaml"), "range": range }])
    );
    client.change("weeks/one.yaml", 2, "cook: [\nmonday: stew\n");
    client.change("weeks/one.yaml", 3, "\nmonday: stew\nx: [\n");
    assert_eq!(
        client.ask("textDocument/definition", "weeks/one.yaml", 0, 0),
        json!([])
    );
    client.end();
}

#[test]
fn a_message_about_another_file_names_that_file_on_the_first_line() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("menu.yaml", "dishes:\n  truffle: {}\n");
    client.wait_until(
        "menu.yaml",
        &["0:0-0 /prices.yaml:2:1: the price of truffle is old"],
    );
    client.change("menu.yaml", 2, "dishes:\n  soup: {}\n  saffron: {}\n");
    client.wait_until(
        "menu.yaml",
        &[
            "0:0-0 /prices.yaml:3:1: saffron is sold out",
            "0:0-0 /prices.yaml:2:1: the price of truffle is old",
        ],
    );
    client.end();
}

#[test]
fn a_slow_check_runs_after_opening_and_saving() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("menu.yaml", "dishes:\n  slow: {}\n");
    assert_eq!(client.messages("menu.yaml"), Vec::<String>::new());
    client.change("menu.yaml", 2, "dishes:\n  caviar: {}\n");
    client.save("menu.yaml");
    client.wait_until("menu.yaml", &["1:0-1 caviar has no price"]);
    client.change("menu.yaml", 3, "dishes:\n  soup: {}\n  caviar: {}\n");
    client.wait_until("menu.yaml", &["2:0-1 caviar has no price"]);
    assert_eq!(
        client.quiet_for(Duration::from_millis(600)),
        Vec::<Value>::new()
    );

    client.change("menu.yaml", 4, "dishes:\n  noprices: {}\n");
    client.save("menu.yaml");
    client.wait_until(
        "menu.yaml",
        &["0:0-0 lint failed: starting the program prices"],
    );
    client.end();
}

fn client_that_shows_progress(project: &Project) -> Client {
    let capabilities = json!({
        "general": { "positionEncodings": ["utf-8"] },
        "window": { "workDoneProgress": true },
    });
    Client::start_with(project, &capabilities, &[""])
}

fn kinds_of(messages: &[Value]) -> Vec<String> {
    let kind = |message: &Value| match message["method"].as_str() {
        Some("textDocument/publishDiagnostics") => {
            let findings = message["params"]["diagnostics"].as_array().map(Vec::len);
            format!("{} findings", findings.unwrap_or_default())
        }
        Some("$/progress") => message["params"]["value"]["kind"].to_string(),
        Some(method) => method.to_string(),
        None => "answer".to_string(),
    };
    messages.iter().map(kind).collect()
}

#[test]
fn the_progress_of_a_check_begins_before_the_next_answer_and_ends_after_its_findings() {
    let project = Project::new(&[]);
    let mut client = client_that_shows_progress(&project);
    client.open("menu.yaml", "dishes:\n  slow: {}\n  caviar: {}\n");
    client.send_request("textDocument/completion", client.at("menu.yaml", 0, 0));
    let messages = client.messages_before_the_end_of_the_progress();
    assert_eq!(
        kinds_of(&messages),
        [
            "window/workDoneProgress/create",
            "\"begin\"",
            "answer",
            "0 findings",
            "1 findings"
        ]
    );
    let token = &messages[0]["params"]["token"];
    assert_eq!(&messages[1]["params"]["token"], token);
    assert!(messages[1]["params"]["value"]["title"].is_string());

    client.save("menu.yaml");
    let messages = client.messages_before_the_end_of_the_progress();
    assert_eq!(
        kinds_of(&messages),
        ["window/workDoneProgress/create", "\"begin\""]
    );
    assert_ne!(&messages[0]["params"]["token"], token);
    client.end();
}

#[test]
fn a_panic_of_the_tool_is_a_finding_and_ends_the_progress() {
    let project = Project::new(&[]);
    let mut client = client_that_shows_progress(&project);
    client.open("menu.yaml", "dishes:\n  explodes: {}\n");
    let messages = client.messages_before_the_end_of_the_progress();
    assert_eq!(kinds_of(&messages).last(), Some(&"1 findings".to_string()));
    let finding = &messages[messages.len() - 1]["params"]["diagnostics"][0];
    assert_eq!(
        finding["message"],
        "lint failed: the tool stopped with a panic: the pan exploded"
    );
    client.end();
}

#[test]
fn a_place_before_the_first_line_is_a_finding_and_the_server_lives() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("menu.yaml", "dishes:\n  nowhere: {}\n");
    client.wait_until(
        "menu.yaml",
        &["0:0-0 lint failed: the tool answered the place 0:1-1, lines and columns start with 1"],
    );
    client.end();
}

#[test]
fn a_failed_question_for_the_kind_belongs_to_a_progress() {
    let project = Project::new(&[]);
    let mut client = client_that_shows_progress(&project);
    client.open("other.yaml", "nocopies: 1\n");
    let messages = client.messages_before_the_end_of_the_progress();
    assert_eq!(
        kinds_of(&messages),
        ["window/workDoneProgress/create", "\"begin\"", "1 findings"]
    );
    client.end();
}

#[test]
fn a_foreign_file_starts_no_progress() {
    let project = Project::new(&[]);
    let mut client = client_that_shows_progress(&project);
    client.open("other.yaml", "a: 1\n");
    client.save("other.yaml");
    assert_eq!(
        client.quiet_for(Duration::from_millis(200)),
        Vec::<Value>::new()
    );
    client.end();
}

#[test]
fn a_canceled_request_gets_no_answer_of_the_server() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("menu.yaml", "dishes:\n  busy: {}\n");
    client.send_request("textDocument/completion", client.at("menu.yaml", 0, 0));
    let first = client.send_request("textDocument/completion", client.at("menu.yaml", 0, 0));
    let second = client.send_request("textDocument/completion", client.at("menu.yaml", 0, 0));
    client.notify("$/cancelRequest", json!({ "id": first }));
    client.notify("$/cancelRequest", json!({ "id": 999 }));
    assert_eq!(client.response(first)["error"]["code"], -32800);
    assert!(client.response(second)["result"].is_array());
    client.end();
}

#[test]
fn an_action_opens_the_source_of_a_copy() {
    let project = Project::new(&[("menu.yaml", MENU)]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("menu.yaml.copy", MENU);
    assert_eq!(
        client.messages("menu.yaml.copy"),
        ["0:0-0 this file is a copy, change menu.yaml"]
    );
    let document = json!({ "textDocument": { "uri": client.uri("menu.yaml.copy") } });
    let id = client.send_request("textDocument/codeAction", document);
    let actions = client.response(id)["result"].clone();
    assert_eq!(actions.as_array().map(Vec::len), Some(2));
    let id = client.send_request("workspace/executeCommand", actions[0]["command"].clone());
    client.response(id);
    let shown = client.wait(|message| message["method"] == "window/showDocument");
    assert_eq!(shown["params"]["uri"], client.uri("menu.yaml"));
    assert_eq!(
        shown["params"]["selection"]["start"],
        json!({ "line": 1, "character": 2 })
    );
    let id = client.send_request("workspace/executeCommand", actions[1]["command"].clone());
    client.response(id);
    let said = client.wait(|message| message["method"] == "window/showMessage");
    assert_eq!(said["params"]["message"], "the copy has no source");
    client.end();
}

#[test]
fn a_foreign_file_and_a_wrong_message_change_nothing() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("other.yaml", "a: [\n");
    client.change("menu.yaml", 2, "a: 1\n");
    client.close("menu.yaml");
    client.save("menu.yaml");
    client.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": "untitled:1", "text": "a" } }),
    );
    assert_eq!(
        client.quiet_for(Duration::from_millis(200)),
        Vec::<Value>::new()
    );
    for method in ["didOpen", "didChange", "didSave", "didClose"] {
        client.notify(&format!("textDocument/{method}"), json!([1]));
        let log = client.wait(|message| message["method"] == "window/logMessage");
        assert_eq!(
            log["params"]["message"],
            format!("the message textDocument/{method} is incomplete, the server ignores it")
        );
    }
    let position = client.at("other.yaml", 0, 0);
    let id = client.send_request("textDocument/completion", position);
    assert_eq!(client.response(id)["result"], json!([]));
    let id = client.send_request("textDocument/hover", json!({}));
    assert_eq!(client.response(id)["error"]["code"], -32601);
    client.end();
}

#[test]
fn the_exit_code_tells_how_the_server_ended() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    let id = client.send_request("shutdown", Value::Null);
    assert_eq!(client.response(id)["result"], Value::Null);
    let id = client.send_request("textDocument/completion", json!({}));
    assert_eq!(client.response(id)["error"]["code"], -32600);
    client.notify("exit", Value::Null);
    assert_eq!(client.exit_code(), Some(0));

    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.notify("exit", Value::Null);
    assert_eq!(client.exit_code(), Some(1));

    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.hang_up();
    assert_eq!(client.exit_code(), Some(1));
}

#[test]
fn the_command_check_prints_the_messages_of_the_server() {
    let project = Project::new(&[("menu.yaml", MENU), ("weeks/one.yaml", "monday: stw\n")]);
    let output = std::process::Command::new(client::program())
        .args(["check", &project.path("")])
        .output()
        .expect("starting the example menu");
    let expected = format!(
        "{}:1:9: unknown dish \"stw\", did you mean \"stew\"?\n",
        project.path("weeks/one.yaml")
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn the_command_check_joins_the_findings_of_the_schema_and_of_the_tool_like_the_server() {
    let menu = "dishes:\n  soup:\n    minuts: 20\n  caviar: {}\n";
    let week = "cook: Ada # noguests\nmonday: 5\n";
    let project = Project::new(&[("menu.yaml", menu), ("weeks/one.yaml", week)]);
    let output = std::process::Command::new(client::program())
        .args(["check", &project.path("")])
        .output()
        .expect("starting the example menu");
    let printed = String::from_utf8_lossy(&output.stdout).to_string();
    let lines: Vec<&str> = printed.lines().collect();
    let [wrong_key, no_price, failed_names, wrong_dish] = lines[..] else {
        panic!("4 lines are expected, the command printed:\n{printed}");
    };
    assert!(wrong_key.starts_with(&format!("{}:3:5: ", project.path("menu.yaml"))));
    assert_eq!(
        no_price,
        format!(
            "{}:4:1: warning: caviar has no price",
            project.path("menu.yaml")
        )
    );
    assert_eq!(
        failed_names,
        format!(
            "{}:1:1: lint failed: reading the list of guests",
            project.path("weeks/one.yaml")
        )
    );
    assert!(wrong_dish.starts_with(&format!("{}:2:9: ", project.path("weeks/one.yaml"))));
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn only_an_error_fails_the_command_check() {
    for (menu, line, code) in [
        (
            "dishes:\n  caviar: {}\n",
            "2:1: warning: caviar has no price",
            0,
        ),
        (
            "dishes:\n  lobster: {}\n",
            "2:1: info: the price of lobster changes every day",
            0,
        ),
        (
            "dishes:\n  noprices: {}\n",
            "1:1: lint failed: starting the program prices",
            1,
        ),
    ] {
        let project = Project::new(&[("menu.yaml", menu)]);
        let output = std::process::Command::new(client::program())
            .args(["check", &project.path("")])
            .output()
            .expect("starting the example menu");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            format!("{}:{line}\n", project.path("menu.yaml"))
        );
        assert_eq!(output.status.code(), Some(code), "{line}");
    }
}

#[test]
fn two_stars_find_a_file_in_every_directory() {
    let project = Project::new(&[
        ("shop.yaml", "caviar\n"),
        ("a/b/shop.yaml", "caviar\n"),
        (".hidden/shop.yaml", "caviar\n"),
        ("target/CACHEDIR.TAG", ""),
        ("target/shop.yaml", "caviar\n"),
    ]);
    std::os::unix::fs::symlink(project.path(""), project.path("a/loop")).expect("linking");
    let output = std::process::Command::new(client::program())
        .args(["check", &project.path("")])
        .output()
        .expect("starting the example menu");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        ["a/b/shop.yaml", "shop.yaml"]
            .map(|file| format!("{}:1:1: warning: caviar has no price\n", project.path(file)))
            .concat()
    );

    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("a/b/shop.yaml", "caviar\n");
    client.wait_until("a/b/shop.yaml", &["0:0-1 caviar has no price"]);
    client.end();
}

fn printed_by_check(directory: &str) -> (String, Option<i32>) {
    let output = std::process::Command::new(client::program())
        .args(["check", directory])
        .output()
        .expect("starting the example menu");
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        output.status.code(),
    )
}

#[test]
fn two_stars_also_stand_for_the_directories_above_the_root() {
    let project = Project::new(&[
        ("stall/goods.yaml", "caviar\n"),
        ("stall/north/goods.yaml", "caviar\n"),
        ("weeks/one.yaml", "monday: stw\n"),
    ]);
    let found = format!(
        "{}:1:1: warning: caviar has no price\n",
        project.path("stall/goods.yaml")
    );
    assert_eq!(
        printed_by_check(&project.path("stall")),
        (found.clone(), Some(0))
    );

    let stall = project.path("stall");
    for spelling in [
        &format!("{stall}/"),
        &format!("{stall}//"),
        &format!("{stall}/."),
        &format!("{stall}/north/.."),
        "..",
        "../",
        "./..",
        "../../stall",
    ] {
        let output = std::process::Command::new(client::program())
            .args(["check", spelling])
            .current_dir(project.path("stall/north"))
            .output()
            .expect("starting the example menu");
        assert_eq!(String::from_utf8_lossy(&output.stdout), found, "{spelling}");
    }

    let mut client = Client::start_with_roots(&project, &json!(["utf-8"]), &["stall"]);
    client.open("stall/goods.yaml", "caviar\n");
    client.wait_until("stall/goods.yaml", &["0:0-1 caviar has no price"]);
    client.end();

    let mut client = Client::start_with_roots(&project, &json!(["utf-8"]), &["weeks"]);
    client.open("weeks/one.yaml", "monday: stw\n");
    assert_eq!(
        client.quiet_for(Duration::from_millis(200)),
        Vec::<Value>::new(),
        "a pattern without two stars starts at the root"
    );
    client.end();
}

#[test]
fn an_empty_start_directory_is_refused() {
    let output = std::process::Command::new(client::program())
        .args(["check", ""])
        .output()
        .expect("starting the example menu");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "menu check: invalid start directory \"\", expected a path such as ./shop: cannot make an empty path absolute\n"
    );
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn a_directory_without_a_file_to_check_gives_a_warning_on_the_command_line() {
    let project = Project::new(&[
        ("stall/prices.txt", ""),
        ("weeks/one.yaml", "monday: stw\n"),
    ]);
    std::fs::create_dir(project.path("empty")).expect("creating a directory");
    for root in ["empty", "stall", "weeks"] {
        let root = project.path(root);
        let expected = format!(
            "{root}:1:1: warning: no file to lint, no file matches menu.yaml, weeks/*.yaml, **/shop.yaml or **/stall/goods.yaml\n"
        );
        assert_eq!(printed_by_check(&root), (expected, Some(0)));
    }

    let mut client = Client::start_with_roots(&project, &json!(["utf-8"]), &["empty"]);
    assert_eq!(
        client.quiet_for(Duration::from_millis(200)),
        Vec::<Value>::new(),
        "an editor shows messages only for open files"
    );
    client.open("empty/shop.yaml", "caviar\n");
    client.wait_until("empty/shop.yaml", &["0:0-1 caviar has no price"]);
    client.end();
}

fn set_mode(path: &str, mode: u32) {
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode))
        .expect("changing the permissions");
}

#[test]
fn the_server_reads_no_file_that_no_document_describes() {
    let project = Project::new(&[("locked/shop.yaml", "")]);
    set_mode(&project.path("locked"), 0o000);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("shop.yaml", "bread\n");
    let messages = client.messages("shop.yaml");
    set_mode(&project.path("locked"), 0o755);
    assert_eq!(messages, Vec::<String>::new());
    client.end();
}

#[test]
fn a_directory_that_cannot_be_read_is_a_warning_and_the_rest_is_checked() {
    let project = Project::new(&[
        ("a/shop.yaml", "caviar\n"),
        ("locked/shop.yaml", ""),
        ("menu.yaml", MENU),
        ("weeks/one.yaml", "monday: unknown_dish\n"),
        ("z/shop.yaml", "caviar\n"),
    ]);
    let check = |locked: &str, mode| {
        set_mode(&project.path(locked), mode);
        let output = std::process::Command::new(client::program())
            .args(["check", &project.path("")])
            .output()
            .expect("starting the example menu");
        set_mode(&project.path(locked), 0o755);
        (
            String::from_utf8_lossy(&output.stdout).to_string(),
            output.status.code(),
        )
    };
    let lines = |lines: &[&str]| {
        let lines = lines.iter().map(|line| project.path(line) + "\n");
        lines.collect::<String>()
    };
    let caviar =
        ["a", "z"].map(|shop| format!("{shop}/shop.yaml:1:1: warning: caviar has no price"));
    let unknown = "unknown dish \"unknown_dish\", expected ";
    let locked = "locked:1:1: warning: cannot read this directory: Permission denied (os error 13)";
    for mode in [0o000, 0o444] {
        let (output, code) = check("locked", mode);
        assert!(
            output.starts_with(&lines(&[&caviar[0], locked])),
            "{output}"
        );
        assert!(
            output.contains(&format!("weeks/one.yaml:1:9: warning: {unknown}")),
            "{output}"
        );
        let hint = ", or it may be defined in a directory that cannot be read: ".to_string();
        let end = hint + &lines(&["locked", &caviar[1]]);
        assert!(output.ends_with(&end), "{output}");
        assert_eq!((output.lines().count(), code), (4, Some(0)), "{mode:o}");
        assert_eq!(check("", mode), (String::new(), Some(1)), "{mode:o}");
    }
    let (output, code) = check("locked", 0o755);
    assert!(
        output.contains(&format!("weeks/one.yaml:1:9: {unknown}")),
        "{output}"
    );
    assert!(!output.contains("cannot be read"), "{output}");
    assert_eq!(code, Some(1));
}

#[test]
fn a_file_that_cannot_be_read_is_an_error_and_the_rest_is_checked() {
    let project = Project::new(&[
        ("a/shop.yaml", ""),
        ("menu.yaml", MENU),
        ("weeks/one.yaml", "monday: unknown_dish\n"),
        ("z/shop.yaml", "caviar\n"),
    ]);
    set_mode(&project.path("a/shop.yaml"), 0o000);
    let link = |name: &str, target: &str| {
        std::os::unix::fs::symlink(project.path(target), project.path(name)).expect("linking")
    };
    link("weeks/loop.yaml", "weeks/loop.yaml");
    link("weeks/nowhere.yaml", "weeks/deleted.yaml");
    let output = std::process::Command::new(client::program())
        .args(["check", &project.path("")])
        .output()
        .expect("starting the example menu");
    let text = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = text.lines().collect();
    let expected = [
        "a/shop.yaml:1:1: cannot read this file: Permission denied (os error 13)",
        "weeks/loop.yaml:1:1: cannot read this file: Too many levels of symbolic links (os error 40)",
        "weeks/one.yaml:1:9: warning: unknown dish \"unknown_dish\", expected ",
        "z/shop.yaml:1:1: warning: caviar has no price",
    ]
    .map(|line| project.path(line));
    assert_eq!(lines.len(), expected.len(), "{text}");
    for (line, expected) in lines.iter().zip(&expected) {
        assert!(line.starts_with(expected.as_str()), "{text}");
    }
    let unread = project.path("a/shop.yaml");
    let hint = format!(", or it may be defined in a file that cannot be read: {unread}");
    assert!(lines[2].ends_with(&hint), "{text}");
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn the_editor_shows_a_failed_lint_as_an_error() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("notes.copy", "nocopies\n");
    let report = client.report("notes.copy");
    assert_eq!(report["diagnostics"][0]["severity"], 1);
    client.end();
}

#[test]
fn a_failed_list_of_names_is_reported_and_blames_no_name() {
    let project = Project::new(&[("menu.yaml", MENU)]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("weeks/one.yaml", "cook: Ada # noguests\nmonday: 5\n");
    assert_eq!(
        client.messages("weeks/one.yaml"),
        [
            r#"1:8-9 expected a string but found 5, add quotes: "5""#,
            "0:0-0 lint failed: reading the list of guests"
        ]
    );
    client.change("weeks/one.yaml", 2, "cook: Bob\n");
    assert_eq!(
        client.messages("weeks/one.yaml"),
        [r#"0:6-9 unknown guest "Bob", expected Ada"#]
    );
    client.end();
}

#[test]
fn a_failed_question_for_the_kind_is_reported() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("notes.copy", "nocopies\n");
    assert_eq!(
        client.messages("notes.copy"),
        ["0:0-0 lint failed: reading the list of copies"]
    );
    client.change("notes.copy", 2, "text\n");
    client.save("notes.copy");
    assert_eq!(
        client.messages("notes.copy"),
        ["0:0-0 this file is a copy, change menu.yaml"]
    );
    client.open("notes.txt", "nocopies\n");
    assert_eq!(client.messages("notes.txt").len(), 1);
    client.change("notes.txt", 2, "text\n");
    client.save("notes.txt");
    assert_eq!(client.messages("notes.txt"), Vec::<String>::new());
    client.end();
}

#[test]
fn a_broken_message_gets_an_error_and_the_server_lives() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    for (text, id, code) in [
        (r#"{"id": 7, "method""#, Value::Null, -32700),
        ("[]", Value::Null, -32600),
        (r#"{"jsonrpc": "2.0"}"#, Value::Null, -32600),
        (r#"{"id": 71, "method": 5}"#, json!(71), -32600),
        (r#"{"id": "a", "method": 5}"#, json!("a"), -32600),
    ] {
        client.send_text(text);
        let answer = client.wait(|message| message.get("error").is_some());
        assert_eq!(
            (&answer["id"], &answer["error"]["code"]),
            (&id, &json!(code)),
            "{text}"
        );
    }
    for method in [
        "textDocument/completion",
        "textDocument/definition",
        "textDocument/codeAction",
        "workspace/executeCommand",
    ] {
        let id = client.send_request(method, json!([1]));
        assert_eq!(client.response(id)["error"]["code"], -32602, "{method}");
    }
    client.open("menu.yaml", MENU);
    assert_eq!(client.messages("menu.yaml"), Vec::<String>::new());
    client.end();
}

#[test]
fn a_message_without_an_end_stops_the_server_with_the_reason() {
    let project = Project::new(&[]);
    let start = "menu lsp: reading the next message of the client: ";
    for (bytes, reason) in [
        (
            "Content-Length 5\r\n\r\n{}",
            r#"invalid header "Content-Length 5", expected Content-Length: NUMBER"#,
        ),
        (
            "Content-Length: five\r\n\r\n",
            r#"invalid header "Content-Length: five", expected Content-Length: NUMBER"#,
        ),
        (
            "Content-Type: a\r\n\r\n{}",
            "the message has no header Content-Length",
        ),
        (
            "Content-Length: 99999999999999999\r\n\r\n{}",
            "the message has 99999999999999999 bytes, the server reads at most 67108864 bytes",
        ),
        (
            "Content-Length: 5\r\n\r\n{",
            "the input ended inside a message",
        ),
    ] {
        let mut client = Client::start(&project, &json!(["utf-8"]));
        client.send_raw(bytes);
        client.hang_up();
        assert_eq!(client.last_words(), format!("{start}{reason}\n"));
    }
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.hang_up();
    assert_eq!(
        client.last_words(),
        "menu lsp: the client closed the connection without the message exit\n"
    );
}

#[test]
fn many_wrong_lines_are_reported_quickly() {
    one_attempt_is_fast_enough(24, || {
        (time_of_two_reports(1_000), time_of_two_reports(8_000))
    });
}

fn one_attempt_is_fast_enough(most: u32, attempt: impl Fn() -> (Duration, Duration)) {
    let mut times = Vec::new();
    for _ in 0..5 {
        let (expected, measured) = attempt();
        if measured < expected * most {
            return;
        }
        times.push((expected, measured));
    }
    panic!("each attempt took more than {most} times the expected time: {times:?}");
}

fn time_of_two_reports(lines: usize) -> Duration {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    let text: String = (0..lines)
        .map(|number| format!("  dish{number}:\n    minuts: 1\n"))
        .collect();
    let start = std::time::Instant::now();
    client.open("menu.yaml", &format!("dishes:\n{text}"));
    assert_eq!(client.messages("menu.yaml").len(), lines);
    client.change("menu.yaml", 2, &format!("dishes:\n{text}  broken: [\n"));
    assert_eq!(client.messages("menu.yaml").len(), lines + 1);
    let time = start.elapsed();
    client.end();
    time
}

#[test]
fn a_version_that_a_newer_one_replaced_is_never_read() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    let start = std::time::Instant::now();
    client.open("menu.yaml", "dishes:\n  busy: {}\n");
    for version in 2..=200 {
        client.change(
            "menu.yaml",
            version,
            &format!("dishes:\n  busy: {{}}\nwrong{version}: 1\n"),
        );
    }
    loop {
        let report = client.report("menu.yaml");
        if report["version"] == 200 {
            let message = report["diagnostics"][0]["message"].as_str();
            assert!(message.is_some_and(|text| text.contains("wrong200")));
            break;
        }
    }
    assert!(start.elapsed() < Duration::from_secs(10));
    client.end();
}

#[test]
fn a_report_appears_during_constant_typing() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("menu.yaml", MENU);
    client.messages("menu.yaml");
    for version in 2..=60 {
        client.change(
            "menu.yaml",
            version,
            &format!("dishes: {{}}\nwrong{version}: 1\n"),
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let reports = client.quiet_for(Duration::ZERO);
    assert!(reports.len() > 3, "{} reports", reports.len());
    client.end();
}

#[test]
fn the_last_change_of_a_message_counts() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("menu.yaml", MENU);
    client.messages("menu.yaml");
    let document = json!({ "uri": client.uri("menu.yaml"), "version": 2 });
    let changes = json!([{ "text": "first: 1\n" }, { "text": "dishes: {}\nlast: 1\n" }]);
    client.notify(
        "textDocument/didChange",
        json!({ "textDocument": document, "contentChanges": changes }),
    );
    assert_eq!(
        client.messages("menu.yaml"),
        [r#"1:0-4 unknown key "last", expected dishes"#]
    );
    client.end();
}

#[test]
fn the_nearest_root_owns_a_file_until_the_root_is_removed() {
    let project = Project::new(&[
        ("menu.yaml", "dishes:\n  tea: {}\n"),
        ("weeks/one.yaml", ""),
        ("weeks/menu.yaml", MENU),
        ("weeks/weeks/two.yaml", ""),
    ]);
    let mut client = Client::start_with_roots(&project, &json!(["utf-8"]), &["", "weeks"]);
    client.open("weeks/weeks/two.yaml", "monday: stew\n");
    assert_eq!(
        client.messages("weeks/weeks/two.yaml"),
        Vec::<String>::new()
    );
    client.open("weeks/one.yaml", "monday: stew\n");
    assert_eq!(
        client.quiet_for(Duration::from_millis(200)),
        Vec::<Value>::new()
    );

    client.change("weeks/weeks/two.yaml", 2, "monday: tea\n");
    assert_eq!(client.messages("weeks/weeks/two.yaml").len(), 1);
    let folder = json!([{ "uri": client.uri("weeks"), "name": "weeks" }]);
    client.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "removed": folder, "added": [] } }),
    );
    assert_eq!(
        client.messages("weeks/weeks/two.yaml"),
        Vec::<String>::new()
    );
    assert_eq!(
        client.messages("weeks/one.yaml"),
        [r#"0:8-12 unknown dish "stew", did you mean "tea"?"#]
    );

    client.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "removed": [], "added": folder } }),
    );
    assert_eq!(client.messages("weeks/one.yaml"), Vec::<String>::new());
    assert_eq!(client.messages("weeks/weeks/two.yaml").len(), 1);
    client.end();
}

#[test]
fn a_project_that_cannot_be_read_names_the_file() {
    use std::os::unix::fs::PermissionsExt;

    let project = Project::new(&[("menu.yaml", MENU), ("weeks/one.yaml", "")]);
    let menu = project.path("menu.yaml");
    std::fs::set_permissions(&menu, std::fs::Permissions::from_mode(0o000))
        .expect("locking the file");
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("weeks/one.yaml", "monday: stew\n");
    let root = project.path("");
    assert_eq!(
        client.messages("weeks/one.yaml"),
        [format!(
            "0:0-0 lint failed: reading the files of the project {root:?}: reading {menu:?}: Permission denied (os error 13)"
        )]
    );
    client.end();

    let output = std::process::Command::new(client::program())
        .args(["check", &root])
        .output()
        .expect("starting the example menu");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{menu}:1:1: cannot read this file: Permission denied (os error 13)\n")
    );
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn the_command_check_knows_the_names_of_the_tool() {
    let project = Project::new(&[
        ("weeks/one.yaml", "cook: Ada\n"),
        ("weeks/two.yaml", "cook: Bob\n"),
    ]);
    let output = std::process::Command::new(client::program())
        .args(["check", &project.path("")])
        .output()
        .expect("starting the example menu");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "{}:1:7: unknown guest \"Bob\", expected Ada\n",
            project.path("weeks/two.yaml")
        )
    );
}

#[test]
fn a_file_without_a_root_finds_its_project_by_its_name() {
    let project = Project::new(&[("menu.yaml", MENU)]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("weeks/one.yaml", "monday: stew\n");
    client.open("weeks/deep/weeks/two.yaml", "monday: stew\n");
    assert_eq!(client.messages("weeks/one.yaml"), Vec::<String>::new());
    let folder = json!([{ "uri": format!("{}/", client.uri("")), "name": "all" }]);
    client.notify(
        "workspace/didChangeWorkspaceFolders",
        json!({ "event": { "removed": folder, "added": [] } }),
    );
    assert_eq!(
        client.messages("weeks/deep/weeks/two.yaml"),
        [r#"0:8-12 unknown dish "stew", no dish is defined"#]
    );
    client.change("weeks/one.yaml", 2, "monday: tea\n");
    assert_eq!(client.messages("weeks/one.yaml").len(), 1);
    client.end();
}

#[test]
fn a_request_with_a_wrong_id_gets_an_error() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    for (written, answered) in [
        ("2147483648", json!(2_147_483_648_i64)),
        ("5000000000", json!(5_000_000_000_i64)),
        ("1.5", json!(1.5)),
        ("[7]", Value::Null),
    ] {
        client.send_text(&format!(
            r#"{{"jsonrpc": "2.0", "id": {written}, "method": "textDocument/completion"}}"#
        ));
        let answer = client.wait(|message| message.get("error").is_some());
        assert_eq!(answer["id"], answered);
        assert_eq!(answer["error"]["code"], -32600);
        assert_eq!(
            answer["error"]["message"],
            format!(
                "invalid id {written}, expected a string or an integer from -2147483648 to 2147483647"
            )
        );
    }
    client.end();
}

#[test]
fn a_message_with_too_many_values_is_refused() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    let values = "1,".repeat(1_000_001);
    for (text, id) in [
        (
            format!(r#"{{"jsonrpc": "2.0", "id": 7, "method": "x", "params": [{values}1]}}"#),
            json!(7),
        ),
        (
            format!(
                r#"{{"params": {{"id": 8, "a": [{values}1]}}, "method": "id", "id" : "b,}}" }}"#
            ),
            json!("b,}"),
        ),
        (
            format!(r#"{{"method": "x", "id": [{values}1]}}"#),
            Value::Null,
        ),
        (format!("[{values}1]"), Value::Null),
    ] {
        client.send_text(&text);
        let answer = client.wait(|message| message.get("error").is_some());
        assert_eq!(answer["id"], id);
        assert_eq!(
            answer["error"]["message"],
            "the message has more than 1000000 values"
        );
    }
    client.open("menu.yaml", &format!("# {values}\n{MENU}"));
    assert_eq!(client.messages("menu.yaml"), Vec::<String>::new());
    client.end();
}

#[test]
fn a_closed_output_ends_the_server_with_the_reason() {
    let project = Project::new(&[]);
    for text in [r#"{"jsonrpc": "2.0", "id": 9, "method": "x"}"#, "{"] {
        let mut client = Client::start(&project, &json!(["utf-8"]));
        client.close_output();
        client.repeat_until_the_server_ends(text);
        assert_eq!(
            client.last_words(),
            "menu lsp: writing to the client: Broken pipe (os error 32)\n"
        );
    }
}

#[test]
fn many_findings_in_one_line_are_reported_quickly() {
    one_attempt_is_fast_enough(4, || {
        (time_of_report(6_000, "\n  "), time_of_report(6_000, " "))
    });
}

fn time_of_report(findings: usize, between: &str) -> Duration {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-16"]));
    let dishes: String = (0..findings)
        .map(|number| format!("é{number}: {{ minuts: 1 }},{between}"))
        .collect();
    let start = std::time::Instant::now();
    client.open("menu.yaml", &format!("dishes: {{ {dishes} }}\n"));
    assert_eq!(client.messages("menu.yaml").len(), findings);
    let time = start.elapsed();
    client.end();
    time
}

#[test]
fn a_lone_carriage_return_ends_a_line() {
    let project = Project::new(&[]);
    let mut client = Client::start(&project, &json!(["utf-8"]));
    client.open("menu.yaml", "dishes: {}\rwrong: 1\r");
    assert_eq!(
        client.messages("menu.yaml"),
        [r#"1:0-5 unknown key "wrong", expected dishes"#]
    );
    client.end();
}
