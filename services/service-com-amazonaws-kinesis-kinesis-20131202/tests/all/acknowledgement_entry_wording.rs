// SPDX-License-Identifier: CC0-1.0

//! What the two Kinesis queue ACKNOWLEDGEMENT batches report for a receipt handle the queue they
//! address holds no record under, end to end over the wire.
//!
//! RULE: `AcknowledgeQueueRecords` and `AcknowledgeDeadLetterQueueRecords` answer HTTP 200 and
//! report such a handle as an entry of `Failed` — never as a refusal of the request — carrying the
//! handle the entry supplied, the one `ErrorCode` of the four its member documents that is about the
//! value the entry held (`InvalidArgumentException`), and the sentence this record surface words
//! that fault with: a value WRITTEN as one of the opaque tokens a receive hands a handle out as is
//! quoted back, every other value is the invalid INPUT handle where the operation addresses the
//! queue's own records, and the handle that is not valid where it addresses the dead-letter records.
//! That selection is the one every batch of this surface makes, so an acknowledgement never words
//! this one fault differently from the visibility updates and the restore beside it.
//!
//! The rows span what the rule generalises over: a handle a SIBLING queue of the same data stream
//! genuinely issued, a value written in the token alphabet that no receive handed out, a value
//! carrying characters no encoded token does, a token of the very form a receive mints, one
//! character, and a value at the longest the member admits — each over both acknowledgement
//! operations, alone in a batch and beside an entry the queue can act on.
//!
//! The OTHER sentence an acknowledgement states is NOT this one and stays as it is: a handle whose
//! record the other operation of the pair addresses names the receive that serves that path, which
//! `kinesis_queue_record_delivery` pins.
//!
//! Every case drives the real `awsJson1_1` request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the status, the code
//! and the message asserted here are the ones a client sees.

use std::cell::RefCell;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::RegionalName;

use crate::stream_tags::{poll_until, poll_until_active, Emulator, REGION};

/// The `ErrorCode` an acknowledgement entry carries for a fault about the value it held: "One of
/// ResourceNotFoundException, InvalidArgumentException, ThrottlingException, or
/// InternalFailureException" (`AcknowledgeQueueRecordsErrorEntry$ErrorCode`), and the one of them
/// that is about that value — the queue the request named WAS found.
const ENTRY_INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// The sentence an entry earns for a receipt handle the addressed queue holds no record under where
/// the operation addresses that queue's DEAD-LETTER records and the value is written as no token a
/// receive hands a handle out as — spelled out here, rather than borrowed from the crate, so the
/// case pins the WORDING a client matches on. Entirely fixed text.
const HANDLE_NOT_VALID: &str = "The receipt handle is not valid.";

/// The sentence the same kind of value earns where the operation addresses the queue's OWN records.
/// Entirely fixed text as well, spelled out for the same reason.
const INPUT_HANDLE_INVALID: &str = "The input receipt handle is invalid.";

/// The sentence a value WRITTEN as one of those tokens earns on either record path: that value
/// quoted back, the one variable part this class has.
fn not_a_valid_handle_message(value: &str) -> String {
    format!("The input receipt handle \"{value}\" is not a valid receipt handle.")
}

/// Whether `value` is written as one of those tokens — non-empty and entirely in the alphabet the
/// base64 encoding a handle is handed out under draws on (ASCII alphanumerics plus `+`, `/`, `=`).
/// Written out from that encoding rather than taken from the producer under test.
fn written_as_a_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|at| at.is_ascii_alphanumeric() || matches!(at, '+' | '/' | '='))
}

/// The whole sentence `operation` reports `value` in, by the rule above: quoted back where the
/// value is written as a token, and otherwise the fixed sentence the record path that operation
/// addresses words the fault with — the dead-letter acknowledgement is the one whose name says so.
fn unresolvable_handle_message(operation: &str, value: &str) -> String {
    if written_as_a_token(value) {
        return not_a_valid_handle_message(value);
    }
    if operation.contains("DeadLetter") {
        HANDLE_NOT_VALID.to_string()
    } else {
        INPUT_HANDLE_INVALID.to_string()
    }
}

/// The `@length` maximum of `ReceiptHandle` (`smithy_query(query="shape",shape="ReceiptHandle")` ->
/// len 1..1024), which is the longest value an entry may carry at all.
const MAX_RECEIPT_HANDLE_LENGTH: usize = 1024;

/// The two acknowledgement operations, which address the queue's own records and its dead-letter
/// records respectively — both of them report an entry they cannot act on by the one rule above.
const ACKNOWLEDGEMENTS: [&str; 2] = [
    "AcknowledgeQueueRecords",
    "AcknowledgeDeadLetterQueueRecords",
];

/// How long a receive that expects records waits for one: generous, because the call returns as soon
/// as a record is visible ("If a record becomes visible sooner, the call returns sooner",
/// `ReceiveQueueRecords`), so this bounds nothing a passing case waits out.
const WAIT_FOR_RECORDS: i64 = 10;

