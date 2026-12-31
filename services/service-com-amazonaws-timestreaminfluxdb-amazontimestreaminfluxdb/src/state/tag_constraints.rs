// SPDX-License-Identifier: CC0-1.0

//! The constraints a request's `tags` map must satisfy, and the refusal a map that breaks
//! one gets.
//!
//! Every operation of this service that takes tags takes them as a `RequestTagMap`, whose
//! key is a `TagKey` and whose value is a `TagValue`
//! (`smithy_query(query="shape", shape="RequestTagMap,TagKey,TagValue")`). The framework's
//! boundary walk enforces what a map's VALUES declare and cannot enforce what its KEYS
//! declare — a map key is a value the client chose, and the validating walk captures it as
//! the path segment of the entry rather than as a constrained leaf — so a request carrying
//! a key outside the modelled bounds reaches the handler with the map unexamined.
//!
//! Every operation that takes tags asks this module about them FIRST, before it resolves
//! the resource the request names: a tag the model does not admit is a fact about the
//! REQUEST, so it is reported as that whatever the rest of the request addresses, and a
//! refused request mints, writes and moves nothing. The two sentences such a refusal states
//! live with the error channel ([`crate::scaffolded::INVALID_TAG_KEY_MESSAGE`] and
//! [`crate::scaffolded::INVALID_TAG_VALUE_MESSAGE`]), beside the class it is named by, so
//! the boundary walk's own finding about a tag VALUE is stated in the same words this check
//! states — see [`crate::service::validation_refusal`].

use std::collections::HashMap;
use std::ops::RangeInclusive;

use crate::scaffolded::Scaffolded;

/// The lengths the modelled `TagKey` admits (`@length 1..128`), in Unicode code points —
/// the unit a Smithy `@length` on a string counts.
pub const TAG_KEY_LENGTH: RangeInclusive<usize> = 1..=128;

/// The lengths the modelled `TagValue` admits (`@length 0..256`), counted the same way: a
/// value may be EMPTY, so the floor is zero and only the ceiling refuses anything.
pub const TAG_VALUE_LENGTH: RangeInclusive<usize> = 0..=256;

/// `tags` as the request carried them, or the refusal the map earns — `Ok(())` for a
/// request that carried none at all, since an absent optional member breaks nothing.
///
/// The VALUES of the whole map are read before any key, which is the order the two halves
/// are reported in on the wire: the boundary walk states a refused tag value before any
/// handler runs, so a map breaking both halves is refused for its value and the key half is
/// the only one left for this check to find. Reading all values first also makes the answer
/// independent of the order the map's entries happen to be iterated in.
///
/// Generic over the operation's own modelled error enum because this refusal is none of
/// them — it travels through the error channel's own variant — so a handler lifts it with
/// `?` alone.
pub fn check_request_tags<E>(tags: Option<&HashMap<String, String>>) -> Result<(), Scaffolded<E>> {
    let Some(tags) = tags else {
        return Ok(());
    };
    if tags
        .values()
        .any(|value| !TAG_VALUE_LENGTH.contains(&value.chars().count()))
    {
        return Err(Scaffolded::invalid_tag_value());
    }
    if tags
        .keys()
        .any(|key| !TAG_KEY_LENGTH.contains(&key.chars().count()))
    {
        return Err(Scaffolded::invalid_tag_key());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::scaffolded::{INVALID_TAG_KEY_MESSAGE, INVALID_TAG_VALUE_MESSAGE};

    /// The sentence `tags` earns, or `None` for a map this service admits.
    fn refusal(tags: Option<&HashMap<String, String>>) -> Option<&'static str> {
        match check_request_tags::<()>(tags) {
            Ok(()) => None,
            Err(Scaffolded::InvalidTagParameter(refused)) => Some(refused.message),
            Err(_) => panic!("a tag refusal is stated as the parameter-value class"),
        }
    }

    /// One tag map, built from one entry.
    fn one(key: &str, value: &str) -> HashMap<String, String> {
        HashMap::from([(key.to_string(), value.to_string())])
    }

    /// RULE: a tag entry is admitted exactly when its key and its value sit inside the
    /// lengths the model declares for them, and a map that breaks either bound is refused
    /// for the half that broke.
    ///
    /// The rows sit on both published bounds of each half and one past each of them, on
    /// the empty value the `TagValue` floor admits and the empty key the `TagKey` floor
    /// does not, and on a multi-byte key and value — the length being counted in code
    /// points, a key of 128 non-ASCII characters is admitted while one of 129 is not.
    #[test]
    fn a_tag_is_admitted_exactly_inside_the_modelled_lengths() {
        let key_min = *TAG_KEY_LENGTH.start();
        let key_max = *TAG_KEY_LENGTH.end();
        let value_max = *TAG_VALUE_LENGTH.end();
        let rows: Vec<(&str, HashMap<String, String>, Option<&str>)> = vec![
            ("a key at the modelled minimum", one(&"k".repeat(key_min), "v"), None),
            ("a key at the modelled maximum", one(&"k".repeat(key_max), "v"), None),
            (
                "a key one past the modelled maximum",
                one(&"k".repeat(key_max + 1), "v"),
                Some(INVALID_TAG_KEY_MESSAGE),
            ),
            (
                "a key one under the modelled minimum",
                one("", "v"),
                Some(INVALID_TAG_KEY_MESSAGE),
            ),
            (
                "a multi-byte key at the modelled maximum",
                one(&"é".repeat(key_max), "v"),
                None,
            ),
            (
                "a multi-byte key one past the modelled maximum",
                one(&"é".repeat(key_max + 1), "v"),
                Some(INVALID_TAG_KEY_MESSAGE),
            ),
            ("a value at the modelled minimum", one("k", ""), None),
            ("a value at the modelled maximum", one("k", &"v".repeat(value_max)), None),
            (
                "a value one past the modelled maximum",
                one("k", &"v".repeat(value_max + 1)),
                Some(INVALID_TAG_VALUE_MESSAGE),
            ),
            (
                "a multi-byte value one past the modelled maximum",
                one("k", &"é".repeat(value_max + 1)),
                Some(INVALID_TAG_VALUE_MESSAGE),
            ),
            (
                "one admitted entry beside one whose value is too long",
                HashMap::from([
                    ("env".to_string(), "prod".to_string()),
                    ("long".to_string(), "v".repeat(value_max + 1)),
                ]),
                Some(INVALID_TAG_VALUE_MESSAGE),
            ),
            (
                "a map breaking both bounds, which is refused for the value",
                HashMap::from([
                    ("k".repeat(key_max + 1), "v".to_string()),
                    ("short".to_string(), "v".repeat(value_max + 1)),
                ]),
                Some(INVALID_TAG_VALUE_MESSAGE),
            ),
        ];

        for (case, tags, expected) in rows {
            let stated = refusal(Some(&tags));
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a request that carries no tags at all, and one that carries an empty map,
    /// break no tag constraint — the map's own `@length` is the boundary walk's to state,
    /// not this check's.
    #[test]
    fn a_request_with_no_tag_entries_breaks_no_tag_constraint() {
        for (case, tags) in [
            ("no `tags` member at all", None),
            ("an empty `tags` map", Some(HashMap::new())),
        ] {
            let stated = refusal(tags.as_ref());
            assert_eq!(
                stated, None,
                "case {case:?}: expected no tag refusal, got {stated:?}"
            );
        }
    }
}
