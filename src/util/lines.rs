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
        let bytes = text.as_bytes();
        let ends_line = |at: usize| match bytes[at] {
            b'\n' => true,
            b'\r' => bytes.get(at + 1) != Some(&b'\n'),
            _ => false,
        };
        let after_each_break = (0..bytes.len())
            .filter(|at| ends_line(*at))
            .map(|at| at + 1);
        Self {
            text: text.to_string(),
            starts: std::iter::once(0).chain(after_each_break).collect(),
        }
    }

    pub fn count(&self) -> usize {
        self.starts.len()
    }

    pub fn start(&self, number: usize) -> usize {
        self.starts
            .get(number - 1)
            .copied()
            .unwrap_or(self.text.len())
    }

    pub fn line(&self, number: usize) -> &str {
        self.text[self.start(number)..self.start(number + 1)].trim_end_matches(['\r', '\n'])
    }

    pub fn all(&self) -> Vec<&str> {
        (1..=self.count()).map(|number| self.line(number)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_break_ends_a_line() {
        assert_eq!(Lines::of("a\r\n\né\r\r\nb").all(), ["a", "", "é", "", "b"]);
        assert_eq!(Lines::of("a\r").all(), ["a", ""]);
        assert_eq!(Lines::of("a\u{2028}b\u{85}c").count(), 1);
        assert_eq!(Lines::of("a").line(7), "");
    }
}
