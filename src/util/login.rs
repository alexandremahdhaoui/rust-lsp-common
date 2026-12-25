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

use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::util::pattern::fixed;

const USER_OF_GIT: &str = "git@";

static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r#"([A-Za-z][A-Za-z0-9+.-]*)://([^\t\n\x0C\r "'<>]*(?:["'<>][^\t\n\x0C\r ]*@[^\t\n\x0C\r "'<>]*)?)"#,
    )
});
static HOST: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^(\[[0-9A-Fa-f:.]+\]|[A-Za-z0-9._-]*)(:[0-9]*)?$"));
static COMPLETE_HOST: LazyLock<Regex> = LazyLock::new(|| {
    fixed(r"^(\[[0-9A-Fa-f:.]+\]|localhost|[A-Za-z0-9_-]+(\.[A-Za-z0-9_-]+)+)(:[0-9]*)?$")
});

pub fn without_logins(text: &str) -> String {
    let shown =
        |found: &Captures| format!("{}://{}", &found[1], without_login(&found[1], &found[2]));
    ADDRESS.replace_all(text, shown).into_owned()
}

fn without_login<'a>(scheme: &str, rest: &'a str) -> &'a str {
    if scheme == "file" && rest.starts_with('/') {
        return rest;
    }
    let is_engine = scheme == "forge" || scheme == "alias";
    let kept = &rest[end_of_login(rest, is_engine)..];
    if scheme == "alias" {
        return kept;
    }
    let kept = before(kept, &['?', '#']);
    let host = before(kept.strip_prefix(USER_OF_GIT).unwrap_or(kept), &['/', '@']);
    if HOST.is_match(host) || kept.starts_with(USER_OF_GIT) {
        kept
    } else {
        ""
    }
}

fn end_of_login(rest: &str, is_engine: bool) -> usize {
    if let Some(remote) = rest.strip_prefix(USER_OF_GIT) {
        return match end_of_login(&remote.replacen(':', "/", 1), true) {
            0 => 0,
            end => USER_OF_GIT.len() + end,
        };
    }
    let first = before(rest, &['/', '?', '#']);
    let scope = if COMPLETE_HOST.is_match(first) || first.contains('@') {
        before(rest, &['?', '#'])
    } else {
        rest
    };
    let Some(at) = scope.rfind('@') else {
        return 0;
    };
    let (address, version) = (&scope[..at], &scope[at + 1..]);
    if !may_be_version(address, version, is_engine) {
        return at + 1;
    }
    let inner = after_last_at(address);
    let (host, path) = address[inner..]
        .split_once('/')
        .unwrap_or((&address[inner..], ""));
    let is_host = HOST.is_match(host) && (inner == 0 || COMPLETE_HOST.is_match(host));
    if is_host && !path.contains(':') {
        inner
    } else {
        at + 1
    }
}

fn may_be_version(address: &str, version: &str, is_engine: bool) -> bool {
    let start = before(version, &['/']);
    let is_numbered =
        start.starts_with('v') && start[1..].starts_with(|next: char| next.is_ascii_digit());
    let starts_like_a_version = is_numbered || !COMPLETE_HOST.is_match(start);
    let has_path = address.contains('/');
    let host = before(address, &['/']);
    let is_behind_a_repository = has_path && COMPLETE_HOST.is_match(&host[after_last_at(host)..]);
    if version.contains(':') {
        return false;
    }
    if version.contains('/') {
        return is_behind_a_repository && starts_like_a_version;
    }
    if !is_engine {
        return is_behind_a_repository;
    }
    has_path || starts_like_a_version
}

fn before<'a>(text: &'a str, ends: &[char]) -> &'a str {
    text.split(ends).next().unwrap_or(text)
}

fn after_last_at(text: &str) -> usize {
    text.rfind('@').map_or(0, |at| at + 1)
}
