// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH steps `ListAutomationEventSteps` reports once an
//! automation event has run more than once.
//!
//! Every case drives the service the way a client does: an awsJson1_0 `POST /`
//! with `X-Amz-Target: ComputeOptimizerAutomationService.<Operation>`,
//! dispatched through the same [`MultiServiceRouter`] the emulator binary
//! mounts. The one thing reached into the store directly is the precondition no
//! wire call of this API establishes within a test that must not wait for a
//! clock: an automation event whose forward run is already over.
//!
//! The rule under test: the listing is a window onto the event's step
//! collection as the store holds it AT CALL TIME — every step any run of the
//! event has performed or has queued, in the order they happened — not a
//! snapshot of the sequence the event was created with. So a run initiated
//! after the event was created (`RollbackAutomationEvent`) extends what this
//! listing reports, at every page size and for a walk resumed by a token minted
//! before that run began.

use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state::{
    self, StoredEvent, StoredStep,
};
use smithy_server_runtime::MultiServiceRouter;

use super::automation_rule_lifecycle::{
    call_ok, emulator_with_engine, member, seed_event, string_member,
};

/// One stored automation event whose forward run is OVER: it is in the terminal
/// success status with every step of that run terminal too, which is the state a
/// started event reaches once the clock has carried it there — seeded, so no
/// case here waits for that span to pass.
///
/// `eventId` and every `stepId` are 16 characters of `[0-9A-Za-z]` (the model's
/// `EventId` and `StepId` patterns), and `resourceType` carries the single value
/// the model's `ResourceType` enum declares.
fn completed_event(index: usize, event_type: &str, forward_step_types: &[&str]) -> StoredEvent {
    let created = DateTime::from(std::time::SystemTime::now()).secs() - 600;
    let steps = forward_step_types
        .iter()
        .enumerate()
        .map(|(position, step_type)| {
            let ran_at = created + i64::try_from(position).expect("a representable step position");
            StoredStep {
                step_id: format!("fw{index}{position:013}"),
                step_type: (*step_type).to_string(),
                step_status: state::STEP_STATUS_COMPLETE.to_string(),
                resource_id: Some(format!("vol-{index:08}")),
                start_timestamp: Some(DateTime::from_secs(ran_at)),
                completed_timestamp: Some(DateTime::from_secs(ran_at + 1)),
                estimated_monthly_savings: None,
            }
        })
        .collect();
    StoredEvent {
        event_id: format!("hst{index:013}"),
        event_description: Some(format!("seeded event {index}")),
        event_type: event_type.to_string(),
        event_status: state::EVENT_STATUS_COMPLETE.to_string(),
        event_status_reason: None,
        resource_arn: None,
        resource_id: Some(format!("vol-{index:08}")),
        recommended_action_id: None,
        account_id: engine::EMULATOR_ACCOUNT_ID.to_string(),
        region: Some("us-east-1".to_string()),
        rule_id: None,
        resource_type: "EbsVolume".to_string(),
        created_timestamp: DateTime::from_secs(created),
        completed_timestamp: Some(DateTime::from_secs(created + 60)),
        estimated_monthly_savings: None,
        steps,
        // The event is already in the status it names, so the clock owes it no
        // transition.
        pending: None,
    }
}

/// One `ListAutomationEventSteps` page: its steps and its `nextToken`.
async fn steps_page(
    router: &MultiServiceRouter,
    body: &Value,
    case: &str,
) -> (Vec<Value>, Option<String>) {
    let listed = call_ok(router, "ListAutomationEventSteps", body, case).await;
    let steps = member(&listed, "automationEventSteps")
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: automationEventSteps must be a list, got {listed}"))
        .clone();
    let token = member(&listed, "nextToken").as_str().map(str::to_string);
    (steps, token)
}

