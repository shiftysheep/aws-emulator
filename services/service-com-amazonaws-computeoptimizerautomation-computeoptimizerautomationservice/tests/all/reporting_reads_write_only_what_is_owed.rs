// SPDX-License-Identifier: CC0-1.0

//! What a REPORTING operation of this service writes, which is what its handler's
//! module doc has to say it writes.
//!
//! RULE: a reporting operation computes its answer from what the store holds and
//! writes only what that store already owed at the instant it observes it — the
//! stored organization enrollment configurations brought up to date with the
//! organization and the opt-ins as they stand, and the event status transitions
//! that have fallen due — each of them owed whether or not anybody called, each a
//! function of the stored records alone, and each idempotent; a reporting
//! operation that owes neither writes nothing at all. So every reporting call
//! leaves the next caller exactly what it read itself, and nothing is advanced
//! BECAUSE something was read.
//!
//! The rows span what the rule generalises over: every reporting operation of
//! this service that observes the organization (the event listing, the enrollment
//! reader, the organizational-unit listing, both rule previews and the
//! recommended-action summaries), beside the two readers that observe nothing and
//! so really do write nothing — the stored-configuration listing and the tag
//! reader — and, for the second write the event listing performs, a transition
//! the clock has already made due against one it has not.
//!
//! Where each account sits and what it opted in to are PRECONDITIONS written where
//! the services that own them write them, because the Organizations operations
//! that place an account under a node are not implemented yet; everything the rule
//! is asserted on is driven over this service's own wire, and what the store holds
//! afterwards is read out of the store itself, because a write a reader makes is
//! not visible in its own answer.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state::{
    self, PendingTransition, StoredEvent,
};

use super::automation_events::stored_event;
use super::automation_rule_lifecycle::{call_ok, create_rule, emulator_with_engine, seed_event};
use super::organization_configuration_enables_automation::{
    organizational_unit_target, put, stored_action_ids, ANY_ALLOWED,
};
use super::organization_configuration_opt_in_restriction::seed_compute_optimizer_opt_in;
use super::organization_configuration_reaches_accounts_that_join_later::{
    emulator_without_the_joiner, join_organization, whole_inventory, JOINS_LATER,
};

/// Both `RecommendedActionType` values, from
/// `smithy_query(query="shape",shape="RecommendedActionType")`: a preview naming
/// them selects over the whole of an account's inventory.
const RECOMMENDED_ACTION_TYPES: [&str; 2] =
    ["UpgradeEbsVolumeType", "SnapshotAndDeleteUnattachedEbsVolume"];

/// One row of the reporting table: the case name, the operation, the request
/// (built from the ARN of the rule the fixture created, for the one row that
/// names a resource), and whether this operation observes the organization and so
/// owes the enabling write.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: fn(&str) -> Value,
    observes_the_organization: bool,
}

/// A preview request for the calling account's own rule type: `organizationScope`
/// is documented as not to be specified for `AccountRule`, so this names none.
fn account_rule_preview() -> Value {
    json!({
        "ruleType": "AccountRule",
        "recommendedActionTypes": RECOMMENDED_ACTION_TYPES,
    })
}

/// Every reporting operation of this service, with the two that observe nothing
/// as the standing control.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "list-automation-events",
            operation: "ListAutomationEvents",
            request: |_| json!({}),
            observes_the_organization: true,
        },
        Row {
            case: "get-enrollment-configuration",
            operation: "GetEnrollmentConfiguration",
            request: |_| json!({}),
            observes_the_organization: true,
        },
        Row {
            case: "list-organizational-units",
            operation: "ListOrganizationalUnits",
            request: |_| json!({}),
            observes_the_organization: true,
        },
        Row {
            case: "list-automation-rule-preview",
            operation: "ListAutomationRulePreview",
            request: |_| account_rule_preview(),
            observes_the_organization: true,
        },
        Row {
            case: "list-automation-rule-preview-summaries",
            operation: "ListAutomationRulePreviewSummaries",
            request: |_| account_rule_preview(),
            observes_the_organization: true,
        },
        Row {
            case: "list-recommended-action-summaries",
            operation: "ListRecommendedActionSummaries",
            request: |_| json!({}),
            observes_the_organization: true,
        },
        Row {
            // Reports the stored configurations themselves and resolves nothing
            // through the organization: it owes no write.
            case: "list-organization-enrollment-configurations",
            operation: "ListOrganizationEnrollmentConfigurations",
            request: |_| json!({}),
            observes_the_organization: false,
        },
        Row {
            // Reports one rule's tag list: nothing in the organization, and no
            // automation event, bears on it.
            case: "list-tags-for-resource",
            operation: "ListTagsForResource",
            request: |rule_arn| json!({"resourceArn": rule_arn}),
            observes_the_organization: false,
        },
    ]
}

