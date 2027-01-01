// SPDX-License-Identifier: CC0-1.0

//! The ONE report a request whose tag collection carries an entry outside the window the
//! model publishes for it is refused with.
//!
//! `TagMap`'s key targets `TagKey` (`@length(min: 1, max: 128)`) and its value `TagValue`
//! (`@length(min: 0, max: 256)`)
//! (`smithy_query(query="shape",shape="TagMap,TagKey,TagValue")`), and the collection reaches
//! this service in the BODY of the two operations that write one — the create that carries a
//! collection of its own and the tag-plane write — so a collection breaking either window is
//! refused by the request-validation layer in front of the handlers rather than by a handler
//! in words of its own:
//!
//! * the clause is stated at the COLLECTION member, quoting the whole map the request carried
//!   and nesting EVERY requirement the broken side has — not at the entry that broke one with
//!   the one bound it broke, which is where the framework's walk reports a map's value;
//! * the member it names is the name that layer gives the tags a request ADDS
//!   ([`ADDED_TAGS_MEMBER`]), not the `tags` member the model binds the collection to on the
//!   wire;
//! * it is carried by the class that layer refuses a body with
//!   (`::service_common::front_door::BAD_REQUEST_EXCEPTION`, which this model declares
//!   nowhere) rather than by one of the operation's modelled errors — the collection was
//!   weighed where the body was.
//!
//! A collection is ONE member, so a request whose collection breaks BOTH windows is one
//! refusal carrying a clause for each ([`tag_entry_report`] over
//! [`::service_common::validation_message::envelope_over`], the tree's one statement of AWS's
//! validation envelope), the key clause first — the order the two sides of an entry are read
//! in.
//!
//! Every sentence is the shared one each service of this emulator states
//! ([`::service_common::validation_message`], [`::service_common::validation`]), so this
//! service's clause cannot drift from another's, and the map is quoted in KEY order — the one
//! order derivable from the entries themselves — under the shared ceiling on how much of one
//! value a clause may quote.
//!
//! This is the one place the report is built, so the two layers that can state it cannot word
//! one collection two ways: the door in front of the handlers, which is where a value outside
//! its window is reported because the walk reports one ([`crate::service::tag_entry_bounds`]),
//! and each handler that writes a collection, which is where a KEY outside its window is
//! reported because no walk ahead of a handler reports a map's keys at all.

use ::service_common::validation::rendered_map_in_key_order;
use ::service_common::validation_message::{
    collection_clause, envelope_over, map_key_set_requirement, map_value_set_requirement,
    requirement,
};
use ::smithy_server_runtime::ViolationKind;

use super::{MAX_TAG_KEY_LENGTH, MAX_TAG_VALUE_LENGTH, MIN_TAG_KEY_LENGTH};

/// The member the resource-tagging layer names the tags a request ADDS at.
///
/// A member path is the name that layer REPORTS a value under, and a model states its member
/// names for the wire, so it is spelled here rather than read off an input shape: both writers
/// of a collection of this service bind it to `tags`, and both are reported at this name.
pub const ADDED_TAGS_MEMBER: &str = "addedTags";

/// The smallest `TagValue` the model admits (`@length(min: 0)`), which a nested requirement
/// states as the floor it is: a tag may name a key with no value at all.
pub const MIN_TAG_VALUE_LENGTH: usize = 0;

/// Both bounds of a window as a nested clause states them — the maximum first, each in the
/// framework's own words for that class — so a requirement nested in a grouped clause reads
/// exactly like one a reported member gets.
fn both_bounds(min: usize, max: usize) -> Vec<String> {
    vec![
        requirement(ViolationKind::MaxLength(bound(max))),
        requirement(ViolationKind::MinLength(bound(min))),
    ]
}

/// One published bound as the framework's requirement sentences carry it.
fn bound(length: usize) -> i64 {
    i64::try_from(length).unwrap_or(i64::MAX)
}

/// How many characters a value is, as a `@length` on a string counts one: a key or a value of
/// non-ASCII letters is bounded by how many letters it has, not by how many bytes they take.
fn counted(value: &str) -> usize {
    value.chars().count()
}

