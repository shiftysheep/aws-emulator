// SPDX-License-Identifier: CC0-1.0

//! The tags a resource CREATE carries, judged as the tags the call ADDS.
//!
//! A create that carries `tags` writes them with the resource it mints, and AppSync judges
//! that map before the resource exists: a key no tag could be addressed by leaves a resource
//! carrying a tag no caller can name, so the create is refused and nothing is written.
//!
//! The judgement is over the whole KEY RULE: `TagMap`'s key targets `TagKey`, `@length`
//! 1..128 with `@pattern "^(?!aws:)[ a-zA-Z+-=._:/]+$"`
//! (`smithy_query(query="shape", shape="TagMap,TagKey")`), and a map's keys are the one
//! constraint class no walk ahead of a handler reports — the validating walk treats a key as
//! a path segment rather than as a constrained leaf
//! (`vendor/smithy-schema-server/src/constraints.rs`), which is the same split
//! [`crate::state::is_environment_variable_key`] is there for — so the handler applies it.
//!
//! The two halves of that rule are worded differently, because the service words them
//! differently:
//!
//! * a key outside the shape's declared `@length` takes the validation report over the
//!   member AppSync names the added tags in (`addedTags`, [`ADDED_TAGS_MEMBER`]), quoting the
//!   map the request carried and listing what a key of it has to satisfy
//!   ([`::service_common::validation_message::map_key_refusal_quoting`], the tree's one
//!   statement of a map-key clause). It carries the key shape's two length requirements and
//!   no expression: the report states the requirements that judgement applies;
//! * a key holding a character tags may not hold, or sitting under the prefix AWS reserves,
//!   takes the TAGGING surface's own sentence for that ground
//!   ([`crate::state::tag_key_refusal`]) — the same sentence the tag write and the untag
//!   state, because it is one rule about one alphabet wherever a key is submitted.
//!
//! The map's VALUES are judged here too, against the ALPHABET a tag may hold
//! ([`crate::state::tag_value_refusal`]): a value satisfying `TagValue`'s expression can
//! still stand outside the set the service states, because that expression's `+-=` run is a
//! regex range, so the boundary's walk over the values cannot be the whole judgement (see
//! that module). The value's declared `@length` is the boundary's, and is not re-read here.
//!
//! Shared by every operation whose input carries a `TagMap` beside the resource it creates
//! (`CreateApi`, `CreateGraphqlApi`, `CreateChannelNamespace`, `CreateDomainName`), so one
//! unusable key or value is refused one way whichever resource the call mints.

use std::collections::HashMap;

use ::aws_smithy_schema_server::constraints::ViolationKind;

use super::{TagKeyOrigin, TAG_KEY_MAX_LEN, TAG_KEY_MIN_LEN};

/// The member AppSync states a create's tag map in: the tags the call ADDS, which is the map
/// its tagging judgement is made over rather than the request member they arrived on.
pub const ADDED_TAGS_MEMBER: &str = "addedTags";

/// Whether `key` is as long as a `TagKey` has to be: between [`TAG_KEY_MIN_LEN`] and
/// [`TAG_KEY_MAX_LEN`] characters, which is what `@length` counts on a string.
fn tag_key_length_admitted(key: &str) -> bool {
    (TAG_KEY_MIN_LEN..=TAG_KEY_MAX_LEN).contains(&key.chars().count())
}