/// Everything this service's store holds that a reporting call could change, as
/// one comparable text: the enrollment of every account it knows, in ascending
/// account id, the stored organization enrollment configurations, the
/// recommended-action inventory and every stored automation event, each in the
/// store's own order.
///
/// Formatted rather than compared field by field so a write anywhere in the store
/// — a status, a rule mode, an update instant, an appended step — shows in the
/// assertion's own message.
fn store_snapshot(engine: &Arc<engine::InMemoryEngine>) -> String {
    let handle = state::service_state(&**engine).expect("the engine bears this service's state");
    let guard = handle.lock();
    let mut enrollments: Vec<String> = guard
        .enrollments
        .iter()
        .map(|(account_id, enrollment)| format!("{account_id}={enrollment:?}"))
        .collect();
    enrollments.sort();
    let actions: Vec<String> = guard
        .recommended_actions
        .iter_in_order()
        .map(|action| format!("{action:?}"))
        .collect();
    let events: Vec<String> = guard
        .events
        .iter_in_order()
        .map(|event| format!("{event:?}"))
        .collect();
    format!(
        "enrollments={enrollments:?} configurations={:?} actions={actions:?} events={events:?}",
        guard.organization_enrollment_configurations
    )
}

/// The status the STORE holds for `event_id`, read without going through a
/// handler, because the write a reader makes is not visible in its own answer.
fn stored_status(engine: &Arc<engine::InMemoryEngine>, event_id: &str) -> String {
    let handle = state::service_state(&**engine).expect("the engine bears this service's state");
    let guard = handle.lock();
    guard
        .events
        .get(event_id)
        .map(|event| event.event_status.clone())
        .unwrap_or_else(|| panic!("the fixture seeded the event {event_id}"))
}

/// One stored event of the calling account, mid-run, with the completion the
/// clock owes it falling due at `due`.
///
/// Its steps are built where `StartAutomationEvent` builds them, so the run a
/// listing settles is the one a real start would have stored.
fn running_event(index: usize, due: SystemTime) -> StoredEvent {
    let created = DateTime::from(SystemTime::now());
    let stored = stored_event(
        index,
        &state::caller_account_id(),
        state::EVENT_TYPE_UPGRADE_EBS_VOLUME_TYPE,
        state::EVENT_STATUS_IN_PROGRESS,
        created.secs(),
    );
    let steps = state::steps_for_started_event(
        &stored.event_id,
        &stored.event_type,
        stored.resource_id.as_deref(),
        None,
        created,
    );
    StoredEvent {
        created_timestamp: created,
        steps,
        pending: Some(PendingTransition {
            due,
            terminal_status: state::EVENT_STATUS_COMPLETE.to_string(),
            first_step: 0,
        }),
        ..stored
    }
}

