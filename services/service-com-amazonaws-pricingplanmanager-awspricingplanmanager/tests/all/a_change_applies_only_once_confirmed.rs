// SPDX-License-Identifier: CC0-1.0

//! A scheduled change takes effect only once it has been confirmed.
//!
//! `ScheduledChange$effectiveDate` is "populated after the change is confirmed by the billing
//! system" (`smithy_query(query="shape", shape="ScheduledChange")`), so the confirmation is
//! what dates a pending change — and a change that has not been confirmed has not taken
//! effect either: the instant the store applies a change at is never earlier than the instant
//! its confirmation is due, however near the scheduling call lands to the end of the billing
//! period the change takes effect at. Until that confirmation has arrived the subscription
//! still reports the plan it is on and still carries the change, whatever the clock has
//! reached.
//!
//! The rows place the instant the store applies the change at in the PAST while the
//! confirmation is still ahead — the state a change scheduled in the closing seconds of a
//! billing period would otherwise be stored in — and span both modelled `ScheduledChangeType`
//! values, both operations that attach one, plan families, tiers, resource counts and how
//! far past the application instant is. `state.rs` covers the same rule over the instants
//! the scheduling call itself computes.

use std::sync::Arc;

use aws_smithy_types::DateTime;
use serde_json::{json, Value};

use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::state::now as state_now;

use super::scheduled_change_confirmation::{pending_change, place_change_instants};
use super::subscription_wire_form::{call, create, create_body, router_on};

/// How far past the clock the confirmation of a row's change is held, so it cannot arrive
/// while the row is running however slow the host is.
const CONFIRMATION_HELD_OFF_SECONDS: i64 = 365 * 24 * 60 * 60;

/// One row: the subscription it schedules a change on, which change that is, and how long
/// ago the store was due to apply it.
struct Row {
    label: &'static str,
    family: &'static str,
    tier: &'static str,
    resources: usize,
    /// The tier to move to, which makes the row a `DOWNGRADE`; `None` cancels instead, which
    /// makes it a `CANCELLATION`.
    downgrade_to: Option<&'static str>,
    /// How far in the past the instant the store applies the change at is placed.
    due_seconds_ago: i64,
}

impl Row {
    /// The modelled `ScheduledChangeType` this row's change carries.
    fn change_type(&self) -> &'static str {
        if self.downgrade_to.is_some() {
            "DOWNGRADE"
        } else {
            "CANCELLATION"
        }
    }

    /// The request that attaches this row's pending change to `arn`.
    fn request(&self, arn: &str) -> (&'static str, Value) {
        match self.downgrade_to {
            Some(target) => (
                "UpdateSubscription",
                json!({"arn": arn, "planTier": target}),
            ),
            None => ("CancelSubscription", json!({"arn": arn})),
        }
    }
}

const ROWS: &[Row] = &[
    Row {
        label: "downgrade to the bottom of the ladder, due a second ago",
        family: "CloudFront",
        tier: "PREMIUM",
        resources: 2,
        downgrade_to: Some("FREE"),
        due_seconds_ago: 1,
    },
    Row {
        label: "downgrade one step, due an hour ago",
        family: "Route53",
        tier: "BUSINESS",
        resources: 3,
        downgrade_to: Some("PRO"),
        due_seconds_ago: 60 * 60,
    },
    Row {
        label: "downgrade a top-tier CloudFront plan, due a month ago",
        family: "CloudFront",
        tier: "PREMIUM",
        resources: 5,
        downgrade_to: Some("PRO"),
        due_seconds_ago: 31 * 24 * 60 * 60,
    },
    Row {
        label: "cancel a paid CloudFront subscription, due a second ago",
        family: "CloudFront",
        tier: "PRO",
        resources: 2,
        downgrade_to: None,
        due_seconds_ago: 1,
    },
    Row {
        label: "cancel a free Route53 subscription, due a day ago",
        family: "Route53",
        tier: "FREE",
        resources: 4,
        downgrade_to: None,
        due_seconds_ago: 24 * 60 * 60,
    },
];

