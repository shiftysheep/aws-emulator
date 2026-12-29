// SPDX-License-Identifier: CC0-1.0

//! The members a read SERVES when it has no value for any of them, so its answer is the
//! output shape it declares rather than an empty object.
//!
//! # The gap this closes
//!
//! A read of this service reports an attribute of a resource — the log level overriding a
//! resource's logging, the messages waiting in a device's downlink queue — and reports it
//! whether or not anything has set one: every recorded 200 from such a read carries the
//! members of its output shape, each present and NULL where the service has no value for it.
//! The framework's schema serializer writes a member only where the handler returned a value,
//! so an answer with nothing to report reaches the wire as `{}` — a body carrying none of the
//! output shape's members, which a client reading one of them cannot tell from a body it
//! failed to parse, and which gives a caller asking "is an override in force?" no member to
//! read.
//!
//! The members are therefore written HERE, over the body the framework's own serializer just
//! rendered, at the seam this service already runs every answered request through
//! ([`super::served_fuota_task_protocol`]) and through the shared plumbing every service whose
//! wire carries a member its renderer did not write uses
//! ([`::service_common::success_body_members`]).
//!
//! # What it reports, and what it never touches
//!
//! ONLY a success body that rendered as the EMPTY OBJECT is filled, and it is filled from the
//! operation's own generated OUTPUT SCHEMA — so the members are the model's, in the model's own
//! wire spelling, and a body carrying even one value the handler did report is left exactly as
//! the renderer wrote it. A member bound to anything but the body (a header, the status code,
//! the payload) is not a member of the body and is skipped.
//!
//! [`SERVED_OUTPUT_MEMBERS`] names the reads this holds for, each with the schema its own
//! answer is built from.

use ::aws_smithy_schema::Schema;
use ::service_common::success_body_members::{raw_value, RawObject};

/// One read whose answer carries the members of its output shape whatever the store holds.
#[derive(Debug, Clone, Copy)]
pub struct ServedOutput {
    /// The operation, as the routing table names it.
    pub operation: &'static str,
    /// The generated schema of that operation's output shape — the model's own member set,
    /// so this table names no member itself.
    pub output: &'static Schema,
}

/// Every read of this service whose recorded answer carries its output shape's members when it
/// has no value for any of them.
///
/// Both are reads of a resource ATTRIBUTE whose whole answer can be "nothing is set": the
/// log-level override a resource carries, and the downlink queue a device holds.
pub const SERVED_OUTPUT_MEMBERS: &[ServedOutput] = &[
    ServedOutput {
        operation: "GetResourceLogLevel",
        output: crate::ops::types::GET_RESOURCE_LOG_LEVEL_OUTPUT_SCHEMA,
    },
    ServedOutput {
        operation: "ListQueuedMessages",
        output: crate::ops::types::LIST_QUEUED_MESSAGES_OUTPUT_SCHEMA,
    },
];

/// The wire name of one member of an output shape — its `@jsonName` where the model declares
/// one, and its member name otherwise — or `None` for a member that is not part of the body.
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

/// `body` as this service sends it for `operation` — the members of the operation's output
/// shape, each with no value — or `None` when this rule owns nothing about it: another
/// operation's answer, a body that is not a JSON object, and any body that already carries a
/// value.
#[must_use]
pub fn served_success_body(operation: &str, body: &[u8]) -> Option<Vec<u8>> {
    let row = SERVED_OUTPUT_MEMBERS
        .iter()
        .find(|row| row.operation == operation)?;
    let object: RawObject = ::serde_json::from_slice(body).ok()?;
    if !object.is_empty() {
        return None;
    }
    let unset = raw_value(b"null")?;
    let mut served = RawObject::new();
    for member in row.output.members() {
        if let Some(name) = body_member_name(member) {
            served.insert(name.to_string(), unset);
        }
    }
    if served.is_empty() {
        return None;
    }
    ::serde_json::to_vec(&served).ok()
}

#[cfg(test)]
mod tests {
    //! The rule, driven on bodies built by hand. The wire behaviour it adds up to is
    //! `tests/all/resource_log_level_overrides.rs` and `tests/all/downlink_message_queue.rs`.

    use super::*;
    use ::serde_json::Value;

    /// RULE: a read that has no value to report answers the members of its output shape, each
    /// with no value — asserted for every read the table carries, against that read's own
    /// modelled member set.
    #[test]
    fn a_read_with_nothing_to_report_serves_its_output_members() {
        for row in SERVED_OUTPUT_MEMBERS {
            let served = served_success_body(row.operation, b"{}")
                .unwrap_or_else(|| panic!("case {:?}: expected a served body", row.operation));
            let document: Value =
                ::serde_json::from_slice(&served).expect("the served body is JSON");
            let object = document
                .as_object()
                .unwrap_or_else(|| panic!("case {:?}: expected an object", row.operation));
            let modelled: Vec<&str> = row
                .output
                .members()
                .iter()
                .filter_map(|member| body_member_name(member))
                .collect();
            assert!(
                !modelled.is_empty(),
                "case {:?}: the output shape must declare members",
                row.operation
            );
            for member in &modelled {
                assert_eq!(
                    object.get(*member),
                    Some(&Value::Null),
                    "case {:?}: expected {member} served with no value, got {document}",
                    row.operation
                );
            }
            assert_eq!(
                object.len(),
                modelled.len(),
                "case {:?}: expected exactly the modelled members {modelled:?}, got {document}",
                row.operation
            );
        }
    }

    /// Nothing to serve: an operation this rule does not cover, a body carrying a value
    /// already, a body that is not an object and one that is not JSON.
    #[test]
    fn a_body_this_rule_does_not_own_is_left_alone() {
        // (case, the operation, the body)
        let rows: &[(&str, &str, &str)] = &[
            ("another read's empty answer", "GetMetricConfiguration", "{}"),
            (
                "a log level the store holds",
                "GetResourceLogLevel",
                r#"{"LogLevel":"INFO"}"#,
            ),
            (
                "a queue read that served a page",
                "ListQueuedMessages",
                r#"{"DownlinkQueueMessagesList":[{"MessageId":"m-1"}],"NextToken":""}"#,
            ),
            ("not an object", "GetResourceLogLevel", "[]"),
            ("not JSON", "GetResourceLogLevel", "<Error/>"),
        ];

        for (case, operation, body) in rows {
            assert!(
                served_success_body(operation, body.as_bytes()).is_none(),
                "case {case:?}: the body must be left alone"
            );
        }
    }
}
