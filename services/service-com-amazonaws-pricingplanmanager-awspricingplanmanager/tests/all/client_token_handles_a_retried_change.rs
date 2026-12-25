// SPDX-License-Identifier: CC0-1.0

//! What the `clientToken` of a call that CHANGES a subscription stands for: the request it
//! was given to, and the answer that request was served.
//!
//! `clientToken` is "a unique, case-sensitive identifier that you provide to ensure the
//! request is handled only once"
//! (`smithy_query(query="doc",shape="ApprovePaidSubscriptionInput",member="clientToken")`,
//! the same sentence on every input of this service that carries the member). Handling a
//! request only once is a promise about a RETRY: a caller whose answer was lost sends the
//! same request again under the same token, and the service answers it with what the first
//! call produced instead of weighing it a second time — the change has already been made,
//! so weighing it again can only refuse it, over the entity tag the first call moved, over
//! the status that call left the record in, or over a record that call ended altogether.
//!
//! Two answers follow, and both are asserted over a table whose rows differ along what the
//! rule generalises over — which operation is retried, whether it takes further input
//! members of its own and whether they are a value, an omission or a resource set, whether
//! the change is applied at once, scheduled, asynchronous or no change at all, and whether
//! the subscription survives the change:
//!
//! 1. the identical request, replayed, is answered with the answer the first call produced
//!    and writes nothing;
//! 2. the same token carrying a DIFFERENT request of that operation is a caller mistake —
//!    the token promised to stand for the first request — so it is the modelled
//!    `ConflictException` (HTTP 409) naming the subscription the token stands for, and
//!    writes nothing.
//!
//! A request that is not a remembered retry is still weighed by the `If-Match` gate, which
//! the second test pins: the token is what makes a retry a retry, not a weakening of the
//! concurrency control.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The HTTP harness and the `CreateSubscription` body builder are
// `subscription_wire_form`'s and `subscription_lifecycle`'s — the ONE harness of this
// crate's integration tests — the resource-ARN forms, the settle poll and the wait for a
// cancelled subscription to be gone are `subscription_lifecycle`'s, holding a pending
// change as it was attached is `scheduled_change_confirmation`'s, and the two refusal
// sentences are owned by the suites that pin them, so this suite adds no second copy of
// any of them.
use super::precondition_failure_is_one_mapping::etag_mismatch_message;
use super::scheduled_change_confirmation::hold_confirmation_off;
use super::subscription_lifecycle::{
    create_body_naming, distribution, hosted_zone, poll_until_absent, poll_until_active, web_acl,
};
use super::subscription_refusal_surface::{CONFLICT_EXCEPTION, TOKEN_PARAMETERS_DIFFER};
use super::subscription_wire_form::{call, create, router_on};

/// The plan family whose resource composition the model documents.
const FAMILY: &str = "CloudFront";

/// A version no subscription of this suite was ever at — the entity tag is a revision
/// count, which starts at one and only ever advances.
const ANOTHER_VERSION: &str = "9999";

/// The change a row retries, and what a DIFFERENT request of the same operation looks like.
enum Mutation {
    /// `ApprovePaidSubscription`: the subscription and the version it is weighed against are
    /// the whole request.
    Approve,
    /// `CancelSubscription`, likewise.
    Cancel,
    /// `CancelSubscriptionChange`, likewise.
    CancelChange,
    /// `UpdateSubscription`: the plan the subscription moves to is part of the request.
    Update {
        plan_tier: &'static str,
        usage_level: Option<&'static str>,
        /// The plan a DIFFERENT request of this operation asks for.
        other_plan_tier: &'static str,
        other_usage_level: Option<&'static str>,
    },
    /// `AssociateResourcesToSubscription`: the resources it names are part of the request.
    Associate { joining: String, other: String },
    /// `DisassociateResourcesFromSubscription`, likewise.
    Disassociate { leaving: String, other: String },
}

impl Mutation {
    /// The operation this change is asked of, and the body asking for it — beside the
    /// `clientToken` the row adds and the `If-Match` it is weighed against.
    fn request(&self, arn: &str) -> (&'static str, Value) {
        match self {
            Self::Approve => ("ApprovePaidSubscription", json!({"arn": arn})),
            Self::Cancel => ("CancelSubscription", json!({"arn": arn})),
            Self::CancelChange => ("CancelSubscriptionChange", json!({"arn": arn})),
            Self::Update {
                plan_tier,
                usage_level,
                ..
            } => (
                "UpdateSubscription",
                update_body(arn, plan_tier, *usage_level),
            ),
            Self::Associate { joining, .. } => (
                "AssociateResourcesToSubscription",
                json!({"arn": arn, "resourceArns": [joining]}),
            ),
            Self::Disassociate { leaving, .. } => (
                "DisassociateResourcesFromSubscription",
                json!({"arn": arn, "resourceArns": [leaving]}),
            ),
        }
    }

