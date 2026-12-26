// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH REFUSAL A REQUEST CARRYING MORE THAN ONE FAULT DRAWS, and for
//! the `Reason:` clause a value outside a published value set carries, driven over the wire
//! (`POST /` with `X-Amz-Target: AmazonSQS.<OperationName>`) through the shared harness in
//! [`super::support`].
//!
//! Three rules are under test:
//!
//! 1. **An attribute value outside the value SET its own documentation publishes is refused
//!    `InvalidAttributeValue` at HTTP 400 with the sentence naming the attribute AND the clause
//!    stating that the value is not a supported one; a value that broke a different rule of the
//!    same attribute class — a number outside a published range, text of the wrong form —
//!    carries the sentence alone.** The clause is the only thing that tells those classes apart
//!    on the wire, since all of them share the code, the status and the leading sentence.
//! 2. **A WRITE to a queue that already exists, carrying several faulty attributes, is refused
//!    for the one the REQUEST WROTE FIRST** — whatever class each fault is and whichever
//!    attribute it names — because such a call judges the entries it is about to store one
//!    after another in the order they arrived. Two classes stand outside that sequence: a value
//!    the attribute's published form does not admit at all is answered ahead of every entry, and
//!    the one change no queue admits (the queue-type designator on a queue that carries it)
//!    after all of them.
//! 3. **A CREATE carrying several faulty attributes is refused for the SAME one whichever order
//!    it wrote them in**: it judges the attribute SET it is about to build the queue from, so
//!    the refusal follows the class of the fault — a value the published form does not admit,
//!    then text no value of that attribute could be read from, then a name the call does not
//!    have, then a value that was read and fell outside a published bound — and, within one
//!    class, the attribute the `Attributes` documentation lists first.
//!
//! The tables span what each rule generalises over rather than one example: every attribute
//! that publishes a value set and several values outside each, every value-fault class beside
//! them, each published bound of a range and one past it, both calls that take an attribute
//! map, several unknown names against several refused values, and every pair submitted in BOTH
//! key orders.
//!
//! The queue a request ADDRESSES is resolved before any of this ([`super::zz_probe_tmp`]).
//!
//! A request's `Attributes` map is a SEQUENCE of entries on this endpoint's wire — a JSON
//! object's members — so the rows that drive rules 2 and 3 post the body as raw bytes, with the
//! entries written in exactly the order each row states.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    all_attributes, call, create, create_ok, emulator, error_code, fifo_attributes, message_of,
    post_bytes,
};

/// The refusal classes these rows assert.
const INVALID_ATTRIBUTE_VALUE: &str = "InvalidAttributeValue";
const INVALID_ATTRIBUTE_NAME: &str = "InvalidAttributeName";

/// The sentence a refused attribute VALUE carries, and the clause a value outside a published
/// value set adds to it — written out here rather than imported, so a drifting constant in the
/// service cannot make a row pass.
fn refused_value(attribute: &str) -> String {
    format!("Invalid value for the parameter {attribute}.")
}

fn refused_unsupported_value(attribute: &str) -> String {
    format!("{} Reason: not a supported value.", refused_value(attribute))
}

/// Every attribute whose own documentation publishes the values it takes, with values outside
/// that set and values inside it.
///
/// Source: `smithy_query(query="doc", shape="com.amazonaws.sqs#CreateQueueRequest",
/// member="Attributes",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`
/// — "Valid values are messageGroup and queue" (`DeduplicationScope`) and "Valid values are
/// perQueue and perMessageGroupId" (`FifoThroughputLimit`). Spelled out here rather than
/// imported, so an attribute the service forgot cannot make a row pass.
const PUBLISHED_VALUE_SETS: &[(&str, &[&str], &[&str])] = &[
    (
        "DeduplicationScope",
        &["messageGroup", "queue"],
        &["messagegroup", "MESSAGEGROUP", "perQueue", "none", " queue"],
    ),
    (
        "FifoThroughputLimit",
        &["perQueue", "perMessageGroupId"],
        &["perqueue", "PERQUEUE", "messageGroup", "perMessage", "1"],
    ),
];

