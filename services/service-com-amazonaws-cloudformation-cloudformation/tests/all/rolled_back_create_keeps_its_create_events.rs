// SPDX-License-Identifier: CC0-1.0

//! What a ROLLED-BACK create leaves in the stack's EVENT HISTORY for the resources it had
//! already created before it failed.
//!
//! RULE under test: **`DescribeStackEvents` reports one record per status transition of each
//! resource a stack operation acted on, and a transition it has recorded is never replaced or
//! dropped by a later one — so the rollback of a failed create ADDS the
//! `DELETE_IN_PROGRESS`/`DELETE_COMPLETE` pair of every resource that create had made and
//! leaves that resource's own `CREATE_IN_PROGRESS`/`CREATE_COMPLETE` pair in the stream, under
//! the same `PhysicalResourceId`.** `StackEvent` carries `LogicalResourceId`,
//! `PhysicalResourceId`, `ResourceType`, `ResourceStatus` ("Current status of the resource")
//! and `Timestamp` ("Time the status was updated")
//! (`smithy_query(query="shape",shape="StackEvent,ResourceStatus")`), which is a record OF a
//! transition: a stream that kept only the latest one could not say what the operation did.
//!
//! Why it matters: a client reconstructing what a failed deployment actually built reads the
//! event stream — the CDK/CloudFormation CLI progress output, drift and audit tooling, and any
//! rollback post-mortem. With the create records gone, a resource that was really provisioned
//! and then really removed reads as having been deleted without ever existing, so a caller
//! cannot pair a `DELETE_COMPLETE` with its `CREATE_COMPLETE`, cannot tell which resources the
//! failed operation created, and cannot report per-resource progress for the part of the
//! deployment that succeeded.
//!
//! Every case drives the emulator through its own wire: the stack operations over
//! CloudFormation's awsQuery endpoint, each custom resource's answer as the plain unsigned
//! `PUT` to the published `ResponseURL` a provider really makes, and the event stream read
//! page by page — newest record first on the wire, since the read is "in reverse chronological
//! order" — exactly as a client that follows a deployment reads it.
//!
//! The rows differ along what the rule generalises over: how the stack was deployed
//! (`CreateStack`, and an executed `CREATE` change set), how many resources the create had
//! finished before it failed (one, two, three), what KIND of resource each of those was (a
//! custom resource a provider answers for, and an `AWS::SSM::Parameter` the owning service
//! creates), and where in the dependency chain each of them sits.
//!
//! The sibling suite `cdk_provider_framework_waiter.rs` drives ONE case of this rule — a
//! resource whose provider answers through a Step Functions waiter, with the create failed by
//! the resource declared behind it; this suite is the rule over the class, so neither spells
//! the other's sequence.
//!
//! Nothing here sleeps for a span the emulator owes: every wait is a poll for the CONDITION
//! under a generous deadline, and no case asserts how long anything took.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::change_set_lifecycle::{
    create_creating_change_set, describe_change_set, execute_change_set,
};
use crate::custom_resource_providers::{emulator, provider_token, put_response, unanswered_requests};
use crate::harness::{call, create_stack, member, xml_text};
// The event reader this crate writes ONCE: `DescribeStackEvents` read through every page it
// hands out, each record carrying the identifier it names.
use crate::stack_event_timeline::{every_event_of, Event};
use crate::update_rollback_recovery::parameter;

/// How long a condition the clock owes is waited for, and how often it is looked at. Generous
/// over every span these operations choose, so a loaded host cannot fail a case.
const DEADLINE: Duration = Duration::from_secs(60);
/// See [`DEADLINE`].
const POLL: Duration = Duration::from_millis(50);

/// The suffix every status a stack operation in flight carries ends in.
const IN_PROGRESS: &str = "_IN_PROGRESS";

/// The logical id every row declares the resource whose provider FAILS the create under, and
/// the `PhysicalResourceId` that provider's answer names for it.
const FAILING: &str = "Bad";
const FAILING_ID: &str = "bad";

/// The reason that `FAILED` answer states — a provider's own text, standing in for the
/// completion handler that raised.
const FAILED_REASON: &str = "the completion handler raised";

