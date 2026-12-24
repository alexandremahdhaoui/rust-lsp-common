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

use std::sync::Arc;

use thiserror::Error;

use crate::types::document::Finding;
use crate::types::schema::OpenApi;

#[derive(Debug, Clone, Error)]
pub enum DocumentError {
    #[error("{0}")]
    Unknown(String),
    #[error("the OpenAPI document {address:?} holds a part that no reader can check")]
    Refused {
        address: String,
        findings: Vec<Finding>,
    },
}

pub trait Documents: Send + Sync {
    fn describe(&self, address: &str, path: &str) -> Result<Arc<OpenApi>, DocumentError>;
}