/// The report a request whose collection carries an entry outside either window is refused
/// with, or `None` when every entry of it is storable.
///
/// THE entry point every layer that weighs a collection of this service reaches: a collection
/// is one member, so one request is one refusal, carrying the key clause and the value clause
/// the collection earned. A request that carries no collection at all names no entry, so it has
/// nothing to refuse.
///
/// The clauses quote the WHOLE collection the request carried, in key order — one clause for
/// the member whatever entry got it wrong and however many did, which is what a clause about a
/// map's keys or values states.
#[must_use]
pub fn tag_entry_report<'a>(tags: impl IntoIterator<Item = (&'a str, &'a str)>) -> Option<String> {
    // Key order, which is the one order derivable from the entries themselves, and the order
    // both layers quote the same collection in.
    let sorted: ::std::collections::BTreeMap<&str, &str> = tags.into_iter().collect();
    let entries: Vec<(&str, String)> = sorted
        .iter()
        .map(|(key, value)| (*key, (*value).to_string()))
        .collect();
    let broken_key = sorted
        .keys()
        .any(|key| !(MIN_TAG_KEY_LENGTH..=MAX_TAG_KEY_LENGTH).contains(&counted(key)));
    let broken_value = sorted
        .values()
        .any(|value| !(MIN_TAG_VALUE_LENGTH..=MAX_TAG_VALUE_LENGTH).contains(&counted(value)));
    if !broken_key && !broken_value {
        return None;
    }
    let quoted = rendered_map_in_key_order(&entries);
    let clauses: Vec<String> = [
        broken_key.then(|| {
            collection_clause(
                ADDED_TAGS_MEMBER,
                quoted.as_deref(),
                &map_key_set_requirement(&both_bounds(MIN_TAG_KEY_LENGTH, MAX_TAG_KEY_LENGTH)),
            )
        }),
        broken_value.then(|| {
            collection_clause(
                ADDED_TAGS_MEMBER,
                quoted.as_deref(),
                &map_value_set_requirement(&both_bounds(
                    MIN_TAG_VALUE_LENGTH,
                    MAX_TAG_VALUE_LENGTH,
                )),
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    envelope_over(&clauses)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of a refusal table: what it exercises, the collection's entries, and the
    /// collection as the clause quotes it.
    type RefusedRow<'a> = (&'a str, Vec<(&'a str, &'a str)>, String);

    /// RULE: the requirements a nested clause states are the published window's, the maximum
    /// first, each in the framework's own words for that class.
    #[test]
    fn the_nested_set_states_the_maximum_then_the_minimum() {
        assert_eq!(
            both_bounds(MIN_TAG_KEY_LENGTH, MAX_TAG_KEY_LENGTH),
            vec![
                "Member must have length less than or equal to 128".to_string(),
                "Member must have length greater than or equal to 1".to_string(),
            ],
            "the key window's nested set must read as the framework words those two classes"
        );
        assert_eq!(
            both_bounds(MIN_TAG_VALUE_LENGTH, MAX_TAG_VALUE_LENGTH),
            vec![
                "Member must have length less than or equal to 256".to_string(),
                "Member must have length greater than or equal to 0".to_string(),
            ],
            "the value window's nested set must read as the framework words those two classes"
        );
    }

    /// RULE: a KEY outside its window earns the map-keys clause, naming the member the layer
    /// states the added tags at and quoting the whole collection in key order.
    ///
    /// The rows differ along which bound the key crosses (the minimum, with the empty key, and
    /// the maximum, one character past it and far past it), whether its characters are single-
    /// or multi-byte, how many entries the collection holds, and whether the offending key
    /// sits beside a storable one.
    #[test]
    fn a_key_outside_its_window_states_the_map_keys_clause() {
        let one_past = "k".repeat(MAX_TAG_KEY_LENGTH + 1);
        let far_past = "k".repeat(MAX_TAG_KEY_LENGTH * 4);
        // Counted in letters, so one accented letter past the maximum is one letter too many.
        let accented_past = "é".repeat(MAX_TAG_KEY_LENGTH + 1);
        // (case, the entries, the collection as the clause quotes it)
        let rows: Vec<RefusedRow<'_>> = vec![
            (
                "the empty key, which the minimum excludes",
                vec![("", "dev")],
                "{=dev}".to_string(),
            ),
            (
                "a key one character past the maximum",
                vec![(one_past.as_str(), "v")],
                format!("{{{one_past}=v}}"),
            ),
            (
                "a key far past the maximum",
                vec![(far_past.as_str(), "v")],
                format!("{{{far_past}=v}}"),
            ),
            (
                "a multi-byte key one character past the maximum",
                vec![(accented_past.as_str(), "v")],
                format!("{{{accented_past}=v}}"),
            ),
            (
                "an offending key beside two storable ones",
                vec![("env", "dev"), (one_past.as_str(), "v"), ("team", "obs")],
                format!("{{env=dev, {one_past}=v, team=obs}}"),
            ),
        ];
        for (case, entries, quoted) in rows {
            let report = tag_entry_report(entries);
            assert_eq!(
                report,
                Some(format!(
                    "1 validation error detected: Value '{quoted}' at 'addedTags' failed to \
                     satisfy constraint: Map keys must satisfy constraint: [Member must have \
                     length less than or equal to 128, Member must have length greater than or \
                     equal to 1]"
                )),
                "case {case:?}: expected the map-keys report"
            );
        }
    }

    /// RULE: a VALUE outside its window earns the map-value clause, at the same member and
    /// quoting the same collection.
    ///
    /// The rows differ along how far past the maximum the value sits, whether its characters
    /// are single- or multi-byte, and how many entries the collection holds.
    #[test]
    fn a_value_outside_its_window_states_the_map_value_clause() {
        let one_past = "v".repeat(MAX_TAG_VALUE_LENGTH + 1);
        let far_past = "v".repeat(MAX_TAG_VALUE_LENGTH * 4);
        let accented_past = "é".repeat(MAX_TAG_VALUE_LENGTH + 1);
        let rows: Vec<RefusedRow<'_>> = vec![
            (
                "a value one character past the maximum",
                vec![("team", one_past.as_str())],
                format!("{{team={one_past}}}"),
            ),
            (
                "a value far past the maximum",
                vec![("team", far_past.as_str())],
                format!("{{team={far_past}}}"),
            ),
            (
                "a multi-byte value one character past the maximum",
                vec![("team", accented_past.as_str())],
                format!("{{team={accented_past}}}"),
            ),
            (
                "an offending value beside a storable entry",
                vec![("env", "dev"), ("team", one_past.as_str())],
                format!("{{env=dev, team={one_past}}}"),
            ),
        ];
        for (case, entries, quoted) in rows {
            let report = tag_entry_report(entries);
            assert_eq!(
                report,
                Some(format!(
                    "1 validation error detected: Value '{quoted}' at 'addedTags' failed to \
                     satisfy constraint: Map value must satisfy constraint: [Member must have \
                     length less than or equal to 256, Member must have length greater than or \
                     equal to 0]"
                )),
                "case {case:?}: expected the map-value report"
            );
        }
    }

    /// A collection breaking BOTH windows is ONE report carrying both clauses, counted as the
    /// two validation errors they are, the key's clause first.
    #[test]
    fn a_collection_breaking_both_windows_states_both_clauses() {
        let long_key = "k".repeat(MAX_TAG_KEY_LENGTH + 1);
        let long_value = "v".repeat(MAX_TAG_VALUE_LENGTH + 1);
        let quoted = format!("{{{long_key}={long_value}}}");
        let report = tag_entry_report(vec![(long_key.as_str(), long_value.as_str())]);
        assert_eq!(
            report,
            Some(format!(
                "2 validation errors detected: Value '{quoted}' at 'addedTags' failed to satisfy \
                 constraint: Map keys must satisfy constraint: [Member must have length less \
                 than or equal to 128, Member must have length greater than or equal to 1]; \
                 Value '{quoted}' at 'addedTags' failed to satisfy constraint: Map value must \
                 satisfy constraint: [Member must have length less than or equal to 256, Member \
                 must have length greater than or equal to 0]"
            )),
            "case \"a key and a value both past their maximum\": expected one report carrying \
             both clauses"
        );
    }

    /// RULE's other half: a collection every entry of which is inside both windows — each
    /// published bound included — is nothing to refuse, and nor is a collection with no entry
    /// at all.
    #[test]
    fn a_collection_inside_both_windows_is_not_refused() {
        let shortest_key = "k".repeat(MIN_TAG_KEY_LENGTH);
        let longest_key = "k".repeat(MAX_TAG_KEY_LENGTH);
        let accented_key = "é".repeat(MAX_TAG_KEY_LENGTH);
        let longest_value = "v".repeat(MAX_TAG_VALUE_LENGTH);
        let accented_value = "é".repeat(MAX_TAG_VALUE_LENGTH);
        let rows: Vec<(&str, Vec<(&str, &str)>)> = vec![
            ("no entry at all", Vec::new()),
            (
                "the shortest key the window admits",
                vec![(shortest_key.as_str(), "v")],
            ),
            (
                "the longest key the window admits",
                vec![(longest_key.as_str(), "v")],
            ),
            (
                "the longest key the window admits, in multi-byte characters",
                vec![(accented_key.as_str(), "v")],
            ),
            (
                "the shortest value the window admits, which is the empty one",
                vec![("note", "")],
            ),
            (
                "the longest value the window admits",
                vec![("note", longest_value.as_str())],
            ),
            (
                "the longest value the window admits, in multi-byte characters",
                vec![("note", accented_value.as_str())],
            ),
            (
                "several storable entries at once",
                vec![("team", "payments"), ("env", "staging"), ("note", "")],
            ),
        ];
        for (case, entries) in rows {
            let report = tag_entry_report(entries);
            assert_eq!(
                report, None,
                "case {case:?}: expected nothing to refuse, got {report:?}"
            );
        }
    }
}
