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

#[allow(dead_code)]
mod client;

use std::process::Command;

use client::Project;

#[test]
#[ignore = "the stage neovim starts a real Neovim"]
fn neovim_shows_findings_completes_and_jumps() {
    let project = Project::new(&[
        (
            "menu.yaml",
            "dishes:\n  soup:\n    minutes: 20\n  stew:\n    hot: true\n",
        ),
        ("weeks/one.yaml", "# é🥞\nmonday:\n  é: 1\ncook: Adda\n"),
        ("other.yaml", "a: [\n"),
        ("empty/nvim/init.lua", ""),
    ]);
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/neovim.lua");
    let output = Command::new("nvim")
        .args(["--headless", "--clean", "-l", script])
        .env("MENU", client::program())
        .env("PROJECT", project.path(""))
        .envs(
            ["CONFIG", "DATA", "STATE", "CACHE"]
                .map(|name| (format!("XDG_{name}_HOME"), project.path("empty"))),
        )
        .output()
        .expect("starting Neovim");
    let shown = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let expected = [
        "2:1-7 the value is no string, write a text, in quotes when it looks like a number",
        "4:7-11 the guest \"Adda\" is unknown, the guests are Ada, write Ada",
        "after the repair: 0",
        "completion: soup stew",
        "completion after a wrong line below: course: Place in the meal, hot: Served hot, minutes: Time to cook the dish",
        "jump: menu.yaml line 4 column 3",
        "clients of a foreign file: 0",
        "the server ended with 0",
    ];
    assert_eq!(
        shown.replace('\r', "").trim().lines().collect::<Vec<_>>(),
        expected
    );
}