/// The change set name the change-set row plans its create under.
const CHANGE_SET: &str = "the-plan";

/// The `RequestType` a provider is sent for a resource being created, as the request document
/// spells it.
const CREATE_REQUEST: &str = "Create";

/// What one resource of a row's chain is, and so WHO creates it: a custom resource the
/// provider answers for under the id carried here, or a Parameter Store parameter the owning
/// service creates and reports an id of its own for.
#[derive(Debug, Clone, Copy)]
enum Created {
    /// A `Custom::<Name>` resource, with the `PhysicalResourceId` its provider's answer mints.
    CustomResource(&'static str),
    /// An `AWS::SSM::Parameter`, whose id CloudFormation takes from the owning service.
    Parameter,
}

/// How a row's stack is deployed, which is one of the things the rule generalises over: the
/// direct create, and the plan-then-execute path a CDK-style deploy takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeployedBy {
    CreateStack,
    ExecutedChangeSet,
}

/// One row: the chain of resources the create FINISHES, in declaration order, before the
/// resource that fails it.
struct Row {
    case: &'static str,
    stack: &'static str,
    deployed_by: DeployedBy,
    /// The resources the create really made, each declared behind the one before it, with the
    /// failing resource declared last and depending on the last of these.
    created: &'static [(&'static str, Created)],
}

/// The class the rule covers: any create that finished some of its resources and then failed,
/// however it was deployed, however many resources it had made and whoever made them.
const ROWS: &[Row] = &[
    Row {
        case: "one custom resource finished before the sibling that failed the create",
        stack: "rolled-back-one-custom",
        deployed_by: DeployedBy::CreateStack,
        created: &[("Ok", Created::CustomResource("ok"))],
    },
    Row {
        case: "two resources of different kinds finished before the failure",
        stack: "rolled-back-two-kinds",
        deployed_by: DeployedBy::CreateStack,
        created: &[
            ("Store", Created::Parameter),
            ("Ok", Created::CustomResource("ok-after-the-parameter")),
        ],
    },
    Row {
        case: "three resources finished, the last of them owned by another service",
        stack: "rolled-back-three",
        deployed_by: DeployedBy::CreateStack,
        created: &[
            ("First", Created::CustomResource("first-instance")),
            ("Second", Created::CustomResource("second-instance")),
            ("Store", Created::Parameter),
        ],
    },
    Row {
        case: "a create deployed by an executed change set, with one resource finished",
        stack: "rolled-back-change-set",
        deployed_by: DeployedBy::ExecutedChangeSet,
        created: &[("Store", Created::Parameter)],
    },
];

/// The declaration of one resource of a row's chain, declared behind the resource before it.
fn declaration(row: &Row, logical_id: &str, created: Created, depends_on: Option<&str>) -> Value {
    let declared = match created {
        Created::CustomResource(_) => json!({
            "Type": format!("Custom::{logical_id}"),
            "Properties": {"ServiceToken": provider_token()},
        }),
        Created::Parameter => parameter(
            &format!("/{}/{logical_id}", row.stack),
            "made-by-the-create",
        ),
    };
    let mut declared: Map<String, Value> = match declared {
        Value::Object(members) => members,
        other => panic!("a resource declaration is an object, got {other:?}"),
    };
    if let Some(dependency) = depends_on {
        declared.insert("DependsOn".to_string(), json!([dependency]));
    }
    Value::Object(declared)
}

/// The template one row deploys: its chain of resources, each declared behind the one before
/// it, and the custom resource that fails the create declared last behind the whole chain.
fn template_of(row: &Row) -> String {
    let mut resources = Map::new();
    let mut previous: Option<&str> = None;
    for (logical_id, created) in row.created {
        resources.insert(
            (*logical_id).to_string(),
            declaration(row, logical_id, *created, previous),
        );
        previous = Some(logical_id);
    }
    resources.insert(
        FAILING.to_string(),
        declaration(row, FAILING, Created::CustomResource(FAILING_ID), previous),
    );
    json!({"Resources": Value::Object(resources)}).to_string()
}

