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

use std::collections::BTreeSet;
use std::fs::DirEntry;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use rust_lsp_common::port::{FoundFiles, ProjectFiles, ProjectFilesError};
use rust_lsp_common::types::document::Document;
use rust_lsp_common::util::glob;

pub struct ProjectDirectory;

impl ProjectFiles for ProjectDirectory {
    fn files(&self, root: &str, patterns: &[&str]) -> Result<FoundFiles, ProjectFilesError> {
        let root = PathBuf::from(format!("{root}/"));
        let mut search = Search::default();
        let mut paths = BTreeSet::new();
        for pattern in patterns {
            let mut found = vec![root.clone()];
            for name in pattern.split('/') {
                found = search.below(found, name);
            }
            paths.extend(found);
        }
        paths.retain(|path| search.is_file(path));
        let mut unread_directories = search.unread_directories;
        let is_root = |unread: &ProjectFilesError| Path::new(&unread.path) == root;
        if let Some(at) = unread_directories.iter().position(is_root) {
            return Err(unread_directories.swap_remove(at));
        }
        let mut documents = Vec::new();
        for path in &paths {
            let text = std::fs::read(path).map_err(|source| error(path, source))?;
            documents.push(Document {
                path: path.to_string_lossy().into_owned(),
                text: String::from_utf8_lossy(&text).into_owned(),
            });
        }
        Ok(FoundFiles {
            documents,
            unread_directories,
        })
    }
}

#[derive(Default)]
struct Search {
    unread_directories: Vec<ProjectFilesError>,
}

impl Search {
    fn below(&mut self, directories: Vec<PathBuf>, pattern: &str) -> Vec<PathBuf> {
        if pattern == "**" {
            return self.with_subdirectories(directories);
        }
        if !pattern.contains('*') {
            return directories
                .iter()
                .map(|directory| directory.join(pattern))
                .collect();
        }
        directories
            .iter()
            .flat_map(|directory| self.entries(directory))
            .filter(|entry| glob::matches_name(pattern, &entry.file_name().to_string_lossy()))
            .map(|entry| entry.path())
            .collect()
    }

    fn with_subdirectories(&mut self, mut directories: Vec<PathBuf>) -> Vec<PathBuf> {
        let mut found = Vec::new();
        while let Some(directory) = directories.pop() {
            let entries = self.entries(&directory);
            directories.extend(
                entries
                    .iter()
                    .filter(|entry| is_searched(entry))
                    .map(DirEntry::path),
            );
            found.push(directory);
        }
        found
    }

    fn entries(&mut self, directory: &Path) -> Vec<DirEntry> {
        let entries = std::fs::read_dir(directory).and_then(Iterator::collect);
        entries.unwrap_or_else(|source| {
            self.keep_unread(directory, source);
            Vec::new()
        })
    }

    fn is_file(&mut self, path: &Path) -> bool {
        path.metadata()
            .map(|facts| facts.is_file())
            .unwrap_or_else(|source| {
                self.keep_unread(path.parent().unwrap_or(path), source);
                false
            })
    }

    fn keep_unread(&mut self, directory: &Path, source: std::io::Error) {
        if !matches!(
            source.kind(),
            ErrorKind::NotFound | ErrorKind::NotADirectory
        ) {
            self.unread_directories.push(error(directory, source));
        }
    }
}

fn is_searched(entry: &DirEntry) -> bool {
    entry.file_type().is_ok_and(|kind| kind.is_dir())
        && !entry.file_name().to_string_lossy().starts_with('.')
        && !entry.path().join("CACHEDIR.TAG").exists()
}

fn error(path: &Path, source: std::io::Error) -> ProjectFilesError {
    ProjectFilesError {
        path: path.to_string_lossy().into_owned(),
        source,
    }
}
