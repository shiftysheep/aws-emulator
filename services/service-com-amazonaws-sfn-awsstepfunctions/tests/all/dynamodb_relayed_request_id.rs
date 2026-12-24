// SPDX-License-Identifier: CC0-1.0

//! The id a DynamoDB answer names its request by, as a `Task` state RELAYS it on the
//! SUCCESS path — driven over both services' own wire protocols through the production
//! `MultiServiceRouter` with Step Functions and DynamoDB mounted on ONE engine, the shape
//! `core/router/src/lib.rs` mounts them in (the harness `tests/all/task_integrations.rs`
//! stands up).
//!
//! The rule under test: an AWS request id is opaque to a client, so each service spells its
//! own, and DynamoDB's is one unbroken run of upper-case letters and digits — never the
//! hyphenated 8-4-4-4-12 form most other services report — which is the form every sample
//! response in the DynamoDB API reference shows. A layer that RELAYS a DynamoDB answer
//! carries that id through verbatim rather than minting one of its own, so the
//! `SdkResponseMetadata.RequestId` of a succeeded optimized task's result is in that form,
//! and each call is named by its OWN id, so no two of them repeat one.
//!
//! The refusal half of the same rule — the request-id token inside the SDK exception
//! sentence a FAILED task reports as its cause — is pinned by
//! `tests/all/dynamodb_task_refusal_relay.rs`, and the envelope the id sits in by
//! `tests/all/sdk_response_envelope.rs`; what this suite adds is the FORM of the relayed
//! id on the path where the call succeeded.
//!
//! The rows differ along what the rule generalises over: the ACTION the task called (a
//! write, a read and a delete), each a different answer document of the same service.
//!
//! No particular id is asserted: an id identifies one call, so it is one run's own value
//! and what is held of it is the form alone.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::task_integrations::Chain;

/// The member a request-response integration reports the SDK's own response facts under,
/// and the member of it that names the call.
const SDK_RESPONSE_METADATA: &str = "SdkResponseMetadata";
/// See [`SDK_RESPONSE_METADATA`].
const REQUEST_ID: &str = "RequestId";

/// Whether `id` is spelled the way DynamoDB spells its own request ids: one unbroken,
/// non-empty run of upper-case ASCII letters and digits.
fn names_a_dynamodb_request(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|character| character.is_ascii_uppercase() || character.is_ascii_digit())
}

/// A one-state definition whose `Task` calls `action` of DynamoDB through the optimized
/// integration family, with `parameters` as the request.
fn one_call(action: &str, parameters: Value) -> Value {
    json!({
        "StartAt": "Work",
        "States": {
            "Work": {
                "Type": "Task",
                "Resource": format!("arn:aws:states:::dynamodb:{action}"),
                "Parameters": parameters,
                "End": true,
            }
        }
    })
}

/// The document a SUCCEEDED execution put out, parsed.
fn output(described: &Value, case: &str) -> Value {
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: expected the run to succeed, got {described:?}"
    );
    let text = described
        .get("output")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected the run's own output in {described:?}"));
    serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("case {case:?}: expected JSON output, got {error}"))
}

/// A succeeded optimized DynamoDB task reports the id of the call it made in the form that
/// service names its own requests in, and two calls never repeat one.
#[tokio::test]
async fn a_relayed_dynamodb_request_id_is_in_that_services_own_form() {
    let chain = Chain::new();
    let table = "relayed-request-id";
    chain.create_table(table).await;

    // Rows: a write, a read and a delete — three answer documents of the same service,
    // each called through the optimized family, which is the family that reports the SDK
    // envelope at all (`tests/all/sdk_response_envelope.rs`).
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a write",
            "putItem",
            json!({ "TableName": table, "Item": { "pk": { "S": "written" } } }),
        ),
        (
            "a read",
            "getItem",
            json!({ "TableName": table, "Key": { "pk": { "S": "written" } } }),
        ),
        (
            "a delete",
            "deleteItem",
            json!({ "TableName": table, "Key": { "pk": { "S": "written" } } }),
        ),
    ];

    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (index, (case, action, parameters)) in rows.into_iter().enumerate() {
        let described = chain
            .run(
                &format!("relayed-request-id-{index}"),
                &one_call(action, parameters),
                &json!({}),
            )
            .await;
        let produced = output(&described, case);
        let metadata = produced
            .get(SDK_RESPONSE_METADATA)
            .unwrap_or_else(|| panic!("case {case:?}: expected the SDK envelope in {produced:?}"));
        let id = metadata
            .get(REQUEST_ID)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a {REQUEST_ID} in {metadata:?}"));
        assert!(
            names_a_dynamodb_request(id),
            "case {case:?}: expected an id of upper-case letters and digits, got {id:?}"
        );
        assert!(
            seen.insert(id.to_string()),
            "case {case:?}: expected each call to be named by its own id, got {id:?} again \
             among {seen:?}"
        );
    }
}