/// The `PhysicalResourceId` a row's provider mints for one of its custom resources.
fn minted_id(row: &Row, logical_id: &str) -> String {
    if logical_id == FAILING {
        return FAILING_ID.to_string();
    }
    row.created
        .iter()
        .find_map(|(declared, created)| match created {
            Created::CustomResource(minted) if *declared == logical_id => Some(minted.to_string()),
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: {logical_id:?} is no custom resource of this row",
                row.case
            )
        })
}

/// The provider of every row: it answers the `Create` of [`FAILING`] `FAILED` — the completion
/// handler that raised — and answers every other request `SUCCESS`, under the id the request
/// names where it names one and under the row's minted id for a `Create`.
async fn answer_what_is_awaited(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
) {
    for (stack_id, request, logical_id) in unanswered_requests(engine, row.stack) {
        let document = if logical_id == FAILING && request.request_type == CREATE_REQUEST {
            json!({
                "Status": "FAILED",
                "PhysicalResourceId": FAILING_ID,
                "Reason": FAILED_REASON,
            })
        } else {
            let minted = request
                .physical_resource_id
                .clone()
                .unwrap_or_else(|| minted_id(row, &logical_id));
            json!({"Status": "SUCCESS", "PhysicalResourceId": minted})
        };
        put_response(
            router,
            engine,
            &stack_id,
            &logical_id,
            &request.request_id,
            &document,
        )
        .await;
    }
}

/// Deploy one row's stack by the path it names.
async fn deploy(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    let body = template_of(row);
    match row.deployed_by {
        DeployedBy::CreateStack => {
            let (code, answered) = create_stack(router, row.stack, &body, &[]).await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected CreateStack to be accepted, got {code} with {answered}"
            );
        }
        DeployedBy::ExecutedChangeSet => {
            let (code, answered) =
                create_creating_change_set(router, row.stack, CHANGE_SET, &body).await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected CreateChangeSet to be accepted, got {code} with \
                 {answered}"
            );
            // A change set is executable once its own creation has completed, so what is
            // waited for is THAT condition rather than a span.
            let giving_up_at = Instant::now() + DEADLINE;
            loop {
                let (code, planned) =
                    describe_change_set(router, CHANGE_SET, Some(row.stack)).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected DescribeChangeSet to answer, got {code} with \
                     {planned}"
                );
                if xml_text(&planned, "ExecutionStatus").as_deref() == Some("AVAILABLE") {
                    break;
                }
                assert!(
                    Instant::now() < giving_up_at,
                    "case {case:?}: the change set never became executable, last was {planned}"
                );
                tokio::time::sleep(POLL).await;
            }
            let (code, answered) = execute_change_set(router, CHANGE_SET, Some(row.stack)).await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected ExecuteChangeSet to be accepted, got {code} with \
                 {answered}"
            );
        }
    }
}

