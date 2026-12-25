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

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use crate::driver::controller_calls::{Action, CallError, ControllerCalls};
use crate::types::document::{Document, Finding, Name, Place, Target};

pub struct GuardedCalls(pub Arc<dyn ControllerCalls>);

fn guarded<T>(call: impl FnOnce() -> Result<T, CallError>) -> Result<T, CallError> {
    catch_unwind(AssertUnwindSafe(call)).unwrap_or_else(|panic| {
        let reason = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("the panic has no text");
        Err(format!("the tool stopped with a panic: {reason}").into())
    })
}

fn checked(place: Place) -> Result<(), CallError> {
    let Place {
        line,
        column,
        end_column,
    } = place;
    if line > 0 && column > 0 && end_column > 0 {
        return Ok(());
    }
    Err(format!(
        "the tool answered the place {line}:{column}-{end_column}, lines and columns start with 1"
    )
    .into())
}

fn with_checked_places<T>(
    answers: Vec<T>,
    place: impl Fn(&T) -> Place,
) -> Result<Vec<T>, CallError> {
    answers
        .iter()
        .try_for_each(|answer| checked(place(answer)))?;
    Ok(answers)
}

impl ControllerCalls for GuardedCalls {
    fn kind(&self, document: &Document) -> Result<Option<String>, CallError> {
        guarded(|| self.0.kind(document))
    }

    fn check(&self, kind: &str, document: &Document) -> Result<Vec<Finding>, CallError> {
        let findings = guarded(|| self.0.check(kind, document))?;
        with_checked_places(findings, |finding| finding.place)
    }

    fn check_on_save(&self, kind: &str, document: &Document) -> Result<Vec<Finding>, CallError> {
        let findings = guarded(|| self.0.check_on_save(kind, document))?;
        with_checked_places(findings, |finding| finding.place)
    }

    fn names(&self, kind: &str, document: &Document) -> Result<Vec<Name>, CallError> {
        let names = guarded(|| self.0.names(kind, document))?;
        with_checked_places(names, |name| name.target.place)
    }

    fn actions(&self) -> Vec<Action> {
        self.0.actions()
    }

    fn act(&self, action: &str, document: &Document) -> Result<Target, CallError> {
        let target = guarded(|| self.0.act(action, document))?;
        checked(target.place)?;
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Answers(Place);

    impl Answers {
        fn target(&self) -> Target {
            Target {
                path: "/menu.yaml".to_string(),
                place: self.0,
            }
        }
    }

    impl ControllerCalls for Answers {
        fn kind(&self, _document: &Document) -> Result<Option<String>, CallError> {
            panic!("the pan is {}", "hot")
        }

        fn check(&self, _kind: &str, document: &Document) -> Result<Vec<Finding>, CallError> {
            let message = "caviar has no price".to_string();
            Ok(vec![Finding::error(
                &document.path,
                self.0,
                "price",
                message,
            )])
        }

        fn check_on_save(
            &self,
            kind: &str,
            document: &Document,
        ) -> Result<Vec<Finding>, CallError> {
            self.check(kind, document)
        }

        fn names(&self, _kind: &str, _document: &Document) -> Result<Vec<Name>, CallError> {
            Ok(vec![Name {
                set: "guest".to_string(),
                name: "Ada".to_string(),
                target: self.target(),
            }])
        }

        fn act(&self, _action: &str, _document: &Document) -> Result<Target, CallError> {
            Ok(self.target())
        }
    }

    fn errors_with(line: usize, column: usize, end_column: usize) -> Vec<Option<String>> {
        let place = Place {
            line,
            column,
            end_column,
        };
        let calls = GuardedCalls(Arc::new(Answers(place)));
        let document = Document {
            path: "/menu.yaml".to_string(),
            text: String::new(),
        };
        let text = |error: CallError| error.to_string();
        vec![
            calls.check("menu", &document).map_err(text).err(),
            calls.check_on_save("menu", &document).map_err(text).err(),
            calls.names("menu", &document).map_err(text).err(),
            calls.act("open", &document).map_err(text).err(),
        ]
    }

    #[test]
    fn a_place_before_the_first_line_or_column_is_an_error_of_every_method() {
        assert_eq!(errors_with(1, 1, 1), [None, None, None, None]);
        for (line, column, end_column) in [(0, 1, 1), (1, 0, 1), (1, 1, 0)] {
            let wanted = format!(
                "the tool answered the place {line}:{column}-{end_column}, lines and columns start with 1"
            );
            assert_eq!(errors_with(line, column, end_column), vec![Some(wanted); 4]);
        }
    }

    #[test]
    fn a_panic_of_the_tool_is_an_error_with_its_text() {
        let calls = GuardedCalls(Arc::new(Answers(Place::START)));
        let document = Document {
            path: "/menu.yaml".to_string(),
            text: String::new(),
        };
        let error = calls.kind(&document).expect_err("the method panics");
        assert_eq!(
            error.to_string(),
            "the tool stopped with a panic: the pan is hot"
        );
    }
}
