// SPDX-License-Identifier: CC0-1.0

//! The length a TAG VALUE a request writes has to fall in, and the ONE report a request whose
//! tag collection breaks either side of an entry — its key or its value — is refused with.
//!
//! `Tags` is "a map whose key is `__string`" and whose value targets
//! `StringWithLengthBetween1And1600` (`smithy_query(query="shape", shape="Tags")`), so the
//! model bounds a tag value only by that far wider window and no walk ahead of a handler
//! reports the tagging one. A tag value IS bounded by the resource-tagging layer this plane is
//! fronted by, though: AWS publishes a maximum of 256 characters for a tag value, and a tag
//! value may be empty (unlike a key, which an entry needs to be an entry), so the window a
//! value falls in is 0 to 256 characters. Every operation of this service that WRITES a tag
//! collection holds its values to that window here, in one place, beside the key window
//! [`super::tag_key_bound`] owns — so the tag-plane write and the creates that carry a
//! collection of their own cannot disagree about which entries are storable or about the words
//! a refusal carries.
//!
//! # One refusal over the whole collection, as the layer hands it on
//!
//! A tag collection is ONE member, so a request whose collection breaks both windows is one
//! refusal carrying a clause for each ([`validate_tag_entries`] over
//! [`::service_common::validation_message::envelope_over`], the tree's one statement of AWS's
//! validation envelope): the key clause [`super::tag_key_bound`] states, then the value clause
//! here, which is the order the two sides of an entry are read in. A collection that breaks one
//! window alone is the single-clause report that window states on its own.
//!
//! That report is a REQUEST-VALIDATION report, and the resource-tagging layer this plane is
//! fronted by does not pass one on bare: it hands on the one-member JSON document it rendered
//! the report into, which is what becomes the `message` of the refusal a client reads
//! ([`::service_common::tagging_refusal::validation_report_document`], the tree's one rendering
//! of that document, shared with every other service that layer fronts). The sentence inside it
//! is this service's to state; the framing around it is the layer's.
//!
//! The VALUE clause is the framework's own clause at the map member, quoting the map the
//! request carried and nesting what a value of it has to satisfy — built by
//! [`::service_common::validation_message::collection_clause`] over
//! [`::service_common::validation_message::map_value_set_requirement`], the tree's one
//! statement of a map-value clause, over the map as
//! [`super::tag_key_bound::quoted_collection`] renders one. It lists the two length
//! requirements and nothing else: the alphabet AWS publishes for a tag value is not part of the
//! report this surface states.
//!
//! WHO states the report decides the MEMBER it names, exactly as it does for the key window:
//! the ARN-addressed tag plane states the tags the call ADDS
//! ([`super::tag_key_bound::ADDED_TAGS_MEMBER`]) and a create states the member its own
//! collection arrived in ([`super::tag_key_bound::TAGS_MEMBER`]).
//!
//! # The namespace a customer's key may not lie in
//!
//! A collection whose entries are all the right shape is weighed once more, against the
//! namespace rule [`super::tag_key_bound`] states: a key in the `aws:` namespace belongs to
//! the tags AWS's own services generate and a CUSTOMER may not set one
//! ([`super::tag_key_bound::is_reserved_tag_key`]), while the in-process path those services
//! write their own tags on may ([`super::tag_key_bound::TagKeyOrigin`]). That is a rule about
//! the namespace a key sits in and who states it rather than a constraint on its text, so it
//! earns no clause of the validation envelope above: it is refused in the tagging layer's own
//! fixed sentence ([`super::tag_key_bound::RESERVED_TAG_KEY_MESSAGE`]), which names nothing of
//! the request at all. It is weighed AFTER the two windows, because the request-validation
//! report is stated by the layer in front of the service: a collection that is not even well
//! formed is refused there and never reaches the rule about which namespace its keys sit in.

use std::collections::HashMap;

use ::service_common::validation_message::{
    collection_clause, envelope_over, map_value_set_requirement, requirement,
};
use aws_smithy_schema_server::ViolationKind;

use super::tag_key_bound::{
    key_clause, names_a_reserved_key, quoted_collection, TagKeyOrigin, RESERVED_TAG_KEY_MESSAGE,
};

/// The fewest characters a tag value carries: a tag may name a key with no value at all, which
/// is the empty string.
pub const MIN_TAG_VALUE_LEN: usize = 0;

/// The most characters a tag value carries — the 256-character maximum AWS publishes for a tag
/// value, which is far below the `StringWithLengthBetween1And1600` the member's own shape
/// declares and is the bound the resource-tagging layer in front of this plane enforces.
pub const MAX_TAG_VALUE_LEN: usize = 256;

