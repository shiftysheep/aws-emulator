// SPDX-License-Identifier: CC0-1.0

//! WHICH class a failed delivery to an SQS target falls in, end to end over the
//! wire (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through
//! the real `MultiServiceRouter` with Amazon SQS on the same engine — so each row's
//! class is read where a client reads one: off the `ERROR_CODE` message attribute of
//! the dead letter the target's `DeadLetterConfig` queue received.
//!
//! The RULE asserted here: EventBridge assumes no role for an SQS target, so the
//! destination queue's own resource policy is what authorizes the delivery
//! (`PutTargets`: "for Lambda functions, Amazon SNS topics and Amazon SQS queues,
//! EventBridge relies on resource-based policies"), and the dead letter's
//! `ERROR_CODE` is the class of WHAT the delivery's failure was. Amazon SQS does not
//! disclose a queue it will not let the caller write to — it
//! models no authorization failure on `SendMessage` at all
//! (`smithy_query(query="operation",
//! operation="SendMessage",
//! model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`)
//! and answers a send the documents in force over the queue leave ungranted under its own
//! not-found code, the code it answers an absent queue under too, with a different
//! SENTENCE for each — a queue carrying no document at all included, since it grants that
//! send nowhere either.
//! The class beside that one answer is what tells the failures apart: a
//! document admitting this service's send NOWHERE establishes neither the queue nor the
//! caller, so the delivery is the resource class (`NO_RESOURCE`) that code belongs to, while
//! one that GRANTS that send and reaches only other deliveries named both, so what this
//! delivery lacks is a permission (`NO_PERMISSIONS`). Each row
//! states the sentence its answer must carry beside the class, so the two kinds of
//! answer stay told apart by what that service said as well.
//!
//! The table spans both kinds rather than one case: the rows differ along the FORM
//! the withholding takes (no document at all, an
//! explicit `Deny`, a grant scoped by `aws:SourceArn` to another rule, one scoped by
//! `aws:SourceAccount` to another account, a grant of another action, of another
//! resource, to another principal) and along the form a
//! target that is not there takes (an ARN no queue was created for, and a queue
//! deleted after the target was written). Each
//! row is a FRESH emulator, so one row's document never decides another row's
//! delivery.
//!
//! The condition operators and keys the rows use are IAM's own, because a queue's
//! `Policy` is an IAM policy document
//! (`smithy_query(query="doc",shape="com.amazonaws.sqs#QueueAttributeName")`).
//!
//! The last test closes the loop the class leaves open: the very queue a withheld
//! delivery was dead-lettered for receives the NEXT event once its policy grants the
//! send, with nothing else changed — so the queue was there all along and only the
//! authorization had failed, which is exactly what that service's answer declines to
//! disclose and what an operator reading the letter has to repair.
//!
//! Between the two, a FAN-OUT test drives the same classification where one rule reaches
//! a permitted target carrying an `InputTransformer` beside the withheld one: each target
//! of a matched rule is decided against its own queue's document and handed its own input,
//! so what the sibling's template renders decides neither the class nor the sentence of
//! the other target's dead letter, and that letter still carries the event as published
//! rather than the sibling's rendering. `tests/all/queue_targets_of_one_rule_are_decided_one_by_one.rs`
//! is the suite for the fan-out itself — several queue targets of one rule, decided one by
//! one, attributed off the dead-letter queue they share; what the test here adds to it is
//! the TRANSFORMED sibling and the body the withheld target's letter carries beside it.
//!
//! The harness (the router with EventBridge, Amazon SQS, Step Functions, IAM and
//! CloudWatch on one engine) is `tests/all/target_dispatch.rs`'s.

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{
    rule_arn, DEFAULT_EVENT_BUS_NAME, SERVICE_PRINCIPAL,
};

use crate::target_dispatch::{
    drain, emulator, given_queue, given_queue_with_policy, given_rule, granting_events, publish,
    sqs, Emulator, DETAIL, DETAIL_TYPE, QUEUE_ABSENT_SENTENCE, QUEUE_NOT_DISCLOSED_SENTENCE,
    REGION, SOURCE,
};

