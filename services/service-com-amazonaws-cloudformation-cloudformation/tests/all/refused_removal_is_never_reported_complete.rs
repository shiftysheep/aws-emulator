// SPDX-License-Identifier: CC0-1.0

//! What a stack's EVENT STREAM reports for a removal it accepted and that has not been carried
//! out.
//!
//! RULE under test: **a resource's terminal event for an operation is recorded only once
//! whoever was asked has carried the work out, so a removal CloudFormation accepted and holds a
//! wait for reports `DELETE_IN_PROGRESS` for as long as that answer is outstanding — however
//! long the operation's own walk took — and the answer is what decides the terminal event:
//! `DELETE_COMPLETE` for a removal that happened, `DELETE_FAILED` for one that did not, never
//! both.** For a `Custom::` resource the one asked is the PROVIDER its `ServiceToken` names,
//! which answers at the pre-signed `ResponseURL` with `Status: SUCCESS` or `Status: FAILED`.
//!
//! Why it matters: a client tearing a stack down reads `DescribeStackEvents` to learn what was
//! released. A stream that reports a resource `DELETE_COMPLETE` while its provider is still
//! deciding tells that client the resource is gone when it is not, so its rollback and teardown
//! logic acts on a resource that is still there.
//!
//! Every observation is one a client makes, over CloudFormation's own awsQuery wire, with the
//! provider's answer as the plain unsigned `PUT` to the published `ResponseURL` a provider
//! really makes. The one thing done to the store directly is reaching the instant the
//! operation's own walk had elapsed ([`age_the_walk`]) — the span is this service's own clock,
//! so it is moved rather than waited out.
//!
//! The rows differ along what the rule generalises over: what the provider answers the `Delete`
//! with (`FAILED` stating its own reason, `FAILED` stating none, and `SUCCESS`), which terminal
//! event that answer owes, and how the custom resource's type is spelled (the author's own
//! `Custom::<Name>` namespace and the generic `AWS::CloudFormation::CustomResource`).

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use service_com_amazonaws_cloudformation_cloudformation::state::{
    resource_status, STATUS_TRANSITION_DELAY,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_resource_providers::{
    awaited_request_of_type, emulator, put_response, template, POLL_ATTEMPTS, POLL_INTERVAL,
};
use crate::harness::{call, create_stack, member, store, xml_blocks, xml_text, REGION};

/// The logical id the shared template declares its custom resource under.
const THING: &str = "Thing";

/// The suffix every status a stack operation in flight carries ends in.
const IN_PROGRESS: &str = "_IN_PROGRESS";

/// The request types the provider is sent, as the request document spells them.
const CREATE_REQUEST: &str = "Create";
const DELETE_REQUEST: &str = "Delete";

/// The `PhysicalResourceId` every provider here mints for the resource it creates.
const MINTED: &str = "thing-instance-1";

/// How far into the past one row moves the operation's walk: past the span every stack
/// operation's own walk is laid out inside (`state::STATUS_TRANSITION_DELAY`), so the instant
/// the walk had computed for the removal's end has gone by while the provider's answer is still
/// outstanding. Nothing sleeps for it.
fn past_the_walk() -> Duration {
    STATUS_TRANSITION_DELAY * 4
}

/// One row: what the provider answers the `Delete` with, and the terminal event that answer
/// owes the resource.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The custom resource's `Type`.
    resource_type: &'static str,
    /// Whether the provider carries the `Delete` out.
    carries_the_delete_out: bool,
    /// The `Reason` it states for a `Delete` it refuses, where it states one.
    reason: Option<&'static str>,
    /// The ONE terminal event the resource's stream must carry for the removal.
    terminal: &'static str,
    /// The terminal event it must NOT carry: the other outcome of the same removal.
    never: &'static str,
}