/// Whether `value` is as long as a tag value may be.
///
/// Counted in CHARACTERS rather than bytes, which is what a length requirement counts on a
/// string, so a value of non-ASCII letters is bounded by how many letters it has — the same
/// counting the key window makes.
fn value_length_admitted(value: &str) -> bool {
    (MIN_TAG_VALUE_LEN..=MAX_TAG_VALUE_LEN).contains(&value.chars().count())
}

/// The clause a collection carrying a value outside the window is reported with, or `None`
/// when every value of it is storable.
///
/// ONE clause for the map member whatever value got it wrong and however many values did, which
/// is what a clause about a map's values states, and the clause quotes the WHOLE map the request
/// carried.
#[must_use]
pub fn value_clause(member: &str, tags: &HashMap<String, String>) -> Option<String> {
    if tags.values().all(|value| value_length_admitted(value)) {
        return None;
    }
    Some(collection_clause(
        member,
        quoted_collection(tags).as_deref(),
        &map_value_set_requirement(&[
            requirement(ViolationKind::MaxLength(MAX_TAG_VALUE_LEN as i64)),
            requirement(ViolationKind::MinLength(MIN_TAG_VALUE_LEN as i64)),
        ]),
    ))
}

/// `Ok(())`, or the report a request whose tag collection carries an entry outside either
/// window — or a key in the namespace a customer may not set — is refused with: the message
/// for the operation's `BadRequestException`.
///
/// THE entry point every writer of a tag collection of this service holds its input to: a
/// collection is one member, so one request is one refusal, carrying the key clause and the
/// value clause the collection earned. `member` is the path the report names (see the module
/// docs). A request that carries no collection at all names no entry, so it has nothing to
/// refuse. Called BEFORE anything is minted or written, so a refused request leaves no tag
/// behind.
///
/// A collection every entry of which is the right shape is then weighed against the NAMESPACE
/// rule, which is refused in its own fixed sentence rather than as a clause of the validation
/// envelope (see the module docs for why it is weighed second, and why only the envelope
/// travels in the layer's document). `origin` is the path the write arrived on, which is what
/// decides whether a key in the reserved namespace may be written at all
/// ([`super::tag_key_bound::tag_key_origin`]).
pub fn validate_tag_entries(
    member: &str,
    tags: Option<&HashMap<String, String>>,
    origin: TagKeyOrigin,
) -> Result<(), String> {
    let Some(tags) = tags else {
        return Ok(());
    };
    let clauses: Vec<String> = [key_clause(member, tags), value_clause(member, tags)]
        .into_iter()
        .flatten()
        .collect();
    if let Some(report) = envelope_over(&clauses) {
        return Err(::service_common::tagging_refusal::validation_report_document(
            &report,
        ));
    }
    if names_a_reserved_key(tags, origin) {
        return Err(RESERVED_TAG_KEY_MESSAGE.to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tag_key_bound::{
        ADDED_TAGS_MEMBER, MAX_TAG_KEY_LEN, TAGS_MEMBER,
    };
    use super::*;

    /// The path a CLIENT's write arrives on, which every row below is weighed as: the
    /// namespace rule is a rule about who states the key, and the in-process service path has
    /// its own rows in [`super::super::tag_key_bound`].
    const FROM_A_CALLER: TagKeyOrigin = TagKeyOrigin::Caller;

    /// The report a refusal over the map `quoted` states for a VALUE outside the window, as the
    /// resource-tagging layer hands it on ([`layer_document`]): the validation sentence, naming
    /// the member the collection was written through. Written out rather than taken from the
    /// crate's own builders: a test that asserts a handler's own rendering back at it cannot
    /// catch the wording drifting away from AWS's.
    fn expected_value_report(member: &str, quoted: &str) -> String {
        layer_document(&format!(
            "1 validation error detected: Value '{quoted}' at '{member}' failed to satisfy \
             constraint: Map value must satisfy constraint: [Member must have length less than \
             or equal to {MAX_TAG_VALUE_LEN}, Member must have length greater than or equal to \
             {MIN_TAG_VALUE_LEN}]"
        ))
    }

    /// `report` as the resource-tagging layer PASSES IT ON: its own one-member JSON document,
    /// with the apostrophes the report quotes a value and a member name with escaped on top of
    /// the JSON encoding. Written out here, byte for byte, for the reason the sentences are.
    fn layer_document(report: &str) -> String {
        format!("{{\"message\": \"{}\"}}", report.replace('\'', "\\'"))
    }

    /// `pairs` as a tag collection.
    fn tags(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// One refused row: what it exercises, the collection's entries, and the map as the report
    /// quotes it.
    type RefusedRow<'a> = (&'a str, Vec<(&'a str, &'a str)>, String);

    /// One admitted-or-not row: what it exercises, the collection, and whether it is storable.
    type AdmissionRow<'a> = (&'a str, Option<HashMap<String, String>>, bool);

    /// RULE: a tag value outside the window refuses the write, with the report naming the
    /// member the collection was written through, quoting the submitted map in key order and
    /// listing both length requirements.
    ///
    /// The rows differ along how far past the maximum the value sits (one character, far past
    /// it, a non-ASCII value past it), how many entries the map holds, and whether the
    /// offending entry sits beside a storable one.
    #[test]
    fn a_value_outside_the_window_states_the_map_value_report() {
        let one_past = "v".repeat(MAX_TAG_VALUE_LEN + 1);
        let far_past = "v".repeat(MAX_TAG_VALUE_LEN * 4);
        // Counted in letters, so one accented letter past the maximum is one letter too many.
        let accented_past = "é".repeat(MAX_TAG_VALUE_LEN + 1);
        let rows: Vec<RefusedRow<'_>> = vec![
            (
                "a value one character past the maximum",
                vec![("env", one_past.as_str())],
                format!("{{env={one_past}}}"),
            ),
            (
                "a value far past the maximum",
                vec![("env", far_past.as_str())],
                format!("{{env={far_past}}}"),
            ),
            (
                "a non-ASCII value past the maximum",
                vec![("env", accented_past.as_str())],
                format!("{{env={accented_past}}}"),
            ),
            (
                "an offending value beside a storable entry",
                vec![("team", "payments"), ("env", one_past.as_str())],
                format!("{{env={one_past}, team=payments}}"),
            ),
            (
                "two offending values at once, which is still one clause",
                vec![("env", one_past.as_str()), ("note", far_past.as_str())],
                format!("{{env={one_past}, note={far_past}}}"),
            ),
        ];
        for (case, pairs, quoted) in rows {
            let refusal = validate_tag_entries(ADDED_TAGS_MEMBER, Some(&tags(&pairs)), FROM_A_CALLER);
            assert_eq!(
                refusal,
                Err(expected_value_report(ADDED_TAGS_MEMBER, &quoted)),
                "case {case:?}: expected the map-value report"
            );
        }
    }

    /// A CREATE states the same report at the member its own collection arrived in.
    #[test]
    fn a_creates_own_refusal_states_the_report_at_its_own_member() {
        let one_past = "v".repeat(MAX_TAG_VALUE_LEN + 1);
        let refusal = validate_tag_entries(
            TAGS_MEMBER,
            Some(&tags(&[("env", one_past.as_str())])),
            FROM_A_CALLER,
        );
        assert_eq!(
            refusal,
            Err(expected_value_report(
                TAGS_MEMBER,
                &format!("{{env={one_past}}}")
            )),
            "case \"a create carrying an over-long value\": expected the report at that member"
        );
    }

    /// RULE's other half: a collection whose values are all inside the window — each published
    /// bound included — is nothing to refuse, and nor is a request carrying no collection.
    #[test]
    fn a_value_inside_the_window_is_not_refused() {
        let shortest = "v".repeat(MIN_TAG_VALUE_LEN);
        let longest = "v".repeat(MAX_TAG_VALUE_LEN);
        let accented = "é".repeat(MAX_TAG_VALUE_LEN);
        let rows: Vec<AdmissionRow<'_>> = vec![
            ("no collection at all", None, true),
            ("the empty collection", Some(HashMap::new()), true),
            (
                "the shortest value the window admits",
                Some(tags(&[("note", shortest.as_str())])),
                true,
            ),
            (
                "the longest value the window admits",
                Some(tags(&[("note", longest.as_str())])),
                true,
            ),
            (
                "a non-ASCII value at the maximum",
                Some(tags(&[("note", accented.as_str())])),
                true,
            ),
            (
                "several storable entries",
                Some(tags(&[("team", "payments"), ("env", "staging")])),
                true,
            ),
        ];
        for (case, collection, storable) in rows {
            let refusal = validate_tag_entries(ADDED_TAGS_MEMBER, collection.as_ref(), FROM_A_CALLER);
            assert_eq!(
                refusal.is_ok(),
                storable,
                "case {case:?}: expected storable {storable}, got {refusal:?}"
            );
            let through_a_create = validate_tag_entries(TAGS_MEMBER, collection.as_ref(), FROM_A_CALLER);
            assert_eq!(
                through_a_create.is_ok(),
                storable,
                "case {case:?}: expected a create to admit exactly what the tag plane does, got \
                 {through_a_create:?}"
            );
        }
    }

    /// RULE: a collection naming a key in the reserved namespace is refused in the tagging
    /// layer's own fixed sentence, through the same entry point every writer holds its
    /// collection to — whichever member that writer states its report at, since the sentence
    /// names no member.
    ///
    /// The rows differ along how the prefix is cased, what follows it, how many entries the
    /// collection holds and whether a storable entry sits beside the reserved one.
    #[test]
    fn a_reserved_key_is_refused_in_the_namespaces_own_sentence() {
        let prefix = super::super::tag_key_bound::RESERVED_TAG_KEY_PREFIX;
        let rows: Vec<(&str, Vec<(String, String)>)> = vec![
            (
                "the prefix alone, as the whole key",
                vec![(prefix.to_string(), "v".to_string())],
            ),
            (
                "a key AWS's own services generate",
                vec![(
                    format!("{prefix}cloudformation:stack-name"),
                    "a-stack".to_string(),
                )],
            ),
            (
                "the prefix in capitals",
                vec![(format!("{}owner", prefix.to_uppercase()), "v".to_string())],
            ),
            (
                "a reserved key beside a storable entry",
                vec![
                    ("team".to_string(), "payments".to_string()),
                    (format!("{prefix}owner"), "platform".to_string()),
                ],
            ),
            (
                "two reserved keys at once, which is still one refusal",
                vec![
                    (format!("{prefix}owner"), "platform".to_string()),
                    (format!("{prefix}region"), "eu-west-1".to_string()),
                ],
            ),
        ];
        for (case, pairs) in rows {
            let collection: HashMap<String, String> = pairs.into_iter().collect();
            for member in [ADDED_TAGS_MEMBER, TAGS_MEMBER] {
                let refusal = validate_tag_entries(member, Some(&collection), FROM_A_CALLER);
                assert_eq!(
                    refusal,
                    Err(
                        "Invalid tag key. Customers cannot set tag keys starting with aws: (case \
                         insensitive)"
                            .to_string()
                    ),
                    "case {case:?} through {member:?}: expected the reserved-namespace sentence"
                );
                // The same collection on the path AWS's own services write on is storable:
                // what the namespace closes is a CALLER's write of it.
                let from_a_service =
                    validate_tag_entries(member, Some(&collection), TagKeyOrigin::Service);
                assert_eq!(
                    from_a_service,
                    Ok(()),
                    "case {case:?} through {member:?}: expected the in-process service path to \
                     store it, got {from_a_service:?}"
                );
            }
        }
    }

    /// A collection that breaks a WINDOW and names a reserved key is refused with the
    /// validation report: the request-validation report is stated by the layer in front of the
    /// service, so a collection that is not even well formed never reaches the namespace rule.
    #[test]
    fn a_window_a_collection_breaks_is_reported_before_its_namespace() {
        let prefix = super::super::tag_key_bound::RESERVED_TAG_KEY_PREFIX;
        let reserved_and_too_long = format!("{prefix}{}", "k".repeat(MAX_TAG_KEY_LEN));
        let collection = tags(&[(reserved_and_too_long.as_str(), "v")]);
        let refusal = validate_tag_entries(ADDED_TAGS_MEMBER, Some(&collection), FROM_A_CALLER)
            .expect_err("a key past the maximum is refused");
        assert!(
            refusal.starts_with("{\"message\": \"1 validation error detected: "),
            "case \"a reserved key that is also past the maximum\": expected the validation \
             report, got {refusal:?}"
        );
    }

    /// A collection that breaks BOTH windows is ONE refusal carrying both clauses, counted as
    /// the two validation errors they are, the key's clause first.
    #[test]
    fn a_collection_breaking_both_windows_states_both_clauses() {
        let long_key = "k".repeat(MAX_TAG_KEY_LEN + 1);
        let long_value = "v".repeat(MAX_TAG_VALUE_LEN + 1);
        let collection = tags(&[(long_key.as_str(), long_value.as_str())]);
        let quoted = format!("{{{long_key}={long_value}}}");
        let expected = layer_document(&format!(
            "2 validation errors detected: Value '{quoted}' at '{ADDED_TAGS_MEMBER}' failed to \
             satisfy constraint: Map keys must satisfy constraint: [Member must have length \
             less than or equal to {MAX_TAG_KEY_LEN}, Member must have length greater than or \
             equal to 1]; Value '{quoted}' at '{ADDED_TAGS_MEMBER}' failed to satisfy \
             constraint: Map value must satisfy constraint: [Member must have length less than \
             or equal to {MAX_TAG_VALUE_LEN}, Member must have length greater than or equal to \
             {MIN_TAG_VALUE_LEN}]"
        ));
        let refusal = validate_tag_entries(ADDED_TAGS_MEMBER, Some(&collection), FROM_A_CALLER);
        assert_eq!(
            refusal,
            Err(expected),
            "case \"a key and a value both past their maximum\": expected one report carrying \
             both clauses"
        );
    }
}
