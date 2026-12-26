// SPDX-License-Identifier: CC0-1.0

//! The QUEUE RECORD operations' own parameter bounds, end to end over the wire: how a request
//! outside one of them is refused.
//!
//! RULE: the operations that act on a queue's records — the five that carry a batch of `Entries`
//! and the two receives — declare no `ValidationException` in their own model
//! (`smithy_query(query="operation",operation="AcknowledgeQueueRecords,…")`: each lists
//! `AccessDeniedException`, `InternalFailureException`, `InvalidArgumentException`,
//! `ResourceNotFoundException` and `ThrottlingException`, the receives adding the KMS family), so
//! a request breaking one of their parameter bounds is refused HTTP 400 with the parameter error
//! they do declare, `InvalidArgumentException`, in AWS's sentence for that class of parameter:
//!
//! * a batch past the `Entries` member's `@length` maximum names the maximum and the number of
//!   entries the request sent, and a batch naming none says what it should have carried at least
//!   one of — never a clause quoting the entries;
//! * a batch entry's `ReceiptHandle` names the member as the API reaches it through the batch
//!   (`Entries.ReceiptHandle`): the parameter the request has to carry where the entry supplies no
//!   value for it, and the length requirement, with the value withheld, where it carries one
//!   outside the member's own `@length`;
//! * a receive parameter outside its `@range` names the value as submitted, the member as the API
//!   spells it and the interval the member admits;
//! * a `QueueARN` outside the member's own `@length` names the parameter and that length, and one
//!   the member's own `@pattern` excludes names the part of the queue ARN GRAMMAR the value breaks —
//!   the same sentence the handler behind this layer states for an identifier that expression admits
//!   and no queue can be resolved by, so one defect reads alike whichever layer sees it.
//!
//! The operations of the queue CONTROL plane (`CreateQueue`, `DeleteQueue`, `DescribeQueue`,
//! `UpdateQueue`, `ListQueues`) declare `ValidationException` themselves and keep the shared
//! constraint envelope: they are the contrast rows below.
//!
//! The rows differ along what the rule generalises over: which operation carries the parameter,
//! how far past the bound the request is (one, two and many entries past the maximum), which
//! ranged member is outside its range, which end of the range it fell outside, and which part of
//! the ARN grammar a malformed identifier breaks.
//!
//! Every case drives the real awsJson1_1 request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the statuses, codes
//! and messages asserted here are the ones a client sees. None of them needs a queue to exist:
//! every one is refused on the request itself, before any queue is resolved.

use serde_json::{json, Value};

use crate::stream_tags::{error_code, error_message, Emulator, REGION};

/// The parameter error every operation of this surface declares, and the one this surface answers
/// a broken parameter bound with.
const INVALID_ARGUMENT_EXCEPTION: &str = "InvalidArgumentException";

/// The error code the queue CONTROL plane answers a broken constraint with, which its own model
/// declares and this surface's does not.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `@length` maximum every batch member of this surface declares
/// (`smithy_query(query="operation",operation="AcknowledgeQueueRecords,AcknowledgeDeadLetterQueueRecords,UpdateQueueRecordsVisibility,UpdateDeadLetterQueueRecordsVisibility,RestoreDeadLetterQueueRecords")`
/// -> `Entries` len 1..10).
const MAX_ENTRIES: usize = 10;

/// The `@length` maximum every request entry's `ReceiptHandle` declares
/// (`smithy_query(query="shape",shape="AcknowledgeQueueRecordsRequestEntry")` -> `ReceiptHandle`
/// required, len 1..1024).
const MAX_RECEIPT_HANDLE_LENGTH: usize = 1024;

/// AWS's sentence for a batch entry supplying no value for the handle it has to carry.
const ABSENT_HANDLE_MESSAGE: &str = "The request must contain the parameter Entries.ReceiptHandle.";

/// AWS's sentence for a handle outside the member's own `@length`: the parameter as the API reaches
/// it through the batch, and the requirement, with no value.
fn handle_length_message(requirement: &str) -> String {
    format!("Value for parameter Entries.ReceiptHandle is invalid. Reason: {requirement}")
}

