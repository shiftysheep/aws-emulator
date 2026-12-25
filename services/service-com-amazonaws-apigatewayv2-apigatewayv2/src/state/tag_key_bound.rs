// SPDX-License-Identifier: CC0-1.0

//! What a TAG KEY a request writes has to be: the length window it falls in, the report a
//! request carrying a key outside that window is refused with, and the namespace a key a
//! CUSTOMER sets may not lie in.
//!
//! `Tags` is "a map whose key is `__string`" (`smithy_query(query="shape", shape="Tags")`),
//! so the model declares no constraint on a key at all and no walk ahead of a handler
//! reports one — a map's keys are in any case the one constraint class such a walk treats as
//! a path segment rather than as a constrained leaf. A tag key IS bounded, though: AWS
//! publishes a maximum of 128 characters for one, and an entry needs a key to be an entry,
//! so the window a key falls in is 1 to 128 characters. Every operation of this service that
//! WRITES a tag collection holds its keys to that window here, in one place, so the
//! tag-plane write and the creates that carry a collection of their own cannot disagree
//! about which keys are storable or about the words a refusal carries.
//!
//! The REFUSAL is the validation report over the member the service names the written tags
//! in, quoting the map the request carried and listing what a key of it has to satisfy —
//! built by [`::service_common::validation_message::map_key_clause_quoting`], the tree's one
//! statement of a map-key clause, over the map as
//! [`::service_common::validation::rendered_map_in_key_order`] quotes one. It lists the two
//! length requirements and no expression: the alphabet AWS publishes for a tag key is not
//! part of the report this surface states.
//!
//! The VALUE side of an entry is bounded too, and by the same writers: [`super::tag_entry_bounds`]
//! owns that window and states the ONE report a collection breaking either side is refused with,
//! over the clause [`key_clause`] contributes here.
//!
//! WHO states the report decides the MEMBER it names. The ARN-addressed tag plane is fronted
//! by the resource-tagging layer, which states the tags the call ADDS
//! ([`ADDED_TAGS_MEMBER`]) rather than the member they arrived on — the one place this
//! service's wording is not a member of its own model. A CREATE that carries a collection of
//! its own states the member the collection arrived in ([`TAGS_MEMBER`]).
//!
//! # The namespace a customer's key may not lie in
//!
//! A key is not storable merely by being the right length: the `aws:` prefix names the tags
//! AWS's own services generate, and a customer may not set a key there
//! ([`RESERVED_TAG_KEY_PREFIX`], matched however it is cased). That is a rule about the
//! NAMESPACE a key sits in rather than a constraint on its text, so it is not a clause of the
//! validation report above: it is refused in the tagging layer's own fixed sentence
//! ([`RESERVED_TAG_KEY_MESSAGE`]), which names neither the key nor the member it arrived in
//! and is therefore the same sentence for every writer. It is weighed by the one entry point
//! every writer holds its collection to
//! ([`super::tag_entry_bounds::validate_tag_entries`]), AFTER the windows: a collection whose
//! entries are not even the right shape is refused by the request-validation report in front
//! of the service, and only a well-formed collection is weighed against the namespace rule.
//!
//! The reservation is about WHO states the key, not about the key alone: the tags in that
//! namespace EXIST on resources of this service, because AWS's own services write them through
//! no public API at all — which is how an api, a stage or a custom domain name a
//! CloudFormation stack provisioned carries the records that service keeps about every
//! resource it manages. So a write weighs the PATH it arrived on ([`TagKeyOrigin`],
//! [`tag_key_origin`]), exactly as the other API Gateway control plane does
//! (`service-com-amazonaws-apigateway-backplanecontrolservice`'s `state::tag_key_origin`): in
//! this emulator one service reaches another only through the in-process callback, which the
//! framework stamps with a request EXTENSION no wire carries, so a client's reserved key is
//! refused whatever that client sends.
//!
//! A child module of [`super`] rather than more of that file: the bound and its report are
//! one concern, and the operations that need them reach them as they reach everything else
//! there.

use std::collections::HashMap;