/// A change whose application instant has passed while its confirmation has not arrived is
/// NOT applied: the subscription reports the plan it is on and still carries the change,
/// undated. Once the confirmation falls due the same read applies it.
#[tokio::test]
async fn a_change_is_not_applied_until_it_has_been_confirmed() {
    for row in ROWS {
        let label = row.label;
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(Arc::clone(&engine));
        let created = create(
            &router,
            create_body(row.family, row.tier, row.resources, None, Some("IMMEDIATE")),
        )
        .await;
        let arn = created.string("arn");
        let status = created.string("status");
        let etag = created.require_etag(label);

        let (operation, body) = row.request(&arn);
        let scheduled = call(&router, operation, body, Some(&etag)).await;
        assert_eq!(
            scheduled.status, 200,
            "case {label}: {operation} must schedule the change, got {} {:?}",
            scheduled.status, scheduled.body
        );
        let token = scheduled.require_etag(label);

        // The state a change scheduled within one confirmation span of the end of its
        // billing period would stand in: the store is past the instant it applies the change
        // at, and the confirmation the change waits for has not arrived.
        let due = DateTime::from_secs(state_now().secs() - row.due_seconds_ago);
        let unreachable = DateTime::from_secs(state_now().secs() + CONFIRMATION_HELD_OFF_SECONDS);
        place_change_instants(&engine, &arn, label, |change| {
            change.due_at = due;
            change.confirm_at = unreachable;
        });

        let read = call(&router, "GetSubscription", json!({"arn": arn.clone()}), None).await;
        assert_eq!(
            read.status, 200,
            "case {label}: the subscription is still there, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.string("planTier"),
            row.tier,
            "case {label}: an unconfirmed change has not taken effect, got {:?}",
            read.body
        );
        assert_eq!(
            read.string("status"),
            status,
            "case {label}: the subscription keeps its status until the change takes effect, \
             got {:?}",
            read.body
        );
        let still_pending = pending_change(&read.body)
            .unwrap_or_else(|| panic!("case {label}: no scheduledChange in {:?}", read.body));
        assert_eq!(
            still_pending["changeType"],
            json!(row.change_type()),
            "case {label}: unexpected changeType in {still_pending:?}"
        );
        assert!(
            still_pending
                .get("effectiveDate")
                .is_none_or(Value::is_null),
            "case {label}: an unconfirmed change carries no effectiveDate, got \
             {still_pending:?}"
        );
        assert_eq!(
            read.require_etag(label),
            token,
            "case {label}: reading an unapplied change must not move the ETag"
        );

        // The confirmation arrives; the very next read applies the change the store was
        // already past the instant of.
        let confirmed_at = DateTime::from_secs(state_now().secs() - 1);
        place_change_instants(&engine, &arn, label, |change| {
            change.confirm_at = confirmed_at;
        });
        let applied = call(&router, "GetSubscription", json!({"arn": arn.clone()}), None).await;
        match row.downgrade_to {
            Some(target) => {
                assert_eq!(
                    applied.status, 200,
                    "case {label}: a downgraded subscription is still readable, got {} {:?}",
                    applied.status, applied.body
                );
                assert_eq!(
                    applied.string("planTier"),
                    target,
                    "case {label}: the confirmed downgrade must have taken effect, got {:?}",
                    applied.body
                );
                assert!(
                    pending_change(&applied.body).is_none(),
                    "case {label}: an applied change is no longer pending, got {:?}",
                    applied.body
                );
            }
            None => {
                assert_eq!(
                    (applied.status, applied.error_code.as_deref()),
                    (404, Some("ResourceNotFoundException")),
                    "case {label}: the confirmed cancellation must have ended the \
                     subscription, got {} {:?}",
                    applied.status,
                    applied.body
                );
            }
        }
    }
}