    /// A DIFFERENT request of the same operation: `(the body, the version it is weighed
    /// against)`.
    ///
    /// For an operation that takes members of its own, one of those members differs — its
    /// value or whether it is stated at all. For one whose whole request is the
    /// subscription and the version, the VERSION differs: `moved_to` is a version no
    /// request the caller sent under this token was weighed against.
    fn other_request(&self, arn: &str, if_match: &str, moved_to: &str) -> (Value, String) {
        match self {
            Self::Approve | Self::Cancel | Self::CancelChange => {
                (self.request(arn).1, moved_to.to_string())
            }
            Self::Update {
                other_plan_tier,
                other_usage_level,
                ..
            } => (
                update_body(arn, other_plan_tier, *other_usage_level),
                if_match.to_string(),
            ),
            Self::Associate { other, .. } | Self::Disassociate { other, .. } => (
                json!({"arn": arn, "resourceArns": [other]}),
                if_match.to_string(),
            ),
        }
    }
}

/// An `UpdateSubscription` body asking for `plan_tier`, stating `usage_level` only when the
/// request states one.
fn update_body(arn: &str, plan_tier: &str, usage_level: Option<&str>) -> Value {
    let mut body = json!({"arn": arn, "planTier": plan_tier});
    if let Some(level) = usage_level {
        body["usageLevel"] = json!(level);
    }
    body
}

/// What the subscription is once the change has taken effect, which decides what the row
/// waits for before it retries.
enum Outcome {
    /// The record stays, and settles back to `ACTIVE` on the clock.
    Settles,
    /// The record goes away — at once for a subscription that was waiting for approval, on
    /// the clock for an active one whose cancellation was scheduled.
    Absent,
}

/// One row: the subscription to create, the change to make under a `clientToken`, and what
/// the subscription is afterwards.
struct Case {
    label: &'static str,
    tier: &'static str,
    approval: &'static str,
    resources: Vec<String>,
    /// A downgrade to attach before the row's own change, for a row whose operation acts on
    /// a change that is already pending.
    schedule_downgrade_to: Option<&'static str>,
    change: Mutation,
    outcome: Outcome,
}

/// The rows: one per operation that carries the member, plus the second branch of the
/// cancellation (the subscription is deleted outright rather than scheduled), a downgrade
/// (scheduled rather than applied at once) and an update that restates the stored plan, so
/// a retry of a call that wrote NOTHING is covered too.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "approve a subscription held for approval",
            tier: "PRO",
            approval: "MANUAL",
            resources: vec![distribution("E1RETRY"), web_acl("acl-retry-1")],
            schedule_downgrade_to: None,
            change: Mutation::Approve,
            outcome: Outcome::Settles,
        },
        Case {
            label: "cancel a subscription held for approval, which deletes it",
            tier: "PRO",
            approval: "MANUAL",
            resources: vec![distribution("E2RETRY"), web_acl("acl-retry-2")],
            schedule_downgrade_to: None,
            change: Mutation::Cancel,
            outcome: Outcome::Absent,
        },
        Case {
            label: "cancel an active subscription, which schedules the end",
            tier: "PRO",
            approval: "IMMEDIATE",
            resources: vec![distribution("E3RETRY"), web_acl("acl-retry-3")],
            schedule_downgrade_to: None,
            change: Mutation::Cancel,
            outcome: Outcome::Absent,
        },
        Case {
            label: "update onto a higher tier, applied at once",
            tier: "PRO",
            approval: "IMMEDIATE",
            resources: vec![distribution("E4RETRY"), web_acl("acl-retry-4")],
            schedule_downgrade_to: None,
            change: Mutation::Update {
                plan_tier: "PREMIUM",
                usage_level: Some("LEVEL_2"),
                // Differing only in whether the optional member is STATED.
                other_plan_tier: "PREMIUM",
                other_usage_level: None,
            },
            outcome: Outcome::Settles,
        },
        Case {
            label: "update onto a lower tier, which is scheduled",
            tier: "PREMIUM",
            approval: "IMMEDIATE",
            resources: vec![distribution("E5RETRY"), web_acl("acl-retry-5")],
            schedule_downgrade_to: None,
            change: Mutation::Update {
                plan_tier: "PRO",
                usage_level: None,
                other_plan_tier: "FREE",
                other_usage_level: None,
            },
            outcome: Outcome::Settles,
        },
        Case {
            label: "update restating the stored plan, which writes nothing",
            tier: "PRO",
            approval: "IMMEDIATE",
            resources: vec![distribution("E6RETRY"), web_acl("acl-retry-6")],
            schedule_downgrade_to: None,
            change: Mutation::Update {
                plan_tier: "PRO",
                usage_level: None,
                other_plan_tier: "BUSINESS",
                other_usage_level: None,
            },
            outcome: Outcome::Settles,
        },
        Case {
            label: "associate a resource, which is applied asynchronously",
            tier: "PRO",
            approval: "IMMEDIATE",
            resources: vec![distribution("E7RETRY"), web_acl("acl-retry-7")],
            schedule_downgrade_to: None,
            change: Mutation::Associate {
                joining: hosted_zone("Z7RETRY"),
                other: hosted_zone("Z7OTHER"),
            },
            outcome: Outcome::Settles,
        },
        Case {
            label: "disassociate a resource, which is applied asynchronously",
            tier: "PRO",
            approval: "IMMEDIATE",
            resources: vec![
                distribution("E8RETRY"),
                web_acl("acl-retry-8"),
                hosted_zone("Z8RETRY"),
            ],
            schedule_downgrade_to: None,
            change: Mutation::Disassociate {
                leaving: hosted_zone("Z8RETRY"),
                other: hosted_zone("Z8OTHER"),
            },
            outcome: Outcome::Settles,
        },
        Case {
            label: "cancel a scheduled change",
            tier: "PREMIUM",
            approval: "IMMEDIATE",
            resources: vec![distribution("E9RETRY"), web_acl("acl-retry-9")],
            schedule_downgrade_to: Some("PRO"),
            change: Mutation::CancelChange,
            outcome: Outcome::Settles,
        },
    ]
}

