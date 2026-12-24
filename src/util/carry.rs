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

use crate::types::document::Place;
use crate::util::lines::Lines;

pub struct Carry {
    same_start: usize,
    same_end: usize,
    old_length: usize,
    new_length: usize,
}

impl Carry {
    pub fn between(old: &str, new: &str) -> Self {
        let (old, new) = (Lines::of(old), Lines::of(new));
        let (old, new) = (old.all(), new.all());
        let same_start = old
            .iter()
            .zip(&new)
            .take_while(|(left, right)| left == right)
            .count();
        let changed = old.len().min(new.len()) - same_start;
        let same_end = old
            .iter()
            .rev()
            .zip(new.iter().rev())
            .take(changed)
            .take_while(|(left, right)| left == right)
            .count();
        Self {
            same_start,
            same_end,
            old_length: old.len(),
            new_length: new.len(),
        }
    }

    pub fn place(&self, place: Place) -> Option<Place> {
        if place.line <= self.same_start {
            return Some(place);
        }
        let below = self.old_length.saturating_sub(place.line);
        (below < self.same_end).then(|| Place {
            line: self.new_length - below,
            ..place
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(line: usize, old: &str, new: &str) -> Option<usize> {
        let place = Place {
            line,
            column: 1,
            end_column: 2,
        };
        Carry::between(old, new)
            .place(place)
            .map(|place| place.line)
    }

    #[test]
    fn a_place_moves_with_its_line() {
        assert_eq!(line(1, "a\nb\nc", "a\nx\ny\nc"), Some(1));
        assert_eq!(line(3, "a\nb\nc", "a\nx\ny\nc"), Some(4));
        assert_eq!(line(3, "a\nb\nc", "a\nc"), Some(2));
    }

    #[test]
    fn a_place_in_a_changed_line_disappears() {
        assert_eq!(line(2, "a\nb\nc", "a\nx\nc"), None);
        assert_eq!(line(1, "a", "b"), None);
        assert_eq!(line(2, "a\na", "a"), None);
    }
}
