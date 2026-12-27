// SPDX-License-Identifier: CC0-1.0

//! The IN-PROGRESS records a resource's provisioning makes, end to end over the awsQuery wire.
//!
//! RULE: a resource a stack operation provisions records exactly two `*_IN_PROGRESS` events for
//! its logical id — the one that OPENS the transition, carrying no `ResourceStatusReason`, and
//! the one reasoned `Resource creation Initiated` once the work is with the service that owns
//! the resource — and then the `*_COMPLETE` or `*_FAILED` that ends the transition. Nothing
//! stands between the initiation and that terminal record: no record of a provisioning reports
//! a stage of its own, whatever the resource type and whichever operation is creating it, so
//! none of them carries a `DetailedStatus` either. A client that reads the stream positionally
//! — a console tail, a progress printer, a gate keying on the record behind the initiation —
//! therefore sees ONE in-progress pair per resource and no phantom retry.
//!
//! The rows differ along what the rule generalises over: the resource TYPE and the service that
//! owns it (an Amazon SQS queue, an Amazon SNS topic, an AWS Systems Manager parameter, an
//! Amazon S3 bucket and a type no owning service holds at all), HOW MANY resources one
//! operation provisions, and a create the owning service REFUSED, which is the row that makes
//! the others mean something. The second test adds the other operation that creates a physical
//! resource: an update that REPLACES one, whose create is reported under that update's own
//! statuses.
//!
//! Every wait here is on the CONDITION the case needs — a stack status that is no longer an
//! operation in flight ([`crate::harness::settled_stack_status`]) — and nothing asserts on
//! elapsed time.

use service_com_amazonaws_cloudformation_cloudformation::state::{
    resource_status, status, RESOURCE_CREATION_INITIATED, RESOURCE_REPLACEMENT_IN_PROGRESS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router_with_engine, settled_stack_status, xml_blocks, xml_text,
    REGION,
};

/// The shared router, plus Amazon SQS — which OWNS the `AWS::SQS::Queue` the rows below declare
/// and is not one of the services [`router_with_engine`] mounts — on the SAME engine, the shape
/// `core/router/src/lib.rs` mounts every service in.
fn router() -> MultiServiceRouter {
    let (mut router, engine) = router_with_engine();
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// The `ResourceStatusReason` no record of a provisioning words: the sentence a resource's
/// progress would carry if its transition reported a stage of its own between the initiation
/// and its end. No record of any resource type carries it.
const NO_STAGE_REASON: &str = "Eventual consistency check initiated";

/// What a record's `ResourceStatusReason` must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    /// No reason at all: the status says what became of the resource.
    None,
    /// This exact sentence, which is CloudFormation's own fixed text.
    Fixed(&'static str),
    /// The OWNING SERVICE's own refusal, whose wording is that service's: only that the
    /// record carries one is asserted here.
    OwningService,
}

/// One `StackEvent` of one resource, reduced to the three members the rule is about.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    status: String,
    reason: Option<String>,
    detailed_status: Option<String>,
}

/// What one record must report.
#[derive(Debug, Clone, Copy)]
struct Expected {
    status: &'static str,
    reason: Reason,
}

/// Whether `reported` is what `expected` states — including the `DetailedStatus`, which no
/// record of a provisioning carries.
fn matches(reported: &Record, expected: &Expected) -> bool {
    let reason_holds = match expected.reason {
        Reason::None => reported.reason.is_none(),
        Reason::Fixed(text) => reported.reason.as_deref() == Some(text),
        Reason::OwningService => reported
            .reason
            .as_deref()
            .is_some_and(|reason| !reason.is_empty()),
    };
    reported.status == expected.status && reason_holds && reported.detailed_status.is_none()
}

/// The records one logical resource has, OLDEST FIRST: `DescribeStackEvents` "returns all
/// stack related events for a specified stack in reverse chronological order", so the stream
/// is read back to front.
fn records_in(body: &str, logical_id: &str) -> Vec<Record> {
    let mut records: Vec<Record> = xml_blocks(body, "member")
        .iter()
        .filter(|event| xml_text(event, "LogicalResourceId").as_deref() == Some(logical_id))
        .map(|event| Record {
            status: xml_text(event, "ResourceStatus").unwrap_or_default(),
            reason: xml_text(event, "ResourceStatusReason"),
            detailed_status: xml_text(event, "DetailedStatus"),
        })
        .collect();
    records.reverse();
    records
}