/// Every step the listing reports for `event_id`, walked to the end at
/// `page_size` (the default page when it is `None`).
async fn walk_steps(
    router: &MultiServiceRouter,
    event_id: &str,
    page_size: Option<usize>,
    case: &str,
) -> Vec<Value> {
    let mut walked: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0_usize;
    loop {
        let mut body = json!({"eventId": event_id});
        if let Some(page_size) = page_size {
            body["maxResults"] = json!(page_size);
        }
        if let Some(token) = &token {
            body["nextToken"] = json!(token);
        }
        let (page, next) = steps_page(router, &body, case).await;
        walked.extend(page);
        pages += 1;
        assert!(
            pages <= walked.len() + 1,
            "case {case:?}: the walk must terminate, it has taken {pages} pages for {} steps",
            walked.len()
        );
        match next {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    walked
}

/// The `stepId`s of a reported sequence, in the order reported.
fn step_ids(steps: &[Value]) -> Vec<String> {
    steps
        .iter()
        .map(|step| string_member(step, "stepId"))
        .collect()
}

/// The `stepType`s of a reported sequence, in the order reported.
fn step_types(steps: &[Value]) -> Vec<String> {
    steps
        .iter()
        .map(|step| string_member(step, "stepType"))
        .collect()
}

/// `StepId` is modelled `^[0-9A-Za-z]{16}$`.
fn is_step_id(value: &str) -> bool {
    value.len() == 16 && value.chars().all(|c| c.is_ascii_alphanumeric())
}

/// One row: an event whose forward run is over, and the steps the rollback of
/// that run appends to it.
struct Case {
    case: &'static str,
    event_type: &'static str,
    forward_step_types: &'static [&'static str],
    rollback_step_types: &'static [&'static str],
}

/// The listing reports the event's step collection as the store holds it when
/// the call arrives: a second run of the event (its rollback) extends the
/// reported sequence, the steps of the run that is over are reported unchanged
/// ahead of it, and every page size walks the extended sequence exactly once.
///
/// The table spans the modelled `EventType` values, whose forward sequences
/// differ in length, plus an event type outside that set — whose rollback
/// performs no step, so the listing reports the same sequence as before. The
/// sequences are written out here rather than read from the service:
/// `EventType` is `SnapshotAndDeleteUnattachedEbsVolume | UpgradeEbsVolumeType`
/// and `StepType` is `CreateEbsSnapshot | CreateEbsVolume | DeleteEbsVolume |
/// ModifyEbsVolume` (`smithy_query(query="shape",shape="EventType,StepType")`),
/// an event type's steps are the work its name states, and the rollback's are
/// the work that undoes it — putting a deleted volume back is `CreateEbsVolume`,
/// and undoing a type upgrade modifies the volume again.
#[tokio::test]
async fn the_step_listing_reports_every_run_of_the_event() {
    let cases = [
        Case {
            case: "upgrade",
            event_type: "UpgradeEbsVolumeType",
            forward_step_types: &["ModifyEbsVolume"],
            rollback_step_types: &["ModifyEbsVolume"],
        },
        Case {
            case: "snapshot-delete",
            event_type: "SnapshotAndDeleteUnattachedEbsVolume",
            forward_step_types: &["CreateEbsSnapshot", "DeleteEbsVolume"],
            rollback_step_types: &["CreateEbsVolume"],
        },
        Case {
            case: "unmodelled-event-type",
            event_type: "SomeFutureEventType",
            forward_step_types: &[
                "CreateEbsSnapshot",
                "DeleteEbsVolume",
                "ModifyEbsVolume",
            ],
            rollback_step_types: &[],
        },
    ];

    for (index, row) in cases.iter().enumerate() {
        let case = row.case;
        let (router, engine) = emulator_with_engine();
        let event = completed_event(index, row.event_type, row.forward_step_types);
        seed_event(&engine, &event);

        // Before the second run: the listing reports exactly the steps the
        // forward run performed.
        let before = walk_steps(&router, &event.event_id, None, case).await;
        assert_eq!(
            step_types(&before),
            row.forward_step_types
                .iter()
                .map(|step_type| (*step_type).to_string())
                .collect::<Vec<_>>(),
            "case {case:?}: before a second run the listing reports the forward run's steps, \
             got {before:?}"
        );

        let answer = call_ok(
            &router,
            "RollbackAutomationEvent",
            &json!({"eventId": event.event_id.clone()}),
            case,
        )
        .await;
        assert_eq!(
            string_member(&answer, "eventId"),
            event.event_id,
            "case {case:?}: the rollback runs on the event it names, got {answer}"
        );

        // After it: the same listing reports the whole history of the event —
        // the forward run's steps exactly as before, then the rollback's.
        let after = walk_steps(&router, &event.event_id, None, case).await;
        let expected_types: Vec<String> = row
            .forward_step_types
            .iter()
            .chain(row.rollback_step_types.iter())
            .map(|step_type| (*step_type).to_string())
            .collect();
        assert_eq!(
            step_types(&after),
            expected_types,
            "case {case:?}: the listing must report the forward run's steps and then the \
             rollback's, got {after:?}"
        );
        assert_eq!(
            &after[..before.len()],
            before.as_slice(),
            "case {case:?}: the steps of the run that is over are reported unchanged, \
             got {after:?}"
        );

        let forward_ids = step_ids(&before);
        for (offset, step) in after.iter().skip(before.len()).enumerate() {
            let step_case = format!("{case}-appended-{offset}");
            let step_id = string_member(step, "stepId");
            assert!(
                is_step_id(&step_id),
                "case {step_case:?}: expected a stepId matching ^[0-9A-Za-z]{{16}}$, \
                 got {step_id:?}"
            );
            assert!(
                !forward_ids.contains(&step_id),
                "case {step_case:?}: an appended step is a step of its own, got {step_id:?} \
                 among {forward_ids:?}"
            );
            assert_eq!(
                string_member(step, "eventId"),
                event.event_id,
                "case {step_case:?}: an appended step belongs to the same event, got {step}"
            );
            assert_eq!(
                Some(string_member(step, "resourceId")),
                event.resource_id,
                "case {step_case:?}: an appended step acts on the event's resource, got {step}"
            );
            // The first step of the run in flight is the one it is on, and the
            // rest are queued behind it; once the run's terminal status falls
            // due every step of it is terminal. Which of those a given call
            // observes is the clock's, so the case asserts the set.
            let status = string_member(step, "stepStatus");
            let expected = if offset == 0 {
                vec!["InProgress".to_string(), "Complete".to_string()]
            } else {
                vec![
                    "Ready".to_string(),
                    "InProgress".to_string(),
                    "Complete".to_string(),
                ]
            };
            assert!(
                expected.contains(&status),
                "case {step_case:?}: expected a stepStatus among {expected:?}, got {step}"
            );
        }

        // Every page size walks the extended sequence exactly once, in the
        // order it happened: one step at a time, a size that neither divides
        // nor exceeds it, and more than the event holds.
        let live_ids = step_ids(&after);
        for page_size in [1_usize, 2, 100] {
            let page_case = format!("{case}-page-size-{page_size}");
            let walked = walk_steps(&router, &event.event_id, Some(page_size), &page_case).await;
            assert_eq!(
                step_ids(&walked),
                live_ids,
                "case {page_case:?}: the walk must report every step of every run exactly once, \
                 in the order they happened, got {walked:?}"
            );
        }
    }
}