/// The two classes a failed delivery to a queue target falls in, written out here rather
/// than imported from the service, so a wrong token in the implementation cannot make a row
/// below pass: the class of an answer given under a service's NOT-FOUND code, and the class
/// of a delivery that wants a permission.
const NO_RESOURCE: &str = "NO_RESOURCE";
const NO_PERMISSIONS: &str = "NO_PERMISSIONS";

/// The rule every row publishes through.
const RULE: &str = "classified-queue-delivery";

/// The id the one target of that rule carries.
const TARGET_ID: &str = "queue";

/// The IAM action a delivery to a queue target performs on that queue.
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The dead-letter message attributes this suite reads.
const ERROR_CODE_ATTRIBUTE: &str = "ERROR_CODE";
const ERROR_MESSAGE_ATTRIBUTE: &str = "ERROR_MESSAGE";
const RULE_ARN_ATTRIBUTE: &str = "RULE_ARN";
const TARGET_ARN_ATTRIBUTE: &str = "TARGET_ARN";

/// The account every resource below belongs to.
fn account() -> &'static str {
    engine::emulator_account_id()
}

/// A statement list wrapped as a policy document.
fn document(statements: Value) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// An `Allow` of `action` to `principal` on `resource`, scoped by `condition` when
/// the row states one.
fn grant(principal: &str, action: &str, resource: &str, condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Effect": "Allow",
        "Principal": {"Service": principal},
        "Action": action,
        "Resource": resource,
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// The ARN of a rule of this account and Region that is NOT the one publishing here,
/// which a row can scope its grant to so the grant does not reach this delivery.
fn another_rule_arn() -> String {
    rule_arn(REGION, DEFAULT_EVENT_BUS_NAME, "somebody-elses-rule")
}

/// How a row brings its target queue into the state the row needs.
enum Setup {
    /// A queue carrying the document the row's function builds from its own ARN, or
    /// none at all when the function is `None`.
    Queue(Option<fn(&str) -> String>),
    /// A queue ARN of this account and Region that no queue was ever created for.
    NeverCreated,
    /// A queue created, named by the target, and then deleted.
    Deleted,
}

/// One row: the case, how its target queue is brought about, the class the dead
/// letter is to report and WHICH of Amazon SQS's answers the sentence beside it is to
/// carry.
struct Row {
    case: &'static str,
    setup: Setup,
    class: &'static str,
    sentence: Answer,
}

/// Which answer a row's refused send reads back: the two sentences that service's one
/// not-found code carries — the one that discloses neither the queue nor the caller, and
/// the one it words for a queue that is simply not there.
#[derive(Clone, Copy)]
enum Answer {
    NotDisclosed,
    Absent,
}

impl Answer {
    /// The sentence this answer states.
    fn sentence(self) -> String {
        match self {
            Self::NotDisclosed => QUEUE_NOT_DISCLOSED_SENTENCE.to_string(),
            Self::Absent => QUEUE_ABSENT_SENTENCE.to_string(),
        }
    }
}

/// A document stating nothing about this service: the send is granted to another
/// service principal only.
fn granting_another_principal(queue_arn: &str) -> String {
    document(json!([grant(
        "s3.amazonaws.com",
        SEND_MESSAGE,
        queue_arn,
        None
    )]))
}

/// A document granting this service a DIFFERENT action on the queue, so the action
/// the delivery performs is not among the ones allowed.
fn granting_another_action(queue_arn: &str) -> String {
    document(json!([grant(
        SERVICE_PRINCIPAL,
        "sqs:ReceiveMessage",
        queue_arn,
        None
    )]))
}

/// A document granting this service the send on ANOTHER queue, so no statement is
/// about the queue the delivery is made on.
fn granting_another_resource(queue_arn: &str) -> String {
    let other = format!("{queue_arn}-unrelated");
    document(json!([grant(SERVICE_PRINCIPAL, SEND_MESSAGE, &other, None)]))
}

/// A document granting this service the send, scoped by `aws:SourceArn` to the
/// deliveries of a rule other than the one publishing.
fn granting_another_rule(queue_arn: &str) -> String {
    document(json!([grant(
        SERVICE_PRINCIPAL,
        SEND_MESSAGE,
        queue_arn,
        Some(json!({"ArnEquals": {"aws:SourceArn": another_rule_arn()}})),
    )]))
}

/// A document granting this service the send, scoped by `aws:SourceAccount` to the
/// rules of an account other than the one this delivery is made for.
fn granting_another_account(queue_arn: &str) -> String {
    document(json!([grant(
        SERVICE_PRINCIPAL,
        SEND_MESSAGE,
        queue_arn,
        Some(json!({"StringEquals": {"aws:SourceAccount": "111122223333"}})),
    )]))
}

/// A document granting this service the send and DENYING it beside the grant, which
/// refuses the delivery whatever is granted.
fn granting_then_denying(queue_arn: &str) -> String {
    document(json!([
        grant(SERVICE_PRINCIPAL, SEND_MESSAGE, queue_arn, None),
        {
            "Effect": "Deny",
            "Principal": {"Service": SERVICE_PRINCIPAL},
            "Action": SEND_MESSAGE,
            "Resource": queue_arn,
        },
    ]))
}

/// The ARN the row's target names, with whatever the row's state needs done to it
/// already done, and the queue's url when the row has one.
async fn given_target(
    emulator: &Emulator,
    case: &str,
    index: usize,
    setup: &Setup,
) -> (String, Option<String>) {
    let name = format!("classified-target-{index}");
    match setup {
        Setup::Queue(policy) => {
            let policy: Option<&dyn Fn(&str) -> String> =
                policy.as_ref().map(|written| written as &dyn Fn(&str) -> String);
            let (url, arn) = given_queue_with_policy(emulator, &name, policy).await;
            (arn, Some(url))
        }
        Setup::NeverCreated => (
            format!("arn:aws:sqs:{REGION}:{}:never-created-{index}", account()),
            None,
        ),
        Setup::Deleted => {
            let (url, arn) = given_queue(emulator, &name).await;
            let (status, body) = sqs(emulator, "DeleteQueue", &json!({ "QueueUrl": url })).await;
            assert_eq!(
                status, 200,
                "case {case:?}: DeleteQueue answered {status} {body}"
            );
            (arn, None)
        }
    }
}

/// The string value of the dead letter's message attribute `name`.
fn attribute(message: &Value, name: &str) -> String {
    message["MessageAttributes"][name]["StringValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The dead-letter `ERROR_CODE` is the class of what the delivery's failure was, over
/// every form a withheld delivery and an absent target take — and the sentence beside it
/// is the one the target service worded for its own answer.
#[tokio::test]
async fn a_queue_targets_failure_class_is_the_one_its_own_state_puts_it_in() {
    let rows = [
        Row {
            case: "a queue carrying no policy at all",
            setup: Setup::Queue(None),
            // No document grants this service's send, so the queue is not disclosed to the
            // sender: the same answer, and the same class, as a document that withholds it.
            class: NO_RESOURCE,
            sentence: Answer::NotDisclosed,
        },
        Row {
            case: "a queue whose policy denies the send beside granting it",
            setup: Setup::Queue(Some(granting_then_denying)),
            class: NO_RESOURCE,
            sentence: Answer::NotDisclosed,
        },
        Row {
            case: "a queue whose grant is scoped by aws:SourceArn to another rule",
            setup: Setup::Queue(Some(granting_another_rule)),
            // That document GRANTS this send on this queue and reaches only another rule's
            // deliveries, so it named the queue and the caller: the class names the
            // permission, under the one answer that service gives either way.
            class: NO_PERMISSIONS,
            sentence: Answer::NotDisclosed,
        },
        Row {
            case: "a queue whose grant is scoped by aws:SourceAccount to another account",
            setup: Setup::Queue(Some(granting_another_account)),
            class: NO_PERMISSIONS,
            sentence: Answer::NotDisclosed,
        },
        Row {
            case: "a queue granting this service another action",
            setup: Setup::Queue(Some(granting_another_action)),
            class: NO_RESOURCE,
            sentence: Answer::NotDisclosed,
        },
        Row {
            case: "a queue whose grant names another queue as its resource",
            setup: Setup::Queue(Some(granting_another_resource)),
            class: NO_RESOURCE,
            sentence: Answer::NotDisclosed,
        },
        Row {
            case: "a queue granting the send to another service principal",
            setup: Setup::Queue(Some(granting_another_principal)),
            class: NO_RESOURCE,
            sentence: Answer::NotDisclosed,
        },
        Row {
            case: "a queue ARN no queue was created for",
            setup: Setup::NeverCreated,
            class: NO_RESOURCE,
            sentence: Answer::Absent,
        },
        Row {
            case: "a queue deleted after the target was written",
            setup: Setup::Deleted,
            class: NO_RESOURCE,
            sentence: Answer::Absent,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = emulator();
        let case = row.case;
        let (dead_letter_url, dead_letter_arn) =
            given_queue(&emulator, &format!("classified-dlq-{index}")).await;
        let (target_arn, target_url) = given_target(&emulator, case, index, &row.setup).await;
        given_rule(
            &emulator,
            RULE,
            json!([{
                "Id": TARGET_ID,
                "Arn": target_arn,
                "DeadLetterConfig": { "Arn": dead_letter_arn },
                "RetryPolicy": { "MaximumRetryAttempts": 0, "MaximumEventAgeInSeconds": 60 },
            }]),
        )
        .await;

        publish(&emulator).await;

        if let Some(url) = &target_url {
            let delivered = drain(&emulator, url).await;
            assert!(
                delivered.is_empty(),
                "case {case:?}: a withheld delivery leaves the target queue empty, got \
                 {delivered:?}"
            );
        }
        let dead_lettered = drain(&emulator, &dead_letter_url).await;
        assert_eq!(
            dead_lettered.len(),
            1,
            "case {case:?}: expected exactly one dead letter, got {dead_lettered:?}"
        );
        let message = &dead_lettered[0];
        let code = attribute(message, ERROR_CODE_ATTRIBUTE);
        assert_eq!(
            code, row.class,
            "case {case:?}: expected the dead-letter {ERROR_CODE_ATTRIBUTE} {:?}, got {code:?} \
             in {message:?}",
            row.class
        );
        // The class says nothing about the target the failure was on, so the dead
        // letter names both the rule and the target beside it, and reports the
        // answer the delivery read in full.
        assert_eq!(
            attribute(message, RULE_ARN_ATTRIBUTE),
            rule_arn(REGION, DEFAULT_EVENT_BUS_NAME, RULE),
            "case {case:?}: expected the dead letter to name the rule, got {message:?}"
        );
        assert_eq!(
            attribute(message, TARGET_ARN_ATTRIBUTE),
            target_arn,
            "case {case:?}: expected the dead letter to name the target, got {message:?}"
        );
        // The answer beside the class is the one that service worded for what it
        // answered, which is how the two kinds of answer under one code stay apart.
        let reported = attribute(message, ERROR_MESSAGE_ATTRIBUTE);
        let stated = row.sentence.sentence();
        assert!(
            reported.contains(&stated),
            "case {case:?}: expected the answer to state {stated:?}, got {reported:?}"
        );
    }
}

/// The queue a withheld delivery was dead-lettered for IS there: the same queue,
/// with nothing changed but its policy, receives the next event — so the answer the
/// letter carries is the one that service gives without disclosing the queue, and the
/// policy is what an operator reading it has to repair.
#[tokio::test]
async fn the_queue_a_withheld_delivery_names_receives_once_its_policy_grants_the_send() {
    let case = "a target queue granted the send after a withheld delivery";
    let emulator = emulator();
    let (dead_letter_url, dead_letter_arn) = given_queue(&emulator, "regranted-dlq").await;
    let (target_url, target_arn) =
        given_queue_with_policy(&emulator, "regranted-target", None).await;
    given_rule(
        &emulator,
        RULE,
        json!([{
            "Id": TARGET_ID,
            "Arn": target_arn,
            "DeadLetterConfig": { "Arn": dead_letter_arn },
            "RetryPolicy": { "MaximumRetryAttempts": 0, "MaximumEventAgeInSeconds": 60 },
        }]),
    )
    .await;

    publish(&emulator).await;

    let dead_lettered = drain(&emulator, &dead_letter_url).await;
    assert_eq!(
        dead_lettered.len(),
        1,
        "case {case:?}: expected one dead letter before the grant, got {dead_lettered:?}"
    );
    let code = attribute(&dead_lettered[0], ERROR_CODE_ATTRIBUTE);
    assert_eq!(
        code, NO_RESOURCE,
        "case {case:?}: expected the dead-letter {ERROR_CODE_ATTRIBUTE} {NO_RESOURCE:?}, got \
         {code:?} in {:?}",
        dead_lettered[0]
    );

    let (status, body) = sqs(
        &emulator,
        "SetQueueAttributes",
        &json!({
            "QueueUrl": target_url,
            "Attributes": { "Policy": granting_events(&target_arn) },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: SetQueueAttributes answered {status} {body}"
    );

    publish(&emulator).await;

    let delivered = drain(&emulator, &target_url).await;
    assert_eq!(
        delivered.len(),
        1,
        "case {case:?}: the granted queue receives the next event, got {delivered:?}"
    );
    let dead_lettered = drain(&emulator, &dead_letter_url).await;
    assert!(
        dead_lettered.is_empty(),
        "case {case:?}: a delivery that went through is not dead-lettered, got {dead_lettered:?}"
    );
}

/// The id the permitted sibling target of the fan-out carries.
const SIBLING_TARGET_ID: &str = "tx";

/// The `InputTransformer` that sibling carries: one member of the published detail selected
/// by `InputPathsMap` and spliced into a template of its own
/// (`smithy_query(query="shape", shape="InputTransformer")` —  `InputPathsMap` "map of JSON
/// paths to be extracted from the event", `InputTemplate` "input template where you specify
/// placeholders").
fn sibling_transformer() -> Value {
    json!({
        "InputPathsMap": { "order": "$.detail.orderId" },
        "InputTemplate": "{\"o\": \"<order>\"}",
    })
}

/// What that template renders to for the event every row below publishes, which is what the
/// sibling target receives in place of the envelope.
const RENDERED_SIBLING_INPUT: &str = "{\"o\": \"A-1\"}";

/// One row of the fan-out table: the document the SECOND target's queue carries (`None` for
/// a queue carrying none at all) and the class its dead letter is to report — `None` where
/// that document grants the send, so the delivery goes through and nothing is parked.
struct FanOut {
    case: &'static str,
    policy: Option<fn(&str) -> String>,
    class: Option<&'static str>,
}

/// The envelope `message` carries, as the JSON document its body states.
fn body_document(case: &str, message: &Value) -> Value {
    let body = message["Body"].as_str().unwrap_or_default();
    serde_json::from_str(body).unwrap_or_else(|error| {
        panic!("case {case:?}: the body is not JSON ({error}): {body:?}")
    })
}

/// RULE: every target of a matched rule is decided against its OWN queue's document and
/// handed its OWN input, so a sibling target whose `InputTransformer` renders a document of
/// its own decides nothing about the other target — the class of that target's dead letter is
/// still the one its own document puts the failure in (the resource class where no statement
/// admits this service's send, the permission class where a statement grants it and reaches
/// only other deliveries), the sentence is still the one Amazon SQS words without disclosing
/// the queue, and the parked body is still the event AS PUBLISHED rather than the sibling's
/// rendering.
#[tokio::test]
async fn a_transformed_siblings_rendering_does_not_decide_the_other_targets_class() {
    let rows = [
        FanOut {
            case: "a second target carrying no document at all",
            policy: None,
            class: Some(NO_RESOURCE),
        },
        FanOut {
            case: "a second target whose document admits the send nowhere",
            policy: Some(granting_another_resource),
            class: Some(NO_RESOURCE),
        },
        FanOut {
            case: "a second target granting this service another action",
            policy: Some(granting_another_action),
            class: Some(NO_RESOURCE),
        },
        FanOut {
            case: "a second target whose grant is scoped by aws:SourceArn to another rule",
            policy: Some(granting_another_rule),
            class: Some(NO_PERMISSIONS),
        },
        FanOut {
            case: "a second target whose grant is scoped by aws:SourceAccount to another account",
            policy: Some(granting_another_account),
            class: Some(NO_PERMISSIONS),
        },
        FanOut {
            // The control: with the same fan-out and the same transformer beside it, a
            // document that grants the send has the delivery go through, so the table cannot
            // pass by failing every delivery.
            case: "a second target whose document grants this service's send",
            policy: Some(granting_events),
            class: None,
        },
    ];

    let published_detail: Value =
        serde_json::from_str(DETAIL).expect("the harness publishes a JSON detail");

    for (index, row) in rows.iter().enumerate() {
        let emulator = emulator();
        let case = row.case;
        let (sibling_url, sibling_arn) =
            given_queue(&emulator, &format!("fanned-sibling-{index}")).await;
        let (dead_letter_url, dead_letter_arn) =
            given_queue(&emulator, &format!("fanned-dlq-{index}")).await;
        let policy: Option<&dyn Fn(&str) -> String> = row
            .policy
            .as_ref()
            .map(|written| written as &dyn Fn(&str) -> String);
        let (target_url, target_arn) =
            given_queue_with_policy(&emulator, &format!("fanned-target-{index}"), policy).await;
        given_rule(
            &emulator,
            RULE,
            json!([
                {
                    "Id": SIBLING_TARGET_ID,
                    "Arn": &sibling_arn,
                    "InputTransformer": sibling_transformer(),
                },
                {
                    "Id": TARGET_ID,
                    "Arn": &target_arn,
                    "DeadLetterConfig": { "Arn": &dead_letter_arn },
                    "RetryPolicy": { "MaximumRetryAttempts": 0, "MaximumEventAgeInSeconds": 60 },
                },
            ]),
        )
        .await;

        publish(&emulator).await;

        // The permitted sibling received exactly its own rendering, whatever the other
        // target's document decided.
        let rendered: Vec<String> = drain(&emulator, &sibling_url)
            .await
            .iter()
            .map(|message| message["Body"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            rendered,
            vec![RENDERED_SIBLING_INPUT.to_string()],
            "case {case:?}: expected the transformed sibling to receive its rendering, got \
             {rendered:?}"
        );

        let received = drain(&emulator, &target_url).await;
        let parked = drain(&emulator, &dead_letter_url).await;
        let Some(class) = row.class else {
            assert_eq!(
                received.len(),
                1,
                "case {case:?}: expected the granted second target to receive the published \
                 event, got {received:?}"
            );
            let envelope = body_document(case, &received[0]);
            assert_eq!(
                (&envelope["source"], &envelope["detail-type"], &envelope["detail"]),
                (&json!(SOURCE), &json!(DETAIL_TYPE), &published_detail),
                "case {case:?}: expected the untransformed target to receive the event as \
                 published, got {envelope:?}"
            );
            assert!(
                parked.is_empty(),
                "case {case:?}: expected a delivery that went through to park nothing, got \
                 {parked:?}"
            );
            continue;
        };

        assert!(
            received.is_empty(),
            "case {case:?}: expected a withheld delivery to leave its target queue empty, got \
             {received:?}"
        );
        assert_eq!(
            parked.len(),
            1,
            "case {case:?}: expected exactly the withheld target's event to be dead-lettered, \
             got {parked:?}"
        );
        let message = &parked[0];
        let code = attribute(message, ERROR_CODE_ATTRIBUTE);
        assert_eq!(
            code, class,
            "case {case:?}: expected the dead-letter {ERROR_CODE_ATTRIBUTE} {class:?}, got \
             {code:?} in {message:?}"
        );
        let reported = attribute(message, ERROR_MESSAGE_ATTRIBUTE);
        assert!(
            reported.contains(QUEUE_NOT_DISCLOSED_SENTENCE),
            "case {case:?}: expected the answer to state {QUEUE_NOT_DISCLOSED_SENTENCE:?}, got \
             {reported:?}"
        );
        assert_eq!(
            attribute(message, RULE_ARN_ATTRIBUTE),
            rule_arn(REGION, DEFAULT_EVENT_BUS_NAME, RULE),
            "case {case:?}: expected the dead letter to name the rule, got {message:?}"
        );
        assert_eq!(
            attribute(message, TARGET_ARN_ATTRIBUTE),
            target_arn,
            "case {case:?}: expected the dead letter to name the withheld target, got {message:?}"
        );
        // What the sibling's transformer rendered is the SIBLING's input: the parked copy is
        // the event the withheld target itself would have been handed.
        let envelope = body_document(case, message);
        assert_eq!(
            (&envelope["source"], &envelope["detail-type"], &envelope["detail"]),
            (&json!(SOURCE), &json!(DETAIL_TYPE), &published_detail),
            "case {case:?}: expected the parked body to be the event as published, got \
             {envelope:?}"
        );
    }
}
