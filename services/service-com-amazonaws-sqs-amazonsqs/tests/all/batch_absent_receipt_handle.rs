// SPDX-License-Identifier: CC0-1.0

//! What a batch entry that names NO RECEIPT HANDLE is reported as, driven over the wire
//! (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! The rule under test: **an entry whose `ReceiptHandle` holds nothing fails ALONE, in that
//! entry's own result, under the class this API words an unusable handle with —
//! `ReceiptHandleIsInvalid`, which is what a consumer branches on to drop or re-receive the
//! message — carrying the sentence that names the parameter the entry did not carry, while
//! every sibling entry is acted on and the message the faulty entry asked nothing of is kept.**
//! The single-message form of the same call, where the absent parameter is the REQUEST's,
//! is refused `MissingParameter` with that same sentence.
//!
//! The rows span what the rule generalises over: both batch calls that take a receipt handle,
//! where in the batch the handle-less entry sits, and the single-message form of each call.

use serde_json::{json, Value};

use super::support::{
    call, create_ok, emulator, error_code, message_counts, message_of, messages, ok, send_all,
};

/// The class an unusable receipt handle is reported under, in a batch entry's own `Code`.
const RECEIPT_HANDLE_IS_INVALID: &str = "ReceiptHandleIsInvalid";

/// The class a REQUEST that left a parameter out is refused under, with its status.
const MISSING_PARAMETER: (u16, &str) = (400, "MissingParameter");

/// The sentence both forms carry: the parameter the call had to be given. Written out here
/// rather than imported, so a drifting constant in the service cannot make a row pass.
const ABSENT_HANDLE_SENTENCE: &str = "The request must contain the parameter ReceiptHandle.";

/// The two batch calls that take a receipt handle per entry, with the member each entry adds
/// beside the handle and the single-message call that does the same thing.
const CALLS: &[(&str, &str, &str)] = &[
    (
        "ChangeMessageVisibilityBatch",
        "VisibilityTimeout",
        "ChangeMessageVisibility",
    ),
    ("DeleteMessageBatch", "", "DeleteMessage"),
];

/// An entry naming no handle fails alone; its siblings are acted on and the queue keeps every
/// message no entry could act on.
#[tokio::test]
async fn a_batch_entry_naming_no_receipt_handle_fails_alone() {
    for (row, (operation, extra, _)) in CALLS.iter().enumerate() {
        // The handle-less entry first, then last: its place in the request decides nothing.
        for (position, case) in [(0usize, "first"), (1, "last")] {
            let router = emulator();
            let url = create_ok(&router, &format!("absent-handle-{row}-{position}"), &json!({}))
                .await;
            send_all(&router, &url, &["kept".to_string(), "acted-on".to_string()]).await;
            let received = messages(
                &ok(
                    &router,
                    "ReceiveMessage",
                    json!({"QueueUrl": &url, "MaxNumberOfMessages": 2}),
                )
                .await,
            );
            assert_eq!(
                received.len(),
                2,
                "case {operation} {case}: expected both messages received, got {received:?}"
            );
            let handle = received[0]["ReceiptHandle"]
                .as_str()
                .unwrap_or_default()
                .to_string();

            let mut blank = json!({ "Id": "blank", "ReceiptHandle": "" });
            let mut real = json!({ "Id": "real", "ReceiptHandle": handle });
            if !extra.is_empty() {
                blank[*extra] = json!(0);
                real[*extra] = json!(0);
            }
            let entries: Vec<Value> = if position == 0 {
                vec![blank, real]
            } else {
                vec![real, blank]
            };

            let answer = ok(
                &router,
                operation,
                json!({ "QueueUrl": &url, "Entries": entries }),
            )
            .await;

            let taken: Vec<String> = answer["Successful"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|entry| entry["Id"].as_str().unwrap_or_default().to_string())
                .collect();
            assert_eq!(
                taken,
                vec!["real".to_string()],
                "case {operation} {case}: expected the sibling entry acted on, got {answer}"
            );
            let failed: Vec<(String, String, bool, String)> = answer["Failed"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|entry| {
                    (
                        entry["Id"].as_str().unwrap_or_default().to_string(),
                        entry["Code"].as_str().unwrap_or_default().to_string(),
                        entry["SenderFault"].as_bool().unwrap_or_default(),
                        entry["Message"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            assert_eq!(
                failed,
                vec![(
                    "blank".to_string(),
                    RECEIPT_HANDLE_IS_INVALID.to_string(),
                    true,
                    ABSENT_HANDLE_SENTENCE.to_string(),
                )],
                "case {operation} {case}: expected the handle-less entry alone to fail under \
                 {RECEIPT_HANDLE_IS_INVALID}, got {answer}"
            );

            // The entry that named no handle asked nothing of any message, so every message
            // the batch did not act on is still the queue's: a visibility change handed the
            // one it was given straight back, and a delete removed only that one.
            let (available, _delayed, in_flight) = message_counts(&router, &url).await;
            let expected_held = if *operation == "DeleteMessageBatch" {
                // One message deleted by the entry that named it; the other is still held,
                // in flight under the handle this call never used.
                (0, 1)
            } else {
                // Nothing deleted: the one the change was given is visible again and the
                // other is still in flight.
                (1, 1)
            };
            assert_eq!(
                (available, in_flight),
                expected_held,
                "case {operation} {case}: expected (available, in flight) {expected_held:?}, got \
                 ({available}, {in_flight})"
            );
            if *operation != "DeleteMessageBatch" {
                let kept = messages(
                    &ok(
                        &router,
                        "ReceiveMessage",
                        json!({"QueueUrl": &url, "MaxNumberOfMessages": 2}),
                    )
                    .await,
                );
                let bodies: Vec<&str> = kept
                    .iter()
                    .map(|message| message["Body"].as_str().unwrap_or_default())
                    .collect();
                let expected = vec![received[0]["Body"].as_str().unwrap_or_default()];
                assert_eq!(
                    bodies, expected,
                    "case {operation} {case}: expected the queue to hand back {expected:?}, got \
                     {bodies:?}"
                );
            }
        }
    }
}

/// The single-message form of each call states the same sentence for the parameter it was not
/// given — as the REQUEST's absent parameter, which is the class that names.
#[tokio::test]
async fn the_single_message_form_is_refused_for_the_parameter_it_was_not_given() {
    let router = emulator();
    let url = create_ok(&router, "absent-handle-single", &json!({})).await;

    for (_, extra, operation) in CALLS {
        let mut body = json!({ "QueueUrl": &url, "ReceiptHandle": "" });
        if !extra.is_empty() {
            body[*extra] = json!(0);
        }
        let (status, answer) = call(&router, operation, &body).await;
        assert_eq!(
            (status, error_code(&answer), message_of(&answer)),
            (
                MISSING_PARAMETER.0,
                MISSING_PARAMETER.1.to_string(),
                ABSENT_HANDLE_SENTENCE.to_string(),
            ),
            "case {operation}: expected a {} {} reading {ABSENT_HANDLE_SENTENCE:?}, got {status} \
             with {answer}",
            MISSING_PARAMETER.0,
            MISSING_PARAMETER.1
        );
    }
}