/// The refusal text for a create whose `tags` carry a key no tag could be addressed by, or a
/// value no tag could hold, or `None` for a map every entry of which is a tag the service
/// stores — a request carrying no tags at all included.
///
/// A key outside `TagKey`'s declared `@length` states the report at the added-tags member:
/// ONE clause whatever key got it wrong and however many keys did, which is what a clause
/// about map keys states — the requirements are the key shape's whole declared set as the
/// judgement applies it, not the one bound a key crossed.
///
/// The map is quoted the way a clause quotes one — `{<key>=<value>, …}` in KEY order
/// ([`::service_common::validation::rendered_map_in_key_order`]) — because the map reaches a
/// handler as the built input's own unordered map, so the order the request wrote its entries
/// in is not there to state. A rendering past the largest value one clause quotes leaves the
/// clause without its value half rather than growing the answer with the request.
///
/// Every OTHER ground a key can be refused on — a character tags may not hold, the prefix
/// AWS reserves where the request is a CALLER's ([`super::TagKeyOrigin`]) — takes the tagging
/// surface's own sentence for it
/// ([`super::tag_key_refusal`]), and is stated after the report: a key the length rule
/// already refuses is not diagnosed twice. The keys are weighed in KEY order, so a map
/// getting two of them wrong is refused the same way on every call.
///
/// A VALUE outside the alphabet a tag may hold is refused last, in that same key order, with
/// the one sentence that states that alphabet ([`super::tag_value_refusal`]) — the same
/// sentence an out-of-alphabet key takes, because a tag's grammar is one rule however the
/// offending text reached the service.
pub fn added_tags_refusal(
    tags: Option<&HashMap<String, String>>,
    origin: TagKeyOrigin,
) -> Option<String> {
    let tags = tags?;
    if let Some(report) = added_tags_length_report(tags) {
        return Some(report);
    }
    let mut entries: Vec<(&str, &str)> = tags
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    entries.sort_unstable();
    if let Some(refusal) = entries
        .iter()
        .find_map(|(key, _)| super::tag_key_refusal(key, origin))
    {
        return Some(refusal);
    }
    entries
        .into_iter()
        .find_map(|(_, value)| super::tag_value_refusal(value))
}

/// The report for a `tags` map carrying a key outside `TagKey`'s declared `@length`, or
/// `None` when every key is inside it (see [`added_tags_refusal`]).
fn added_tags_length_report(tags: &HashMap<String, String>) -> Option<String> {
    if tags.keys().all(|key| tag_key_length_admitted(key)) {
        return None;
    }
    let entries: Vec<(&str, String)> = tags
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    let quoted = ::service_common::validation::rendered_map_in_key_order(&entries);
    Some(
        ::service_common::validation_message::map_key_refusal_quoting(
            ADDED_TAGS_MEMBER,
            quoted.as_deref(),
            TAG_KEY_MIN_LEN as i64,
            TAG_KEY_MAX_LEN as i64,
            // No expression: the report this surface states lists the length requirements
            // alone (see the module docs).
            None,
        ),
    )
}

/// The minimum length of a `TagValue`: the shape declares `min: 0`, so the empty string is
/// a value a tag may carry (`smithy_query(query="shape", shape="TagValue")`).
pub const TAG_VALUE_MIN_LEN: usize = 0;

/// The maximum length of a `TagValue` ([`TAG_VALUE_MIN_LEN`]).
pub const TAG_VALUE_MAX_LEN: usize = 256;

