// SPDX-License-Identifier: CC0-1.0

//! The constraints a `MetadataMap` KEY carries, and the refusal a key outside them earns.
//!
//! A map's KEY is the one constrained leaf no walk ahead of a handler judges: the validating
//! walk treats a key as a path SEGMENT rather than as a value of the key shape, so a map's
//! own `@length` and its VALUE shape's constraints are reported before any handler runs while
//! its KEY shape's are not. They are therefore applied here, and every operation of this
//! service that takes a `MetadataMap` — the metadata a record is written with, and the
//! metadata a listing filters on — applies them through this one module, so one map cannot be
//! judged two ways.
//!
//! What the refusal SAYS is the report the walk states for the same member: the framework's
//! envelope and clause over the MAP member, listing the key shape's whole declared constraint
//! set (`service_common::validation_message::map_key_refusal`), with the `@pattern` rendered
//! the way every other clause of this service renders one — without the whole-value anchors
//! the model writes around it ([`crate::service::validation`]) — and with no value half at
//! all, which is what a clause about this service's metadata map states
//! ([`crate::service::validation::states_the_submitted_value`]).

use crate::ops::types::ValidationException;

/// The member a clause about the metadata a record is written with names: the lowerCamel
/// spelling the validating walk reports a violation of a top-level member at.
pub const METADATA_MEMBER: &str = "metadata";

/// The member a clause about the metadata a listing filters on names.
pub const METADATA_FILTERS_MEMBER: &str = "metadataFilters";

/// The fewest characters a metadata key carries: `MetadataKey`'s modelled `@length`
/// (`smithy_query query="shape" shape="MetadataKey"` -> `length {min: 1, max: 128}`).
pub const METADATA_KEY_MIN_LENGTH: i64 = 1;

/// The most characters a metadata key carries ([`METADATA_KEY_MIN_LENGTH`] names the source).
pub const METADATA_KEY_MAX_LENGTH: i64 = 128;

/// The expression a metadata key has to satisfy: `MetadataKey`'s modelled `@pattern`, written
/// as the model writes it. Its own doc says what the alphabet is for — "letters, digits,
/// hyphens (-), and underscores (_). Dots are not allowed, because a query uses dots to
/// separate nested field names."
pub const METADATA_KEY_PATTERN: &str = "^[a-zA-Z0-9_-]+$";

/// Whether `key` satisfies everything `MetadataKey` declares: its `@length` bounds, counted
/// in CHARACTERS as the walk counts every other length of this service, and the alphabet its
/// `@pattern` admits.
#[must_use]
pub fn is_metadata_key(key: &str) -> bool {
    let length = i64::try_from(key.chars().count()).unwrap_or(i64::MAX);
    (METADATA_KEY_MIN_LENGTH..=METADATA_KEY_MAX_LENGTH).contains(&length)
        && key
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
}

/// The refusal a metadata map holding a key outside [`is_metadata_key`] earns at
/// `member_path`, and `None` when every key it holds is one — a map with no entries included.
///
/// ONE clause however many keys are at fault: the clause names the member and lists what a
/// key of it has to satisfy, which is the same sentence for every offending key, so one
/// offending map is one validation error.
#[must_use]
pub fn metadata_key_refusal<'a>(
    member_path: &str,
    keys: impl IntoIterator<Item = &'a String>,
) -> Option<ValidationException> {
    if keys.into_iter().all(|key| is_metadata_key(key)) {
        return None;
    }
    Some(ValidationException {
        message: ::service_common::validation_message::map_key_refusal(
            member_path,
            METADATA_KEY_MIN_LENGTH,
            METADATA_KEY_MAX_LENGTH,
            &::service_common::validation::unanchored(METADATA_KEY_PATTERN),
        ),
        // The refusal belongs to the constraint walk's own class, and that walk's refusals
        // carry the message alone: a clause this module has to state for the one constraint
        // class the walk does not report reads exactly like the clauses beside it.
        reason: None,
        field_list: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The report a refused map earns at `member_path`.
    fn expected(member_path: &str) -> String {
        format!(
            "1 validation error detected: Value at '{member_path}' failed to satisfy \
             constraint: Map keys must satisfy constraint: [Member must have length less than \
             or equal to {METADATA_KEY_MAX_LENGTH}, Member must have length greater than or \
             equal to {METADATA_KEY_MIN_LENGTH}, Member must satisfy regular expression \
             pattern: [a-zA-Z0-9_-]+]"
        )
    }

    /// A key at each published bound, one past each of them, and one outside the alphabet:
    /// what `MetadataKey` declares, applied to the key itself.
    #[test]
    fn a_key_outside_the_declared_key_shape_is_refused_and_one_inside_it_is_not() {
        let at_maximum = "k".repeat(usize::try_from(METADATA_KEY_MAX_LENGTH).unwrap_or_default());
        let past_maximum = format!("{at_maximum}k");
        let rows: &[(&str, String, bool)] = &[
            ("a one-character key, the length minimum", "k".to_string(), false),
            ("a key at the length maximum", at_maximum.clone(), false),
            ("a key one character past the maximum", past_maximum, true),
            ("an empty key, under the minimum", String::new(), true),
            ("digits, hyphens and underscores", "a_9-Z".to_string(), false),
            ("a key carrying a dot", "phase.one".to_string(), true),
            ("a key carrying a space", "phase one".to_string(), true),
            ("a key outside ASCII", "phasé".to_string(), true),
        ];
        for (case, key, refused) in rows {
            let keys = vec![key.clone()];
            let stated = metadata_key_refusal(METADATA_MEMBER, &keys);
            assert_eq!(
                stated.is_some(),
                *refused,
                "case {case:?}: expected refused={refused}, got {:?}",
                stated.as_ref().map(|refusal| refusal.message.clone())
            );
            if let Some(refusal) = stated {
                assert_eq!(
                    refusal.message,
                    expected(METADATA_MEMBER),
                    "case {case:?}: expected the map-keys clause"
                );
            }
        }
    }

    /// The clause is stated at the member the request carried the map on, whichever of this
    /// service's metadata members that is, and it is ONE clause however many keys are at
    /// fault.
    #[test]
    fn the_refusal_names_the_member_it_is_about_once() {
        let keys = vec![
            "well_formed".to_string(),
            "phase.one".to_string(),
            "k".repeat(200),
        ];
        for member in [METADATA_MEMBER, METADATA_FILTERS_MEMBER] {
            let refusal =
                metadata_key_refusal(member, &keys).expect("two keys outside the key shape");
            assert_eq!(
                refusal.message,
                expected(member),
                "case {member:?}: expected one clause naming the member, got {:?}",
                refusal.message
            );
        }
    }

    /// A map whose every key is a `MetadataKey`, and a map with no entries at all, are
    /// nothing to refuse.
    #[test]
    fn a_map_whose_keys_are_all_well_formed_is_not_refused() {
        let rows: &[(&str, Vec<String>)] = &[
            ("no entries at all", Vec::new()),
            (
                "every key inside the key shape",
                vec!["phase".to_string(), "run-1".to_string(), "A_9".to_string()],
            ),
        ];
        for (case, keys) in rows {
            let stated = metadata_key_refusal(METADATA_FILTERS_MEMBER, keys);
            assert!(
                stated.is_none(),
                "case {case:?}: expected the map to be accepted, got {:?}",
                stated.map(|refusal| refusal.message)
            );
        }
    }
}
