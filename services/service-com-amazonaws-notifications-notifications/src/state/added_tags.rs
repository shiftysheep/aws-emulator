// SPDX-License-Identifier: CC0-1.0

//! The tag map a request SETS, judged against the key rule no walk ahead of a handler
//! evaluates.
//!
//! `TagMap`'s key targets `TagKey`, which declares one constraint for the whole key rule:
//! `@pattern("^(?!aws:).{1,128}$")`
//! (`smithy_query(query="shape",shape="TagMap,TagKey")`). Two things keep that rule out of
//! the boundary validator — the leading negative lookahead is not a construct its
//! regular-expression engine implements, and a map's KEY is read as a path segment rather
//! than as a constrained leaf — so the handler applies it, and AWS words its two halves
//! differently, because they are two different findings about the request:
//!
//! * a key outside the 1..128 characters the expression admits takes the resource-tagging
//!   layer's request-validation REPORT, stated over the member that layer names the tags a
//!   call adds by ([`ADDED_TAGS_MEMBER`]) rather than over the request member they arrived
//!   on, quoting the whole map the request carried and listing what a key of it has to
//!   satisfy ([`::service_common::validation_message::map_key_refusal_quoting`], the tree's
//!   one statement of a map-key clause) — so one offending map is ONE validation error
//!   however many of its keys got it wrong;
//! * a key under the prefix AWS reserves takes that layer's own one sentence for that
//!   ground ([`super::reserved_tag_keys`]).
//!
//! Both travel in that layer's own bad-request class
//! ([`super::tagged_request_refused`]) rather than in the serving model's
//! `ValidationException`: the layer judged the request, so the class is the layer's.
//!
//! This is the whole judgement every operation whose input carries a `TagMap` makes before
//! it writes anything — the create that persists one and the tag write that merges one — so
//! one unusable key is refused the same way whichever call carried it. The map's VALUES are
//! not re-read here: `TagValue` declares a plain `@length(0..256)`, which the boundary
//! validator does evaluate.

use std::collections::HashMap;

/// The member the resource-tagging layer states a request's tag map at: the tags the call
/// ADDS, which is what its judgement is made over rather than the request member they
/// arrived on.
pub const ADDED_TAGS_MEMBER: &str = "addedTags";

/// The fewest characters a `TagKey` may hold: the `{1,128}` of its modelled expression.
pub const TAG_KEY_MIN_LEN: usize = 1;

/// The most characters a `TagKey` may hold ([`TAG_KEY_MIN_LEN`]).
pub const TAG_KEY_MAX_LEN: usize = 128;

/// Whether `key` holds as many characters as a `TagKey` may, which is what a length
/// requirement counts on a string.
fn key_length_admitted(key: &str) -> bool {
    (TAG_KEY_MIN_LEN..=TAG_KEY_MAX_LEN).contains(&key.chars().count())
}

/// The refusal a request setting `tags` is answered with, or `None` for a map every entry of
/// which is a tag this service stores.
///
/// The length half is stated first and the reserved half second, so a key the length rule
/// already refuses is not diagnosed twice. See the module docs for why the two are worded
/// differently and why both carry the tagging layer's own class.
pub fn refusal<E>(tags: &HashMap<String, String>) -> Option<crate::scaffolded::Scaffolded<E>> {
    if let Some(report) = key_length_report(tags) {
        return Some(super::tagged_request_refused(report));
    }
    if super::reserved_tag_keys::sets_a_reserved_tag_key(tags.keys().map(String::as_str)) {
        return Some(super::reserved_tag_keys::reserved_tag_key_refusal());
    }
    None
}