/// AWS's sentence for a batch naming no entry at all, which the whole surface shares.
pub(crate) const EMPTY_BATCH_MESSAGE: &str = "There should be at least one entry in the request.";

/// AWS's sentence for a batch naming more entries than one request may: the maximum, and how many
/// the request named.
fn entry_count_message(sent: usize) -> String {
    format!("Maximum number of entries per request are {MAX_ENTRIES}. You have sent {sent}.")
}

/// AWS's sentence for a parameter whose value its `@range` does not admit: the value as
/// submitted, the member as the API spells it, and the interval it admits.
fn range_message(parameter: &str, value: i64, min: i64, max: i64) -> String {
    format!(
        "Value {value} for parameter {parameter} is invalid. Reason: Must be between {min} and \
         {max}, if provided."
    )
}

/// AWS's sentence for a `QueueARN` refused on its form, in the form a clause faulting a segment of
/// the ARN's STRUCTURE takes: the parameter and the reason, with no value.
fn arn_form_message(reason: &str) -> String {
    format!("Value for parameter QueueARN is invalid. Reason: {reason}")
}

/// The clause of the queue ARN grammar whose sentence reproduces the submitted value: the one that
/// faults the queue NAME the ARN carries, the part of the value the caller supplied as a name.
const QUEUE_NAME_CLAUSE: &str = "queue name contains invalid characters.";

/// AWS's sentence for a `QueueARN` refused on the queue NAME it carries: the submitted ARN between
/// "Value" and "for parameter", reproduced as the request carried it.
fn arn_value_message(arn: &str, reason: &str) -> String {
    format!("Value {arn} for parameter QueueARN is invalid. Reason: {reason}")
}