const ROWS: &[Row] = &[
    // The recorded case: the provider says it cannot release what it holds, so the removal did
    // not happen and nothing may report it complete.
    Row {
        case: "a provider that answers the Delete FAILED, stating its own reason",
        stack: "refused-removal-answered",
        resource_type: "Custom::Provisioner",
        carries_the_delete_out: false,
        reason: Some("the provisioner could not release what it holds"),
        terminal: resource_status::DELETE_FAILED,
        never: resource_status::DELETE_COMPLETE,
    },
    // The same refusal stating no reason at all, on the generic spelling of the type: what
    // decides the terminal event is the `Status`, not whether a message came with it.
    Row {
        case: "a provider that answers the Delete FAILED, stating no reason",
        stack: "refused-removal-unreasoned",
        resource_type: "AWS::CloudFormation::CustomResource",
        carries_the_delete_out: false,
        reason: None,
        terminal: resource_status::DELETE_FAILED,
        never: resource_status::DELETE_COMPLETE,
    },
    // The complement, which is what says the rule is about the ANSWER and not about every
    // removal a provider is sent: a `Delete` the provider carries out is reported complete and
    // nothing about it is reported as failed.
    Row {
        case: "a provider that carries the Delete out",
        stack: "refused-removal-carried-out",
        resource_type: "Custom::Provisioner",
        carries_the_delete_out: true,
        reason: None,
        terminal: resource_status::DELETE_COMPLETE,
        never: resource_status::DELETE_FAILED,
    },
];

/// Move the operation in flight — and the walk over the stack's resources it is laid out as —
/// `by` further into the past, so every instant that walk computed has been reached.
///
/// The instants are this service's OWN clock (`state::timeline`), so a suite that needs the
/// walk's span to have elapsed moves it rather than sleeping it out: what is under test is what
/// the stream reports once the walk's own span has gone by with the provider's answer still
/// outstanding.
fn age_the_walk(engine: &Arc<engine::InMemoryEngine>, stack_name: &str, by: Duration) {
    let held = store(engine);
    let mut locked = held.lock();
    let Some(stack) = locked.resolve_mut(REGION, stack_name) else {
        return;
    };
    if let Some(pending) = stack.pending.as_mut() {
        pending.started_at -= by;
    }
    if let Some(walk) = stack.resource_timeline.as_mut() {
        walk.started_at -= by;
    }
}

/// Answer the provider request of `request_type` the stack is waiting for, where one is
/// outstanding, and answer whether anything was answered.
///
/// `succeeds` is what the provider does with it, and `reason` the message a refusal states.
async fn answer_request(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    stack: &str,
    request_type: &str,
    succeeds: bool,
    reason: Option<&str>,
) -> bool {
    let Some((stack_id, request, _)) = awaited_request_of_type(engine, stack, THING, request_type)
    else {
        return false;
    };
    let physical_resource_id = request
        .physical_resource_id
        .clone()
        .unwrap_or_else(|| MINTED.to_string());
    let mut document = json!({
        "Status": if succeeds { "SUCCESS" } else { "FAILED" },
        "PhysicalResourceId": physical_resource_id,
    });
    if let Some(reason) = reason {
        document["Reason"] = json!(reason);
    }
    put_response(
        router,
        engine,
        &stack_id,
        THING,
        &request.request_id,
        &document,
    )
    .await;
    true
}

