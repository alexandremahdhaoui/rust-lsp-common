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

mod embedded_documents;
mod project_directory;

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use embedded_documents::EmbeddedDocuments;
use project_directory::ProjectDirectory;
use rust_lsp_common::controller::LanguageControllerImpl;
use rust_lsp_common::driver::{Action, CallError, ControllerCalls, LspDriver};
use rust_lsp_common::types::document::{
    DescribedBy, Document, FileKind, Finding, Name, Place, Severity, Target,
};
use rust_lsp_common::util::error_chain::error_chain;

const MENU: &str = include_str!("menu.v1.yaml");

struct MenuCalls;

fn line_with(document: &Document, word: &str) -> Option<Place> {
    let line = document.text.lines().position(|line| line.contains(word))?;
    Some(Place {
        line: line + 1,
        column: 1,
        end_column: 2,
    })
}

fn warning(document: &Document, place: Place, rule: &str, message: &str) -> Finding {
    Finding {
        severity: Severity::Warning,
        ..Finding::error(&document.path, place, rule, message.to_string())
    }
}

impl ControllerCalls for MenuCalls {
    fn kind(&self, document: &Document) -> Result<Option<String>, CallError> {
        if line_with(document, "nocopies").is_some() {
            return Err("reading the list of copies".into());
        }
        Ok(document.path.ends_with(".copy").then(|| "copy".to_string()))
    }

    fn check(&self, kind: &str, document: &Document) -> Result<Vec<Finding>, CallError> {
        if let Some(place) = line_with(document, "saffron") {
            return Ok(vec![Finding {
                path: "/prices.yaml".to_string(),
                ..warning(document, place, "price", "saffron is sold out")
            }]);
        }
        if kind != "copy" {
            return Ok(Vec::new());
        }
        Ok(vec![warning(
            document,
            Place::START,
            "copy",
            "this file is a copy, change menu.yaml",
        )])
    }

    fn check_on_save(&self, _kind: &str, document: &Document) -> Result<Vec<Finding>, CallError> {
        if line_with(document, "slow").is_some() {
            std::thread::sleep(Duration::from_millis(400));
        }
        if line_with(document, "noprices").is_some() {
            return Err("starting the program prices".into());
        }
        assert!(
            line_with(document, "explodes").is_none(),
            "the pan exploded"
        );
        if line_with(document, "nowhere").is_some() {
            let place = Place {
                line: 0,
                ..Place::START
            };
            return Ok(vec![warning(document, place, "price", "nobody sells it")]);
        }
        if let Some(place) = line_with(document, "truffle") {
            return Ok(vec![Finding {
                path: "/prices.yaml".to_string(),
                ..warning(document, place, "price", "the price of truffle is old")
            }]);
        }
        let caviar = line_with(document, "caviar")
            .map(|place| warning(document, place, "price", "caviar has no price"));
        let lobster = line_with(document, "lobster").map(|place| Finding {
            severity: Severity::Information,
            ..warning(
                document,
                place,
                "price",
                "the price of lobster changes every day",
            )
        });
        Ok(caviar.into_iter().chain(lobster).collect())
    }

    fn names(&self, _kind: &str, document: &Document) -> Result<Vec<Name>, CallError> {
        if line_with(document, "busy").is_some() {
            std::thread::sleep(Duration::from_millis(400));
        }
        if line_with(document, "noguests").is_some() {
            return Err("reading the list of guests".into());
        }
        let target = Target {
            path: "/guests".to_string(),
            place: Place::START,
        };
        Ok(vec![Name {
            set: "guest".to_string(),
            name: "Ada".to_string(),
            target,
        }])
    }

    fn actions(&self) -> Vec<Action> {
        ["openSource", "openNothing"]
            .map(|name| Action {
                name: name.to_string(),
                title: format!("Run {name}"),
                kind: "copy".to_string(),
            })
            .to_vec()
    }

    fn act(&self, action: &str, document: &Document) -> Result<Target, CallError> {
        if action != "openSource" {
            return Err("the copy has no source".into());
        }
        let path = document.path.replace(".copy", "");
        Ok(Target {
            path,
            place: Place {
                line: 2,
                column: 3,
                end_column: 7,
            },
        })
    }
}

fn kind(name: &str, files: &[&str], schema: Option<&str>) -> FileKind {
    FileKind {
        name: name.to_string(),
        files: files.iter().map(ToString::to_string).collect(),
        described_by: schema.map(|schema| DescribedBy {
            document: "menu".to_string(),
            schema: schema.to_string(),
        }),
    }
}

fn main() -> ExitCode {
    let kinds = vec![
        kind("menu", &["menu.yaml"], Some("Menu")),
        kind("week", &["weeks/*.yaml"], Some("Week")),
        kind("shop", &["**/shop.yaml", "**/stall/goods.yaml"], None),
        kind("copy", &[], None),
    ];
    let documents = Arc::new(EmbeddedDocuments::new([("menu", MENU)]));
    let controller = Arc::new(LanguageControllerImpl::new(
        kinds,
        Arc::new(ProjectDirectory),
        documents,
    ));
    let driver = LspDriver::new("menu", controller, Arc::new(MenuCalls));
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["check", root] => check(&driver, root),
        ["lsp"] => match driver.serve_stdio() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("menu lsp: {}", error_chain(&error));
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: menu check DIRECTORY, or menu lsp");
            ExitCode::FAILURE
        }
    }
}

fn check(driver: &LspDriver, root: &str) -> ExitCode {
    match driver.check(root) {
        Ok(findings) => {
            findings.iter().for_each(|finding| println!("{finding}"));
            let fails = findings
                .iter()
                .any(|finding| finding.severity == Severity::Error);
            ExitCode::from(u8::from(fails))
        }
        Err(error) => {
            eprintln!("menu check: {}", error_chain(&error));
            ExitCode::FAILURE
        }
    }
}