/// The member path the TAG-PLANE WRITE's report names.
///
/// `TagResource` takes its collection as the `Tags` member of its own request
/// (`smithy_query(query="operation", operation="TagResource")`), and the service states the
/// tags the call ADDS to the resource rather than the member they arrived on — the same
/// member every other API Gateway surface's tag write states, which is not that member's
/// wire spelling, so the path each writer states is carried beside the writer.
pub const ADDED_TAGS_MEMBER: &str = "addedTags";

/// The member path a writer that carries its own tag collection names: the member the
/// collection arrived in, as the wire spells it (`tags` on every create of a taggable
/// resource).
pub const TAGS_MEMBER: &str = "tags";

/// The fewest characters a tag key carries: an entry needs a key to be an entry, so the
/// empty string names no tag.
pub const MIN_TAG_KEY_LEN: usize = 1;

/// The most characters a tag key carries — the 128-character maximum AWS publishes for a tag
/// key.
pub const MAX_TAG_KEY_LEN: usize = 128;

/// The prefix of the tag-key namespace AWS keeps for the tags its own services generate: a
/// customer may not set a key beginning with it, however it is cased
/// ([`is_reserved_tag_key`]).
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// The sentence a request whose tag collection names a key in that namespace is refused with,
/// as the `message` of the operation's `BadRequestException`.
///
/// ALL fixed text: it names neither the offending key, nor the member the collection arrived
/// in, nor the resource addressed — so it is the same sentence whichever writer carried the
/// collection and whichever of its keys lies in the namespace.
pub const RESERVED_TAG_KEY_MESSAGE: &str =
    "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)";

/// Whether `key` lies in the namespace [`RESERVED_TAG_KEY_PREFIX`] reserves.
///
/// The prefix is matched however the key CASES it — the namespace is one namespace whether a
/// key spells it `aws:`, `AWS:` or `Aws:` — and only where the key BEGINS with it: a key
/// carrying it anywhere else is a key of the customer's own. A key shorter than the prefix, or
/// one whose opening characters are too wide for the prefix's bytes to end on a character
/// boundary, carries no prefix at all.
#[must_use]
pub fn is_reserved_tag_key(key: &str) -> bool {
    key.get(..RESERVED_TAG_KEY_PREFIX.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(RESERVED_TAG_KEY_PREFIX))
}

/// Whether `tags` names any key in that namespace that a request from `origin` may not write
/// — one refusal for the collection, since the sentence it earns names no key of it.
///
/// A write from the in-process service path names no key a customer named, so the namespace is
/// open to it: those tags are AWS's own, and this is the path they are written on (see the
/// module docs).
#[must_use]
pub fn names_a_reserved_key(tags: &HashMap<String, String>, origin: TagKeyOrigin) -> bool {
    match origin {
        TagKeyOrigin::Service => false,
        TagKeyOrigin::Caller => tags.keys().any(|key| is_reserved_tag_key(key)),
    }
}

/// Which path a tag write arrived on, which is what decides whether a key in the reserved
/// namespace may be written ([`names_a_reserved_key`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagKeyOrigin {
    /// A request a CLIENT made, arriving from a socket. A key in the reserved namespace is
    /// AWS's own, so such a request may not set one.
    Caller,
    /// A request another emulated service made in-process, while provisioning or managing a
    /// resource of its own — the path the tags AWS sets from inside itself arrive on, which no
    /// client's request can be.
    Service,
}

/// Where the tag keys this request names came from.
///
/// The signal is the framework's own callback stamp
/// ([`::smithy_server_runtime::CallbackRecursionDepth`]), the request extension the in-process
/// callback transport puts on every call one service of this emulator makes to another. An
/// extension has no representation on the wire at all, so nothing a client sends — on any
/// socket, signed with any credential — can claim the service path.
#[must_use]
pub fn tag_key_origin(ctx: &::smithy_server_runtime::OperationContext<'_>) -> TagKeyOrigin {
    match ctx
        .parts()
        .extensions
        .get::<::smithy_server_runtime::CallbackRecursionDepth>()
    {
        Some(_) => TagKeyOrigin::Service,
        None => TagKeyOrigin::Caller,
    }
}

/// Whether `key` is as long as a tag key has to be.
///
/// Counted in CHARACTERS rather than bytes, which is what a length requirement counts on a
/// string, so a key of non-ASCII letters is bounded by how many letters it has.
fn key_length_admitted(key: &str) -> bool {
    (MIN_TAG_KEY_LEN..=MAX_TAG_KEY_LEN).contains(&key.chars().count())
}

