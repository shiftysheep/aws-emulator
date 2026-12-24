// SPDX-License-Identifier: CC0-1.0

//! Comparing two strings in a CONST context.
//!
//! `str::eq` is not a `const fn`, so a const table that reads another const table by NAME —
//! one published catalog keyed by an engine version, an instance family or a parameter — has
//! to compare the two literals itself. That comparison is one function, here, rather than one
//! per catalog.

/// Whether two string literals are equal, in a const context.
pub const fn eq(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The comparison answers what `str::eq` answers, at compile time and at run time.
    #[test]
    fn two_literals_compare_the_way_the_standard_comparison_does() {
        // Rows differ along what the rule generalises over: equal values, values differing in
        // one byte, in length, in case, and the empty value.
        let cases: [(&str, &str); 7] = [
            ("1.4.8.0", "1.4.8.0"),
            ("1.4.8.0", "1.4.8.1"),
            ("1.4.8.0", "1.4.8"),
            ("neptune1.4", "neptune1.4"),
            ("neptune1.4", "NEPTUNE1.4"),
            ("", ""),
            ("", "r6g"),
        ];
        for (left, right) in cases {
            assert_eq!(
                eq(left, right),
                left == right,
                "case ({left:?}, {right:?}): expected {}",
                left == right
            );
        }
    }
}