/// A walk resumed by a token minted BEFORE the second run reports the live
/// remainder of the event's steps, the ones that run appended included: the
/// token names the position a page stopped at in the event's step collection,
/// not a snapshot of the sequence as it stood when the token was issued.
#[tokio::test]
async fn a_token_minted_before_the_rollback_resumes_onto_the_appended_steps() {
    let (router, engine) = emulator_with_engine();
    // Two forward steps, so a page of one stops INSIDE the run that is over and
    // the token names a position the second run later extends past.
    let event = completed_event(
        7,
        "SnapshotAndDeleteUnattachedEbsVolume",
        &["CreateEbsSnapshot", "DeleteEbsVolume"],
    );
    seed_event(&engine, &event);

    let (first_page, token) = steps_page(
        &router,
        &json!({"eventId": event.event_id.clone(), "maxResults": 1}),
        "first-page",
    )
    .await;
    assert_eq!(
        step_ids(&first_page),
        vec![event.steps[0].step_id.clone()],
        "case \"first-page\": a page of one reports the first step of the sequence, \
         got {first_page:?}"
    );
    let token = token.expect("a walk with a step still to come carries a token");

    call_ok(
        &router,
        "RollbackAutomationEvent",
        &json!({"eventId": event.event_id.clone()}),
        "rollback",
    )
    .await;

    let live_ids = step_ids(&walk_steps(&router, &event.event_id, None, "live").await);
    assert_eq!(
        live_ids.len(),
        3,
        "case \"live\": the rollback of a snapshot-and-delete appends one step to the two the \
         automation performed, got {live_ids:?}"
    );

    let (resumed, next) = steps_page(
        &router,
        &json!({"eventId": event.event_id.clone(), "nextToken": token}),
        "resumed",
    )
    .await;
    assert_eq!(
        step_ids(&resumed),
        live_ids[1..].to_vec(),
        "case \"resumed\": a token minted before the rollback must resume onto the live \
         remainder of the event's steps, got {resumed:?}"
    );
    assert!(
        next.is_none(),
        "case \"resumed\": the page that reaches the end of the sequence carries no token, \
         got {next:?}"
    );
}