/// The tag collection `tags` as a CLAUSE about it quotes it: `{key=value, …}`, in key order.
///
/// Key order because the map reaches a handler as the built input's own unordered map, so the
/// order the request wrote its entries in is not there to state. `None` when the rendering
/// would be past the largest value a clause quotes, which is the valueless clause
/// ([`::service_common::validation::rendered_map_in_key_order`] owns both readings).
///
/// The one rendering EVERY clause about a tag collection of this service quotes it by — the
/// key clause here and the value clause [`super::tag_entry_bounds`] states — so one map can
/// never be quoted two ways in one report.
#[must_use]
pub fn quoted_collection(tags: &HashMap<String, String>) -> Option<String> {
    let entries: Vec<(&str, String)> = tags
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    ::service_common::validation::rendered_map_in_key_order(&entries)
}

/// The clause a collection carrying a key outside the window is reported with, or `None` when
/// every key of it is storable.
///
/// ONE clause for the map member whatever key got it wrong and however many keys did, which
/// is what a clause about map keys states, and the clause quotes the WHOLE map the request
/// carried ([`quoted_collection`]). The CLAUSE rather than the whole report, because a
/// collection is one member and so one request is one refusal however many of an entry's two
/// sides it got wrong ([`super::tag_entry_bounds::validate_tag_entries`], the entry point
/// every writer holds its collection to).
#[must_use]
pub fn key_clause(member: &str, tags: &HashMap<String, String>) -> Option<String> {
    if tags.keys().all(|key| key_length_admitted(key)) {
        return None;
    }
    Some(
        ::service_common::validation_message::map_key_clause_quoting(
            member,
            quoted_collection(tags).as_deref(),
            MIN_TAG_KEY_LEN as i64,
            MAX_TAG_KEY_LEN as i64,
            // No expression: the report this surface states lists the length requirements
            // alone (see the module docs).
            None,
        ),
    )
}

