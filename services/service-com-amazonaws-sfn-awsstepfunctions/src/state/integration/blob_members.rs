// SPDX-License-Identifier: CC0-1.0

//! WHICH members of an integration call's request the invoked operation types as a BLOB,
//! and the form such a member goes on the wire in.
//!
//! A JSON document has no byte type, so a member whose shape is a `blob` travels as the
//! BASE64 text of its bytes — which is what an AWS SDK client of that service writes for
//! the caller, and what the invoked service's own deserializer reads back. A task's
//! integration parameters, and a universal target's input, carry such a member as the
//! VALUE the state resolved — the text the record is made of — so the bytes are what the
//! state wrote and this is where they are rendered into the form the protocol carries
//! them in. Without it the member goes out as text the invoked service cannot read as a
//! blob at all, and the call is refused for its BODY rather than served.
//!
//! The members are stated per operation ([`BLOB_MEMBERS`]) for the reason every other
//! wire fact in this tree is: which member of which operation is a blob is the INVOKED
//! model's own fact, which this crate cannot read. They are keyed by the invoked
//! OPERATION, so one statement holds whichever integration family's `Resource` named the
//! call — the same keying the kinds of an ANSWER's members are stated under
//! ([`super::ANSWER_KINDS`]).
//!
//! Pure: the rendering is one value in the form its own protocol carries it in, so it is
//! pinned by this module's own tests.

use super::*;

/// The members of one call's REQUEST that the invoked operation types as a `blob` and the
/// request's own document carries, each named by the PATH to it: every segment is a member
/// of the object reached so far, and a LIST on the way is walked element by element, so one
/// path names the same member of every entry of a request that takes a list of them — the
/// paths [`super::Call::json_text_at`] is stated by.
///
/// Keyed by `<the service's ARN namespace>:<the operation as its model spells it>`, because
/// a member's TYPE is a fact of the invoked operation's own input shape: the AWS SDK family
/// and the optimized one both reach the same operation, and both carry the member as the
/// value a state resolved.
///
/// Only a member the request's own DOCUMENT carries is named here. A member a REST protocol
/// binds as the operation's `httpPayload` is the BODY itself rather than a value in a
/// document — its bytes are the body's bytes ([`super::Body::BlobMember`],
/// [`super::Call::payload_document`]) — and a blob nested below a caller's own DATA (a
/// value of a map keyed by the caller's keys) is not a member of the operation at all, so
/// neither is one of these paths. An operation with no entry carries no such member.
///
/// Amazon Kinesis Data Streams: `PutRecord`'s `Data` is a blob, "the data blob to put into
/// the record, which is base64-encoded when the blob is serialized", and `PutRecords`
/// carries one per entry of its `Records` list (`PutRecordsRequestEntry$Data`, the same
/// blob and the same sentence) — `smithy_query(query="operation",operation="PutRecord,
/// PutRecords",model_path="services/service-com-amazonaws-kinesis-kinesis-20131202/
/// smithy-model/com-amazonaws-kinesis-kinesis-20131202.json")` and
/// `smithy_query(query="shape",shape="PutRecordsRequestEntry")` on that model.
///
/// AWS Secrets Manager: the three writes of a secret's value each carry `SecretBinary`, a
/// blob, beside the `SecretString` that holds a value's text
/// (`smithy_query(query="operation",operation="CreateSecret,PutSecretValue,UpdateSecret",
/// model_path="services/service-com-amazonaws-secretsmanager-secretsmanager/smithy-model/
/// com-amazonaws-secretsmanager-secretsmanager.json")`).
pub(super) const BLOB_MEMBERS: &[(&str, &[&[&str]])] = &[
    ("kinesis:PutRecord", &[&["Data"]]),
    ("kinesis:PutRecords", &[&["Records", "Data"]]),
    ("secretsmanager:CreateSecret", &[&["SecretBinary"]]),
    ("secretsmanager:PutSecretValue", &[&["SecretBinary"]]),
    ("secretsmanager:UpdateSecret", &[&["SecretBinary"]]),
];

