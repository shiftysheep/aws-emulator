// SPDX-License-Identifier: CC0-1.0

//! The sentence this service refuses a request for a member it carried no value for with, worded
//! as AWS words the error CLASS, end to end over the wire.
//!
//! RULE (the value half of a constraint clause): the clause of a member the request carried NO
//! value for states the `null` that absent value is, between `Value` and `at`. That holds for a
//! member whose SUBMITTED value a clause of this service states nothing of as well — a BLOB
//! (`PutRecordInput$Data`, `@length` 0..10485760; `PutRecordsRequestEntry$Data`, `@length`
//! 0..1048576, `smithy_query(query="operation",operation="PutRecord,PutRecords")`), whose bytes
//! have no text rendering for a clause to quote — because there is no rendering to leave out where
//! no bytes were sent, and `null` is what says the member carried nothing at all rather than
//! something a bound excludes. The whole refusal is the generic request-constraint one:
//! `ValidationException` at HTTP 400, in the envelope `<N> validation error(s) detected: ` over one
//! clause per violation.
//!
//! The rows span what the rule generalises over rather than the one recorded request: which input
//! declares the blob, and whether the request omitted it or sent bytes outside its own bound. Every
//! case drives the real awsJson1_1 request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the statuses, codes and
//! messages asserted here are the ones a client sees.
//!
//! The OTHER sentence this service's refusal wording was corrected in — the shard reader's
//! iterator-type/sequence-number pairing — is pinned where its table already lives, over every
//! `ShardIteratorType` the model declares ([`crate::refusal_message_templates`] for
//! `GetShardIterator` and [`crate::enhanced_fanout_subscriptions`] for the subscription reader),
//! rather than copied here.
//!
//! The wire harness is [`crate::stream_tags`]', reused rather than copied.

use serde_json::{json, Value};

use crate::stream_tags::{error_code, error_message, poll_until_active, Emulator};

/// The error class the generic request-constraint pass answers with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// AWS's envelope around the one clause a single-violation refusal carries.
fn envelope(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The code and the message `operation` refuses `body` with, asserting the client status.
async fn refusal(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    body: &Value,
) -> (String, String) {
    let (status, response) = emulator.call(operation, body).await;
    assert_eq!(
        status, 400,
        "case {case}: expected the modelled client refusal, got {status} with body {response}"
    );
    (error_code(&response), error_message(&response))
}

/// RULE 1, over both inputs that declare the blob and over both halves of the rule: the clause of
/// an ABSENT blob states the `null` it was, and the clause of a blob the request DID carry states
/// no value at all.
#[tokio::test]
async fn an_absent_blob_member_is_stated_with_the_null_value_token() {
    let emulator = Emulator::new();
    let stream = "null-value-token";
    emulator
        .ok(
            "setup",
            "CreateStream",
            &json!({ "StreamName": stream, "ShardCount": 1 }),
        )
        .await;
    poll_until_active(&emulator, "setup", stream).await;

    // The blob's own `@length` maximum inside a batch entry
    // (`smithy_query(query="shape",shape="com.amazonaws.kinesis#PutRecordsRequestEntry")` -> `Data`
    // blob, `@length` 0..1048576), one byte past which the value is outside that bound.
    const MAX_ENTRY_DATA_BYTES: usize = 1_048_576;
    let past_the_bound = aws_smithy_types::base64::encode(vec![b'x'; MAX_ENTRY_DATA_BYTES + 1]);

    // Each row: the case, the operation, the request, and the clause it earns.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            // The recorded case: the required blob omitted altogether.
            "a record carrying no data member at all",
            "PutRecord",
            json!({ "StreamName": stream, "PartitionKey": "pk-1" }),
            "Value null at 'data' failed to satisfy constraint: Member must not be null"
                .to_string(),
        ),
        (
            // The same member reached through a batch entry: the rule follows the VALUE's absence
            // and not one input shape.
            "a batch entry carrying no data member at all",
            "PutRecords",
            json!({
                "StreamName": stream,
                "Records": [{ "PartitionKey": "pk-1" }],
            }),
            "Value null at 'records.1.member.data' failed to satisfy constraint: Member must not \
             be null"
                .to_string(),
        ),
        (
            // The contrast: bytes WERE submitted, so the clause states the bound alone — the blob
            // has no text rendering for it to quote, and nothing of a caller's bytes comes back.
            "a batch entry carrying data past the member's own length",
            "PutRecords",
            json!({
                "StreamName": stream,
                "Records": [{ "PartitionKey": "pk-1", "Data": past_the_bound }],
            }),
            format!(
                "Value at 'records.1.member.data' failed to satisfy constraint: Member must have \
                 length less than or equal to {MAX_ENTRY_DATA_BYTES}"
            ),
        ),
    ];

    for (case, operation, body, clause) in rows {
        let (code, message) = refusal(&emulator, case, operation, &body).await;
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {case}: expected {VALIDATION_EXCEPTION}, got {code} with {message:?}"
        );
        let expected = envelope(&clause);
        assert_eq!(
            message, expected,
            "case {case}: expected {expected:?}, got {message:?}"
        );
    }
}

