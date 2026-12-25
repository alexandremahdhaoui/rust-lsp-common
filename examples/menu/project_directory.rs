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

use rust_lsp_common::port::{ProjectFiles, ProjectFilesError};
use rust_lsp_common::types::document::Document;
use rust_lsp_common::util::glob;

pub struct ProjectDirectory;

impl ProjectFiles for ProjectDirectory {
    fn files(&self, root: &str, patterns: &[&str]) -> Result<Vec<Document>, ProjectFilesError> {
        let mut paths = BTreeSet::new();
        for pattern in patterns {
            let mut found = vec![PathBuf::from(format!("{root}/"))];
            for name in pattern.split('/') {
                found = below(&found, name)?;
            }
            paths.extend(found);
        }
        let mut documents = Vec::new();
        for path in paths.iter().filter(|path| path.is_file()) {
            let text = std::fs::read(path).map_err(|source| error(path, source))?;
            documents.push(Document {
                path: path.to_string_lossy().into_owned(),
                text: String::from_utf8_lossy(&text).into_owned(),
            });
        }
        Ok(documents)
    }
}

fn below(directories: &[PathBuf], pattern: &str) -> Result<Vec<PathBuf>, ProjectFilesError> {
    if !pattern.contains('*') {
        return Ok(directories
            .iter()
            .map(|directory| directory.join(pattern))
            .filter(|path| path.exists())
            .collect());
    }
    if pattern == "**" {
        return with_subdirectories(directories);
    }
    let mut found = Vec::new();
    for directory in directories {
        for entry in entries(directory)? {
            if glob::matches_name(pattern, &entry.file_name().to_string_lossy()) {
                found.push(entry.path());
            }
        }
    }
    Ok(found)
}

fn with_subdirectories(directories: &[PathBuf]) -> Result<Vec<PathBuf>, ProjectFilesError> {
    let mut found = Vec::new();
    let mut unread = directories.to_vec();
    while let Some(directory) = unread.pop() {
        for entry in entries(&directory)? {
            let kind = entry
                .file_type()
                .map_err(|source| error(&entry.path(), source))?;
            if kind.is_dir() && !is_hidden(&entry) && !is_cache(&entry.path()) {
                unread.push(entry.path());
            }
        }
        found.push(directory);
    }
    Ok(found)
}

fn is_hidden(entry: &DirEntry) -> bool {
    entry.file_name().to_string_lossy().starts_with('.')
}

fn is_cache(directory: &Path) -> bool {
    directory.join("CACHEDIR.TAG").exists()
}

fn entries(directory: &Path) -> Result<Vec<DirEntry>, ProjectFilesError> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(source)
            if matches!(
                source.kind(),
                ErrorKind::NotFound | ErrorKind::NotADirectory
            ) =>
        {
            return Ok(Vec::new())
        }
        Err(source) => return Err(error(directory, source)),
    };
    entries
        .collect::<Result<_, _>>()
        .map_err(|source| error(directory, source))
}

fn error(path: &Path, source: std::io::Error) -> ProjectFilesError {
    ProjectFilesError {
        path: path.to_string_lossy().into_owned(),
        source,
    }
}