/// The report a refusal states for a tag whose VALUE is outside `TagValue`'s declared
/// `@length`, over the map `quoted` the call carried — or `None` when the map the clause
/// would quote is not in hand, which leaves the refusal to the clause the validating walk
/// built for the ENTRY.
///
/// The value shape's constraints are checked by that walk ON EACH ENTRY and reported at the
/// entry (`<map member>.<key>`) with the one bound that was crossed, where AppSync reports
/// them at the member it names the added tags by ([`ADDED_TAGS_MEMBER`]), quoting the whole
/// map that member held and listing the value shape's WHOLE declared set
/// ([`::service_common::validation_message::map_value_set_requirement`], the tree's one
/// statement of a map-value clause) — so one offending map is ONE validation error however
/// many of its entries got it wrong.
pub fn added_tags_value_report(quoted: Option<&str>) -> Option<String> {
    let requirements = [
        ::service_common::validation_message::requirement(ViolationKind::MaxLength(
            TAG_VALUE_MAX_LEN as i64,
        )),
        ::service_common::validation_message::requirement(ViolationKind::MinLength(
            TAG_VALUE_MIN_LEN as i64,
        )),
    ];
    let clause = format!(
        "Value '{}' at '{ADDED_TAGS_MEMBER}' failed to satisfy constraint: {}",
        quoted?,
        ::service_common::validation_message::map_value_set_requirement(&requirements),
    );
    ::service_common::validation_message::envelope_over(&[clause])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The report a refusal states for the map `quoted`.
    fn expected(quoted: &str) -> String {
        format!(
            "1 validation error detected: Value '{quoted}' at '{ADDED_TAGS_MEMBER}' failed to \
             satisfy constraint: Map keys must satisfy constraint: [Member must have length \
             less than or equal to {TAG_KEY_MAX_LEN}, Member must have length greater than or \
             equal to {TAG_KEY_MIN_LEN}]"
        )
    }

    /// `pairs` as a tag map.
    fn tags(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// One row of the refused table: what it exercises, the map's entries, and the map as
    /// the clause quotes it.
    type Row<'a> = (&'a str, Vec<(&'a str, &'a str)>, &'a str);

    /// RULE: a key outside the key shape's declared `@length` refuses the create, with the
    /// report naming the added-tags member, quoting the submitted map in key order and
    /// listing both length requirements.
    ///
    /// The rows differ along WHICH bound the key crosses (the minimum, with the empty key,
    /// and the maximum, one character past it and far past it), how many entries the map
    /// holds, and whether the offending key sits beside well-formed ones.
    #[test]
    fn a_key_outside_the_declared_length_states_the_added_tags_report() {
        let one_past = "k".repeat(TAG_KEY_MAX_LEN + 1);
        let far_past = "k".repeat(TAG_KEY_MAX_LEN * 3);
        let rows: &[Row<'_>] = &[
            (
                "the empty key alone",
                vec![("", "empty-key")],
                "{=empty-key}",
            ),
            (
                "the empty key beside a well-formed one",
                vec![("", "none"), ("stage", "beta")],
                "{=none, stage=beta}",
            ),
            (
                "a key one character past the maximum",
                vec![(one_past.as_str(), "v")],
                &format!("{{{one_past}=v}}"),
            ),
            (
                "a key far past the maximum",
                vec![(far_past.as_str(), "v")],
                &format!("{{{far_past}=v}}"),
            ),
        ];
        for (case, pairs, quoted) in rows {
            let refusal = added_tags_refusal(Some(&tags(pairs)), TagKeyOrigin::Caller);
            assert_eq!(
                refusal.as_deref(),
                Some(expected(quoted).as_str()),
                "case {case:?}: expected the added-tags report, got {refusal:?}"
            );
        }
    }

    /// RULE's other half: a map whose keys are all inside the declared bounds — each
    /// published bound included — is nothing to refuse, and nor is a request carrying no
    /// tags.
    #[test]
    fn a_key_inside_the_declared_length_is_not_refused() {
        let shortest = "k".repeat(TAG_KEY_MIN_LEN);
        let longest = "k".repeat(TAG_KEY_MAX_LEN);
        let rows: &[(&str, Option<HashMap<String, String>>)] = &[
            ("no tags at all", None),
            ("the shortest key the bound admits", Some(tags(&[(shortest.as_str(), "v")]))),
            ("the longest key the bound admits", Some(tags(&[(longest.as_str(), "v")]))),
            (
                "several well-formed keys, one with an empty value",
                Some(tags(&[("stage", "beta"), ("team", "orders"), ("note", "")])),
            ),
        ];
        for (case, tags) in rows {
            let refusal = added_tags_refusal(tags.as_ref(), TagKeyOrigin::Caller);
            assert!(
                refusal.is_none(),
                "case {case:?}: expected no refusal, got {refusal:?}"
            );
        }
    }

    /// RULE: a create whose map carries a VALUE outside the alphabet a tag may hold is
    /// refused with the sentence that states that alphabet, whichever entry of the map holds
    /// it.
    ///
    /// The rows differ along the character that puts the value outside the set — the three
    /// marks the declared expression's `+-=` range admits by accident, and one outside the
    /// range as well — the position of the offending entry in the map, and how many entries
    /// the map holds.
    #[test]
    fn a_value_outside_the_alphabet_states_the_tag_grammar() {
        let rows: &[(&str, Vec<(&str, &str)>)] = &[
            ("a semicolon in the only entry", vec![("team", "team;a")]),
            ("a comma in the only entry", vec![("stage", "beta,gamma")]),
            ("an angle bracket in the only entry", vec![("stage", "beta<1")]),
            ("an asterisk in the only entry", vec![("stage", "beta*")]),
            (
                "an offending value after a well-formed entry",
                vec![("alpha", "fine"), ("zeta", "bad;value")],
            ),
            (
                "an offending value before a well-formed entry",
                vec![("alpha", "bad;value"), ("zeta", "fine")],
            ),
        ];
        for (case, pairs) in rows {
            let refusal = added_tags_refusal(Some(&tags(pairs)), TagKeyOrigin::Caller);
            assert_eq!(
                refusal.as_deref(),
                Some(crate::state::INVALID_TAG_VALUE_MESSAGE),
                "case {case:?}: expected the tag grammar, got {refusal:?}"
            );
        }
    }

    /// RULE: a key under the prefix AWS reserves is refused to a CALLER's create and travels on
    /// the in-process provisioning path — where it is still held to everything else a key has to
    /// be.
    ///
    /// The rows differ along which reserved key the map carries (each of the three records
    /// CloudFormation keeps, and a reserved key of another namespace), and how many keys sit
    /// beside it; the last check is the other end of the rule — a reserved key that is no tag key
    /// at all is refused whatever path it arrives on.
    #[test]
    fn a_reserved_key_is_refused_to_a_caller_and_travels_on_the_service_path() {
        let rows: &[(&str, Vec<(&str, &str)>)] = &[
            (
                "the stack name CloudFormation records",
                vec![("aws:cloudformation:stack-name", "a-stack")],
            ),
            (
                "the stack id CloudFormation records",
                vec![("aws:cloudformation:stack-id", "arn:aws:cloudformation:::stack/a")],
            ),
            (
                "the logical id CloudFormation records, beside a declared key",
                vec![("owner", "team"), ("aws:cloudformation:logical-id", "Api")],
            ),
            (
                "a reserved key of another namespace",
                vec![("aws:created-by", "someone")],
            ),
        ];
        for (case, pairs) in rows {
            let refusal = added_tags_refusal(Some(&tags(pairs)), TagKeyOrigin::Caller);
            assert_eq!(
                refusal.as_deref(),
                Some(crate::state::RESERVED_TAG_KEY_MESSAGE),
                "case {case:?}: expected a caller's reserved key to be refused, got {refusal:?}"
            );
            let on_the_service_path =
                added_tags_refusal(Some(&tags(pairs)), TagKeyOrigin::Service);
            assert!(
                on_the_service_path.is_none(),
                "case {case:?}: expected the in-process path to admit the key, got \
                 {on_the_service_path:?}"
            );
        }

        // ...and a reserved key that breaks another rule is refused on BOTH paths, by that rule.
        let past_the_length = format!("aws:{}", "k".repeat(TAG_KEY_MAX_LEN));
        for origin in [TagKeyOrigin::Caller, TagKeyOrigin::Service] {
            let refusal = added_tags_refusal(
                Some(&tags(&[(past_the_length.as_str(), "v")])),
                origin,
            );
            assert!(
                refusal.is_some(),
                "expected a key past the declared length to be refused on {origin:?}, got \
                 {refusal:?}"
            );
        }
    }
}