/// A retry of a change this service has already answered is answered with the answer the
/// first call produced — whatever the first call did to the record, and even once that
/// record is gone — and the same token carrying a different request of that operation is
/// the modelled conflict. Neither answer writes anything.
#[tokio::test]
async fn a_retried_change_is_answered_with_the_answer_the_first_call_produced() {
    for (index, case) in cases().into_iter().enumerate() {
        // An engine of its own per row: a resource is covered by at most one subscription,
        // and two rows end their subscription.
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(Arc::clone(&engine));
        let label = case.label;
        let token = format!("retry-token-{index}");

        let created = create(
            &router,
            create_body_naming(FAMILY, case.tier, &case.resources, Some(case.approval)),
        )
        .await;
        let arn = created.string("arn");
        let mut if_match = created.require_etag(label);

        if let Some(target) = case.schedule_downgrade_to {
            let scheduled = call(
                &router,
                "UpdateSubscription",
                json!({"arn": arn, "planTier": target}),
                Some(&if_match),
            )
            .await;
            assert_eq!(
                scheduled.status, 200,
                "case {label:?}: scheduling the change to cancel must be served, got {} {:?}",
                scheduled.status, scheduled.body
            );
            if_match = scheduled.require_etag(label);
            // The change stays exactly as it was attached, however long the host takes
            // between the calls below.
            hold_confirmation_off(&engine, &arn, label);
        }

        let (operation, body) = case.change.request(&arn);
        let mut asked = body.clone();
        asked["clientToken"] = json!(token);

        let first = call(&router, operation, asked.clone(), Some(&if_match)).await;
        assert_eq!(
            first.status, 200,
            "case {label:?}: {operation} {asked:?} must be served, got {} {:?}",
            first.status, first.body
        );
        let first_etag = first.require_etag(label);

        // The change has taken effect by the time the retry arrives, which is the whole
        // point: the store has moved on from the version the request was weighed against.
        match case.outcome {
            Outcome::Settles => {
                poll_until_active(&router, &arn, label).await;
            }
            Outcome::Absent => {
                poll_until_absent(&router, &arn, label).await;
            }
        }
        let before = current_etag(&router, &arn, label).await;

        // 1. The identical request, replayed as a client retrying a lost answer sends it.
        let replay = call(&router, operation, asked.clone(), Some(&if_match)).await;
        assert_eq!(
            replay.status, 200,
            "case {label:?}: a retry of {operation} {asked:?} must be served, got {} {:?}",
            replay.status, replay.body
        );
        assert_eq!(
            replay.body, first.body,
            "case {label:?}: a retry must be answered with the answer the first call \
             produced, got {:?}",
            replay.body
        );
        assert_eq!(
            replay.require_etag(label),
            first_etag,
            "case {label:?}: a retry must carry the entity tag the first call answered with"
        );

        // 2. The same token carrying a request the caller never made under it.
        // A version no request this caller sent under that token was weighed against: the
        // one the first call's write moved the record to, or — for the cancellation of a
        // subscription waiting for approval, which deletes the record without writing it,
        // so its version never moved — one no record of this row was ever at.
        let other_version = if first_etag == if_match {
            ANOTHER_VERSION.to_string()
        } else {
            first_etag.clone()
        };
        let (other_body, other_if_match) =
            case.change
                .other_request(&arn, &if_match, &other_version);
        let mut other = other_body;
        other["clientToken"] = json!(token);
        let refused = call(&router, operation, other.clone(), Some(&other_if_match)).await;
        assert_eq!(
            refused.status, 409,
            "case {label:?}: {operation} {other:?} under a token given to another request \
             must be refused 409, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some(CONFLICT_EXCEPTION),
            "case {label:?}: unexpected error code for {:?}",
            refused.body
        );
        assert_eq!(
            refused.message(label),
            TOKEN_PARAMETERS_DIFFER,
            "case {label:?}: unexpected message for {:?}",
            refused.body
        );
        assert_eq!(
            refused.body.get("resourceId").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {label:?}: the conflict must name the subscription the token stands for, \
             got {:?}",
            refused.body
        );

        // Neither answer wrote anything — and neither resurrected a subscription the
        // change had ended.
        let after = current_etag(&router, &arn, label).await;
        assert_eq!(
            after, before,
            "case {label:?}: a replayed token must leave the stored subscription as it was"
        );
    }
}