/// A queue ARN in the form the model's own expression admits
/// (`smithy_query(query="shape",shape="com.amazonaws.kinesis#QueueARN")`), so a request carrying
/// it breaks nothing but the bound its case is about.
fn queue_arn(name: &str) -> String {
    format!(
        "arn:aws:kinesis:{REGION}:{}:queue/{name}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// Every batch operation of the surface, with one entry of the shape its own entry list declares.
fn batch_operations() -> Vec<(&'static str, Value)> {
    vec![
        (
            "AcknowledgeQueueRecords",
            json!({ "ReceiptHandle": "receipt-handle-1" }),
        ),
        (
            "AcknowledgeDeadLetterQueueRecords",
            json!({ "ReceiptHandle": "receipt-handle-1" }),
        ),
        (
            "UpdateQueueRecordsVisibility",
            json!({ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 30 }),
        ),
        (
            "UpdateDeadLetterQueueRecordsVisibility",
            json!({ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 30 }),
        ),
        (
            "RestoreDeadLetterQueueRecords",
            json!({ "ReceiptHandle": "receipt-handle-1" }),
        ),
    ]
}

/// Both receive operations of the surface.
const RECEIVE_OPERATIONS: &[&str] = &["ReceiveQueueRecords", "ReceiveDeadLetterQueueRecords"];

/// A batch past the entry-count maximum is refused with the count sentence, over every batch
/// operation of the surface and every size past the bound.
#[tokio::test]
async fn a_batch_past_the_entry_count_is_refused_with_the_count_it_sent() {
    let emulator = Emulator::new();

    for (operation, entry) in batch_operations() {
        for sent in [MAX_ENTRIES + 1, MAX_ENTRIES + 2, 25] {
            let case = format!("{operation}/{sent}");
            let entries: Vec<Value> = (0..sent).map(|_| entry.clone()).collect();
            let (status, response) = emulator
                .call(
                    operation,
                    &json!({ "QueueARN": queue_arn("batch-bounds"), "Entries": entries }),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case}: expected the parameter refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, INVALID_ARGUMENT_EXCEPTION,
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
            );
            let expected = entry_count_message(sent);
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// A batch naming NO entry is refused with what it should have carried at least one of, over
/// every batch operation of the surface — the other end of the same bound.
#[tokio::test]
async fn an_empty_batch_is_refused_with_the_empty_batch_sentence() {
    let emulator = Emulator::new();

    for (operation, _) in batch_operations() {
        let (status, response) = emulator
            .call(
                operation,
                &json!({ "QueueARN": queue_arn("batch-bounds"), "Entries": [] }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {operation}: expected the parameter refusal, got {status} with body {response}"
        );
        let code = error_code(&response);
        assert_eq!(
            code, INVALID_ARGUMENT_EXCEPTION,
            "case {operation}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
        );
        let message = error_message(&response);
        assert_eq!(
            message, EMPTY_BATCH_MESSAGE,
            "case {operation}: expected {EMPTY_BATCH_MESSAGE:?}, got {message:?}"
        );
    }
}

/// A batch AT the maximum breaks no bound of the surface, so no parameter refusal reaches the
/// caller whatever the operation then answers about the queue itself: the contrast with the row
/// above, on the same requests.
#[tokio::test]
async fn a_batch_at_the_entry_count_maximum_earns_no_parameter_refusal() {
    let emulator = Emulator::new();

    for (operation, entry) in batch_operations() {
        let entries: Vec<Value> = (0..MAX_ENTRIES).map(|_| entry.clone()).collect();
        let (_, response) = emulator
            .call(
                operation,
                &json!({ "QueueARN": queue_arn("batch-at-maximum"), "Entries": entries }),
            )
            .await;
        let message = error_message(&response);
        assert!(
            !message.contains("Maximum number of entries per request"),
            "case {operation}: expected no entry-count refusal at the maximum, got {message:?}"
        );
    }
}

/// A receive parameter outside its `@range` is refused with the value, the member as the API
/// spells it and the interval the member admits — over both receives, every ranged member, and
/// each end of every range.
///
/// The bounds are the model's (`smithy_query(query="operation",operation="ReceiveQueueRecords")`:
/// `Limit` range 1..10, `WaitTimeSeconds` range 1..20, `VisibilityTimeoutSeconds` range
/// 0..43200), and each published bound is served while the value one step outside it is refused.
#[tokio::test]
async fn a_receive_parameter_outside_its_range_is_refused_with_the_interval() {
    let emulator = Emulator::new();

    // Each row: the member as the API spells it, and the bounds its own `@range` declares.
    let members: &[(&str, i64, i64)] = &[
        ("Limit", 1, 10),
        ("WaitTimeSeconds", 1, 20),
        ("VisibilityTimeoutSeconds", 0, 43_200),
    ];
    for operation in RECEIVE_OPERATIONS {
        for (parameter, min, max) in members {
            for value in [min - 1, max + 1] {
                let case = format!("{operation}/{parameter}={value}");
                let mut body = json!({ "QueueARN": queue_arn("receive-bounds") });
                body[*parameter] = json!(value);
                let (status, response) = emulator.call(operation, &body).await;
                assert_eq!(
                    status, 400,
                    "case {case}: expected the parameter refusal, got {status} with body \
                     {response}"
                );
                let code = error_code(&response);
                assert_eq!(
                    code, INVALID_ARGUMENT_EXCEPTION,
                    "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in \
                     {response}"
                );
                let expected = range_message(parameter, value, *min, *max);
                let message = error_message(&response);
                assert_eq!(
                    message, expected,
                    "case {case}: expected {expected:?}, got {message:?}"
                );
            }
        }
    }
}

/// A `QueueARN` outside the member's own `@length` is refused with that LENGTH requirement, over
/// both receives and every batch operation — the member's length is its own bound, so the surface
/// states it as the parameter error it declares whatever else the value is.
#[tokio::test]
async fn a_queue_arn_outside_the_members_own_length_is_refused_for_that_bound() {
    let emulator = Emulator::new();

    // The member's own `@length` of 1..2048, past its maximum: an ARN padded out with a queue
    // name, which is otherwise in the form the expression admits.
    let arn = queue_arn(&"q".repeat(2048));
    let expected = arn_form_message("must have length less than or equal to 2048.");
    for operation in RECEIVE_OPERATIONS {
        let (status, response) = emulator.call(operation, &json!({ "QueueARN": arn })).await;
        assert_eq!(
            status, 400,
            "case {operation}: expected the parameter refusal, got {status} with body {response}"
        );
        let code = error_code(&response);
        assert_eq!(
            code, INVALID_ARGUMENT_EXCEPTION,
            "case {operation}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
        );
        let message = error_message(&response);
        assert_eq!(
            message, expected,
            "case {operation}: expected {expected:?}, got {message:?}"
        );
    }
    for (operation, entry) in batch_operations() {
        let (status, response) = emulator
            .call(
                operation,
                &json!({ "QueueARN": arn, "Entries": [entry.clone()] }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {operation}: expected the parameter refusal, got {status} with body {response}"
        );
        let code = error_code(&response);
        assert_eq!(
            code, INVALID_ARGUMENT_EXCEPTION,
            "case {operation}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
        );
        let message = error_message(&response);
        assert_eq!(
            message, expected,
            "case {operation}: expected {expected:?}, got {message:?}"
        );
    }
}

/// A `QueueARN` the member's own `@pattern` excludes is refused with the part of the queue ARN
/// GRAMMAR the value breaks, as the modelled parameter error naming it — over every operation of the
/// surface alike, since all of them read that grammar and none of them declares the validation error
/// the shared constraint envelope names.
///
/// The rows differ along which part of the ARN the value breaks — too few components to read as an
/// ARN at all, another service, a resource segment naming no resource, an account segment that is
/// not 12 digits, a resource of another kind of this service, a resource type that merely begins
/// like a queue's, a resource naming no queue, and a name carrying a separator — and every row is
/// driven against every operation of the surface.
#[tokio::test]
async fn a_queue_arn_outside_its_expression_is_refused_with_the_part_of_the_grammar_it_breaks() {
    let emulator = Emulator::new();

    // Each row: the case, the ARN, and the part of the grammar the sentence names for it.
    let cases: Vec<(&str, String, &str)> = vec![
        (
            "a value carrying too few components to read as an ARN",
            "not-an-arn".to_string(),
            "expected at least 6 colon-separated components.",
        ),
        (
            // The service is READ rather than judged, so an ARN of another service is still an ARN
            // whose service segment the sentence can name.
            "another service's ARN",
            format!(
                "arn:aws:firehose:{REGION}:{}:queue/q",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "service must be 'kinesis'.",
        ),
        (
            "a resource segment naming no resource",
            format!(
                "arn:aws:kinesis:{REGION}:{}:a-queue",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "resource must start with 'queue/'.",
        ),
        (
            "an account id of thirteen digits",
            format!("arn:aws:kinesis:{REGION}:0000000000000:queue/q"),
            "account ID must be 12 digits.",
        ),
        (
            "an account id of five digits",
            format!("arn:aws:kinesis:{REGION}:12345:queue/q"),
            "account ID must be 12 digits.",
        ),
        (
            "a resource that is not a queue",
            format!(
                "arn:aws:kinesis:{REGION}:{}:stream/s",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "resource must start with 'queue/'.",
        ),
        (
            "a resource of another kind this service holds",
            format!(
                "arn:aws:kinesis:{REGION}:{}:channel/c",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "resource must start with 'queue/'.",
        ),
        (
            // The resource TYPE is read as the whole segment it is, so one that merely begins like
            // a queue's addresses no queue either.
            "a resource type that begins like a queue's",
            format!(
                "arn:aws:kinesis:{REGION}:{}:queues/q",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "resource must start with 'queue/'.",
        ),
        (
            "a resource naming no queue",
            format!(
                "arn:aws:kinesis:{REGION}:{}:queue/",
                engine::EMULATOR_ACCOUNT_ID
            ),
            "missing queue name.",
        ),
        (
            "a queue name carrying a separator",
            format!(
                "arn:aws:kinesis:{REGION}:{}:queue/a queue",
                engine::EMULATOR_ACCOUNT_ID
            ),
            QUEUE_NAME_CLAUSE,
        ),
    ];
    for (case, arn, part) in cases {
        for operation in RECEIVE_OPERATIONS {
            let case = format!("{operation}/{case}");
            let (status, response) = emulator.call(operation, &json!({ "QueueARN": arn })).await;
            assert_refused_with_the_grammar(&case, status, &response, part, &arn);
        }
        for (operation, entry) in batch_operations() {
            let case = format!("{operation}/{case}");
            let (status, response) = emulator
                .call(
                    operation,
                    &json!({ "QueueARN": arn, "Entries": [entry.clone()] }),
                )
                .await;
            assert_refused_with_the_grammar(&case, status, &response, part, &arn);
        }
    }
}

/// That one refusal, asserted as this surface words it: the modelled parameter error, the part of
/// the grammar the value broke, and the submitted identifier reproduced for the clause that faults
/// the queue NAME and withheld for every clause that faults the ARN's structure.
fn assert_refused_with_the_grammar(
    case: &str,
    status: u16,
    response: &Value,
    part: &str,
    arn: &str,
) {
    let quotes_value = part == QUEUE_NAME_CLAUSE;
    let expected = if quotes_value {
        arn_value_message(arn, part)
    } else {
        arn_form_message(part)
    };
    assert_eq!(
        status, 400,
        "case {case}: expected the refusal, got {status} with body {response}"
    );
    let code = error_code(response);
    assert_eq!(
        code, INVALID_ARGUMENT_EXCEPTION,
        "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
    );
    let message = error_message(response);
    assert_eq!(
        message, expected,
        "case {case}: expected {expected:?}, got {message:?}"
    );
    assert_eq!(
        message.contains(arn),
        quotes_value,
        "case {case}: expected the submitted value {}, got {message:?}",
        if quotes_value { "reproduced" } else { "withheld" }
    );
}

/// A batch entry's `ReceiptHandle` the request supplies no usable value for is refused with the
/// sentence that names it: the LENGTH requirement for a value past the member's own `@length`, with
/// nothing of the value echoed, and the parameter the request has to carry for an entry that
/// supplies no value at all — over every batch operation of the surface and whichever position in
/// the batch the entry sits at.
///
/// The bound is the model's
/// (`smithy_query(query="shape",shape="AcknowledgeQueueRecordsRequestEntry")` -> `ReceiptHandle`
/// required, len 1..1024): the published maximum is served while the value one character past it is
/// refused.
#[tokio::test]
async fn an_entry_receipt_handle_outside_its_length_is_refused_with_that_length() {
    let emulator = Emulator::new();

    // Each row: the case, the handle the entry carried — `None` for an entry carrying the member at
    // all — the position it sits at in the batch, and the sentence the refusal states.
    let cases: Vec<(&str, Option<String>, usize, String)> = vec![
        (
            "one character past the maximum",
            Some("r".repeat(MAX_RECEIPT_HANDLE_LENGTH + 1)),
            0,
            handle_length_message("must have length less than or equal to 1024."),
        ),
        (
            "far past the maximum, in a later entry",
            Some("r".repeat(MAX_RECEIPT_HANDLE_LENGTH * 2)),
            4,
            handle_length_message("must have length less than or equal to 1024."),
        ),
        (
            "the empty handle, which supplies no value at all",
            Some(String::new()),
            0,
            ABSENT_HANDLE_MESSAGE.to_string(),
        ),
        (
            "no handle member at all, which supplies none either",
            None,
            0,
            ABSENT_HANDLE_MESSAGE.to_string(),
        ),
    ];
    for (operation, entry) in batch_operations() {
        for (case, handle, position, expected) in &cases {
            let case = format!("{operation}/{case}");
            let mut entries: Vec<Value> = (0..=*position).map(|_| entry.clone()).collect();
            match handle {
                Some(handle) => entries[*position]["ReceiptHandle"] = json!(handle),
                None => {
                    entries[*position]
                        .as_object_mut()
                        .expect("an entry is a structure")
                        .remove("ReceiptHandle");
                }
            }
            let (status, response) = emulator
                .call(
                    operation,
                    &json!({ "QueueARN": queue_arn("handle-bounds"), "Entries": entries }),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case}: expected the parameter refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, INVALID_ARGUMENT_EXCEPTION,
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
            );
            let message = error_message(&response);
            assert_eq!(
                message, *expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
            assert!(
                handle.as_deref().is_none_or(|handle| handle.is_empty()
                    || !message.contains(handle)),
                "case {case}: expected the refused value to be withheld, got {message:?}"
            );
        }
    }
}

/// A handle AT the member's published maximum breaks no bound, so no parameter refusal reaches the
/// caller: the contrast with the row above, on the same requests.
#[tokio::test]
async fn an_entry_receipt_handle_at_the_maximum_earns_no_parameter_refusal() {
    let emulator = Emulator::new();

    for (operation, entry) in batch_operations() {
        let mut entries = vec![entry];
        entries[0]["ReceiptHandle"] = json!("r".repeat(MAX_RECEIPT_HANDLE_LENGTH));
        let (_, response) = emulator
            .call(
                operation,
                &json!({ "QueueARN": queue_arn("handle-at-maximum"), "Entries": entries }),
            )
            .await;
        let message = error_message(&response);
        assert!(
            !message.contains("Entries.ReceiptHandle"),
            "case {operation}: expected no handle-length refusal at the maximum, got {message:?}"
        );
    }
}

/// RULE, a request breaking two bounds of this surface's own PARAMETER layer at once: every one of
/// them — the queue ARN grammar, a receive's `@range`, a batch entry's `ReceiptHandle` `@length` —
/// is answered as the modelled parameter error naming the parameter as the API spells it, and no
/// refusal of it echoes a value the request carried.
///
/// Which of the layer's sentences such a request earns follows the order the walk reports the
/// violations in, which is the order the input shape declares its members: `QueueARN` ahead of the
/// batch and the ranged parameters, so a request whose ARN is outside the member's own expression is
/// answered for the part of the ARN grammar it broke, and the first bound this layer owns decides
/// for every request whose ARN that expression admits.
///
/// The rows differ along how many of the layer's bounds the request breaks (one, and one of each at
/// once), which bound is broken (a ranged receive parameter, an entry's handle), and which operation
/// of the surface carries it.
#[tokio::test]
async fn the_parameter_layer_answers_a_request_that_also_breaks_a_modelled_constraint() {
    let emulator = Emulator::new();

    // A `QueueARN` the member's own `@pattern` excludes — a resource of another kind — so every
    // request below carries a defect of the constraint pass beside the bound its case is about.
    let off_pattern = format!(
        "arn:aws:kinesis:{REGION}:{}:stream/s",
        engine::EMULATOR_ACCOUNT_ID
    );
    // One character past the entry handle's own `@length`, which is a bound of the parameter layer.
    let over_long = "r".repeat(MAX_RECEIPT_HANDLE_LENGTH + 1);
    // The sentence the ARN's own defect earns from the layer that reads the queue ARN grammar, which
    // is the other parameter sentence a request breaking one of each may be answered with.
    let arn_grammar = arn_form_message("resource must start with 'queue/'.");
    // A queue ARN the member's own expression admits, so a row carrying it breaks the bound its case
    // is about and nothing else.
    let well_formed = queue_arn("two-stages");

    for (operation, entry) in batch_operations() {
        // Each row: the case, the ARN the request carried, whether that ARN is outside the member's
        // own expression, and the sentence the bound this row breaks earns from the layer.
        let rows: Vec<(&str, &str, bool, String)> = vec![
            (
                "an entry handle past its length, with a queue ARN the model admits",
                &well_formed,
                false,
                handle_length_message("must have length less than or equal to 1024."),
            ),
            (
                "an entry handle past its length and a queue ARN outside its expression",
                &off_pattern,
                true,
                handle_length_message("must have length less than or equal to 1024."),
            ),
        ];
        for (case, arn, off_pattern_arn, layer_sentence) in rows {
            let case = format!("{operation}/{case}");
            let mut entries = vec![entry.clone()];
            entries[0]["ReceiptHandle"] = json!(over_long);
            let (status, response) = emulator
                .call(operation, &json!({ "QueueARN": arn, "Entries": entries }))
                .await;
            let expected = expected_sentence(off_pattern_arn, &layer_sentence, &arn_grammar);
            assert_parameter_layer_answered(&case, status, &response, &expected, &over_long, arn);
        }
    }

    for operation in RECEIVE_OPERATIONS {
        // The bound of the parameter layer a receive carries is its ranged parameter: `Limit`'s own
        // `@range` of 1..10 (`smithy_query(query="operation",operation="ReceiveQueueRecords")`).
        let range = range_message("Limit", 0, 1, 10);
        let rows: Vec<(&str, &str, bool, String)> = vec![
            (
                "a limit under its range, with a queue ARN the model admits",
                &well_formed,
                false,
                range.clone(),
            ),
            (
                "a limit under its range and a queue ARN outside its expression",
                &off_pattern,
                true,
                range.clone(),
            ),
        ];
        for (case, arn, off_pattern_arn, layer_sentence) in rows {
            let case = format!("{operation}/{case}");
            let (status, response) = emulator
                .call(operation, &json!({ "QueueARN": arn, "Limit": 0 }))
                .await;
            let expected = expected_sentence(off_pattern_arn, &layer_sentence, &arn_grammar);
            assert_parameter_layer_answered(&case, status, &response, &expected, &over_long, arn);
        }
    }
}

/// The ONE sentence the rule above admits: the ARN's own sentence where the request also carried an
/// ARN whose resource segment addresses no queue, a part of the grammar every operation of the
/// surface owns and whose `QueueARN` violation the walk reports ahead of the bound the row breaks —
/// and the sentence of that bound everywhere else.
fn expected_sentence(off_pattern_arn: bool, layer_sentence: &str, arn_grammar: &str) -> String {
    if off_pattern_arn {
        arn_grammar.to_string()
    } else {
        layer_sentence.to_string()
    }
}

/// That one refusal, asserted as the rule above states it: the modelled parameter error, the sentence
/// the parameter layer states for the bound the request broke, and nothing of either value the
/// request carried.
fn assert_parameter_layer_answered(
    case: &str,
    status: u16,
    response: &Value,
    expected: &str,
    handle: &str,
    arn: &str,
) {
    assert_eq!(
        status, 400,
        "case {case}: expected the parameter refusal, got {status} with body {response}"
    );
    let code = error_code(response);
    assert_eq!(
        code, INVALID_ARGUMENT_EXCEPTION,
        "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
    );
    let message = error_message(response);
    assert_eq!(
        message, expected,
        "case {case}: expected {expected:?}, got {message:?}"
    );
    assert!(
        !message.contains(handle) && !message.contains(arn),
        "case {case}: expected the submitted values to be withheld, got {message:?}"
    );
}

/// The contrast: the queue CONTROL plane declares `ValidationException` itself, so a broken
/// constraint there keeps the shared constraint envelope rather than this surface's parameter
/// error — the rule follows the operation's own model, not the word "queue".
#[tokio::test]
async fn the_queue_control_plane_keeps_the_constraint_envelope() {
    let emulator = Emulator::new();

    // Each row: the case, the operation, and a request breaking one of its own constraints —
    // `ListQueues`'s `MaxResults` (`@range 1..10000`) and `DescribeQueue`'s `QueueARN`.
    let cases: &[(&str, &str, Value)] = &[
        (
            "a page size past its range",
            "ListQueues",
            json!({ "MaxResults": 10_001 }),
        ),
        (
            "a queue ARN outside its expression",
            "DescribeQueue",
            json!({ "QueueARN": "not-an-arn" }),
        ),
    ];
    for (case, operation, body) in cases {
        let (status, response) = emulator.call(operation, body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected the constraint refusal, got {status} with body {response}"
        );
        let code = error_code(&response);
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {case}: expected {VALIDATION_EXCEPTION}, got {code:?} in {response}"
        );
    }
}