/// Where `call`'s request carries a member the invoked operation types as a blob, read
/// under that operation's own name; empty for a call whose request carries none.
pub(super) fn blob_paths(call: &Call) -> &'static [&'static [&'static str]] {
    paths_of(
        BLOB_MEMBERS,
        &format!("{}:{}", call.api.namespace, call.operation),
    )
}

/// Render the member `path` names into the form a JSON document carries a blob in: the
/// base64 text of the member's own bytes.
///
/// The bytes are the value the state resolved: a member written as TEXT is the bytes of
/// that text, and one written as a document — an object, an array, a number, a flag — is
/// the bytes of that document's own JSON text, which is the same reading the payload of an
/// invocation has ([`super::Rest::wired`]). A member the request carries as the null
/// document names no value at all and is left exactly as it came, so a request that writes
/// no blob stays one; a path the request carries nothing at is nothing to render.
///
/// A LIST on the way is walked element by element, exactly as [`super::as_json_text`]
/// walks one.
pub(super) fn as_base64(document: &mut Value, path: &[&str]) {
    if let Some(items) = document.as_array_mut() {
        for item in items {
            as_base64(item, path);
        }
        return;
    }
    let Some((member, rest)) = path.split_first() else {
        return;
    };
    let Some(node) = document.get_mut(*member) else {
        return;
    };
    if !rest.is_empty() {
        as_base64(node, rest);
        return;
    }
    let bytes = match &*node {
        Value::Null => return,
        Value::String(text) => text.clone(),
        held => held.to_string(),
    };
    *node = Value::String(::aws_smithy_types::base64::encode(bytes));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a member the invoked operation types as a blob goes on the wire as the base64
    /// text of the bytes the state resolved for it, wherever in the request that member
    /// sits, and every other member goes as it stands.
    ///
    /// The rows span the class the rule generalises over: the two Kinesis writes (the
    /// single record and one per entry of a batch of them, including an entry carrying
    /// none), a value that is text, one that is a document, one that is empty, one that
    /// carries the characters base64 is written in — which is bytes like any other, not a
    /// value already encoded — a request that names the member nothing at all, a Secrets
    /// Manager write the issue did not cite, and a call whose operation states no blob
    /// member, whose request is untouched.
    #[test]
    fn a_blob_member_goes_on_the_wire_as_the_base64_of_its_bytes() {
        // (case, the `Resource` the task names, the request the state built, the document
        //  the wire carries)
        let rows: &[(&str, &str, Value, Value)] = &[
            (
                "one record's data, as the text a state resolved",
                "arn:aws:states:::aws-sdk:kinesis:putRecord",
                ::serde_json::json!({
                    "StreamName": "a-stream",
                    "PartitionKey": "order-17",
                    "Data": "first payload for the live stream",
                }),
                ::serde_json::json!({
                    "StreamName": "a-stream",
                    "PartitionKey": "order-17",
                    "Data": "Zmlyc3QgcGF5bG9hZCBmb3IgdGhlIGxpdmUgc3RyZWFt",
                }),
            ),
            (
                "the same write named by the optimized family's own token",
                "arn:aws:states:::kinesis:putRecord",
                ::serde_json::json!({ "StreamName": "a-stream", "Data": "payload" }),
                ::serde_json::json!({ "StreamName": "a-stream", "Data": "cGF5bG9hZA==" }),
            ),
            (
                "data a state resolved to a document",
                "arn:aws:states:::aws-sdk:kinesis:putRecord",
                ::serde_json::json!({ "Data": { "id": 7 } }),
                ::serde_json::json!({ "Data": "eyJpZCI6N30=" }),
            ),
            (
                "the empty record the model's own length bound admits",
                "arn:aws:states:::aws-sdk:kinesis:putRecord",
                ::serde_json::json!({ "Data": "" }),
                ::serde_json::json!({ "Data": "" }),
            ),
            (
                "text written in the characters base64 uses, which is bytes like any other",
                "arn:aws:states:::aws-sdk:kinesis:putRecord",
                ::serde_json::json!({ "Data": "AAECAwQ=" }),
                ::serde_json::json!({ "Data": "QUFFQ0F3UT0=" }),
            ),
            (
                "a request that names the blob member no value at all",
                "arn:aws:states:::aws-sdk:kinesis:putRecord",
                ::serde_json::json!({ "StreamName": "a-stream" }),
                ::serde_json::json!({ "StreamName": "a-stream" }),
            ),
            (
                "one blob per entry of a batch, one entry carrying none",
                "arn:aws:states:::aws-sdk:kinesis:putRecords",
                ::serde_json::json!({
                    "StreamName": "a-stream",
                    "Records": [
                        { "Data": "one", "PartitionKey": "a" },
                        { "Data": "two", "PartitionKey": "b" },
                        { "PartitionKey": "c" },
                    ],
                }),
                ::serde_json::json!({
                    "StreamName": "a-stream",
                    "Records": [
                        { "Data": "b25l", "PartitionKey": "a" },
                        { "Data": "dHdv", "PartitionKey": "b" },
                        { "PartitionKey": "c" },
                    ],
                }),
            ),
            (
                "a secret's bytes, the same rule on another service's own blob member",
                "arn:aws:states:::aws-sdk:secretsmanager:putSecretValue",
                ::serde_json::json!({ "SecretId": "a-secret", "SecretBinary": "s3cr3t" }),
                ::serde_json::json!({ "SecretId": "a-secret", "SecretBinary": "czNjcjN0" }),
            ),
            (
                "a secret's TEXT, which the same operation types as a string",
                "arn:aws:states:::aws-sdk:secretsmanager:putSecretValue",
                ::serde_json::json!({ "SecretId": "a-secret", "SecretString": "s3cr3t" }),
                ::serde_json::json!({ "SecretId": "a-secret", "SecretString": "s3cr3t" }),
            ),
            (
                "an operation whose input states no blob member",
                "arn:aws:states:::aws-sdk:kinesis:describeStreamSummary",
                ::serde_json::json!({ "StreamName": "a-stream" }),
                ::serde_json::json!({ "StreamName": "a-stream" }),
            ),
        ];
        for (case, resource, request, expected) in rows {
            let call = read(resource).unwrap_or_else(|why| {
                panic!("case {case:?}: {resource} names a call this emulator makes: {why}")
            });
            let mut wired = wire_request(&call, request);
            // The token an operation leaves to the CLIENT to generate is minted by the
            // same builder ([`generate_idempotency_tokens`]) and is one run's own value, so
            // it is dropped from a row that states no token of its own: what this rule is
            // about is the form the blob member travels in.
            if let Some(members) = wired.as_object_mut() {
                for token in idempotency_tokens_of(call.api, &call.operation) {
                    if expected.get(token).is_none() {
                        members.remove(*token);
                    }
                }
            }
            assert_eq!(
                wired, *expected,
                "case {case:?}: expected {expected}, got {wired}"
            );
        }
    }

    /// RULE: the paths are read under the invoked OPERATION's own name, so one statement
    /// holds whichever family's `Resource` named the call, and an operation with no entry
    /// names no blob member.
    #[test]
    fn the_blob_paths_are_the_invoked_operations_own() {
        // (case, the `Resource`, the paths its request carries a blob at)
        let rows: &[(&str, &str, &[&[&str]])] = &[
            (
                "the AWS SDK family's token for the single write",
                "arn:aws:states:::aws-sdk:kinesis:putRecord",
                &[&["Data"]],
            ),
            (
                "the optimized family's token for the same operation",
                "arn:aws:states:::kinesis:putRecord",
                &[&["Data"]],
            ),
            (
                "the batch, whose blob sits one level in",
                "arn:aws:states:::aws-sdk:kinesis:putRecords",
                &[&["Records", "Data"]],
            ),
            (
                "an operation of the same service with no blob member",
                "arn:aws:states:::aws-sdk:kinesis:listShards",
                &[],
            ),
            (
                "an operation of a service that states none at all",
                "arn:aws:states:::aws-sdk:sqs:sendMessage",
                &[],
            ),
        ];
        for (case, resource, expected) in rows {
            let call = read(resource).unwrap_or_else(|why| {
                panic!("case {case:?}: {resource} names a call this emulator makes: {why}")
            });
            let paths = blob_paths(&call);
            assert_eq!(
                paths, *expected,
                "case {case:?}: expected {expected:?}, got {paths:?}"
            );
        }
    }
}