/// A request that is NOT a remembered retry is weighed by the `If-Match` gate as it always
/// was: the same body under another `clientToken`, and under none at all, is refused the
/// tag the first call's write moved on from.
///
/// The rows differ along the operation and along whether the retrying body carries a token
/// at all, so what answers the retry is the TOKEN and not a weakening of the concurrency
/// control.
#[tokio::test]
async fn a_request_that_is_not_a_remembered_retry_is_still_weighed_by_the_if_match_gate() {
    // (case, the subscription's approval mode, the operation, the body beside `arn`)
    let rows: &[(&str, &str, &str, Option<&str>)] = &[
        ("an approval", "MANUAL", "ApprovePaidSubscription", None),
        ("an update", "IMMEDIATE", "UpdateSubscription", Some("PREMIUM")),
    ];

    for (index, (row, approval, operation, target_tier)) in rows.iter().enumerate() {
        let router = router_on(Arc::new(engine::InMemoryEngine::new()));
        let resources = vec![
            distribution(&format!("E{index}GATE")),
            web_acl(&format!("acl-gate-{index}")),
        ];
        let created = create(
            &router,
            create_body_naming(FAMILY, "PRO", &resources, Some(approval)),
        )
        .await;
        let arn = created.string("arn");
        let if_match = created.require_etag(row);

        let mut asked = json!({"arn": arn});
        if let Some(tier) = target_tier {
            asked["planTier"] = json!(tier);
        }
        let mut first = asked.clone();
        first["clientToken"] = json!(format!("gate-token-{index}"));
        let answered = call(&router, operation, first, Some(&if_match)).await;
        assert_eq!(
            answered.status, 200,
            "case {row:?}: {operation} must be served, got {} {:?}",
            answered.status, answered.body
        );

        // (case, the token the later request carries)
        let later: &[(&str, Option<String>)] = &[
            ("another clientToken", Some(format!("gate-other-{index}"))),
            ("no clientToken at all", None),
        ];
        for (which, token) in later {
            let case = format!("{row}, {which}");
            let mut body = asked.clone();
            if let Some(value) = token {
                body["clientToken"] = json!(value);
            }
            let refused = call(&router, operation, body.clone(), Some(&if_match)).await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: {operation} {body:?} is no remembered retry, so the stale \
                 tag must refuse it, got {} {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.message(&case),
                etag_mismatch_message(&if_match),
                "case {case:?}: unexpected message for {:?}",
                refused.body
            );
        }
    }
}

/// The entity tag `GetSubscription` reports for `arn`, or `None` when the subscription is
/// gone — the one read both outcomes of a row are checked through.
async fn current_etag(router: &MultiServiceRouter, arn: &str, case: &str) -> Option<String> {
    let read = call(router, "GetSubscription", json!({"arn": arn}), None).await;
    match read.status {
        200 => Some(read.require_etag(case)),
        404 => None,
        status => panic!(
            "case {case:?}: GetSubscription answered {status} {:?}",
            read.body
        ),
    }
}
