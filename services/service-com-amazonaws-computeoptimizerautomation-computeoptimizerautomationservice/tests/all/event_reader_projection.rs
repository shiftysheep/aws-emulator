// SPDX-License-Identifier: CC0-1.0

//! Both automation-event readers report one stored event through ONE
//! projection.
//!
//! `GetAutomationEventResponse` declares exactly the members `AutomationEvent`
//! declares
//! (`smithy_query(query="shape",shape="AutomationEvent,GetAutomationEventResponse")`),
//! so `GetAutomationEvent` and `ListAutomationEvents` report the same event the
//! same way: for one stored event, every member either carries the same value in
//! both responses or is reported by neither. These cases drive both readers over
//! one store for a table of events differing in WHICH optional members they
//! hold, so a member projected one way for the listing and another way for the
//! reader fails here.
//!
//! The events are SEEDED through the harness [`crate::automation_events`] owns:
//! an event created through `StartAutomationEvent` needs a stored recommended
//! action, which only Compute Optimizer's analysis produces.

use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::ops::types::EstimatedMonthlySavings;
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state::{
    caller_account_id, StoredEvent,
};

use crate::automation_events::{emulator, now_secs, seed, stored_event};
use crate::automation_rule_lifecycle::{call_ok, member, string_member};

/// The member set both event readers declare, in model order
/// (`smithy_query(query="shape",shape="AutomationEvent,GetAutomationEventResponse")`):
/// no reader may report a member outside it.
const EVENT_MEMBERS: [&str; 15] = [
    "eventId",
    "eventDescription",
    "eventType",
    "eventStatus",
    "eventStatusReason",
    "resourceArn",
    "resourceId",
    "recommendedActionId",
    "accountId",
    "region",
    "ruleId",
    "resourceType",
    "createdTimestamp",
    "completedTimestamp",
    "estimatedMonthlySavings",
];

/// The members the service holds for EVERY event it stores, so both readers
/// always report them: the stored fields that are not optional
/// (`crate::state::StoredEvent`).
const ALWAYS_REPORTED: [&str; 6] = [
    "eventId",
    "eventType",
    "eventStatus",
    "accountId",
    "resourceType",
    "createdTimestamp",
];

/// One `EstimatedMonthlySavings`, as Compute Optimizer's analysis records it on
/// an event.
fn savings(currency: &str, before: f64, after: f64, mode: &str) -> EstimatedMonthlySavings {
    EstimatedMonthlySavings {
        currency: currency.to_string(),
        before_discount_savings: before,
        after_discount_savings: after,
        savings_estimation_mode: mode.to_string(),
    }
}

/// The events this suite seeds, each with the case name that identifies it.
///
/// The rows differ along WHICH optional members the stored event holds — none of
/// them, all of them, and the combinations a real run leaves behind (a failure
/// with a reason and no savings, a completed run with savings, a run a rule
/// triggered) — and along the values they carry, because what the two readers
/// must agree about is each member's projection, not one event's contents.
fn projection_cases(base_secs: i64) -> Vec<(&'static str, StoredEvent)> {
    let account = caller_account_id();
    vec![
        (
            "no-optional-member",
            StoredEvent {
                event_description: None,
                event_status_reason: None,
                resource_arn: None,
                resource_id: None,
                recommended_action_id: None,
                region: None,
                rule_id: None,
                completed_timestamp: None,
                estimated_monthly_savings: None,
                ..stored_event(
                    0,
                    &account,
                    "UpgradeEbsVolumeType",
                    "InProgress",
                    base_secs - 5 * 3600,
                )
            },
        ),
        (
            "every-optional-member",
            StoredEvent {
                event_description: Some("every optional member is held".to_string()),
                event_status_reason: Some("The volume type was upgraded.".to_string()),
                resource_arn: Some(
                    "arn:aws:ec2:us-east-1:111111111111:volume/vol-00000001".to_string(),
                ),
                resource_id: Some("vol-00000001".to_string()),
                recommended_action_id: Some("0123456789abcdef".to_string()),
                region: Some("us-east-1".to_string()),
                rule_id: Some("fedcba9876543210".to_string()),
                completed_timestamp: Some(DateTime::from_secs(base_secs - 4 * 3600 + 60)),
                estimated_monthly_savings: Some(savings("USD", 12.5, 9.75, "AfterDiscount")),
                ..stored_event(
                    1,
                    &account,
                    "UpgradeEbsVolumeType",
                    "Complete",
                    base_secs - 4 * 3600,
                )
            },
        ),
        (
            "failed-with-a-reason-and-no-savings",
            StoredEvent {
                event_status_reason: Some("The volume is attached to a running instance.".to_string()),
                resource_arn: None,
                rule_id: Some("00000000000000aA".to_string()),
                completed_timestamp: Some(DateTime::from_secs(base_secs - 3 * 3600 + 120)),
                estimated_monthly_savings: None,
                ..stored_event(
                    2,
                    &account,
                    "SnapshotAndDeleteUnattachedEbsVolume",
                    "Failed",
                    base_secs - 3 * 3600,
                )
            },
        ),
        (
            "rolled-back-with-savings-and-no-description",
            StoredEvent {
                event_description: None,
                resource_arn: Some(
                    "arn:aws:ec2:us-west-2:111111111111:volume/vol-00000003".to_string(),
                ),
                region: Some("us-west-2".to_string()),
                completed_timestamp: Some(DateTime::from_secs(base_secs - 2 * 3600 + 300)),
                estimated_monthly_savings: Some(savings("USD", 0.0, 0.0, "BeforeDiscount")),
                ..stored_event(
                    3,
                    &account,
                    "UpgradeEbsVolumeType",
                    "RollbackComplete",
                    base_secs - 2 * 3600,
                )
            },
        ),
        (
            "cancelled-with-an-action-but-no-rule",
            StoredEvent {
                event_description: Some(String::new()),
                event_status_reason: Some("The request was cancelled.".to_string()),
                recommended_action_id: Some("Zz9876543210abcd".to_string()),
                rule_id: None,
                completed_timestamp: Some(DateTime::from_secs(base_secs - 3600 + 30)),
                estimated_monthly_savings: Some(savings("USD", 100.0, 87.125, "AfterDiscount")),
                ..stored_event(
                    4,
                    &account,
                    "SnapshotAndDeleteUnattachedEbsVolume",
                    "Cancelled",
                    base_secs - 3600,
                )
            },
        ),
    ]
}

