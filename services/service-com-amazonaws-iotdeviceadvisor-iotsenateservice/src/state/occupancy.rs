// SPDX-License-Identifier: CC0-1.0

//! How long a value this store KEEPS may be, when the service itself does not bound it.
//!
//! Device Advisor accepts a root-group document, and an idempotency token, outside the
//! `@length` its shape publishes (`crate::ops::types`, `crate::state::tag_set`), and this
//! store keeps both: the document is the configuration a suite runs, and the token is the
//! key a retry is recognised by. Neither is bounded by the model any more, so without a
//! ceiling here a caller could grow one record of the in-memory store without limit.
//!
//! The ceilings below are OCCUPANCY BOUNDS this emulator chooses — not a claim about a
//! published AWS quota, exactly as [`super::MAX_SUITE_DEFINITIONS`] bounds how many records
//! the store holds at once. Each is set far past every bound the model publishes for the
//! member, so a caller sending a value of any size the service itself would accept never
//! meets one; past it the creation is refused with the modelled client-input error, the way
//! a real service refuses a request past the size it accepts at all.

/// The longest root-group document this store keeps.
///
/// `RootGroup` publishes `len 0..2048` and the service serves a longer document, so this is
/// an occupancy ceiling rather than that bound: 32 times the published maximum, which is far
/// past any document a suite's groups could spell and still bounds one stored record.
pub const MAX_STORED_ROOT_GROUP_LENGTH: usize = 32 * 2048;

/// The longest `clientToken` this store keeps as the key a retry is recognised by.
///
/// `ClientToken` publishes `len 1..64` and the service serves a longer token, so this is an
/// occupancy ceiling rather than that bound: 64 times the published maximum.
pub const MAX_STORED_CLIENT_TOKEN_LENGTH: usize = 64 * 64;

/// The refusal a value longer than the store keeps earns, or `None` while it fits.
///
/// `member` is the member the value travelled in, and the sentence states the ceiling and
/// the length that met it — the two facts a caller needs — and nothing of the value itself,
/// which at this size is precisely what a message may not quote.
pub fn oversized_value_violation(member: &str, value: &str, ceiling: usize) -> Option<String> {
    let length = value.chars().count();
    (length > ceiling).then(|| {
        super::bounded_message(format!(
            "Cannot store a {member} of {length} characters: this account keeps at most \
             {ceiling} characters of it"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a value is refused exactly past the ceiling, counted in characters, and the
    /// refusal states the ceiling rather than the value.
    #[test]
    fn a_value_is_refused_exactly_past_the_ceiling() {
        let ceiling = 16usize;
        // (case, the value, whether it is refused)
        let rows: Vec<(&str, String, bool)> = vec![
            ("an empty value", String::new(), false),
            ("one character inside the ceiling", "v".repeat(ceiling - 1), false),
            ("exactly at the ceiling", "v".repeat(ceiling), false),
            ("one character past the ceiling", "v".repeat(ceiling + 1), true),
            ("far past the ceiling", "v".repeat(ceiling * 100), true),
            (
                "multi-byte characters at the ceiling, counted in characters",
                "é".repeat(ceiling),
                false,
            ),
            ("multi-byte characters past the ceiling", "é".repeat(ceiling + 1), true),
        ];

        for (case, value, refused) in rows {
            let violation = oversized_value_violation("rootGroup", &value, ceiling);
            assert_eq!(
                violation.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {violation:?}"
            );
            if let Some(message) = violation {
                assert!(
                    message.contains(&ceiling.to_string()) && message.contains("rootGroup"),
                    "case {case:?}: the refusal must state the member and the ceiling, got \
                     {message:?}"
                );
                assert!(
                    !message.contains(&value),
                    "case {case:?}: a value of this size must not be quoted at all"
                );
            }
        }
    }

    /// The ceilings leave every value the SERVICE accepts inside them: each is far past the
    /// bound its member's shape publishes, so no caller sending a value of a size Device
    /// Advisor serves ever meets one.
    #[test]
    fn every_ceiling_is_far_past_the_published_bound() {
        // (case, the ceiling, the bound the member publishes)
        for (case, ceiling, published) in [
            ("rootGroup", MAX_STORED_ROOT_GROUP_LENGTH, 2048usize),
            ("clientToken", MAX_STORED_CLIENT_TOKEN_LENGTH, 64),
        ] {
            assert!(
                ceiling >= published * 32,
                "case {case:?}: the ceiling {ceiling} must leave room well past the published \
                 {published}"
            );
        }
    }
}