/// One reader's whole answer for a stack, asserted to be served.
async fn events_of(router: &MultiServiceRouter, case: &str, action: &str, stack: &str) -> String {
    let (code, body) = call(router, action, &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected {action} to answer 200, got {code} {body}"
    );
    body
}

/// Assert that `logical_id` reports exactly `expected`, record for record.
fn reports(case: &str, logical_id: &str, reported: &[Record], expected: &[Expected]) {
    assert_eq!(
        reported.len(),
        expected.len(),
        "case {case:?}: expected {} records for {logical_id}, got {reported:?}",
        expected.len()
    );
    for (at, (record, wanted)) in reported.iter().zip(expected).enumerate() {
        assert!(
            matches(record, wanted),
            "case {case:?}: expected {logical_id}'s record {at} to be {wanted:?} with no \
             DetailedStatus, got {record:?} in {reported:?}"
        );
    }
}

/// Assert that NOTHING in one reader's answer reports a stage of a resource's progress: no
/// event words [`NO_STAGE_REASON`], whatever the resource and whatever became of it.
/// (`configured_resource_events.rs` owns the other half of this: which events carry a
/// `DetailedStatus`.)
fn no_event_reports_a_stage(case: &str, action: &str, body: &str) {
    for event in xml_blocks(body, "member") {
        let logical_id = xml_text(&event, "LogicalResourceId").unwrap_or_default();
        let reason = xml_text(&event, "ResourceStatusReason");
        assert!(
            reason.as_deref() != Some(NO_STAGE_REASON),
            "case {case:?}: {action} reports {logical_id} with reason {NO_STAGE_REASON:?}, which \
             no record of a provisioning words: {event}"
        );
    }
}

/// The three records EVERY accepted create owes, in the order the walk makes them, under the
/// statuses `opening` and `completed` name: the transition opens (carrying `announced`, the
/// sentence a REPLACEMENT opens with), the create is initiated in the owning service, and the
/// resource finishes. There is no fourth.
fn accepted_create(
    opening: &'static str,
    completed: &'static str,
    announced: Reason,
) -> Vec<Expected> {
    vec![
        Expected {
            status: opening,
            reason: announced,
        },
        Expected {
            status: opening,
            reason: Reason::Fixed(RESOURCE_CREATION_INITIATED),
        },
        Expected {
            status: completed,
            reason: Reason::None,
        },
    ]
}

/// The same, for a create of a resource a stack does not have yet: `CREATE_IN_PROGRESS` twice
/// and then `CREATE_COMPLETE`.
fn created_resource() -> Vec<Expected> {
    accepted_create(
        resource_status::CREATE_IN_PROGRESS,
        resource_status::CREATE_COMPLETE,
        Reason::None,
    )
}

/// One row: a template, the status the stack settles in, and the records each resource of it
/// must report.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    settles_in: &'static str,
    /// Per logical id, the records that resource must report, oldest first.
    resources: Vec<(&'static str, Vec<Expected>)>,
}

/// A template declaring one SQS queue.
const ONE_QUEUE: &str = r#"{"Resources":{"Queue":{"Type":"AWS::SQS::Queue",
    "Properties":{"QueueName":"progress-events-queue"}}}}"#;

/// ...one SNS topic.
const ONE_TOPIC: &str = r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic",
    "Properties":{"TopicName":"progress-events-topic"}}}}"#;

/// ...four resources over three owning services, plus a type no owning service holds.
const FOUR_RESOURCES: &str = r#"{"Resources":{
    "Queue":{"Type":"AWS::SQS::Queue","Properties":{"QueueName":"progress-events-quartet"}},
    "Param":{"Type":"AWS::SSM::Parameter",
      "Properties":{"Name":"/progress-events/param","Type":"String","Value":"v1"}},
    "Bucket":{"Type":"AWS::S3::Bucket",
      "Properties":{"BucketName":"progress-events-bucket"}},
    "Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#;

/// ...and one whose queue Amazon SQS REFUSES: a FIFO queue whose name does not carry the
/// suffix that service requires of one.
const REFUSED_QUEUE: &str = r#"{"Resources":{"Queue":{"Type":"AWS::SQS::Queue",
    "Properties":{"QueueName":"progress-events-refused","FifoQueue":true}}}}"#;

/// The queue the replacement case deploys first, and then renames: a queue's `QueueName` is a
/// create-only property, so a revision asking for another one REPLACES the resource.
const QUEUE_BEFORE: &str = r#"{"Resources":{"Queue":{"Type":"AWS::SQS::Queue",
    "Properties":{"QueueName":"progress-events-before"}}}}"#;
