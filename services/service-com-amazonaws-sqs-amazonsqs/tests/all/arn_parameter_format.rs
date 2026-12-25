// SPDX-License-Identifier: CC0-1.0

//! How a value supplied where an ARN is expected that is not written as one is refused,
//! driven over the wire (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the
//! shared harness in [`super::support`].
//!
//! The rule under test: a value supplied where an Amazon SQS queue ARN is expected that is
//! not WRITTEN as one names no resource of any endpoint, so it is a fault in that
//! PARAMETER'S VALUE and not an address fault — HTTP 400 `InvalidParameterValue`, reading
//! `You must use this format to specify the <Parameter>:
//! arn:<partition>:<service>:<region>:<account-id>:<resource-id>`, with the legacy query
//! report every error of this `awsQueryCompatible` service carries. The angle-bracketed
//! fields are Amazon SQS's own placeholders for the parts of an ARN, so the only variable
//! part of the sentence is the parameter the value was supplied for; the value itself is not
//! echoed, because what the caller has to act on is the format it did not follow.
//!
//! Being written as one is a statement about the LAYOUT alone: the `arn` prefix, the six
//! colon-separated fields of an ARN, and this service's namespace in the service field. What
//! those fields SAY is not — a value written in that layout NAMES a resource, so whether this
//! endpoint holds it is settled by resolving it in the region the call addressed, and a miss
//! is the different fault of the resource it named not existing: the operations' modelled
//! `ResourceNotFoundException` at HTTP 404, which the second table here spans. A second
//! spelling of one queue's ARN is therefore that queue's, which the third test drives through
//! a whole message movement task, and the same two classes decide which refusal a
//! `CancelMessageMoveTask` handle carrying a queue ARN is answered with, which the fourth
//! drives.
//!
//! The rows span what the rule generalises over: the FORM of the value (a bare word, an
//! empty one, a value carrying only the ARN prefix, one with a segment too few, one naming
//! another service, and a value of another shape entirely — and, for the resolving classes,
//! an empty partition, region or account field, a resource carrying a colon, one longer than
//! a queue name may be and one no queue name's form), the PARAMETER it is supplied for
//! (`SourceArn` and `DestinationArn`) and the OPERATION that takes it.

use serde_json::{json, Value};

use super::support::{
    account, call, call_with_headers, dead_letter_queue, emulator, error_code, error_shape,
    expected_arn, expected_arn_in, message_of, ok, OTHER_ACCOUNT, QUERY_ERROR_HEADER, REGION,
};
use service_com_amazonaws_sqs_amazonsqs::state::MAX_QUEUE_NAME_LENGTH;

/// The class a parameter-value refusal names in the body — the shape id of the request
/// framework in front of Amazon SQS — the code a client knows it by, and the status it
/// carries.
const SHAPE: &str = "com.amazon.coral.service#InvalidParameterValueException";
const CODE: &str = "InvalidParameterValue";
const STATUS: u16 = 400;

/// The legacy query report it travels under, beside the fault side a refusal the caller
/// caused is reported with.
const QUERY_REPORT: &str = "InvalidParameterValue;Sender";

/// The sentence the refusal carries: the format an ARN has, with the parameter the value was
/// supplied for filled in and the angle-bracketed fields left exactly as Amazon SQS writes
/// them.
fn arn_format_message(parameter: &str) -> String {
    format!(
        "You must use this format to specify the {parameter}: \
         arn:<partition>:<service>:<region>:<account-id>:<resource-id>"
    )
}

/// Every form of value that is not written as an Amazon SQS queue ARN.
///
/// The catalog is the ARN grammar read negatively: the `arn` prefix and the six
/// colon-separated fields the sentence above names, with this service's own namespace
/// (`sqs`, the model's `arnNamespace`) in the service field — so a value with fewer fields,
/// with no colon at all, or naming another service's resource is none.
fn values_that_are_no_arn() -> Vec<(&'static str, String)> {
    vec![
        ("a bare word", "not-an-arn".to_string()),
        ("a value carrying no text", String::new()),
        ("the ARN prefix alone", "arn:".to_string()),
        (
            "a segment too few",
            format!("arn:aws:sqs:{}:queue-name", account()),
        ),
        (
            "a value naming another service's resource",
            format!("arn:aws:sns:us-east-1:{}:a-topic", account()),
        ),
        (
            "a value naming no service at all",
            format!("arn:aws::us-east-1:{}:queue-name", account()),
        ),
        (
            "a value of another shape entirely",
            "https://sqs.us-east-1.amazonaws.com/000000000000/queue-name".to_string(),
        ),
    ]
}