/// Attribute values that break a DIFFERENT rule of their own attribute: a number outside the
/// range the attribute publishes — on each published bound and one past it — and text no number
/// or document can be read in.
///
/// Source: the same `Attributes` documentation — "An integer from 60 (1 minute) to 1,209,600
/// (14 days)" (`MessageRetentionPeriod`), "An integer from 0 to 43,200 (12 hours)"
/// (`VisibilityTimeout`), "An integer from 0 to 900 seconds" (`DelaySeconds`).
const OTHER_VALUE_FAULTS: &[(&str, &str, bool)] = &[
    // (attribute, value, whether the attribute takes it)
    ("MessageRetentionPeriod", "60", true),
    ("MessageRetentionPeriod", "1209600", true),
    ("MessageRetentionPeriod", "59", false),
    ("MessageRetentionPeriod", "1209601", false),
    ("MessageRetentionPeriod", "not-a-number", false),
    ("VisibilityTimeout", "0", true),
    ("VisibilityTimeout", "43200", true),
    ("VisibilityTimeout", "43201", false),
    ("VisibilityTimeout", "-1", false),
    ("DelaySeconds", "0", true),
    ("DelaySeconds", "900", true),
    ("DelaySeconds", "901", false),
    ("ContentBasedDeduplication", "true", true),
    ("ContentBasedDeduplication", "yes", false),
];

/// A FIFO queue carries every attribute these rows drive, including the high-throughput pair,
/// so one queue serves every row of the value tables.
fn fifo_queue_name(row: usize) -> String {
    format!("values-{row}.fifo")
}

/// The map a row supplies to set `attribute` to `value`, with the other half of the one PAIR
/// rule these attributes carry alongside: "the perMessageGroupId value is allowed only when
/// the value for DeduplicationScope is messageGroup", so a row driving one half supplies the
/// half that keeps the pair admissible and is judged on its own value.
fn pair_safe_map(attribute: &str, value: &str) -> Value {
    match attribute {
        "FifoThroughputLimit" => {
            json!({"DeduplicationScope": "messageGroup", attribute.to_string(): value})
        }
        "DeduplicationScope" => {
            json!({"FifoThroughputLimit": "perQueue", attribute.to_string(): value})
        }
        _ => json!({ attribute.to_string(): value }),
    }
}