/// `Ok(())`, or the report a request whose tag collection carries a key outside the window
/// is refused with — the message for the operation's `BadRequestException`, stating the KEY
/// window alone.
///
/// `member` is the path the report names. The ARN-addressed tag plane is fronted by the
/// resource-tagging layer, which states the tags the call ADDS ([`ADDED_TAGS_MEMBER`]); a
/// create states the member its own collection arrived in ([`TAGS_MEMBER`]). A request that
/// carries no collection at all names no key, so it has nothing to refuse.
///
/// A WRITER reaches [`super::tag_entry_bounds::validate_tag_entries`] instead, which weighs
/// both sides of an entry and states one report over the collection; this is the key half on
/// its own, the clause it contributes there enveloped as the one validation error it is — the
/// REPORT itself, without the document the resource-tagging layer hands a report on in (see
/// [`super::tag_entry_bounds`], which is where a writer's refusal is framed).
pub fn validate_tag_keys(
    member: &str,
    tags: Option<&HashMap<String, String>>,
) -> Result<(), String> {
    let Some(tags) = tags else {
        return Ok(());
    };
    let Some(clause) = key_clause(member, tags) else {
        return Ok(());
    };
    Err(
        ::service_common::validation_message::envelope_over(std::slice::from_ref(&clause))
            .unwrap_or(clause),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The report a refusal states over the map `quoted`: the validation sentence, naming the
    /// member the collection was written through.
    fn expected(member: &str, quoted: &str) -> String {
        format!(
            "1 validation error detected: Value '{quoted}' at '{member}' failed to satisfy \
             constraint: Map keys must satisfy constraint: [Member must have length less than \
             or equal to {MAX_TAG_KEY_LEN}, Member must have length greater than or equal to \
             {MIN_TAG_KEY_LEN}]"
        )
    }

    /// `pairs` as a tag collection.
    fn tags(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// One refused row: what it exercises, the collection's entries, and the map as the
    /// report quotes it.
    type RefusedRow<'a> = (&'a str, Vec<(&'a str, &'a str)>, String);

    /// One admitted-or-not row: what it exercises, the collection, and whether it is storable.
    type AdmissionRow<'a> = (&'a str, Option<HashMap<String, String>>, bool);

    /// RULE: a key outside the window refuses the write, with the report naming the member
    /// the collection was written through, quoting the submitted map in key order and listing
    /// both length requirements.
    ///
    /// The rows differ along WHICH bound the key crosses (the minimum, with the empty key,
    /// and the maximum, one character past it and far past it), how many entries the map
    /// holds, and whether the offending key sits beside a storable one.
    #[test]
    fn a_key_outside_the_window_states_the_map_key_report() {
        let one_past = "k".repeat(MAX_TAG_KEY_LEN + 1);
        let far_past = "k".repeat(MAX_TAG_KEY_LEN * 3);
        let rows: Vec<RefusedRow<'_>> = vec![
            (
                "the empty key alone",
                vec![("", "empty-key")],
                "{=empty-key}".to_string(),
            ),
            (
                "the empty key beside a storable one",
                vec![("", "none"), ("team", "payments")],
                "{=none, team=payments}".to_string(),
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
                "an offending key beside a storable one",
                vec![("env", "staging"), (one_past.as_str(), "over")],
                format!("{{env=staging, {one_past}=over}}"),
            ),
        ];
        for (case, pairs, quoted) in rows {
            let refusal = validate_tag_keys(ADDED_TAGS_MEMBER, Some(&tags(&pairs)));
            assert_eq!(
                refusal,
                Err(expected(ADDED_TAGS_MEMBER, &quoted)),
                "case {case:?}: expected the map-key report"
            );
        }
    }

    /// A CREATE states the same report at the member its own collection arrived in.
    #[test]
    fn a_creates_own_refusal_states_the_report_at_its_own_member() {
        let refusal = validate_tag_keys(TAGS_MEMBER, Some(&tags(&[("", "empty-key")])));
        assert_eq!(
            refusal,
            Err(expected(TAGS_MEMBER, "{=empty-key}")),
            "case \"a create carrying the empty key\": expected the report at that member"
        );
    }

    /// RULE: a key lies in the reserved namespace exactly when it BEGINS with the prefix,
    /// however that prefix is cased — and a CALLER's collection naming one is refused, while
    /// the in-process service path, which is where AWS's own tags are written, admits it.
    ///
    /// The rows differ along how the prefix is cased, where in the key it sits, how long the
    /// key is beside it, and whether the key's opening characters are ASCII at all. The prefix
    /// is read from the constant so a row cannot pin a spelling of its own, and the cases are
    /// built from its letters rather than written out.
    #[test]
    fn a_key_is_reserved_exactly_when_it_begins_with_the_prefix() {
        let prefix = RESERVED_TAG_KEY_PREFIX;
        let letters = prefix.trim_end_matches(':');
        let rows: Vec<(&str, String, bool)> = vec![
            ("the prefix alone", prefix.to_string(), true),
            (
                "the prefix with a key of AWS's own behind it",
                format!("{prefix}cloudformation:stack-name"),
                true,
            ),
            (
                "the prefix in capitals",
                format!("{}owner", prefix.to_uppercase()),
                true,
            ),
            (
                "the prefix with its first letter capitalised",
                format!("A{}owner", &prefix[1..]),
                true,
            ),
            (
                "the prefix cased either way, letter by letter",
                format!("aWs{}owner", &prefix[letters.len()..]),
                true,
            ),
            (
                "the prefix at the 128-character maximum a key may carry",
                format!(
                    "{prefix}{}",
                    "k".repeat(MAX_TAG_KEY_LEN - prefix.chars().count())
                ),
                true,
            ),
            (
                "the prefix's letters without its separator",
                format!("{letters}-owner"),
                false,
            ),
            (
                "the prefix's letters with another letter before the separator",
                format!("{letters}x:owner"),
                false,
            ),
            (
                "the prefix inside the key rather than at its start",
                format!("team:{prefix}owner"),
                false,
            ),
            (
                "the prefix one character into the key",
                format!("_{prefix}owner"),
                false,
            ),
            (
                "a non-ASCII character where the prefix would start",
                format!("é{prefix}owner"),
                false,
            ),
            (
                "a key shorter than the prefix",
                letters[..1].to_string(),
                false,
            ),
            ("the empty key", String::new(), false),
            ("a key of the customer's own", "team".to_string(), false),
        ];
        for (case, key, reserved) in rows {
            let got = is_reserved_tag_key(&key);
            assert_eq!(
                got, reserved,
                "case {case:?}: expected is_reserved_tag_key({key:?}) to be {reserved}, got {got}"
            );
            let collection = tags(&[(key.as_str(), "v")]);
            assert_eq!(
                names_a_reserved_key(&collection, TagKeyOrigin::Caller),
                reserved,
                "case {case:?}: expected the collection carrying {key:?} to name a reserved key \
                 {reserved}"
            );
            // The namespace is AWS's own, so the path AWS's services write on admits every one
            // of these keys: the reservation is a rule about WHO states the key.
            assert!(
                !names_a_reserved_key(&collection, TagKeyOrigin::Service),
                "case {case:?}: expected the in-process service path to admit {key:?}"
            );
            // A collection is refused for ONE reserved key whatever else it carries, and a
            // collection of storable keys alone is not refused for one it does not carry.
            let beside_a_storable_key = tags(&[(key.as_str(), "v"), ("team", "payments")]);
            assert_eq!(
                names_a_reserved_key(&beside_a_storable_key, TagKeyOrigin::Caller),
                reserved,
                "case {case:?}: expected a storable key beside {key:?} to change nothing"
            );
        }
        assert!(
            !names_a_reserved_key(&HashMap::new(), TagKeyOrigin::Caller),
            "case \"the empty collection\": expected no reserved key in a collection with no \
             entry at all"
        );
    }

    /// The sentence a reserved key is refused with names the namespace it is refused for, and
    /// nothing of the request.
    #[test]
    fn the_reserved_namespace_sentence_names_the_prefix_and_no_value() {
        assert_eq!(
            RESERVED_TAG_KEY_MESSAGE,
            "Invalid tag key. Customers cannot set tag keys starting with aws: (case \
             insensitive)",
            "the reserved-namespace sentence is the service's own fixed text"
        );
        assert!(
            RESERVED_TAG_KEY_MESSAGE.contains(RESERVED_TAG_KEY_PREFIX),
            "expected the sentence to name the prefix it is refused for, got \
             {RESERVED_TAG_KEY_MESSAGE:?}"
        );
    }

    /// RULE's other half: a collection whose keys are all inside the window — each published
    /// bound included — is nothing to refuse, and nor is a request carrying no collection.
    #[test]
    fn a_key_inside_the_window_is_not_refused() {
        let shortest = "k".repeat(MIN_TAG_KEY_LEN);
        let longest = "k".repeat(MAX_TAG_KEY_LEN);
        // A key of non-ASCII letters is counted in letters, so as many of them as the
        // maximum admits is storable and one more is not.
        let accented = "é".repeat(MAX_TAG_KEY_LEN);
        let over_accented = "é".repeat(MAX_TAG_KEY_LEN + 1);
        let rows: Vec<AdmissionRow<'_>> = vec![
            ("no collection at all", None, true),
            ("the empty collection", Some(HashMap::new()), true),
            (
                "the shortest key the window admits",
                Some(tags(&[(shortest.as_str(), "v")])),
                true,
            ),
            (
                "the longest key the window admits",
                Some(tags(&[(longest.as_str(), "v")])),
                true,
            ),
            (
                "a non-ASCII key at the maximum",
                Some(tags(&[(accented.as_str(), "v")])),
                true,
            ),
            (
                "a non-ASCII key past the maximum",
                Some(tags(&[(over_accented.as_str(), "v")])),
                false,
            ),
            (
                "several storable keys, one with an empty value",
                Some(tags(&[("team", "payments"), ("note", "")])),
                true,
            ),
        ];
        for (case, collection, storable) in rows {
            let refusal = validate_tag_keys(ADDED_TAGS_MEMBER, collection.as_ref());
            assert_eq!(
                refusal.is_ok(),
                storable,
                "case {case:?}: expected storable {storable}, got {refusal:?}"
            );
            let through_a_create = validate_tag_keys(TAGS_MEMBER, collection.as_ref());
            assert_eq!(
                through_a_create.is_ok(),
                storable,
                "case {case:?}: expected a create to admit exactly what the tag plane does, got \
                 {through_a_create:?}"
            );
        }
    }
}