/// Assert one refusal: the class, the code, the status, the sentence naming `parameter`, and
/// the legacy report beside them.
fn assert_refused(case: &str, status: u16, headers: &http::HeaderMap, answer: &Value, parameter: &str) {
    let expected = arn_format_message(parameter);
    assert_eq!(
        (
            status,
            error_code(answer),
            answer
                .get("message")
                .or_else(|| answer.get("Message"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        (STATUS, CODE.to_string(), expected.clone()),
        "case {case}: expected a {STATUS} {CODE} reading {expected:?}, got {status} with \
         {answer}"
    );
    assert_eq!(
        (
            error_shape(answer),
            headers
                .get(QUERY_ERROR_HEADER)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string(),
        ),
        (SHAPE.to_string(), QUERY_REPORT.to_string()),
        "case {case}: expected the framework's shape and the legacy report, got {answer}"
    );
}

/// Every operation that takes a queue ARN refuses a value that is not written as one with
/// the format that parameter publishes.
#[tokio::test]
async fn a_value_that_is_no_arn_is_refused_with_the_format_the_parameter_publishes() {
    let router = emulator();
    // A dead-letter queue, so the `SourceArn` of the rows that drive `DestinationArn` is one
    // a task could really be started for and the refusal can only be about the destination.
    let (_, dead_letter_arn, _) = dead_letter_queue(&router, "arn-format").await;

    for (case, value) in values_that_are_no_arn() {
        for operation in ["StartMessageMoveTask", "ListMessageMoveTasks"] {
            let (status, headers, answer) = call_with_headers(
                &router,
                operation,
                &json!({"SourceArn": &value}),
            )
            .await;
            assert_refused(
                &format!("{operation} on a SourceArn that is {case}"),
                status,
                &headers,
                &answer,
                "SourceArn",
            );
        }

        // The same rule for the other ARN parameter of the same operation: the refusal names
        // the parameter the bad value was supplied for.
        let (status, headers, answer) = call_with_headers(
            &router,
            "StartMessageMoveTask",
            &json!({"SourceArn": &dead_letter_arn, "DestinationArn": &value}),
        )
        .await;
        if value.is_empty() {
            // "If this field is left blank, the messages will be redriven back to their
            // respective original source queues" — a destination carrying no text names no
            // destination rather than a malformed one, so it is not refused at all.
            assert_eq!(
                status, 200,
                "case a DestinationArn carrying no text: the field may be left blank, got \
                 {status} with {answer}"
            );
            continue;
        }
        assert_refused(
            &format!("StartMessageMoveTask on a DestinationArn that is {case}"),
            status,
            &headers,
            &answer,
            "DestinationArn",
        );
    }
}

/// The class the OTHER half of the rule carries: the operations' own modelled
/// missing-resource error, the code a client knows it by, and its status.
const MISSING_SHAPE: &str = "com.amazonaws.sqs#ResourceNotFoundException";
const MISSING_CODE: &str = "ResourceNotFoundException";
const MISSING_STATUS: u16 = 404;

/// The sentence that refusal carries: fixed text whose only variable part is the parameter
/// the value was supplied for, so nothing of the value itself reaches a caller probing for a
/// queue it may not address.
fn absent_resource_message(parameter: &str) -> String {
    format!("The resource that you specified for the {parameter} parameter doesn't exist.")
}

/// Every form of value that IS written as an Amazon SQS queue ARN and names no queue this
/// endpoint holds.
///
/// The catalog is the ARN grammar read POSITIVELY — the `arn` prefix, six colon-separated
/// fields and `sqs` in the service field — over everything those fields can go on to say: a
/// queue of this region that nothing holds, one of another account, one of another region,
/// and the fields a value may leave empty or fill with something no queue of any account
/// answers to. The resource bound is the member's own ("A queue name can have up to 80
/// characters. Valid values: alphanumeric characters, hyphens (-), and underscores (_)",
/// `CreateQueueRequest$QueueName`), read here as what no queue's name can be rather than as
/// part of the ARN's layout.
fn queue_arns_naming_nothing() -> Vec<(&'static str, String)> {
    vec![
        (
            "a queue of this region that nothing holds",
            expected_arn("no-queue-of-this-name"),
        ),
        (
            "a queue of another account",
            format!("arn:aws:sqs:{REGION}:{OTHER_ACCOUNT}:someone-elses"),
        ),
        (
            "a queue of another region",
            expected_arn_in("us-west-2", "no-queue-of-this-name"),
        ),
        (
            "no region field, over a name nothing holds",
            format!("arn:aws:sqs::{}:no-queue-of-this-name", account()),
        ),
        (
            "no account field",
            format!("arn:aws:sqs:{REGION}::no-queue-of-this-name"),
        ),
        (
            "no partition field",
            format!("arn::sqs:{REGION}:{}:no-queue-of-this-name", account()),
        ),
        (
            "a resource carrying a colon, which no queue name has",
            format!("arn:aws:sqs:{REGION}:{}:no-queue:of-this-name", account()),
        ),
        (
            "a resource longer than a queue name may be",
            format!(
                "arn:aws:sqs:{REGION}:{}:{}",
                account(),
                "q".repeat(MAX_QUEUE_NAME_LENGTH + 1)
            ),
        ),
        (
            "a resource of a form no queue name has",
            format!("arn:aws:sqs:{REGION}:{}:no queue/of this name", account()),
        ),
        (
            "no resource at all",
            format!("arn:aws:sqs:{REGION}:{}:", account()),
        ),
    ]
}

/// Assert one missing-resource refusal: the class, the code, the status and the sentence
/// naming `parameter`.
fn assert_absent(case: &str, status: u16, answer: &Value, parameter: &str) {
    let expected = absent_resource_message(parameter);
    assert_eq!(
        (status, error_code(answer), message_of(answer)),
        (MISSING_STATUS, MISSING_CODE.to_string(), expected.clone()),
        "case {case}: expected a {MISSING_STATUS} {MISSING_CODE} reading {expected:?}, got \
         {status} with {answer}"
    );
    assert_eq!(
        error_shape(answer),
        MISSING_SHAPE,
        "case {case}: expected the operation's own modelled class, got {answer}"
    );
}

/// A value written as a queue ARN NAMES a resource, so every operation that takes one
/// answers for the resource it named rather than for the value's format: whatever those
/// fields say, a value this endpoint resolves to no queue is the missing resource it named.
#[tokio::test]
async fn a_queue_arn_naming_no_queue_reports_the_resource_it_named_missing() {
    let router = emulator();
    assert_ne!(
        OTHER_ACCOUNT,
        account(),
        "case the other-account row: its account id must not be this emulator's"
    );
    // A dead-letter queue, so the `SourceArn` of the rows that drive `DestinationArn` is one
    // a task could really be started for and the refusal can only be about the destination.
    let (_, dead_letter_arn, _) = dead_letter_queue(&router, "arn-absent").await;

    for (case, value) in queue_arns_naming_nothing() {
        for operation in ["StartMessageMoveTask", "ListMessageMoveTasks"] {
            let (status, answer) = call(&router, operation, &json!({"SourceArn": &value})).await;
            assert_absent(
                &format!("{operation} on a SourceArn naming {case}"),
                status,
                &answer,
                "SourceArn",
            );
        }

        let (status, answer) = call(
            &router,
            "StartMessageMoveTask",
            &json!({"SourceArn": &dead_letter_arn, "DestinationArn": &value}),
        )
        .await;
        assert_absent(
            &format!("StartMessageMoveTask on a DestinationArn naming {case}"),
            status,
            &answer,
            "DestinationArn",
        );
        assert!(
            answer.get("TaskHandle").is_none(),
            "case StartMessageMoveTask on a DestinationArn naming {case}: a refusal starts no \
             task, got {answer}"
        );
    }
}

/// One way of writing the ARN of the queue called `name`: the spelling a row addresses it
/// by.
type Spelling = fn(&str) -> String;

/// A queue has more than one ARN written in that layout naming it, and every one of them is
/// that queue's: a task started with a second spelling runs on the same queue, is listed by
/// either spelling, and reports the `SourceArn` the request that started it named ("the ARN
/// of the queue that contained the messages to be moved",
/// `ListMessageMoveTasksResultEntry$SourceArn`).
#[tokio::test]
async fn a_second_spelling_of_a_queue_arn_starts_and_lists_that_queues_task() {
    let router = emulator();
    // (case, how the queue called `name` is addressed). Both spellings are written in the
    // layout and resolve in the region the call addressed; they differ in the one field a
    // value may leave for its reader to supply.
    let spellings: &[(&str, Spelling)] = &[
        ("the ARN the queue itself reports", expected_arn),
        ("the same queue with no region field", |name| {
            format!("arn:aws:sqs::{}:{name}", account())
        }),
    ];

    for (index, (case, spelling)) in spellings.iter().enumerate() {
        // One queue per row: "only one active message movement task is supported per queue at
        // any given time", so each spelling is given a source queue of its own.
        let name = format!("arn-spelling-{index}");
        let (_, canonical, _) = dead_letter_queue(&router, &name).await;
        let supplied = spelling(&name);

        let started = ok(
            &router,
            "StartMessageMoveTask",
            json!({"SourceArn": &supplied}),
        )
        .await;
        assert!(
            started
                .get("TaskHandle")
                .and_then(Value::as_str)
                .is_some_and(|handle| !handle.is_empty()),
            "case {case}: expected a started task's TaskHandle, got {started}"
        );

        // Listed by the spelling that started it and by the queue's own ARN: one queue, one
        // task, whichever of its ARNs a caller names it by.
        let listings = [
            ("the spelling that started it", &supplied),
            ("the ARN the queue itself reports", &canonical),
        ];
        for (listing, listed_by) in listings {
            let reply = ok(
                &router,
                "ListMessageMoveTasks",
                json!({"SourceArn": listed_by}),
            )
            .await;
            let entry = reply
                .get("Results")
                .and_then(Value::as_array)
                .and_then(|results| results.first().cloned())
                .unwrap_or_else(|| panic!("case {case} listed by {listing}: no task in {reply}"));
            assert_eq!(
                entry.get("SourceArn").and_then(Value::as_str),
                Some(supplied.as_str()),
                "case {case} listed by {listing}: expected the task to report the SourceArn it \
                 was started with, got {entry}"
            );
        }
    }
}

/// The same two classes decide which refusal a `CancelMessageMoveTask` handle is answered
/// with: a handle naming a task whose source queue is not WRITTEN as a queue ARN carries a
/// fault in that embedded `SourceArn` — the format sentence above, which is the only thing
/// telling a caller which part of the opaque value is unusable — while one whose source queue
/// IS written as one names a task, and a task no record answers to is the missing task it
/// names.
#[tokio::test]
async fn a_task_handle_is_answered_for_the_queue_arn_its_document_carries() {
    let router = emulator();
    // An identifier of the form this service mints that no start call issued: every handle
    // below names a task no record answers to, so the only thing a row varies is the queue
    // ARN its document carries.
    let unissued = "00000000-0000-0000-0000-000000000000";
    let handle = |source_arn: &str| {
        aws_smithy_types::base64::encode(
            json!({"taskId": unissued, "sourceArn": source_arn}).to_string(),
        )
    };

    for (case, value) in values_that_are_no_arn() {
        let (status, headers, answer) = call_with_headers(
            &router,
            "CancelMessageMoveTask",
            &json!({"TaskHandle": handle(&value)}),
        )
        .await;
        assert_refused(
            &format!("a handle whose source queue is {case}"),
            status,
            &headers,
            &answer,
            "SourceArn",
        );
    }

    for (case, value) in queue_arns_naming_nothing() {
        let (status, answer) = call(
            &router,
            "CancelMessageMoveTask",
            &json!({"TaskHandle": handle(&value)}),
        )
        .await;
        assert_eq!(
            (status, error_code(&answer), message_of(&answer)),
            (
                MISSING_STATUS,
                MISSING_CODE.to_string(),
                "Task does not exist.".to_string()
            ),
            "case a handle naming a task over {case}: expected the missing task, got {status} \
             with {answer}"
        );
    }
}