/// Rule 1, on both calls that take an attribute map: a value outside the set its attribute
/// publishes carries the `Reason:` clause, and a value that broke another rule of the same
/// attribute carries the sentence alone.
#[tokio::test]
async fn a_value_outside_a_published_set_is_refused_with_the_unsupported_reason() {
    let router = emulator();
    let url = create_ok(&router, "values-set.fifo", &fifo_attributes(&[])).await;

    for (attribute, accepted, refused) in PUBLISHED_VALUE_SETS {
        for value in *accepted {
            let (status, parsed) = call(
                &router,
                "SetQueueAttributes",
                &json!({"QueueUrl": url, "Attributes": pair_safe_map(attribute, value)}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {attribute}={value}: a published value must be accepted, got {status} with \
                 {parsed}"
            );
        }
        for value in *refused {
            let (status, parsed) = call(
                &router,
                "SetQueueAttributes",
                &json!({"QueueUrl": url, "Attributes": {attribute.to_string(): value}}),
            )
            .await;
            assert_eq!(
                (status, error_code(&parsed).as_str(), message_of(&parsed)),
                (
                    400,
                    INVALID_ATTRIBUTE_VALUE,
                    refused_unsupported_value(attribute)
                ),
                "case SetQueueAttributes {attribute}={value}: expected the unsupported-value \
                 clause, got {status} with {parsed}"
            );
            // The same value supplied at creation time draws the same sentence.
            let (status, parsed) = create(
                &router,
                &format!("created-{attribute}.fifo"),
                &fifo_attributes(&[(attribute, value)]),
            )
            .await;
            assert_eq!(
                (status, error_code(&parsed).as_str(), message_of(&parsed)),
                (
                    400,
                    INVALID_ATTRIBUTE_VALUE,
                    refused_unsupported_value(attribute)
                ),
                "case CreateQueue {attribute}={value}: expected the unsupported-value clause, \
                 got {status} with {parsed}"
            );
        }
    }
}

/// The other value-fault classes keep the sentence alone, on each published bound and one past
/// it, through both calls.
#[tokio::test]
async fn a_value_that_broke_another_rule_of_its_attribute_states_no_reason() {
    for (row, (attribute, value, taken)) in OTHER_VALUE_FAULTS.iter().enumerate() {
        let router = emulator();
        let url = create_ok(&router, &fifo_queue_name(row), &fifo_attributes(&[])).await;
        let (status, parsed) = call(
            &router,
            "SetQueueAttributes",
            &json!({"QueueUrl": url, "Attributes": {attribute.to_string(): value}}),
        )
        .await;
        if *taken {
            assert_eq!(
                status, 200,
                "case {attribute}={value}: a value the attribute publishes must be accepted, got \
                 {status} with {parsed}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&parsed).as_str(), message_of(&parsed)),
            (400, INVALID_ATTRIBUTE_VALUE, refused_value(attribute)),
            "case {attribute}={value}: expected the sentence alone, got {status} with {parsed}"
        );
    }
}

/// One `Attributes` entry as a row writes it, and the refusal that entry draws ON ITS OWN:
/// the code the answer carries and the whole sentence it states.
struct Entry {
    name: &'static str,
    value: &'static str,
    code: &'static str,
    message: fn(&str) -> String,
}

/// The entry's own refusal sentence, instantiated with its attribute.
impl Entry {
    fn refusal(&self) -> (u16, &'static str, String) {
        (400, self.code, (self.message)(self.name))
    }
}

/// How a row writes an entry into a request body: `"Name":"Value"`, with both halves quoted as
/// JSON, so the body carries the entries in exactly the order the row gives them.
fn written(entry: &Entry) -> String {
    format!(
        "{}:{}",
        Value::from(entry.name),
        Value::from(entry.value)
    )
}

/// The faults these rows pair, one of each class a request can carry, with the refusal each one
/// draws alone. Every unknown NAME is one the call does not have for the queue it addresses: a
/// name no attribute has, one only a read reports, and one only the create takes.
const UNKNOWN_BOGUS: Entry = Entry {
    name: "Bogus",
    value: "x",
    code: INVALID_ATTRIBUTE_NAME,
    message: unknown_name,
};
const UNKNOWN_REPORTED_ONLY: Entry = Entry {
    name: "ApproximateNumberOfMessages",
    value: "7",
    code: INVALID_ATTRIBUTE_NAME,
    message: unknown_name,
};
const UNKNOWN_CREATE_ONLY: Entry = Entry {
    name: "FifoQueue",
    value: "true",
    code: INVALID_ATTRIBUTE_VALUE,
    message: unchangeable_queue_type,
};
/// Values that could not be READ as the attribute's own form: a number that is no number, a
/// flag that is neither of its two words, a document that is no document.
const UNREADABLE_NUMBER: Entry = Entry {
    name: "VisibilityTimeout",
    value: "not-a-number",
    code: INVALID_ATTRIBUTE_VALUE,
    message: refused_value,
};
const UNREADABLE_FLAG: Entry = Entry {
    name: "ContentBasedDeduplication",
    value: "yes",
    code: INVALID_ATTRIBUTE_VALUE,
    message: refused_value,
};
const UNREADABLE_DOCUMENT: Entry = Entry {
    name: "Policy",
    value: "not-json",
    code: INVALID_ATTRIBUTE_VALUE,
    message: refused_value,
};
/// Values that WERE read and then fell outside a bound the attribute publishes.
const OUT_OF_RANGE_WAIT: Entry = Entry {
    name: "ReceiveMessageWaitTimeSeconds",
    value: "21",
    code: INVALID_ATTRIBUTE_VALUE,
    message: refused_value,
};
const OUT_OF_RANGE_RETENTION: Entry = Entry {
    name: "MessageRetentionPeriod",
    value: "30",
    code: INVALID_ATTRIBUTE_VALUE,
    message: refused_value,
};
const OUT_OF_RANGE_DELAY: Entry = Entry {
    name: "DelaySeconds",
    value: "901",
    code: INVALID_ATTRIBUTE_VALUE,
    message: refused_value,
};
/// A value the attribute's published value SET does not hold at all.
const UNSUPPORTED_SCOPE: Entry = Entry {
    name: "DeduplicationScope",
    value: "nowhere",
    code: INVALID_ATTRIBUTE_VALUE,
    message: refused_unsupported_value,
};

fn unknown_name(name: &str) -> String {
    format!("Unknown Attribute {name}.")
}

/// The rule the queue-type designator's refusal states on a queue that carries it: the kind is
/// settled when the queue is made.
fn unchangeable_queue_type(attribute: &str) -> String {
    format!("Invalid value for the parameter {attribute}. Reason: Modifying queue type is not supported.")
}

/// Rule 2's rows: pairs of faults, each spanning two of the classes a request can carry, written
/// into a WRITE in both orders. The pair is refused for the entry the request wrote FIRST.
const WRITTEN_PAIRS: &[(Entry, Entry)] = &[
    (UNKNOWN_BOGUS, OUT_OF_RANGE_WAIT),
    (UNKNOWN_BOGUS, UNREADABLE_NUMBER),
    (UNKNOWN_REPORTED_ONLY, OUT_OF_RANGE_RETENTION),
    (UNREADABLE_DOCUMENT, OUT_OF_RANGE_DELAY),
    (UNREADABLE_FLAG, OUT_OF_RANGE_RETENTION),
    (UNREADABLE_NUMBER, OUT_OF_RANGE_DELAY),
];

/// Rule 2: a write to a queue that already exists is refused for the fault the request wrote
/// FIRST, so the same pair written the other way round draws the other entry's refusal —
/// its class, its code and its sentence alike. A refused write changes nothing about the queue.
#[tokio::test]
async fn a_write_answers_the_entry_the_request_wrote_first() {
    for (row, (left, right)) in WRITTEN_PAIRS.iter().enumerate() {
        let router = emulator();
        let url = create_ok(&router, &format!("written-{row}.fifo"), &fifo_attributes(&[])).await;
        let before = all_attributes(&router, &url).await;
        for (first, second) in [(left, right), (right, left)] {
            let (status, parsed) = set_in_order(&router, &url, &[first, second]).await;
            assert_eq!(
                (status, error_code(&parsed).as_str(), message_of(&parsed)),
                {
                    let (status, code, message) = first.refusal();
                    (status, code, message)
                },
                "case SetQueueAttributes {}={} before {}={}: expected the entry written first to \
                 be answered, got {status} with {parsed}",
                first.name,
                first.value,
                second.name,
                second.value
            );
            assert_eq!(
                all_attributes(&router, &url).await,
                before,
                "case SetQueueAttributes {}={} before {}={}: a refused write must change nothing \
                 about the queue",
                first.name,
                first.value,
                second.name,
                second.value
            );
        }
    }
}

/// Rule 2's two exceptions, each driven from BOTH ends of the map: a value outside the set its
/// attribute publishes is answered however late the request wrote it, and the one change no
/// queue admits however early.
#[tokio::test]
async fn a_write_answers_an_unsupported_value_first_and_the_queue_type_last() {
    let router = emulator();
    let url = create_ok(&router, "written-exceptions.fifo", &fifo_attributes(&[])).await;
    for other in [&OUT_OF_RANGE_DELAY, &UNREADABLE_DOCUMENT, &UNKNOWN_BOGUS] {
        for entries in [
            vec![&UNSUPPORTED_SCOPE, other],
            vec![other, &UNSUPPORTED_SCOPE],
        ] {
            let (status, parsed) = set_in_order(&router, &url, &entries).await;
            let (expected_status, expected_code, expected_message) = UNSUPPORTED_SCOPE.refusal();
            assert_eq!(
                (status, error_code(&parsed).as_str(), message_of(&parsed)),
                (expected_status, expected_code, expected_message),
                "case SetQueueAttributes {} with {}={}: expected the unsupported value whichever \
                 end of the map it was written at, got {status} with {parsed}",
                entries
                    .iter()
                    .map(|entry| entry.name)
                    .collect::<Vec<_>>()
                    .join(","),
                other.name,
                other.value
            );
        }
        for entries in [
            vec![&UNKNOWN_CREATE_ONLY, other],
            vec![other, &UNKNOWN_CREATE_ONLY],
        ] {
            let (status, parsed) = set_in_order(&router, &url, &entries).await;
            let (expected_status, expected_code, expected_message) = other.refusal();
            assert_eq!(
                (status, error_code(&parsed).as_str(), message_of(&parsed)),
                (expected_status, expected_code, expected_message),
                "case SetQueueAttributes {} : expected the queue type to be judged after every \
                 other entry, got {status} with {parsed}",
                entries
                    .iter()
                    .map(|entry| entry.name)
                    .collect::<Vec<_>>()
                    .join(",")
            );
        }
    }
}

/// Rule 3's rows: the same pairs supplied to a CREATE, with the entry the create answers for
/// them — the earlier CLASS of the two, and within one class the attribute the documentation
/// lists first. The answer is the same whichever order the create wrote the pair in.
const CREATED_PAIRS: &[(Entry, Entry, &str)] = &[
    // A name the call does not have is judged after the values it could not read ...
    (UNKNOWN_BOGUS, UNREADABLE_NUMBER, UNREADABLE_NUMBER.name),
    (UNKNOWN_BOGUS, UNREADABLE_DOCUMENT, UNREADABLE_DOCUMENT.name),
    // ... and before the values it read and found out of range.
    (UNKNOWN_BOGUS, OUT_OF_RANGE_WAIT, UNKNOWN_BOGUS.name),
    (
        UNKNOWN_REPORTED_ONLY,
        OUT_OF_RANGE_RETENTION,
        UNKNOWN_REPORTED_ONLY.name,
    ),
    // A value that could not be read, ahead of one that was read and fell out of range.
    (UNREADABLE_DOCUMENT, OUT_OF_RANGE_DELAY, UNREADABLE_DOCUMENT.name),
    (UNREADABLE_FLAG, OUT_OF_RANGE_RETENTION, UNREADABLE_FLAG.name),
    // Two faults of ONE class: the attribute the `Attributes` documentation lists first —
    // DelaySeconds ahead of ReceiveMessageWaitTimeSeconds and of VisibilityTimeout.
    (
        OUT_OF_RANGE_DELAY,
        OUT_OF_RANGE_WAIT,
        OUT_OF_RANGE_DELAY.name,
    ),
    // And a value outside a published set ahead of every other class.
    (UNSUPPORTED_SCOPE, UNREADABLE_DOCUMENT, UNSUPPORTED_SCOPE.name),
    (UNSUPPORTED_SCOPE, OUT_OF_RANGE_DELAY, UNSUPPORTED_SCOPE.name),
];

/// Rule 3: a create answers the same attribute whichever order it wrote the pair in.
#[tokio::test]
async fn a_create_answers_the_same_attribute_in_either_key_order() {
    for (row, (left, right, answered)) in CREATED_PAIRS.iter().enumerate() {
        let expected = [left, right]
            .into_iter()
            .find(|entry| entry.name == *answered)
            .expect("the answered attribute is one of the pair");
        for (index, (first, second)) in [(left, right), (right, left)].into_iter().enumerate() {
            let router = emulator();
            let (status, parsed) = create_in_order(
                &router,
                &format!("created-{row}-{index}.fifo"),
                &[&FIFO_DESIGNATOR, first, second],
            )
            .await;
            let (expected_status, expected_code, expected_message) = expected.refusal();
            assert_eq!(
                (status, error_code(&parsed).as_str(), message_of(&parsed)),
                (expected_status, expected_code, expected_message),
                "case CreateQueue {}={} before {}={}: expected {} whichever order the pair was \
                 written in, got {status} with {parsed}",
                first.name,
                first.value,
                second.name,
                second.value,
                expected.name
            );
        }
    }
}

/// The entry that makes a created queue a FIFO queue, so every FIFO-only attribute these rows
/// drive applies to it. It is never the faulty one.
const FIFO_DESIGNATOR: Entry = Entry {
    name: "FifoQueue",
    value: "true",
    code: INVALID_ATTRIBUTE_VALUE,
    message: refused_value,
};

/// `SetQueueAttributes` for `url` whose `Attributes` map is written in EXACTLY the order
/// `entries` gives, posted as raw bytes: a map of this suite's own could re-order the entries,
/// and the order is what these rows are about.
async fn set_in_order(
    router: &MultiServiceRouter,
    url: &str,
    entries: &[&Entry],
) -> (u16, Value) {
    let body = format!(
        "{{\"QueueUrl\":{},\"Attributes\":{{{}}}}}",
        Value::from(url),
        entries.iter().copied().map(written).collect::<Vec<_>>().join(",")
    );
    answered_raw(router, "SetQueueAttributes", body).await
}

/// The same for a `CreateQueue` of `name`.
async fn create_in_order(
    router: &MultiServiceRouter,
    name: &str,
    entries: &[&Entry],
) -> (u16, Value) {
    let body = format!(
        "{{\"QueueName\":{},\"Attributes\":{{{}}}}}",
        Value::from(name),
        entries.iter().copied().map(written).collect::<Vec<_>>().join(",")
    );
    answered_raw(router, "CreateQueue", body).await
}

/// One request posted VERBATIM, as its status and parsed body.
async fn answered_raw(router: &MultiServiceRouter, operation: &str, body: String) -> (u16, Value) {
    let (status, answer) = post_bytes(router, operation, body.into_bytes()).await;
    (
        status,
        serde_json::from_slice(&answer).unwrap_or(Value::Null),
    )
}

