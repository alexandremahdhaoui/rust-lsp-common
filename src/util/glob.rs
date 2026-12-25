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

pub fn matches(pattern: &str, path: &str) -> bool {
    let patterns: Vec<&str> = pattern.split('/').collect();
    let names: Vec<&str> = path.split('/').collect();
    matches_names(&patterns, &names)
}

fn matches_names(patterns: &[&str], names: &[&str]) -> bool {
    match (patterns, names) {
        ([], []) => true,
        (["**", patterns @ ..], _) => {
            (0..=names.len()).any(|skipped| matches_names(patterns, &names[skipped..]))
        }
        ([pattern, patterns @ ..], [name, names @ ..]) => {
            matches_name(pattern, name) && matches_names(patterns, names)
        }
        _ => false,
    }
}

pub fn matches_name(pattern: &str, name: &str) -> bool {
    let Some((start, rest)) = pattern.split_once('*') else {
        return pattern == name;
    };
    let Some(mut left) = name.strip_prefix(start) else {
        return false;
    };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let end = parts.pop().unwrap_or_default();
    for part in parts {
        match left.split_once(part) {
            Some((_, after)) => left = after,
            None => return false,
        }
    }
    left.ends_with(end)
}

pub fn root_of<'a>(pattern: &str, path: &'a str) -> Option<&'a str> {
    path.rmatch_indices('/')
        .find(|(start, _)| matches(pattern, &path[start + 1..]))
        .map(|(start, _)| &path[..start])
}

pub fn patterns_below(root: &str, pattern: &str) -> Vec<String> {
    let parts: Vec<&str> = pattern.split('/').collect();
    if parts[0] != "**" {
        return vec![pattern.to_string()];
    }
    let directories: Vec<&str> = root.split('/').filter(|name| !name.is_empty()).collect();
    (0..parts.len())
        .filter(|&start| start == 0 || parts[start - 1] != "**")
        .filter(|&start| {
            let above = start + usize::from(parts[start] == "**");
            matches_names(&parts[..above], &directories)
        })
        .map(|start| parts[start..].join("/"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_root_can_contain_the_first_directories_of_a_pattern_with_two_stars() {
        for (root, pattern, below) in [
            ("/p/e2e", "e2e/cases.yaml", vec!["e2e/cases.yaml"]),
            ("/p", "**/e2e/cases.yaml", vec!["**/e2e/cases.yaml"]),
            (
                "/p/e2e",
                "**/e2e/cases.yaml",
                vec!["**/e2e/cases.yaml", "cases.yaml"],
            ),
            (
                "/p/driver",
                "**/driver/*/cli.yaml",
                vec!["**/driver/*/cli.yaml", "*/cli.yaml"],
            ),
            (
                "/p/driver/cli",
                "**/driver/*/cli.yaml",
                vec!["**/driver/*/cli.yaml", "cli.yaml"],
            ),
            (
                "/p/a/x",
                "**/a/**/b.yaml",
                vec!["**/a/**/b.yaml", "**/b.yaml"],
            ),
            ("", "**/*/b.yaml", vec!["**/*/b.yaml"]),
        ] {
            assert_eq!(patterns_below(root, pattern), below, "{root} {pattern}");
        }
    }

    #[test]
    fn a_star_stands_for_a_part_of_one_name() {
        assert!(matches("api/*.v1.yaml", "api/menu.v1.yaml"));
        assert!(matches("cmd/*/forge-dev.yaml", "cmd/a/forge-dev.yaml"));
        assert!(matches("a*b*c", "a-b-b-c"));
        assert!(!matches("cmd/*/forge-dev.yaml", "cmd/a/b/forge-dev.yaml"));
        assert!(!matches("*.yaml", "a/b.yaml"));
        assert!(!matches("aba*aba", "aba"));
    }

    #[test]
    fn two_stars_stand_for_any_number_of_directories() {
        for path in ["forge.yaml", "a/forge.yaml", "a/b/forge.yaml"] {
            assert!(matches("**/forge.yaml", path), "{path}");
        }
        assert!(matches("**/driver/*/cli.yaml", "a/src/driver/cli/cli.yaml"));
        assert!(matches("a/**/b.yaml", "a/b.yaml"));
        assert!(!matches("**/forge.yaml", "a/my-forge.yaml"));
        assert!(!matches("a/**/b.yaml", "c/a/b.yaml"));
        assert_eq!(
            root_of("**/forge.yaml", "/home/me/tool/forge.yaml"),
            Some("/home/me/tool")
        );
        assert_eq!(
            root_of("**/driver/*/cli.yaml", "/home/tool/src/driver/a/cli.yaml"),
            Some("/home/tool/src")
        );
    }

    #[test]
    fn a_pattern_finds_the_root_of_a_project() {
        assert_eq!(
            root_of("src/lsp/*.yaml", "/home/me/tool/src/lsp/lsp.yaml"),
            Some("/home/me/tool")
        );
        assert_eq!(root_of("menu.yaml", "/menu.yaml"), Some(""));
        assert_eq!(root_of("menu.yaml", "/a/other.yaml"), None);
    }
}