/// The visibility timeout the receives below ask for, long enough that no record one serves becomes
/// visible again while the case runs.
const IN_FLIGHT_FOR: i64 = 120;

/// One data stream in the on-demand capacity mode queues are supported on ("Queues are supported
/// only on data streams in on-demand capacity mode", `CreateQueue`), waited for until the service
/// reports it `ACTIVE`; answers its `StreamARN`.
async fn on_demand_stream(emulator: &Emulator, case: &str, name: &str) -> String {
    emulator
        .ok(
            case,
            "CreateStream",
            &json!({
                "StreamName": name,
                "StreamModeDetails": { "StreamMode": "ON_DEMAND" },
            }),
        )
        .await;
    poll_until_active(emulator, case, name).await;
    crate::stream_tags::stream_arn(REGION, name)
}

/// One queue on `stream_arn`, created over the wire and made `ACTIVE` in the STORE rather than
/// waited for: the instant its create armed the transition for is brought forward, which is what the
/// clock does for it on its own, so a case never waits that span out. Answers its `QueueARN`.
async fn active_queue(emulator: &Emulator, case: &str, name: &str, stream_arn: &str) -> String {
    let created = emulator
        .ok(
            case,
            "CreateQueue",
            &json!({
                "QueueName": name,
                "StreamConfigurationList": [{
                    "StreamARN": stream_arn,
                    "StartingPosition": { "Type": "TRIM_HORIZON" },
                }],
                "QueueAttributes": {
                    "VisibilityTimeoutSeconds": IN_FLIGHT_FOR,
                    "DeadLetterConfiguration": {
                        "TargetType": "BUILT_IN",
                        "MaxReceiveCount": 5,
                    },
                },
            }),
        )
        .await;
    let arn = created["QueueDescription"]["QueueARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a create reports the queue's ARN, got {created}"))
        .to_string();
    {
        let store = emulator.store();
        let mut held = store.lock();
        let queue = held
            .queues
            .get_mut(&RegionalName::new(REGION, name))
            .unwrap_or_else(|| panic!("case {case}: the create stored the queue {name}"));
        queue.active_at = SystemTime::now();
    }
    arn
}

/// Write one record to `stream_arn` under `partition_key`.
async fn put(emulator: &Emulator, case: &str, stream_arn: &str, partition_key: &str) {
    emulator
        .ok(
            case,
            "PutRecord",
            &json!({
                "StreamARN": stream_arn,
                "PartitionKey": partition_key,
                "Data": aws_smithy_types::base64::encode(partition_key),
            }),
        )
        .await;
}

/// Receive from `queue_arn` until it has served a record, answering the handle that delivery was
/// issued under.
///
/// A receive "returns the records that are visible at the moment it is served", so the case looks
/// AGAIN until a record is in hand rather than waiting a span out.
async fn one_live_handle(emulator: &Emulator, case: &str, queue_arn: &str) -> String {
    let held: RefCell<Option<String>> = RefCell::new(None);
    poll_until(case, "a record delivered out of the queue", || async {
        let served = emulator
            .ok(
                case,
                "ReceiveQueueRecords",
                &json!({
                    "QueueARN": queue_arn,
                    "Limit": 1,
                    "WaitTimeSeconds": WAIT_FOR_RECORDS,
                    "VisibilityTimeoutSeconds": IN_FLIGHT_FOR,
                }),
            )
            .await;
        if let Some(handle) = served["QueueRecords"][0]["ReceiptHandle"].as_str() {
            *held.borrow_mut() = Some(handle.to_string());
        }
        held.borrow().is_some()
    })
    .await;
    held.into_inner()
        .unwrap_or_else(|| panic!("case {case}: expected one delivered record's handle"))
}

