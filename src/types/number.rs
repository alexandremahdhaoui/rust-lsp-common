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

use std::cmp::Ordering;

const MOST_SHOWN_DIGITS: i64 = 40;

#[derive(Debug, Clone)]
pub struct Number {
    written: String,
    is_negative: bool,
    is_infinite: bool,
    digits: String,
    digits_before_point: i64,
}

impl Number {
    pub fn read(written: &str) -> Option<Self> {
        let unsigned = written.strip_prefix(['-', '+']).unwrap_or(written);
        let is_infinite = matches!(unsigned, ".inf" | ".Inf" | ".INF");
        let (digits, digits_before_point) = if is_infinite {
            (String::new(), 0)
        } else {
            whole_digits(written).or_else(|| decimal_digits(unsigned))?
        };
        let is_zero = digits.is_empty() && !is_infinite;
        Some(Self {
            written: written.to_string(),
            is_negative: written.starts_with('-') && !is_zero,
            is_infinite,
            digits,
            digits_before_point,
        })
    }

    pub fn compare(&self, other: &Self) -> Ordering {
        let size = |number: &Self| {
            let has_digits = !number.digits.is_empty();
            (
                number.is_infinite,
                has_digits,
                number.digits_before_point,
                number.digits.clone(),
            )
        };
        match (self.is_negative, other.is_negative) {
            (false, false) => size(self).cmp(&size(other)),
            (true, true) => size(other).cmp(&size(self)),
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
        }
    }

    pub fn shown(&self) -> String {
        let length = self.digits.len() as i64;
        let zeros_before = 1_i64.saturating_sub(self.digits_before_point).max(0);
        let shown_digits = length
            .max(self.digits_before_point)
            .saturating_add(zeros_before);
        if self.is_infinite || shown_digits > MOST_SHOWN_DIGITS {
            return self.written.clone();
        }
        let sign = if self.is_negative { "-" } else { "" };
        let zeros = |count: i64| "0".repeat(count.max(0) as usize);
        let digits = format!(
            "{}{}{}",
            zeros(zeros_before),
            self.digits,
            zeros(self.digits_before_point - length)
        );
        let (whole, rest) = digits.split_at((self.digits_before_point + zeros_before) as usize);
        let point = if rest.is_empty() { "" } else { "." };
        format!("{sign}{whole}{point}{rest}")
    }
}

fn whole_digits(written: &str) -> Option<(String, i64)> {
    let (digits, radix) = match written.split_at_checked(2)? {
        ("0x", digits) => (digits, 16),
        ("0o", digits) => (digits, 8),
        _ => return None,
    };
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(radix)) {
        return None;
    }
    let decimal = u128::from_str_radix(digits, radix).map_or_else(
        |_| {
            let add = |sum: f64, digit: char| {
                sum * f64::from(radix) + f64::from(digit.to_digit(radix).unwrap_or_default())
            };
            format!("{:.0}", digits.chars().fold(0.0, add).min(f64::MAX))
        },
        |whole| whole.to_string(),
    );
    Some(significant(&decimal, decimal.len() as i64))
}

fn decimal_digits(unsigned: &str) -> Option<(String, i64)> {
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, exponent_of(exponent)?),
        None => (unsigned, 0),
    };
    let (whole, rest) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{rest}");
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(significant(
        &digits,
        exponent.saturating_add(whole.len() as i64),
    ))
}

fn exponent_of(written: &str) -> Option<i64> {
    let digits = written.strip_prefix(['-', '+']).unwrap_or(written);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let size = digits.parse().unwrap_or(i64::MAX / 2);
    Some(if written.starts_with('-') {
        -size
    } else {
        size
    })
}

fn significant(digits: &str, digits_before_point: i64) -> (String, i64) {
    let without_start = digits.trim_start_matches('0');
    if without_start.is_empty() {
        return (String::new(), 0);
    }
    let removed = (digits.len() - without_start.len()) as i64;
    (
        without_start.trim_end_matches('0').to_string(),
        digits_before_point.saturating_sub(removed),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compare(left: &str, right: &str) -> Ordering {
        let number = |text: &str| Number::read(text).expect(text);
        number(left).compare(&number(right))
    }

    #[test]
    fn numbers_compare_without_rounding() {
        for (small, large) in [
            ("9223372036854775807", "9223372036854775808"),
            ("-9223372036854775809", "-9223372036854775808"),
            ("0.1", "0.10000000000000000000000000001"),
            ("99", "1e2"),
            ("1e999999", ".inf"),
            ("-.inf", "-1e999999"),
            ("-1", "0"),
            ("0", "1e-999999"),
            ("-0.5", "-0.05"),
            ("0xfe", "0o400"),
        ] {
            assert_eq!(compare(small, large), Ordering::Less, "{small} {large}");
            assert_eq!(compare(large, small), Ordering::Greater, "{small} {large}");
        }
        for (left, right) in [
            ("1.0", "1"),
            ("-0", "+0.0"),
            ("10e-1", "0x1"),
            ("0x10", "16"),
        ] {
            assert_eq!(compare(left, right), Ordering::Equal, "{left} {right}");
        }
    }

    #[test]
    fn a_number_is_shown_without_an_exponent() {
        for (written, shown) in [
            ("1.0", "1"),
            ("1.10e-1", "0.11"),
            ("-1e-3", "-0.001"),
            ("12.5e3", "12500"),
            ("-0", "0"),
            ("0xFF", "255"),
            ("007", "7"),
            ("9223372036854775807", "9223372036854775807"),
            ("1e50", "1e50"),
            ("1e-50", "1e-50"),
            ("-.inf", "-.inf"),
        ] {
            assert_eq!(Number::read(written).expect(written).shown(), shown);
        }
    }

    #[test]
    fn a_text_is_no_number() {
        for text in [
            "", "-", ".", "e5", "1e", "1e+", "0x", "-0x1", "1_0", "1.2.3", ".nan", "é1",
        ] {
            assert!(Number::read(text).is_none(), "{text}");
        }
    }
}