/// Every reporting operation that observes the organization materialises the
/// enabling a stored configuration already owed an account whose eligibility
/// arrived after the put — and changes nothing else: a second identical call
/// leaves the store byte for byte as the first did. The two readers that observe
/// nothing leave that owed enabling to whoever observes next, which is what their
/// own headers claim.
#[tokio::test]
async fn a_reporting_call_makes_the_owed_write_and_no_other() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        // One store per row, so each row is judged on its own calls.
        let (router, engine, organization) = emulator_without_the_joiner();
        // The one resource a row's request can name, created BEFORE the account
        // joins: creating it observes the organization as it stands then, which
        // is an organization the watched account is no part of.
        let (rule_arn, _revision) = create_rule(
            &router,
            &format!("owed-writes-{index}"),
            "Active",
            &json!([]),
            case,
        )
        .await;

        put(
            &router,
            &organizational_unit_target(&organization.root),
            ANY_ALLOWED,
            case,
        )
        .await;
        join_organization(&engine, JOINS_LATER, &organization.root);
        seed_compute_optimizer_opt_in(&engine, JOINS_LATER);

        // The enabling the stored configuration owes the joined account is due
        // from here on, and nothing has observed the organization since: the put
        // could not have performed it, because the account was neither affected
        // nor opted in when it arrived.
        let before = stored_action_ids(&engine, JOINS_LATER);
        assert!(
            before.is_empty(),
            "case {case:?}: expected no analysed action for {JOINS_LATER} before the reporting \
             call, got {before:?}"
        );

        call_ok(&router, row.operation, &(row.request)(&rule_arn), case).await;

        let after = stored_action_ids(&engine, JOINS_LATER);
        if row.observes_the_organization {
            assert_eq!(
                after,
                whole_inventory(JOINS_LATER),
                "case {case:?}: {} observes the organization, so it materialises the enabling the \
                 stored configuration already owed {JOINS_LATER}, got {after:?}",
                row.operation
            );
        } else {
            assert!(
                after.is_empty(),
                "case {case:?}: {} observes nothing and writes nothing, so the owed enabling is \
                 left to whoever observes next, got {after:?}",
                row.operation
            );
        }

        // And nothing beyond what was owed: with the store already brought up to
        // date, an identical second call changes none of it — no status moves, no
        // instant is restamped, no entry is added.
        let settled = store_snapshot(&engine);
        call_ok(&router, row.operation, &(row.request)(&rule_arn), case).await;
        let again = store_snapshot(&engine);
        assert_eq!(
            again, settled,
            "case {case:?}: a reporting call writes only what was already owed, so {} must leave \
             the store exactly as the call before it did",
            row.operation
        );
    }
}

/// The second write the event listing performs: it settles the status transitions
/// the clock has already made due, and only those.
///
/// Both rows live in ONE store, so a single listing is judged on both at once: the
/// run whose completion fell due before the call is settled in the store, while
/// the run whose completion is still ahead is left exactly where it was. Neither
/// the listing's answer nor any later reader can tell them apart unless the write
/// really happened, so the store itself is read.
#[tokio::test]
async fn the_event_listing_settles_the_due_transition_and_leaves_the_rest() {
    let case = "one-listing-over-a-due-run-and-a-running-one";
    let (router, engine) = emulator_with_engine();

    // Due before the call: the completion was owed at an instant already past.
    let due = running_event(
        1,
        SystemTime::now()
            .checked_sub(Duration::from_secs(1))
            .expect("an instant after the epoch"),
    );
    // Due far enough ahead that the whole case runs well inside it: this row is
    // about a completion the clock does not owe yet, not about how long the case
    // takes.
    let still_running = running_event(2, SystemTime::now() + state::EVENT_SETTLEMENT_DELAY * 120);
    seed_event(&engine, &due);
    seed_event(&engine, &still_running);

    for event in [&due, &still_running] {
        assert_eq!(
            stored_status(&engine, &event.event_id),
            state::EVENT_STATUS_IN_PROGRESS,
            "case {case:?}: the fixture stored {} mid-run",
            event.event_id
        );
    }

    call_ok(&router, "ListAutomationEvents", &json!({}), case).await;

    assert_eq!(
        stored_status(&engine, &due.event_id),
        state::EVENT_STATUS_COMPLETE,
        "case {case:?}: the listing materialises the completion the clock already owed {}",
        due.event_id
    );
    assert_eq!(
        stored_status(&engine, &still_running.event_id),
        state::EVENT_STATUS_IN_PROGRESS,
        "case {case:?}: the clock owes {} nothing yet, so the listing leaves it running",
        still_running.event_id
    );

    // The settled run is settled once: listing again writes nothing further.
    let settled = store_snapshot(&engine);
    call_ok(&router, "ListAutomationEvents", &json!({}), case).await;
    assert_eq!(
        store_snapshot(&engine),
        settled,
        "case {case:?}: a second listing owes nothing, so it leaves the store as the first did"
    );
}
