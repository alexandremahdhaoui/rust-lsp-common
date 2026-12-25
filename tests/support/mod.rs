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

#[path = "../../examples/menu/embedded_documents.rs"]
mod embedded_documents;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

pub use embedded_documents::EmbeddedDocuments;
use rust_lsp_common::controller::{LanguageController, LanguageControllerImpl};
use rust_lsp_common::port::{FoundFiles, ProjectFiles, ProjectFilesError};
use rust_lsp_common::types::document::{DescribedBy, Document, FileKind, Finding};
use rust_lsp_common::types::node::Node;
use rust_lsp_common::util::yaml;

pub struct CaseFiles(pub Vec<Document>);

impl ProjectFiles for CaseFiles {
    fn files(&self, _root: &str, _patterns: &[&str]) -> Result<FoundFiles, ProjectFilesError> {
        Ok(self.0.clone().into())
    }
}

pub fn case_files() -> Vec<Node> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("cases");
    let mut paths: Vec<_> = std::fs::read_dir(directory)
        .expect("the directory cases exists")
        .map(|entry| entry.expect("reading an entry").path())
        .filter(|path| path.extension().is_some_and(|end| end == "yaml"))
        .collect();
    paths.sort();
    let read = |path: &std::path::PathBuf| {
        let mut parsed = yaml::parse(&std::fs::read_to_string(path).expect("reading a case file"));
        assert_eq!(parsed.error, None, "{path:?}");
        parsed.documents.remove(0)
    };
    paths.iter().map(read).collect()
}

fn text(node: &Node, key: &str) -> String {
    node.get(key)
        .and_then(Node::text)
        .unwrap_or_else(|| panic!("a case has no {key}"))
        .to_string()
}

pub fn answers(files: &[Node]) -> BTreeMap<String, Vec<Finding>> {
    let mut answers = BTreeMap::new();
    for file in files {
        let documents: Vec<(&str, &str)> = file
            .get("documents")
            .expect("a case file has documents")
            .entries()
            .iter()
            .map(|(address, text)| {
                (
                    address.text().expect("an address"),
                    text.text().expect("a document"),
                )
            })
            .collect();
        let documents = Arc::new(EmbeddedDocuments::new(documents));
        for case in file.get("cases").expect("a case file has cases").items() {
            let described = case.get("files").expect("a case has files").items();
            let root = "/project";
            let kinds = described.iter().map(|file| FileKind {
                name: text(file, "path"),
                files: vec![text(file, "path")],
                described_by: Some(DescribedBy {
                    document: text(file, "document"),
                    schema: text(file, "schema"),
                }),
            });
            let texts = described.iter().map(|file| Document {
                path: format!("{root}/{}", text(file, "path")),
                text: text(file, "text"),
            });
            let controller = LanguageControllerImpl::new(
                kinds.collect(),
                Arc::new(CaseFiles(texts.collect())),
                documents.clone(),
            );
            let mut findings = controller
                .check_project(root, &|_, _| Some(Vec::new()))
                .expect("the files are in memory");
            for finding in &mut findings {
                finding.path = finding.path.trim_start_matches("/project/").to_string();
            }
            let known = answers.insert(text(case, "name"), findings);
            assert_eq!(
                known,
                None,
                "two cases have the name {}",
                text(case, "name")
            );
        }
    }
    answers
}

pub fn json(finding: &Finding) -> serde_json::Value {
    serde_json::json!({
        "path": finding.path,
        "line": finding.place.line,
        "column": finding.place.column,
        "endColumn": finding.place.end_column,
        "rule": finding.rule,
        "message": finding.message,
    })
}
