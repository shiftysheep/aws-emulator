// SPDX-License-Identifier: CC0-1.0

//! WHICH members an answer of this data plane STATES, and what it states for one the read has
//! no value for.
//!
//! # The rule
//!
//! A success document of this endpoint carries the output shape's own body members — every one
//! of them — and a member the read has no value for is STATED with nothing (JSON `null`) rather
//! than left out of the document. `GetRecord` is the read that shows it: "If no Record with
//! RecordIdentifierValue is found, then an empty result is returned" (`GetRecord`'s own
//! documentation), and that empty result is the output shape with `Record` and `ExpiresAt` both
//! named and carrying nothing, not an object naming neither.
//!
//! An SDK reports "no record" for a key whose value is `null` and substitutes nothing at all for
//! a key the document does not carry, so dropping the key loses the one fact such an answer is
//! about: the identifier was served and the store holds no record for it.
//!
//! The rule keys on the output SHAPE rather than on an operation or a member name — whatever
//! this service's model declares as a body member of an answer is stated — so no two operations
//! can state one absent value two ways, and nothing here names a member of its own.
//!
//! # What it never touches
//!
//! * a member the renderer DID write, and everything nested inside it: every value the
//!   framework's own codec rendered is written back byte for byte
//!   ([`::service_common::success_body_members`]);
//! * a member bound to the response ENVELOPE rather than to the document (a header, the status
//!   code, the raw payload) — it is written somewhere else entirely, where a `null` would mean
//!   something else;
//! * an answer whose body IS one member's value (`@httpPayload`), which has no object to state a
//!   key in, and an operation whose output declares no body member at all, whose answer carries
//!   no document;
//! * a FAILURE, whose body is this service's own refusal ([`super::stated_refusal`]) and whose
//!   status says so.
//!
//! # Why it lives here
//!
//! The generated serializer writes an absent optional member by writing NOTHING, and the shared
//! `restJson1` renderer has no say in it; `vendor/` is read-only. So the statement is made over
//! the body that renderer just wrote, at the seam this service already runs every answered
//! request through ([`super::QuotingSubmittedCollections`]), through the shared plumbing every
//! service whose wire carries a member its renderer did not write uses
//! ([`::service_common::success_body_members::with_rewritten_success_body`]).

use ::aws_smithy_schema::Schema;
use ::service_common::success_body_members::{raw_value, RawObject};

/// The token a document states a member carrying nothing with.
const UNSET: &[u8] = b"null";

/// The wire name of one member of an output shape — its `@jsonName` where the model declares
/// one, and its member name otherwise, which is the name the JSON codec writes — or `None` for a
/// member that is not part of the document.
fn body_member_name(member: &Schema) -> Option<&str> {
    if member.http_header().is_some()
        || member.http_prefix_headers().is_some()
        || member.http_response_code().is_some()
        || member.http_payload().is_some()
    {
        return None;
    }
    member
        .json_name()
        .map(|json_name| json_name.value())
        .or_else(|| member.member_name())
}

/// Whether the rule applies to `output` at all: a shape whose body is one member's own value
/// (`@httpPayload`) carries no object to state a key in.
fn states_its_members(output: &Schema) -> bool {
    output
        .members()
        .iter()
        .all(|member| member.http_payload().is_none())
}

/// `body` as this service sends it for an answer built from `output`: every body member that
/// shape declares and the renderer did not write, stated with nothing.
///
/// `None` when this rule owns nothing about the body — an answer that already states every
/// member its shape declares, a shape whose body is a payload member's value, and a body that is
/// not a JSON object (an answer that carries no document at all, which is how an output shape
/// with no body member is rendered).
#[must_use]
pub(super) fn stated_success_body(output: &'static Schema, body: &[u8]) -> Option<Vec<u8>> {
    if !states_its_members(output) {
        return None;
    }
    let mut document: RawObject = ::serde_json::from_slice(body).ok()?;
    let unset = raw_value(UNSET)?;
    let mut stated = false;
    for member in output.members() {
        let Some(name) = body_member_name(member) else {
            continue;
        };
        if !document.contains_key(name) {
            document.insert(name.to_string(), unset);
            stated = true;
        }
    }
    stated.then(|| ::serde_json::to_vec(&document).ok())?
}

#[cfg(test)]
mod tests {
    //! The rule, driven on bodies built by hand against this service's own generated output
    //! schemas. The wire behaviour it adds up to is `tests/all/stated_answer_members.rs`.

