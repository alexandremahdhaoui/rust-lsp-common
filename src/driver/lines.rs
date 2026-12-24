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

pub struct Lines {
    text: String,
    starts: Vec<usize>,
}

impl Lines {
    pub fn of(text: &str) -> Self {
        let after_each_break = text.match_indices('\n').map(|(at, _)| at + 1);
        Self {
            text: text.to_string(),
            starts: std::iter::once(0).chain(after_each_break).collect(),
        }
    }

    pub fn line(&self, number: usize) -> &str {
        let Some(start) = self.starts.get(number - 1) else {
            return "";
        };
        let end = self
            .starts
            .get(number)
            .map_or(self.text.len(), |next| next - 1);
        self.text[*start..end].trim_end_matches('\r')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_has_no_line_break() {
        let lines = Lines::of("a\r\n\né");
        let found: Vec<&str> = (1..=4).map(|number| lines.line(number)).collect();
        assert_eq!(found, ["a", "", "é", ""]);
    }
}
