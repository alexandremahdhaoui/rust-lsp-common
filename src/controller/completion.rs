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

use crate::controller::reader::CURSOR;
use crate::types::document::{Place, Position};

pub struct Candidates {
    pub texts: Vec<String>,
    pub replaces: Place,
    pub is_followed_by_colon: bool,
}

pub fn candidates(text: &str, position: Position) -> Candidates {
    let line_start = text
        .split('\n')
        .take(position.line - 1)
        .map(|line| line.len() + 1)
        .sum::<usize>()
        .min(text.len());
    let line = text[line_start..]
        .split('\n')
        .next()
        .unwrap_or_default()
        .trim_end_matches('\r');
    let letters: Vec<(usize, char)> = line.char_indices().collect();
    let cursor = (position.column - 1).min(letters.len());
    let is_word = |index: usize| {
        let after = letters.get(index + 1).map(|(_, letter)| *letter);
        match letters[index].1 {
            ':' => after.is_some_and(|letter| !letter.is_whitespace()),
            letter => !letter.is_whitespace() && !"{}[],\"'#".contains(letter),
        }
    };
    let start = (0..cursor)
        .rev()
        .take_while(|index| is_word(*index))
        .last()
        .unwrap_or(cursor);
    let end = (cursor..letters.len())
        .take_while(|index| is_word(*index))
        .last()
        .map_or(cursor, |index| index + 1);
    let byte = |index: usize| line_start + letters.get(index).map_or(line.len(), |(byte, _)| *byte);
    let (before, after) = (&text[..byte(start)], &text[byte(end)..]);
    Candidates {
        texts: ["", ": "]
            .map(|colon| format!("{before}{CURSOR}{colon}{after}"))
            .to_vec(),
        replaces: Place {
            line: position.line,
            column: start + 1,
            end_column: end + 1,
        },
        is_followed_by_colon: after.starts_with(':'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replaced(text: &str, line: usize, column: usize) -> (String, usize, usize) {
        let found = candidates(text, Position { line, column });
        (
            found.texts[0].replace(CURSOR, "@"),
            found.replaces.column,
            found.replaces.end_column,
        )
    }

    #[test]
    fn the_word_around_the_cursor_is_replaced() {
        assert_eq!(
            replaced("a: { minuts: 1 }", 1, 8),
            ("a: { @: 1 }".to_string(), 6, 12)
        );
        assert_eq!(
            replaced("a: forge://go", 1, 14),
            ("a: @".to_string(), 4, 14)
        );
        assert_eq!(replaced("é: ", 1, 4), ("é: @".to_string(), 4, 4));
        assert_eq!(
            replaced("a:\n  \nb: 1", 2, 3),
            ("a:\n  @\nb: 1".to_string(), 3, 3)
        );
        assert_eq!(replaced("a", 9, 9), ("a@".to_string(), 1, 1));
    }
}