/// The report for a `tags` map carrying a key outside the length a `TagKey` may hold, or
/// `None` when every key is inside it.
///
/// The map is quoted the way a clause quotes one — `{<key>=<value>, …}` in KEY order
/// ([`::service_common::validation::rendered_map_in_key_order`]) — because the map reaches a
/// handler as the built input's own unordered map, so the order the request wrote its
/// entries in is not there to state. A rendering past the largest value a clause quotes
/// leaves the clause without its value half rather than growing the answer with the request.
/// The requirements listed are the key rule's two bounds and no expression: the expression
/// is how the model carries those bounds, and the report states what the judgement applied.
pub fn key_length_report(tags: &HashMap<String, String>) -> Option<String> {
    if tags.keys().all(|key| key_length_admitted(key)) {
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
            // No expression: the bounds above are what that expression carries, and the
            // report states the requirements the judgement applied.
            None,
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `pairs` as the tag map a request carries.
    fn tags(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// The report a map `quoted` earns, spelled out here rather than built from the shared
    /// renderer, so the test pins the sentence instead of agreeing with it by construction.
    fn expected(quoted: &str) -> String {
        format!(
            "1 validation error detected: Value '{quoted}' at 'addedTags' failed to satisfy \
             constraint: Map keys must satisfy constraint: [Member must have length less than \
             or equal to 128, Member must have length greater than or equal to 1]"
        )
    }

    /// RULE: a key outside the 1..128 characters the key rule admits earns ONE report, at
    /// the added-tags member, quoting the submitted map in key order and listing both
    /// bounds — whichever key got it wrong and however many did.
    ///
    /// The rows differ along which bound the key crosses (the minimum, with the empty key,
    /// and the maximum, one character past it and far past it), how many entries the map
    /// holds, and whether the offending key sits beside well-formed ones.
    #[test]
    fn a_key_outside_the_length_rule_earns_one_report_over_the_whole_map() {
        let past_the_maximum = "k".repeat(TAG_KEY_MAX_LEN + 1);
        let far_past_the_maximum = "k".repeat(TAG_KEY_MAX_LEN * 3);
        for (case, entries, quoted) in [
            (
                "one character past the maximum",
                tags(&[(past_the_maximum.as_str(), "v")]),
                format!("{{{past_the_maximum}=v}}"),
            ),
            (
                "far past the maximum",
                tags(&[(far_past_the_maximum.as_str(), "v")]),
                format!("{{{far_past_the_maximum}=v}}"),
            ),
            (
                "the empty key, under the minimum",
                tags(&[("", "v")]),
                "{=v}".to_string(),
            ),
            (
                "an offending key beside a well-formed one",
                tags(&[("env", "dev"), (past_the_maximum.as_str(), "v")]),
                format!("{{env=dev, {past_the_maximum}=v}}"),
            ),
        ] {
            let report = key_length_report(&entries)
                .unwrap_or_else(|| panic!("case {case:?}: expected a report, got none"));
            assert_eq!(
                report,
                expected(&quoted),
                "case {case:?}: expected {:?}, got {report:?}",
                expected(&quoted)
            );
        }
    }

    /// RULE: a map every key of which the rule admits earns no report at all, at either
    /// bound.
    #[test]
    fn a_map_of_admitted_keys_earns_no_report() {
        let at_the_maximum = "k".repeat(TAG_KEY_MAX_LEN);
        for (case, entries) in [
            ("no tags at all", tags(&[])),
            ("an ordinary key", tags(&[("env", "dev")])),
            ("one character, the minimum", tags(&[("k", "v")])),
            ("exactly the maximum", tags(&[(at_the_maximum.as_str(), "v")])),
        ] {
            let report = key_length_report(&entries);
            assert!(
                report.is_none(),
                "case {case:?}: expected no report, got {report:?}"
            );
        }
    }

    /// RULE: the length half is stated before the reserved half, so a key that breaks both
    /// is diagnosed once — and a reserved key the length rule admits still earns the
    /// reserved sentence. Both travel in the tagging layer's own class at its own status.
    #[test]
    fn the_length_report_is_stated_before_the_reserved_sentence() {
        /// The code, status and sentence a refusal carries.
        fn stated(refused: &crate::scaffolded::Scaffolded<()>) -> (&str, u16, &str) {
            match refused {
                crate::scaffolded::Scaffolded::WireCoded(coded) => {
                    (coded.code, coded.status, coded.message.as_str())
                }
                _ => panic!("the tagging layer's refusal carries its own wire code"),
            }
        }

        let reserved_and_over_long = format!("aws:{}", "k".repeat(TAG_KEY_MAX_LEN));
        let refused: crate::scaffolded::Scaffolded<()> =
            refusal(&tags(&[(reserved_and_over_long.as_str(), "v")]))
                .expect("a key breaking both halves is refused");
        let (code, status, message) = stated(&refused);
        assert_eq!(
            (code, status),
            ("BadRequestException", 400),
            "the tagging layer words its own class, got {code:?} {status}"
        );
        assert!(
            message.contains("Map keys must satisfy constraint"),
            "a key over the length is stated as the report, got {message:?}"
        );

        let reserved: crate::scaffolded::Scaffolded<()> = refusal(&tags(&[("aws:billing", "v")]))
            .expect("a reserved key is refused");
        let (code, status, message) = stated(&reserved);
        assert_eq!(
            (code, status, message),
            (
                "BadRequestException",
                400,
                super::super::reserved_tag_keys::RESERVED_TAG_KEY_MESSAGE
            ),
            "a reserved key the length admits states the reserved sentence, got {message:?}"
        );

        assert!(
            refusal::<()>(&tags(&[("env", "dev")])).is_none(),
            "a map of admitted keys is not refused"
        );
    }
}
