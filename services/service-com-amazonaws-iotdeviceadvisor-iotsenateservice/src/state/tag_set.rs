// SPDX-License-Identifier: CC0-1.0

//! What a TAG a request names has to satisfy — and what it does not.
//!
//! `CreateSuiteDefinitionRequest$tags` and `TagResourceRequest$tags` both carry a `TagMap`
//! whose key targets `String128` (`len 1..128`) and whose value targets `String256`
//! (`len 1..256`), with the map itself `len 0..50`
//! (`smithy_query(query="shape",shape="TagMap,String128,String256",model_path="services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice/smithy-model/com-amazonaws-iotdeviceadvisor-iotsenateservice.json")`).
//!
//! Of those bounds Device Advisor decides a request by the CEILINGS and by the size of the
//! set: a key longer than its shape admits, a value longer than its shape admits, and a set
//! past the per-resource tag quota are each refused. The FLOORS it does not apply — an empty
//! tag value is accepted and stored, where `String256`'s `min 1` would refuse it — so the
//! member carries `skip_validation` in `crate::ops::types` and the rules the service does
//! apply live here, once, for both operations that accept a tag map.
//!
//! The KEY is also the one constraint class no walk ahead of a handler can reach: a map's
//! key is written against the map member's own schema and becomes the PATH SEGMENT of the
//! entry's value rather than a constrained leaf of its own
//! (`vendor/smithy-schema-server/src/constraints.rs`), so the handler that accepts the map
//! is the only place a rule on a key can be applied at all.
//!
//! Neither the CHECK nor the WORDING is this crate's own: the sentence a requirement is
//! stated in, the bracketed list a map-key clause carries it as, the clause a refused value
//! earns and the envelope counting them are `service-common`'s
//! ([`::service_common::validation_message`]), so a refusal made here reads exactly like one
//! the request boundary would have made — except that the offending value is quoted WHOLE
//! rather than elided with a byte count, which is text the service never sends.

use std::collections::BTreeMap;

use ::service_common::validation_message::{
    collection_clause, envelope_over, map_key_clause_quoting, requirement,
};
use ::smithy_server_runtime::ViolationKind;

/// The member a request's tag map is reported at: both operations that accept one bind it
/// to `tags`, and nothing recorded shows either naming it otherwise.
pub const TAG_MAP_MEMBER: &str = "tags";

/// The shortest a tag KEY may be — `TagMap`'s key targets `String128`, `len 1..128`.
pub const MIN_TAG_KEY_LENGTH: i64 = 1;

/// The longest a tag KEY may be. See [`MIN_TAG_KEY_LENGTH`].
pub const MAX_TAG_KEY_LENGTH: i64 = 128;

/// The longest a tag VALUE may be — `TagMap`'s value targets `String256`, `len 1..256`,
/// whose MINIMUM this service does not apply ([`tag_violation`]).
pub const MAX_TAG_VALUE_LENGTH: i64 = 256;

/// How many entries one refusal states a clause about.
///
/// A clause about a value quotes the value it refused, so a refusal that named every entry
/// of an arbitrarily large request would let one request size the response answering it. The
/// most entries a caller can usefully be told about is the most a resource may hold
/// ([`super::MAX_TAGS_PER_RESOURCE`]): a request naming more than that cannot be served
/// whatever its entries say.
const MAX_STATED_ENTRIES: usize = super::MAX_TAGS_PER_RESOURCE;

/// The refusal the tag set `tags` earns, or `None` when every entry of it satisfies what
/// this service holds a tag to.
///
/// `member` is the member the operation reports its map under ([`TAG_MAP_MEMBER`]). Two
/// classes, in one envelope, counted the way the request boundary counts its own findings:
///
/// * the map's KEYS, stated as ONE clause at the member — the constraint belongs to the
///   key's shape rather than to one entry, so the clause quotes the map (in key order, and
///   only while its rendering is inside the largest value a clause quotes) and states the
///   whole constraint a key has to satisfy;
/// * each VALUE longer than its own shape admits, stated at the entry it was sent at.
///
/// Every length is counted in CHARACTERS, as a `@length` is everywhere in this emulator, so
/// a bound in characters is not a bound in bytes. The entries are walked in KEY order: a map
/// reaches a handler unordered, so that is the one order derivable from the entries
/// themselves, which is what gives one request exactly one refusal text.
pub fn tag_violation(member: &str, tags: &BTreeMap<String, String>) -> Option<String> {
    let characters = |value: &str| i64::try_from(value.chars().count()).unwrap_or(i64::MAX);
    let mut clauses: Vec<String> = Vec::new();

    let key_outside = |key: &String| {
        !(MIN_TAG_KEY_LENGTH..=MAX_TAG_KEY_LENGTH).contains(&characters(key))
    };
    if tags.keys().any(key_outside) {
        let entries: Vec<(&str, String)> = tags
            .iter()
            .take(MAX_STATED_ENTRIES)
            .map(|(key, value)| (key.as_str(), value.clone()))
            .collect();
        clauses.push(map_key_clause_quoting(
            member,
            ::service_common::validation::rendered_map_in_key_order(&entries).as_deref(),
            MIN_TAG_KEY_LENGTH,
            MAX_TAG_KEY_LENGTH,
            // `String128` carries no `@pattern`, so the list names the two bounds and
            // nothing more.
            None,
        ));
    }

    for (key, value) in tags.iter().take(MAX_STATED_ENTRIES) {
        if characters(value) > MAX_TAG_VALUE_LENGTH {
            // The entry's own path, as the walk spells one: the member first, because a
            // caller's key may itself carry a `.`.
            clauses.push(collection_clause(
                &format!("{member}.{key}"),
                Some(value),
                &requirement(ViolationKind::MaxLength(MAX_TAG_VALUE_LENGTH)),
            ));
        }
    }

    envelope_over(&clauses).map(super::bounded_message)
}