    use super::*;
    use ::serde_json::Value;

    /// The document `stated_success_body` answers for `body`, parsed.
    fn stated(output: &'static Schema, body: &str) -> Value {
        let answered = stated_success_body(output, body.as_bytes())
            .unwrap_or_else(|| panic!("expected a stated body for {body}"));
        ::serde_json::from_slice(&answered).expect("the stated body is JSON")
    }

    /// RULE: every body member of the answer's output shape is named, with nothing for one the
    /// read did not write — asserted over the reads of this service, whose output shapes
    /// declare between one and three members.
    #[test]
    fn an_answer_states_every_body_member_of_its_output_shape() {
        // (case, the output shape the answer is built from, the body the renderer wrote)
        let rows: &[(&str, &'static Schema, &str)] = &[
            (
                "a read that found no record",
                crate::ops::types::GET_RECORD_OUTPUT_SCHEMA,
                "{}",
            ),
            (
                "a read that found a record but reports no expiry",
                crate::ops::types::GET_RECORD_OUTPUT_SCHEMA,
                r#"{"Record":[{"FeatureName":"customer_id","ValueAsString":"C1"}]}"#,
            ),
            (
                "a listing with no page to resume from",
                crate::ops::types::LIST_RECORDS_OUTPUT_SCHEMA,
                r#"{"RecordIdentifiers":["C1"]}"#,
            ),
            (
                "a batch read that served nothing",
                crate::ops::types::BATCH_GET_RECORD_OUTPUT_SCHEMA,
                "{}",
            ),
        ];

        for (case, output, body) in rows {
            let document = stated(output, body);
            let object = document
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: expected an object, got {document}"));
            let modelled: Vec<&str> = output
                .members()
                .iter()
                .filter_map(|member| body_member_name(member))
                .collect();
            assert!(
                !modelled.is_empty(),
                "case {case:?}: the output shape must declare body members"
            );
            for member in &modelled {
                assert!(
                    object.contains_key(*member),
                    "case {case:?}: expected {member} stated, got {document}"
                );
            }
            assert_eq!(
                object.len(),
                modelled.len(),
                "case {case:?}: expected exactly the modelled members {modelled:?}, got \
                 {document}"
            );
        }
    }

    /// RULE: a value the renderer wrote is written back unchanged, and only the members it did
    /// not write carry nothing.
    #[test]
    fn a_value_the_renderer_wrote_is_written_back() {
        let document = stated(
            crate::ops::types::GET_RECORD_OUTPUT_SCHEMA,
            r#"{"Record":[{"FeatureName":"customer_id","ValueAsString":"C1"}]}"#,
        );
        assert_eq!(
            document.get("Record").and_then(Value::as_array).map(Vec::len),
            Some(1),
            "case \"a record the read served\": expected the rendered record, got {document}"
        );
        assert_eq!(
            document.get("ExpiresAt"),
            Some(&Value::Null),
            "case \"an expiry the read has none of\": expected it stated with nothing, got \
             {document}"
        );
    }

    /// Nothing to state: a document that already names every member its shape declares, a body
    /// that is not an object, a body that is not JSON at all, and the empty body an output shape
    /// with no body member is rendered as.
    #[test]
    fn a_body_this_rule_does_not_own_is_left_alone() {
        // (case, the output shape, the body the renderer wrote)
        let rows: &[(&str, &'static Schema, &str)] = &[
            (
                "every member already stated",
                crate::ops::types::GET_RECORD_OUTPUT_SCHEMA,
                r#"{"ExpiresAt":null,"Record":null}"#,
            ),
            (
                "a listing that states both of its members",
                crate::ops::types::LIST_RECORDS_OUTPUT_SCHEMA,
                r#"{"NextToken":"t","RecordIdentifiers":["C1"]}"#,
            ),
            (
                "not an object",
                crate::ops::types::GET_RECORD_OUTPUT_SCHEMA,
                "[]",
            ),
            (
                "not JSON",
                crate::ops::types::GET_RECORD_OUTPUT_SCHEMA,
                "<Error/>",
            ),
            (
                "the empty body of an answer that carries no document",
                crate::ops::PUT_RECORD_OUTPUT_SCHEMA,
                "",
            ),
        ];

        for (case, output, body) in rows {
            assert!(
                stated_success_body(output, body.as_bytes()).is_none(),
                "case {case:?}: the body must be left alone"
            );
        }
    }
}