/// Poll the stack until it leaves every `*_IN_PROGRESS` status, answering every provider
/// request it is waiting for on the way, and answer the status it settled in.
///
/// A read is what asks a wait about, so polling is what a client does.
async fn settled(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
) -> String {
    let case = row.case;
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let (code, body) = call(router, "DescribeStacks", &[member("StackName", row.stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected DescribeStacks to answer, got {code} with {body}"
        );
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.ends_with(IN_PROGRESS) {
            return reported;
        }
        answer_what_is_awaited(router, engine, row).await;
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: {:?} never left an in-progress status; last was {reported:?}",
            row.stack
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Every event of a stack, OLDEST FIRST, read page by page exactly as a client following a
/// deployment reads it: the response reports them "in reverse chronological order", so the
/// whole paged stream is reversed once.
async fn every_event(router: &MultiServiceRouter, stack: &str) -> Vec<Event> {
    let mut oldest_first = every_event_of(router, stack).await;
    oldest_first.reverse();
    oldest_first
}

/// The statuses one logical resource went through, oldest first.
fn statuses_of(events: &[Event], logical_id: &str) -> Vec<String> {
    events
        .iter()
        .filter(|event| event.logical_id == logical_id)
        .map(|event| event.status.clone())
        .collect()
}

/// The TERMINAL records of one logical resource — the pairs a client pairing a removal with
/// the creation it undid reads: each `*_COMPLETE` status with the `PhysicalResourceId` it
/// reports, oldest first.
fn terminal_records(events: &[Event], logical_id: &str) -> Vec<(String, String)> {
    events
        .iter()
        .filter(|event| event.logical_id == logical_id)
        .filter(|event| event.status.ends_with("_COMPLETE"))
        .map(|event| (event.status.clone(), event.physical_id.clone()))
        .collect()
}

#[tokio::test]
async fn a_rolled_back_create_keeps_the_create_events_of_what_it_had_made() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = emulator(case).await;
        deploy(&router, row).await;

        let reached = settled(&router, &engine, row).await;
        assert_eq!(
            reached,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the failed create to roll back, got {reached:?}"
        );

        let events = every_event(&router, row.stack).await;

        // The resource that FAILED the create is reported as failed: that is what makes the
        // rest of the stream the history of a rolled-back create.
        let failed = statuses_of(&events, FAILING);
        assert!(
            failed.contains(&resource_status::CREATE_FAILED.to_string()),
            "case {case:?}: expected {FAILING} to report {}, got {failed:?}",
            resource_status::CREATE_FAILED
        );

        // Every resource the create had FINISHED keeps both halves of its own history: the
        // create it completed, and the removal the rollback then performed — in that order,
        // under one physical id.
        for (logical_id, created) in row.created {
            let went_through = statuses_of(&events, logical_id);
            // What the stream says about this resource, with the instant each record carries:
            // the failure message of every assertion below, since what each one is about is
            // the history itself.
            let stamped: Vec<(String, String)> = events
                .iter()
                .filter(|event| event.logical_id == *logical_id)
                .map(|event| (event.status.clone(), event.timestamp.clone()))
                .collect();
            assert_eq!(
                went_through.first().map(String::as_str),
                Some(resource_status::CREATE_IN_PROGRESS),
                "case {case:?}: expected {logical_id} to open with {}, got {stamped:?}",
                resource_status::CREATE_IN_PROGRESS
            );
            for owed in [
                resource_status::CREATE_COMPLETE,
                resource_status::DELETE_IN_PROGRESS,
                resource_status::DELETE_COMPLETE,
            ] {
                assert!(
                    went_through.iter().any(|status| status == owed),
                    "case {case:?}: expected {logical_id} to report {owed}, got {stamped:?}"
                );
            }
            // ...and its create was reported BEFORE its removal: the rollback appends the
            // removal to what the create had already recorded rather than taking its place.
            let last_create = went_through
                .iter()
                .rposition(|status| status.starts_with("CREATE_"));
            let first_delete = went_through
                .iter()
                .position(|status| status.starts_with("DELETE_"));
            assert!(
                matches!((last_create, first_delete), (Some(created), Some(removed))
                    if created < removed),
                "case {case:?}: expected every create record of {logical_id} to precede its \
                 removal, got {stamped:?}"
            );

            let terminal = terminal_records(&events, logical_id);
            let reported_id = terminal
                .first()
                .map(|(_, physical)| physical.clone())
                .unwrap_or_default();
            assert!(
                !reported_id.is_empty(),
                "case {case:?}: expected {logical_id}'s completed create to report the id it \
                 was created under, got {terminal:?}"
            );
            let expected = vec![
                (
                    resource_status::CREATE_COMPLETE.to_string(),
                    reported_id.clone(),
                ),
                (
                    resource_status::DELETE_COMPLETE.to_string(),
                    reported_id.clone(),
                ),
            ];
            assert_eq!(
                terminal, expected,
                "case {case:?}: expected {logical_id} to be reported created and then deleted \
                 by the rollback, got {terminal:?}"
            );
            // ...and for a custom resource that id is the one its PROVIDER minted, so the
            // create record names the resource that really existed rather than a placeholder.
            if let Created::CustomResource(minted) = created {
                assert_eq!(
                    reported_id, *minted,
                    "case {case:?}: expected {logical_id} to be reported under the id its \
                     provider answered with, got {reported_id:?}"
                );
            }
        }
    }
}
