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

use thiserror::Error;

use crate::types::document::Document;

#[derive(Debug, Error)]
#[error("reading {path:?}")]
pub struct ProjectFilesError {
    pub path: String,
    #[source]
    pub source: std::io::Error,
}

#[derive(Debug, Default)]
pub struct FoundFiles {
    pub documents: Vec<Document>,
    pub unread_directories: Vec<ProjectFilesError>,
    pub unread_files: Vec<ProjectFilesError>,
}

impl From<Vec<Document>> for FoundFiles {
    fn from(documents: Vec<Document>) -> Self {
        Self {
            documents,
            ..Self::default()
        }
    }
}

pub trait ProjectFiles: Send + Sync {
    fn files(&self, root: &str, patterns: &[&str]) -> Result<FoundFiles, ProjectFilesError>;
}