/// The sentence a tag set past the per-resource tag quota is refused with.
///
/// Entirely FIXED text whose one variable part is the quota itself
/// ([`super::MAX_TAGS_PER_RESOURCE`]): it states the condition — the set the call would
/// LEAVE the resource holding, not the number of entries this one request carried — and
/// interpolates nothing from the request, so the same sentence answers a call naming one
/// entry too many and one naming a thousand.
pub fn tag_quota_message() -> String {
    format!(
        "The resultant tag set must not have more than {} user tags.",
        super::MAX_TAGS_PER_RESOURCE
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tag map in key order, for the rows below.
    fn tags(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// The requirement a map-key clause of this service states.
    const KEY_REQUIREMENT: &str = "at 'tags' failed to satisfy constraint: Map keys must \
                                   satisfy constraint: [Member must have length less than or \
                                   equal to 128, Member must have length greater than or \
                                   equal to 1]";

    /// RULE: a tag is judged by the CEILINGS its shapes publish and not by their floors —
    /// over keys and values at both bounds, one past each, multi-byte characters at a bound
    /// (a `@length` counts characters), and an empty value, which `String256`'s minimum
    /// would refuse and this service serves.
    #[test]
    fn a_tag_is_judged_by_the_published_ceilings_and_not_by_the_floors() {
        let max_key = usize::try_from(MAX_TAG_KEY_LENGTH).expect("the bound is a usable length");
        let max_value =
            usize::try_from(MAX_TAG_VALUE_LENGTH).expect("the bound is a usable length");
        // (case, the entries, the clause the refusal has to state, if any)
        let rows: Vec<(&str, BTreeMap<String, String>, Option<&str>)> = vec![
            ("no tags at all", tags(&[]), None),
            ("a key at the minimum length", tags(&[("k", "v")]), None),
            ("a key at the maximum length", tags(&[(&"k".repeat(max_key), "v")]), None),
            (
                "a multi-byte key at the maximum length",
                tags(&[(&"é".repeat(max_key), "v")]),
                None,
            ),
            (
                "a key one past the maximum",
                tags(&[(&"k".repeat(max_key + 1), "v")]),
                Some(KEY_REQUIREMENT),
            ),
            ("an empty key", tags(&[("", "v")]), Some(KEY_REQUIREMENT)),
            ("a value at the maximum length", tags(&[("env", &"v".repeat(max_value))]), None),
            (
                "a multi-byte value at the maximum length",
                tags(&[("env", &"é".repeat(max_value))]),
                None,
            ),
            ("an empty value, below the published minimum", tags(&[("env", "")]), None),
            (
                "a value one past the maximum",
                tags(&[("env", &"v".repeat(max_value + 1))]),
                Some(
                    "at 'tags.env' failed to satisfy constraint: Member must have length less \
                     than or equal to 256",
                ),
            ),
        ];

        for (case, entries, expected) in rows {
            let violation = tag_violation(TAG_MAP_MEMBER, &entries);
            match expected {
                None => assert!(
                    violation.is_none(),
                    "case {case:?}: expected the set to be served, got {violation:?}"
                ),
                Some(clause) => {
                    let message = violation.unwrap_or_else(|| {
                        panic!("case {case:?}: expected the set to be refused")
                    });
                    assert!(
                        message.contains(clause),
                        "case {case:?}: the refusal must state {clause:?}, got {message:?}"
                    );
                    assert!(
                        message.starts_with("1 validation error detected: "),
                        "case {case:?}: one fault is one counted finding, got {message:?}"
                    );
                    assert!(
                        message.chars().count() <= super::super::MAX_MESSAGE_LENGTH,
                        "case {case:?}: a refusal must fit the member it travels in, got {} \
                         characters",
                        message.chars().count()
                    );
                }
            }
        }
    }

    /// RULE: a request that breaks both halves at once earns ONE envelope counting both
    /// findings, and an over-long value is quoted whole rather than elided.
    #[test]
    fn both_classes_are_counted_in_one_envelope() {
        let over_long_key = "k".repeat(usize::try_from(MAX_TAG_KEY_LENGTH).unwrap_or(128) + 1);
        let over_long_value = "v".repeat(usize::try_from(MAX_TAG_VALUE_LENGTH).unwrap_or(256) + 1);
        let entries = tags(&[(&over_long_key, "v"), ("env", &over_long_value)]);
        let message = tag_violation(TAG_MAP_MEMBER, &entries)
            .expect("a set breaking both halves is refused");
        assert!(
            message.starts_with("2 validation errors detected: "),
            "two faults are two counted findings, got {message:?}"
        );
        assert!(
            message.contains(&over_long_value),
            "the offending value is quoted whole, got {message:?}"
        );
        assert!(
            !message.contains("bytes]"),
            "the service states no byte-count elision, got {message:?}"
        );
    }
}
