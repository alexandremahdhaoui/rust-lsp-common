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

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use thiserror::Error;

use crate::controller::completion::candidates;
use crate::controller::names::{names_of, unknown_names};
use crate::controller::reader::{read, Reading};
use crate::port::{DocumentError, Documents, FoundFiles, ProjectFiles, ProjectFilesError};
use crate::types::document::{
    DescribedBy, Document, FileKind, Finding, Name, Offer, Place, Position, Severity, Target,
};
use crate::types::node::Node;
use crate::util::carry::Carry;
use crate::util::yaml::{self, Parsed, SyntaxError};
use crate::util::{glob, wording};

#[derive(Debug, Error)]
pub enum LanguageError {
    #[error("reading the files of the project {root:?}")]
    Files {
        root: String,
        #[source]
        source: ProjectFilesError,
    },
    #[error("invalid start directory {written:?}, expected a path such as ./shop")]
    StartDirectory {
        written: String,
        #[source]
        source: std::io::Error,
    },
}

pub type NamesOfTool<'a> = &'a dyn Fn(&str, &Document) -> Option<Vec<Name>>;

pub trait LanguageController: Send + Sync {
    fn set_roots(&self, roots: Vec<String>);
    fn kind(&self, path: &str) -> Option<String>;
    fn open(&self, document: Document, kind: &str, names: Option<Vec<Name>>);
    fn close(&self, path: &str);
    fn text(&self, path: &str) -> Result<Option<String>, LanguageError>;
    fn check(&self, path: &str) -> Result<BTreeMap<String, Vec<Finding>>, LanguageError>;
    fn check_project(&self, root: &str, names: NamesOfTool) -> Result<Vec<Finding>, LanguageError>;
    fn complete(&self, path: &str, position: Position) -> Result<Vec<Offer>, LanguageError>;
    fn define(&self, path: &str, position: Position) -> Result<Vec<Target>, LanguageError>;
}

pub struct LanguageControllerImpl {
    kinds: Vec<FileKind>,
    files: Arc<dyn ProjectFiles>,
    documents: Arc<dyn Documents>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    roots: Vec<String>,
    open: BTreeMap<String, OpenDocument>,
}

#[derive(Clone)]
struct OpenDocument {
    text: String,
    error: Option<SyntaxError>,
    valid_text: String,
    valid_nodes: Arc<Vec<Node>>,
    was_valid: bool,
    kind: String,
    names: Option<Vec<Name>>,
}

impl OpenDocument {
    fn new(
        text: String,
        kind: &str,
        names: Option<Vec<Name>>,
        earlier: Option<&OpenDocument>,
    ) -> Self {
        let Parsed { documents, error } = yaml::parse(&text);
        let was_valid = error.is_none();
        let document = Self {
            valid_text: text.clone(),
            text,
            error,
            valid_nodes: Arc::new(documents),
            was_valid,
            kind: kind.to_string(),
            names,
        };
        match earlier {
            Some(earlier) if !was_valid => Self {
                valid_text: earlier.valid_text.clone(),
                valid_nodes: earlier.valid_nodes.clone(),
                was_valid: earlier.was_valid,
                ..document
            },
            _ => document,
        }
    }
}

struct FileReading {
    path: String,
    reading: Reading,
    names: Option<Vec<Name>>,
    is_open: bool,
}

struct Project {
    files: Vec<FileReading>,
    refused: Vec<Finding>,
    unread_directories: Vec<ProjectFilesError>,
    unread_files: Vec<ProjectFilesError>,
}

fn unread_files(root: &str, source: ProjectFilesError) -> LanguageError {
    LanguageError::Files {
        root: root.to_string(),
        source,
    }
}

fn unread_directory(unread: &ProjectFilesError) -> Finding {
    warning(Finding::error(
        &unread.path,
        Place::START,
        "unread-directory",
        format!("cannot read this directory: {}", unread.source),
    ))
}

fn unread_file(unread: &ProjectFilesError) -> Finding {
    Finding::error(
        &unread.path,
        Place::START,
        "unread-file",
        format!("cannot read this file: {}", unread.source),
    )
}

fn warning(finding: Finding) -> Finding {
    Finding {
        severity: Severity::Warning,
        ..finding
    }
}