/// The receipt handles a reported `Successful` list carries, in the order it reports them.
fn successful_handles(case: &str, response: &Value) -> Vec<String> {
    response["Successful"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: a batch answers a Successful list, got {response}"))
        .iter()
        .map(|entry| {
            entry["ReceiptHandle"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The reported `Failed` list, each entry as the three facts it reports: the handle it echoes, the
/// code it carries and the sentence beside it.
fn failed_entries(case: &str, response: &Value) -> Vec<(String, String, String)> {
    response["Failed"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: a batch answers a Failed list, got {response}"))
        .iter()
        .map(|entry| {
            (
                entry["ReceiptHandle"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                entry["ErrorCode"].as_str().unwrap_or_default().to_string(),
                entry["ErrorMessage"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// RULE: both acknowledgement batches report EVERY receipt handle the addressed queue holds no
/// record under in the sentence the record surface words that fault with — the value quoted back
/// where it is written as one of the tokens a receive hands a handle out as, and otherwise the fixed
/// sentence the addressed record path states — with the handle echoed in the entry's own member.
#[tokio::test]
async fn an_acknowledgement_words_an_unresolvable_handle_as_the_record_surface_does() {
    let emulator = Emulator::new();
    let case = "an unresolvable handle";
    let stream_arn = on_demand_stream(&emulator, case, "acknowledgement-wording").await;
    // Two queues on ONE stream: a handle is issued per delivery out of the queue that delivered, so
    // a handle the issuer genuinely minted names no record of its sibling.
    let issuer = active_queue(&emulator, case, "ack-issuer", &stream_arn).await;
    let sibling = active_queue(&emulator, case, "ack-sibling", &stream_arn).await;
    put(&emulator, case, &stream_arn, "delivered").await;
    let issued = one_live_handle(&emulator, case, &issuer).await;

    // (the row, the value the entry carries). The rows span how a value can be written and where it
    // came from: a handle another queue of the same stream really issued, a complete encoded token
    // the service never minted, an unterminated group of the same alphabet, a word carrying
    // characters no encoded token does, a token of the very form a receive mints, one character,
    // and a value at the longest the member admits.
    let rows: Vec<(&str, String)> = vec![
        ("a handle the sibling queue issued", issued.clone()),
        (
            "an encoded token no receive handed out",
            "Zm9yZ2VkLWJ5LXRoZS1jYWxsZXI=".to_string(),
        ),
        (
            "an unterminated group of the same alphabet",
            "Zm9yZ2VkLW9uZQ".to_string(),
        ),
        (
            "a word no receive ever handed out",
            "handle-this-queue-never-issued".to_string(),
        ),
        (
            "a token of the form a receive hands out",
            aws_smithy_types::base64::encode("f".repeat(64)),
        ),
        // A value at the member's minimum length, written with a character the sentence itself does
        // not carry — so the echo check below still says something.
        ("one character", "~".to_string()),
        (
            "a value at the longest the member admits",
            "A".repeat(MAX_RECEIPT_HANDLE_LENGTH),
        ),
    ];
    for (row, handle) in rows {
        for operation in ACKNOWLEDGEMENTS {
            let case = format!("{case} / {row} / {operation}");
            let expected = unresolvable_handle_message(operation, &handle);
            let answered = emulator
                .ok(
                    &case,
                    operation,
                    &json!({
                        "QueueARN": &sibling,
                        "Entries": [{ "ReceiptHandle": &handle }],
                    }),
                )
                .await;
            assert_eq!(
                successful_handles(&case, &answered),
                Vec::<String>::new(),
                "case {case:?}: expected nothing acknowledged, got {answered}"
            );
            assert_eq!(
                failed_entries(&case, &answered),
                vec![(
                    handle.clone(),
                    ENTRY_INVALID_ARGUMENT.to_string(),
                    expected.clone(),
                )],
                "case {case:?}: expected the entry reported as {expected:?}, got {answered}"
            );
            // The same requirement read the other way: the value the caller sent is in the message
            // exactly where the rule quotes it, and withheld everywhere else.
            let message = answered["Failed"][0]["ErrorMessage"]
                .as_str()
                .unwrap_or_default();
            assert_eq!(
                message.contains(handle.as_str()),
                written_as_a_token(&handle),
                "case {case:?}: expected the submitted value quoted only where it is written as \
                 a token, got {message:?}"
            );
        }
    }
}

/// RULE, the same one read over a MIXED batch: an entry the queue can act on is still served while
/// the unresolvable ones beside it are each reported in the sentence their own value earns, so the
/// sentence belongs to the entry and not to the batch it travelled in.
#[tokio::test]
async fn an_unresolvable_entry_is_reported_beside_the_live_entries_a_batch_serves() {
    let emulator = Emulator::new();
    let case = "a mixed acknowledgement batch";
    let stream_arn = on_demand_stream(&emulator, case, "acknowledgement-mixed").await;
    let queue_arn = active_queue(&emulator, case, "ack-mixed", &stream_arn).await;
    put(&emulator, case, &stream_arn, "acknowledged").await;
    let live = one_live_handle(&emulator, case, &queue_arn).await;

    // One forged value of each FORM the rule selects between: a token of the alphabet a handle is
    // handed out in, which is quoted back, and a value that is no such token, which earns the fixed
    // sentence this operation's record path states.
    let forged = [
        "Zm9yZ2VkLXR3bw==".to_string(),
        "forged-by-the-caller".to_string(),
    ];
    let answered = emulator
        .ok(
            case,
            "AcknowledgeQueueRecords",
            &json!({
                "QueueARN": &queue_arn,
                "Entries": [
                    { "ReceiptHandle": &forged[0] },
                    { "ReceiptHandle": &live },
                    { "ReceiptHandle": &forged[1] },
                ],
            }),
        )
        .await;
    assert_eq!(
        successful_handles(case, &answered),
        vec![live.clone()],
        "case {case:?}: expected the live handle acknowledged, got {answered}"
    );
    assert_eq!(
        failed_entries(case, &answered),
        forged
            .iter()
            .map(|handle| (
                handle.clone(),
                ENTRY_INVALID_ARGUMENT.to_string(),
                unresolvable_handle_message("AcknowledgeQueueRecords", handle),
            ))
            .collect::<Vec<_>>(),
        "case {case:?}: expected each forged entry in the sentence its own value earns, got \
         {answered}"
    );
}