const QUEUE_AFTER: &str = r#"{"Resources":{"Queue":{"Type":"AWS::SQS::Queue",
    "Properties":{"QueueName":"progress-events-after"}}}}"#;

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a queue Amazon SQS creates",
            stack: "progress-one",
            template: ONE_QUEUE,
            settles_in: status::CREATE_COMPLETE,
            resources: vec![("Queue", created_resource())],
        },
        Row {
            case: "a topic Amazon SNS creates",
            stack: "progress-topic",
            template: ONE_TOPIC,
            settles_in: status::CREATE_COMPLETE,
            resources: vec![("Topic", created_resource())],
        },
        Row {
            // Four resources over three owning services and one type no service holds: every
            // one of them reports the same pair of in-progress records, so the stream a client
            // tails carries one pair per resource however wide the template is.
            case: "a queue, a parameter, a bucket and a type no service holds",
            stack: "progress-four",
            template: FOUR_RESOURCES,
            settles_in: status::CREATE_COMPLETE,
            resources: vec![
                ("Queue", created_resource()),
                ("Param", created_resource()),
                ("Bucket", created_resource()),
                ("Handle", created_resource()),
            ],
        },
        Row {
            // Nothing accepted this create: the resource's records are the one that opened its
            // transition and the failure carrying that service's own refusal — the initiation
            // never happened, so no record claims it did.
            case: "a queue Amazon SQS refuses",
            stack: "progress-refused",
            template: REFUSED_QUEUE,
            settles_in: status::ROLLBACK_COMPLETE,
            resources: vec![(
                "Queue",
                vec![
                    Expected {
                        status: resource_status::CREATE_IN_PROGRESS,
                        reason: Reason::None,
                    },
                    Expected {
                        status: resource_status::CREATE_FAILED,
                        reason: Reason::OwningService,
                    },
                    // ...and the rollback of the failed create disposes of the record.
                    Expected {
                        status: resource_status::DELETE_COMPLETE,
                        reason: Reason::None,
                    },
                ],
            )],
        },
    ]
}

/// Every row: a resource reports the records the rule owes and no more, in both readers of the
/// log.
#[tokio::test]
async fn a_provisioning_records_two_in_progress_events_per_resource() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own deployment.
        let router = router();
        let (code, body) = create_stack(&router, row.stack, row.template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to be accepted, got {code} {body}"
        );
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled, row.settles_in,
            "case {case:?}: expected the stack to settle {}, got {settled:?}",
            row.settles_in
        );

        // Both readers of the log: the events belong to the STACK, so each reader reports the
        // same records for each resource of it.
        for action in ["DescribeStackEvents", "DescribeEvents"] {
            let body = events_of(&router, case, action, row.stack).await;
            for (logical_id, expected) in &row.resources {
                reports(case, logical_id, &records_in(&body, logical_id), expected);
            }
            no_event_reports_a_stage(case, action, &body);
        }
    }
}

/// An update that REPLACES a resource creates a new physical resource for it, so that create
/// owes the same two in-progress records — under the UPDATE's own statuses, behind the record
/// that says why the resource is being created at all.
#[tokio::test]
async fn a_replacing_update_records_two_in_progress_events() {
    let case = "a queue renamed by an update";
    let stack = "progress-replacement";
    let router = router();
    let (code, body) = create_stack(&router, stack, QUEUE_BEFORE, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} {body}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the stack to be created, got {settled:?}"
    );

    let (code, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", QUEUE_AFTER),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected UpdateStack to be accepted, got {code} {body}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the replacing update to complete, got {settled:?}"
    );

    // The resource's records: its create's three, then the replacement's three under the
    // update's own statuses, and then the removal of the resource it replaced.
    let mut expected = created_resource();
    expected.extend(accepted_create(
        resource_status::UPDATE_IN_PROGRESS,
        resource_status::UPDATE_COMPLETE,
        Reason::Fixed(RESOURCE_REPLACEMENT_IN_PROGRESS),
    ));
    expected.extend([
        Expected {
            status: resource_status::DELETE_IN_PROGRESS,
            reason: Reason::None,
        },
        Expected {
            status: resource_status::DELETE_COMPLETE,
            reason: Reason::None,
        },
    ]);

    let body = events_of(&router, case, "DescribeStackEvents", stack).await;
    reports(case, "Queue", &records_in(&body, "Queue"), &expected);
    no_event_reports_a_stage(case, "DescribeStackEvents", &body);
}