/// The events of one `ListAutomationEvents` page, keyed by `eventId`.
fn listed_by_id(body: &Value) -> Vec<(String, Value)> {
    member(body, "automationEvents")
        .as_array()
        .unwrap_or_else(|| panic!("automationEvents must be a list, got {body}"))
        .iter()
        .map(|event| (string_member(event, "eventId"), event.clone()))
        .collect()
}

/// Every member a response carries belongs to the modelled member set, and the
/// members the store holds for every event are present.
fn assert_member_set(reported: &Value, case: &str, reader: &str) {
    let object = reported
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: {reader} must report an object, got {reported}"));
    for name in object.keys() {
        assert!(
            EVENT_MEMBERS.contains(&name.as_str()),
            "case {case:?}: {reader} reports {name:?}, which the event shape does not declare, in \
             {reported}"
        );
    }
    for name in ALWAYS_REPORTED {
        assert!(
            object.contains_key(name),
            "case {case:?}: {reader} must report {name} for every stored event, got {reported}"
        );
    }
}

/// `GetAutomationEvent` and `ListAutomationEvents` report one stored event
/// identically: member for member, including the members neither reports.
#[tokio::test]
async fn both_event_readers_report_one_stored_event_identically() {
    let (router, engine) = emulator();
    let cases = projection_cases(now_secs());
    let events: Vec<StoredEvent> = cases.iter().map(|(_, event)| event.clone()).collect();
    seed(&engine, &events);

    // One page over the whole fixture: the listing's projection of every seeded
    // event at one instant.
    let listed = call_ok(
        &router,
        "ListAutomationEvents",
        &json!({"maxResults": 100}),
        "listing",
    )
    .await;
    let listing = listed_by_id(&listed);
    assert_eq!(
        listing.len(),
        cases.len(),
        "the listing must report every seeded event, got {listed}"
    );

    for (case, event) in &cases {
        let listed_event = listing
            .iter()
            .find(|(event_id, _)| event_id == &event.event_id)
            .map(|(_, value)| value.clone());
        assert!(
            listed_event.is_some(),
            "case {case:?}: the seeded event {} must be listed, got {listed}",
            event.event_id
        );
        let listed_event = listed_event.unwrap_or(Value::Null);

        let fetched = call_ok(
            &router,
            "GetAutomationEvent",
            &json!({"eventId": &event.event_id}),
            case,
        )
        .await;

        assert_member_set(&listed_event, case, "ListAutomationEvents");
        assert_member_set(&fetched, case, "GetAutomationEvent");
        assert_eq!(
            fetched, listed_event,
            "case {case:?}: both readers report one stored event through the same projection, so \
             GetAutomationEvent must report {listed_event}, got {fetched}"
        );
    }
}