/// `DescribeStacks` for one stack by its own id, which is the spelling a stack answers to once
/// its deletion has gone through ("Deleted stacks: You must specify the unique stack ID").
async fn stack_status(router: &MultiServiceRouter, case: &str, stack_id: &str) -> String {
    let (status, body) = call(router, "DescribeStacks", &[member("StackName", stack_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeStacks to answer for the stack's own id, got {status} \
         with {body}"
    );
    xml_text(&body, "StackStatus").unwrap_or_default()
}

/// Poll the stack until it leaves every `*_IN_PROGRESS` status, answering the `Create` on the
/// way, and answer the status it settled in.
async fn settled_create(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
    stack_id: &str,
) -> String {
    let mut last = String::new();
    for _ in 0..POLL_ATTEMPTS {
        last = stack_status(router, row.case, stack_id).await;
        if !last.is_empty() && !last.ends_with(IN_PROGRESS) {
            return last;
        }
        answer_request(router, engine, row.stack, CREATE_REQUEST, true, None).await;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case {:?}: {:?} never left an in-progress status; last was {last:?}",
        row.case, row.stack
    );
}

/// Poll until the stack is waiting for an answer to a `Delete` about the custom resource —
/// which is the state the rule is about: the removal accepted, nothing answered yet.
async fn awaiting_the_delete(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
    stack_id: &str,
) {
    for _ in 0..POLL_ATTEMPTS {
        if awaited_request_of_type(engine, row.stack, THING, DELETE_REQUEST).is_some() {
            return;
        }
        stack_status(router, row.case, stack_id).await;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case {:?}: expected the provider to have been sent a Delete about {THING}",
        row.case
    );
}

/// Poll the stack until the deletion leaves every `*_IN_PROGRESS` status, answering the
/// `Delete` as the row's provider does.
async fn settled_deletion(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
    stack_id: &str,
) -> String {
    let mut last = String::new();
    for _ in 0..POLL_ATTEMPTS {
        last = stack_status(router, row.case, stack_id).await;
        if !last.is_empty() && !last.ends_with(IN_PROGRESS) {
            return last;
        }
        answer_request(
            router,
            engine,
            row.stack,
            DELETE_REQUEST,
            row.carries_the_delete_out,
            row.reason,
        )
        .await;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case {:?}: {:?} never left an in-progress status; last was {last:?}",
        row.case, row.stack
    );
}

/// Every status the stack recorded for `THING`, oldest first — the per-resource account a
/// client cleaning up after a teardown reads.
async fn resource_statuses(router: &MultiServiceRouter, case: &str, stack_id: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        "DescribeStackEvents",
        &[member("StackName", stack_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeStackEvents to answer, got {status} with {body}"
    );
    let mut statuses: Vec<String> = xml_blocks(&body, "member")
        .iter()
        .filter(|entry| xml_text(entry, "LogicalResourceId").as_deref() == Some(THING))
        .filter_map(|entry| xml_text(entry, "ResourceStatus"))
        .collect();
    // "Returns all stack related events … with the most recently added events appearing
    // first", so the account a client reads in the order things happened is the reverse.
    statuses.reverse();
    statuses
}

#[tokio::test]
async fn a_removal_is_reported_by_the_answer_it_got_and_never_by_both_outcomes() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = emulator(case).await;
        let (status, created) = create_stack(
            &router,
            row.stack,
            &template(row.resource_type, "v1", &[]),
            &[],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateStack to be accepted, got {status} with {created}"
        );
        let stack_id = xml_text(&created, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: expected CreateStack to answer a StackId"));

        let reached = settled_create(&router, &engine, row, &stack_id).await;
        assert_eq!(
            reached, "CREATE_COMPLETE",
            "case {case:?}: expected the create its provider answered to complete, got \
             {reached:?}"
        );

        let (deleted, body) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            deleted, 200,
            "case {case:?}: expected DeleteStack to be accepted, got {deleted} with {body}"
        );

        // The removal is ACCEPTED and nothing has answered it: the walk is moved past its own
        // span and the stack is read, so every instant that walk computed has been reached
        // while the provider's answer is still outstanding. The resource is reported as being
        // removed and NOTHING reports its removal as finished.
        awaiting_the_delete(&router, &engine, row, &stack_id).await;
        age_the_walk(&engine, row.stack, past_the_walk());
        stack_status(&router, case, &stack_id).await;
        let outstanding = resource_statuses(&router, case, &stack_id).await;
        assert_eq!(
            outstanding.last().map(String::as_str),
            Some(resource_status::DELETE_IN_PROGRESS),
            "case {case:?}: expected a removal nothing has answered to report only that it is \
             under way, got {outstanding:?}"
        );

        settled_deletion(&router, &engine, row, &stack_id).await;

        // ...and once the provider has answered, the resource's stream carries exactly the one
        // terminal event that answer owes — never the other outcome of the same removal, at any
        // point in the stream.
        let statuses = resource_statuses(&router, case, &stack_id).await;
        assert!(
            statuses.contains(&resource_status::DELETE_IN_PROGRESS.to_string()),
            "case {case:?}: expected the removal to be reported as opened, got {statuses:?}"
        );
        assert!(
            statuses.contains(&row.terminal.to_string()),
            "case {case:?}: expected the removal to report {:?}, got {statuses:?}",
            row.terminal
        );
        assert!(
            !statuses.contains(&row.never.to_string()),
            "case {case:?}: expected the removal never to report {:?}, got {statuses:?}",
            row.never
        );
    }
}