impl LanguageControllerImpl {
    pub fn new(
        kinds: Vec<FileKind>,
        files: Arc<dyn ProjectFiles>,
        documents: Arc<dyn Documents>,
    ) -> Self {
        Self {
            kinds,
            files,
            documents,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn root_and_kind(&self, path: &str) -> Option<(String, &FileKind)> {
        let state = self.state();
        let inside = |root: &&String| {
            path.strip_prefix(root.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        };
        let root = state
            .roots
            .iter()
            .filter(inside)
            .max_by_key(|root| root.len());
        self.kinds.iter().find_map(|kind| {
            kind.files.iter().find_map(|pattern| match root {
                Some(root) => glob::patterns_below(root, pattern)
                    .iter()
                    .any(|pattern| glob::matches(pattern, &path[root.len() + 1..]))
                    .then(|| (root.clone(), kind)),
                None => glob::root_of(pattern, path).map(|root| (root.to_string(), kind)),
            })
        })
    }

    fn root(&self, path: &str) -> String {
        if let Some((root, _)) = self.root_and_kind(path) {
            return root;
        }
        let state = self.state();
        let inside = |root: &&String| {
            path.strip_prefix(root.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        };
        let directory = path.rsplit_once('/').map_or("", |(directory, _)| directory);
        state
            .roots
            .iter()
            .filter(inside)
            .max_by_key(|root| root.len())
            .cloned()
            .unwrap_or(directory.to_string())
    }

    fn no_file(&self, root: &str) -> Finding {
        let patterns = self.kinds.iter().flat_map(|kind| &kind.files);
        warning(Finding::error(
            root,
            Place::START,
            "no-file",
            wording::no_file(patterns.map(String::as_str)),
        ))
    }

    fn described_by(&self, kind: &str) -> Option<&DescribedBy> {
        self.kinds
            .iter()
            .find(|known| known.name == kind)?
            .described_by
            .as_ref()
    }

    fn open_documents(&self, root: &str) -> BTreeMap<String, OpenDocument> {
        let open = self.state().open.clone();
        open.into_iter()
            .filter(|(path, _)| self.root(path) == root)
            .collect()
    }

    fn saved(&self, root: &str, patterns: &[&str]) -> Result<FoundFiles, LanguageError> {
        self.files
            .files(root, patterns)
            .map_err(|source| unread_files(root, source))
    }

    fn project(&self, root: &str) -> Result<Project, LanguageError> {
        let described = self.kinds.iter().filter(|kind| kind.described_by.is_some());
        let mut project = self.project_with_names(root, described, &|_, _| None)?;
        let unread = project.unread_files.pop();
        match unread.or_else(|| project.unread_directories.pop()) {
            Some(source) => Err(unread_files(root, source)),
            None => Ok(project),
        }
    }

    fn project_with_names<'a>(
        &self,
        root: &str,
        kinds: impl Iterator<Item = &'a FileKind>,
        names: NamesOfTool,
    ) -> Result<Project, LanguageError> {
        let patterns: Vec<&str> = kinds
            .flat_map(|kind| &kind.files)
            .map(String::as_str)
            .collect();
        let saved = self.saved(root, &patterns)?;
        let mut open = self.open_documents(root);
        let mut project = Project {
            files: Vec::new(),
            refused: Vec::new(),
            unread_directories: saved.unread_directories,
            unread_files: saved.unread_files,
        };
        for document in saved
            .documents
            .into_iter()
            .filter(|document| !open.contains_key(&document.path))
            .collect::<Vec<_>>()
        {
            if let Some((_, kind)) = self.root_and_kind(&document.path) {
                let names = names(&kind.name, &document);
                let saved = OpenDocument::new(document.text, &kind.name, names, None);
                self.add(&mut project, document.path, saved, false);
            }
        }
        while let Some((path, document)) = open.pop_first() {
            self.add(&mut project, path, document, true);
        }
        Ok(project)
    }

    fn add(&self, project: &mut Project, path: String, document: OpenDocument, is_open: bool) {
        let mut reading = Reading::default();
        if let Some(described_by) = self.described_by(&document.kind) {
            match self.read_carried(&path, &document, described_by) {
                Ok(read) => reading = read,
                Err(DocumentError::Refused { address, findings }) => {
                    let first = findings
                        .first()
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    let message =
                        format!("invalid document {}: {first}", wording::quoted(&address));
                    reading
                        .findings
                        .push(Finding::error(&path, Place::START, "document", message));
                    project.refused.extend(findings);
                }
                Err(DocumentError::Unknown(message)) => {
                    reading
                        .findings
                        .push(Finding::error(&path, Place::START, "document", message));
                }
            }
        }
        project.files.push(FileReading {
            path,
            reading,
            names: document.names,
            is_open,
        });
    }

    fn read_carried(
        &self,
        path: &str,
        document: &OpenDocument,
        described_by: &DescribedBy,
    ) -> Result<Reading, DocumentError> {
        let mut reading = self.read_nodes(path, &document.valid_nodes, described_by)?;
        let Some(error) = &document.error else {
            return Ok(reading);
        };
        if !document.was_valid {
            reading.findings.clear();
            reading.referred.clear();
        }
        let carry = Carry::between(&document.valid_text, &document.text);
        reading.findings.retain_mut(|finding| {
            carry
                .place(finding.place)
                .map(|place| finding.place = place)
                .is_some()
        });
        reading.referred.retain_mut(|name| {
            carry
                .place(name.target.place)
                .map(|place| name.target.place = place)
                .is_some()
        });
        for name in &mut reading.defined {
            name.target.place = carry.place(name.target.place).unwrap_or(name.target.place);
        }
        reading.findings.insert(
            0,
            Finding::error(path, error.place, "syntax", error.message.clone()),
        );
        Ok(reading)
    }

    fn read_nodes(
        &self,
        path: &str,
        nodes: &[Node],
        described_by: &DescribedBy,
    ) -> Result<Reading, DocumentError> {
        let api = self.documents.describe(&described_by.document, path)?;
        let Some(schema) = api.schemas.get(&described_by.schema) else {
            let known = api.schemas.keys().map(String::as_str);
            return Err(DocumentError::Unknown(wording::unknown(
                "schema",
                &described_by.schema,
                known,
            )));
        };
        Ok(read(path, nodes, &api, schema, self.documents.as_ref()))
    }
}

impl Project {
    fn defined<'a>(&'a self, names: &'a [Name]) -> Vec<&'a Name> {
        self.files
            .iter()
            .flat_map(|file| &file.reading.defined)
            .chain(names)
            .collect()
    }

    fn findings(&self, file: &FileReading) -> Vec<Finding> {
        let mut findings = file.reading.findings.clone();
        if let Some(names) = &file.names {
            let unknown = unknown_names(&file.reading.referred, &self.defined(names));
            findings.extend(
                unknown
                    .into_iter()
                    .map(|finding| self.warning_if_unread(finding)),
            );
        }
        findings.sort();
        findings.dedup();
        findings
    }

    fn warning_if_unread(&self, finding: Finding) -> Finding {
        let file = self.unread_files.first().map(|unread| ("file", unread));
        let directory = self.unread_directories.first();
        match file.or(directory.map(|unread| ("directory", unread))) {
            Some((what, unread)) => warning(Finding {
                message: wording::or_defined_in(&finding.message, what, &unread.path),
                ..finding
            }),
            None => finding,
        }
    }
}

impl LanguageController for LanguageControllerImpl {
    fn set_roots(&self, roots: Vec<String>) {
        self.state().roots = roots;
    }

    fn kind(&self, path: &str) -> Option<String> {
        self.root_and_kind(path).map(|(_, kind)| kind.name.clone())
    }

    fn open(&self, document: Document, kind: &str, names: Option<Vec<Name>>) {
        let Document { path, text } = document;
        let mut state = self.state();
        let document = OpenDocument::new(text, kind, names, state.open.get(&path));
        state.open.insert(path, document);
    }

    fn close(&self, path: &str) {
        self.state().open.remove(path);
    }

    fn text(&self, path: &str) -> Result<Option<String>, LanguageError> {
        if let Some(open) = self.state().open.get(path) {
            return Ok(Some(open.text.clone()));
        }
        let (root, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut saved = self.saved(root, &[name])?;
        if let Some(source) = saved.unread_files.pop() {
            return Err(unread_files(root, source));
        }
        Ok(saved
            .documents
            .into_iter()
            .find(|document| document.path == path)
            .map(|document| document.text))
    }

    fn check(&self, path: &str) -> Result<BTreeMap<String, Vec<Finding>>, LanguageError> {
        let project = self.project(&self.root(path))?;
        let open = project.files.iter().filter(|file| file.is_open);
        Ok(open
            .map(|file| (file.path.clone(), project.findings(file)))
            .collect())
    }

    fn check_project(&self, root: &str, names: NamesOfTool) -> Result<Vec<Finding>, LanguageError> {
        let project = self.project_with_names(root, self.kinds.iter(), names)?;
        let mut findings = project.refused.clone();
        if findings.is_empty() {
            findings = project
                .files
                .iter()
                .flat_map(|file| project.findings(file))
                .collect();
        }
        findings.extend(project.unread_directories.iter().map(unread_directory));
        findings.extend(project.unread_files.iter().map(unread_file));
        if project.files.is_empty() && project.unread_files.is_empty() {
            findings.push(self.no_file(root));
        }
        findings.sort();
        findings.dedup();
        Ok(findings)
    }

    fn complete(&self, path: &str, position: Position) -> Result<Vec<Offer>, LanguageError> {
        let Some(document) = self.state().open.get(path).cloned() else {
            return Ok(Vec::new());
        };
        let Some(described_by) = self.described_by(&document.kind) else {
            return Ok(Vec::new());
        };
        let found = candidates(&document.text, position);
        for text in &found.texts {
            let nodes = yaml::parse(text).documents;
            let Ok(reading) = self.read_nodes(path, &nodes, described_by) else {
                return Ok(Vec::new());
            };
            let mut offers = reading.offers;
            if let Some(set) = &reading.offered_set {
                let project = self.project(&self.root(path))?;
                let of_tool = document.names.as_deref().unwrap_or_default();
                let names = names_of(set, &project.defined(of_tool));
                offers.extend(
                    names
                        .into_iter()
                        .map(|name| (name.to_string(), String::new())),
                );
            }
            if offers.is_empty() {
                continue;
            }
            let end = if reading.offers_keys && !found.is_followed_by_colon {
                ": "
            } else {
                ""
            };
            let offer = |(word, description): (String, String)| Offer {
                inserted: format!("{word}{end}"),
                word,
                description,
                replaces: found.replaces,
            };
            return Ok(offers.into_iter().map(offer).collect());
        }
        Ok(Vec::new())
    }

    fn define(&self, path: &str, position: Position) -> Result<Vec<Target>, LanguageError> {
        let project = self.project(&self.root(path))?;
        let Some(file) = project.files.iter().find(|file| file.path == path) else {
            return Ok(Vec::new());
        };
        let Some(place) = file
            .reading
            .referred
            .iter()
            .find(|name| name.target.place.holds(position))
        else {
            return Ok(Vec::new());
        };
        let of_tool = file.names.as_deref().unwrap_or_default();
        let defined = project.defined(of_tool).into_iter();
        let same = defined.filter(|name| name.set == place.set && name.name == place.name);
        Ok(same.map(|name| name.target.clone()).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::schema::OpenApi;

    struct LockedFile;

    impl ProjectFiles for LockedFile {
        fn files(&self, root: &str, patterns: &[&str]) -> Result<FoundFiles, ProjectFilesError> {
            Ok(FoundFiles {
                unread_files: vec![ProjectFilesError {
                    path: format!("{root}/{}", patterns[0]),
                    source: std::io::ErrorKind::PermissionDenied.into(),
                }],
                ..FoundFiles::default()
            })
        }
    }

    impl Documents for LockedFile {
        fn describe(&self, address: &str, _path: &str) -> Result<Arc<OpenApi>, DocumentError> {
            Err(DocumentError::Unknown(address.to_string()))
        }
    }

    #[test]
    fn the_text_of_a_file_that_cannot_be_read_is_an_error() {
        let controller =
            LanguageControllerImpl::new(Vec::new(), Arc::new(LockedFile), Arc::new(LockedFile));
        let Err(LanguageError::Files { source, .. }) = controller.text("/home/ada/guests") else {
            panic!("the text of a locked file is no error");
        };
        assert_eq!(source.path, "/home/ada/guests");
    }
}
