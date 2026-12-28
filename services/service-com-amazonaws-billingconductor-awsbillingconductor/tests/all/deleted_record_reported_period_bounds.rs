// SPDX-License-Identifier: CC0-1.0

//! The ONE pair of bounds every question about the billing periods a DELETED record is
//! still reported in is answered from, driven end to end over the service's real
//! `restJson1` wire through [`MultiServiceRouter::dispatch`] — the same path the production
//! router serves.
//!
//! RULE: a read can still report a record a delete removed over the half-open stretch of
//! billing periods from the one the record was created in up to, but not including, the one
//! the delete was made in — so a record whose delete fell in the very period it was created
//! in is reported in no period at all, and whatever a reported period reported of it (a
//! generation of it, an association it held) is reported nowhere either.
//!
//! Both delete gates that decide a precondition from a removed record read that one
//! stretch, so they cannot answer it differently: `DeletePricingPlan` is refused while a
//! still-reported generation of a DELETED billing group computes with the plan, and
//! `DeletePricingRule` is refused while a still-reported association of a DELETED pricing
//! plan names the rule. Each row of the table below puts the same pair of
//! created/deleted periods behind both gates and requires the same answer of them, so a
//! correction to what "reported in some period" means reaches both.
//!
//! The billing-period reach of each gate on its own is owned by
//! `tests/all/deleted_billing_group_holds_pricing_plan_back.rs` and
//! `tests/all/deleted_pricing_plan_holds_pricing_rule_back.rs`; this suite is about the two
//! agreeing. Rows differ along what the rule generalises over: the length of the reported
//! stretch (none at all, one period, twelve, thirteen — which crosses a year) and where it
//! falls relative to the current period (ending in it, ending a year back).
//!
//! The wire can neither write nor delete in a PAST billing period — a call happens now — so
//! a row writes through the real wire and then backdates the stored instants, through the
//! harnesses `tests/all/billing_group_billing_periods.rs` and
//! `tests/all/pricing_rule_association_periods.rs` own.

use serde_json::json;

use crate::association_delete_gate_spans_billing_periods::error_code;
use crate::billing_group_billing_periods::{
    current_period, primary_account_id, Emulator as GroupEmulator,
};
use crate::pricing_rule_association_periods::{
    shift_period, Emulator as PlanEmulator, DELETE_PLAN_PATH, DELETE_RULE_PATH,
};

/// One row: a record created in one billing period and removed by a delete made in another.
struct Case {
    label: &'static str,
    /// How many billing periods back from the current one the record was CREATED in.
    created_back: i64,
    /// How many periods back the DELETE of that record was made in.
    deleted_back: i64,
    /// Does any billing period still report that record — and so hold the resource it
    /// names back? Stated per row rather than derived, so the table says what the rule
    /// requires of both gates.
    reported_in_some_period: bool,
}

/// Is `DeletePricingPlan` refused for a plan whose only holder is a billing group created
/// in `created` and removed by a delete made in `deleted`? The gate that reads the
/// still-reported GENERATIONS of a deleted record.
async fn plan_delete_is_refused(
    em: &GroupEmulator,
    index: usize,
    case: &Case,
    created: &str,
    deleted: &str,
) -> bool {
    let label = case.label;
    let plan = em.create_plan(&format!("BoundsGatePlan{index}")).await;
    let group = em
        .create_group(
            &format!("BoundsGateGroup{index}"),
            &plan,
            &primary_account_id(index),
            &json!({}),
        )
        .await;
    em.created_in(&group, created);
    em.delete_group(label, &group).await;
    em.deleted_in(&group, deleted);

    let (status, body) = em.post(DELETE_PLAN_PATH, &json!({"Arn": plan})).await;
    match status {
        200 => false,
        409 => {
            assert_eq!(
                error_code(&body),
                "ConflictException",
                "case {label:?}: expected ConflictException refusing the plan's delete, got \
                 {body:?}"
            );
            assert_eq!(
                body["Reason"].as_str(),
                Some("PRICING_PLAN_ATTACHED_TO_BILLING_GROUP_DELETE_CONFLICT"),
                "case {label:?}: expected the reason the model enumerates for this conflict, got \
                 {body:?}"
            );
            assert_eq!(
                body["ResourceId"].as_str(),
                Some(plan.as_str()),
                "case {label:?}: expected the conflict to name the plan in use, got {body:?}"
            );
            true
        }
        other => panic!(
            "case {label:?}: expected DeletePricingPlan to answer 200 or 409, got {other} with \
             {body:?}"
        ),
    }
}

/// Is `DeletePricingRule` refused for a rule whose only holder is a pricing plan created in
/// `created` and removed by a delete made in `deleted`? The gate that reads the
/// still-reported ASSOCIATIONS of a deleted record.
async fn rule_delete_is_refused(
    em: &PlanEmulator,
    index: usize,
    case: &Case,
    created: &str,
    deleted: &str,
) -> bool {
    let label = case.label;
    let rule = em.create_rule(&format!("BoundsGateRule{index}")).await;
    let plan = em
        .create_plan(
            &format!("bounds-gate-plan-{index}"),
            std::slice::from_ref(&rule),
        )
        .await;
    em.create_plan_in(&plan, created);
    if case.created_back != 0 {
        em.start_association_in(&plan, &rule, created);
    }
    let (status, body) = em.post(DELETE_PLAN_PATH, &json!({"Arn": plan})).await;
    assert_eq!(
        status, 200,
        "case {label:?}: setup DeletePricingPlan expected 200, got {status} with {body:?}"
    );
    em.delete_plan_in(&plan, deleted);

    let (status, body) = em.post(DELETE_RULE_PATH, &json!({"Arn": rule})).await;
    match status {
        200 => false,
        409 => {
            assert_eq!(
                error_code(&body),
                "ConflictException",
                "case {label:?}: expected ConflictException refusing the rule's delete, got \
                 {body:?}"
            );
            assert_eq!(
                body["Reason"].as_str(),
                Some("PRICING_RULE_ATTACHED_TO_PRICING_PLAN_DELETE_CONFLICT"),
                "case {label:?}: expected the reason the model enumerates for this conflict, got \
                 {body:?}"
            );
            assert_eq!(
                body["ResourceId"].as_str(),
                Some(rule.as_str()),
                "case {label:?}: expected the conflict to name the rule in use, got {body:?}"
            );
            true
        }
        other => panic!(
            "case {label:?}: expected DeletePricingRule to answer 200 or 409, got {other} with \
             {body:?}"
        ),
    }
}

#[tokio::test]
async fn both_delete_gates_read_one_reported_period_stretch_of_a_deleted_record() {
    let groups = GroupEmulator::new();
    let plans = PlanEmulator::new();
    let now = current_period();

    let cases = [
        Case {
            label: "created and deleted in the current period, so no period reports it",
            created_back: 0,
            deleted_back: 0,
            reported_in_some_period: false,
        },
        Case {
            label: "created one period back, deleted in the current one",
            created_back: 1,
            deleted_back: 0,
            reported_in_some_period: true,
        },
        Case {
            label: "created and deleted in one period a year back",
            created_back: 12,
            deleted_back: 12,
            reported_in_some_period: false,
        },
        Case {
            label: "created two periods back, deleted one period back",
            created_back: 2,
            deleted_back: 1,
            reported_in_some_period: true,
        },
        Case {
            label: "a reported stretch of thirteen periods, crossing a year",
            created_back: 13,
            deleted_back: 0,
            reported_in_some_period: true,
        },
        Case {
            label: "a reported stretch of one period that ended a year back",
            created_back: 13,
            deleted_back: 12,
            reported_in_some_period: true,
        },
        Case {
            label: "created one period back and deleted in that same period",
            created_back: 1,
            deleted_back: 1,
            reported_in_some_period: false,
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        let label = case.label;
        let created = shift_period(&now, -case.created_back);
        let deleted = shift_period(&now, -case.deleted_back);

        let plan_gate = plan_delete_is_refused(&groups, index, case, &created, &deleted).await;
        let rule_gate = rule_delete_is_refused(&plans, index, case, &created, &deleted).await;

        assert_eq!(
            plan_gate, case.reported_in_some_period,
            "case {label:?}: with a record created in {created} and deleted in {deleted}, \
             expected DeletePricingPlan to be refused: {}, got {plan_gate}",
            case.reported_in_some_period
        );
        assert_eq!(
            rule_gate, case.reported_in_some_period,
            "case {label:?}: with a record created in {created} and deleted in {deleted}, \
             expected DeletePricingRule to be refused: {}, got {rule_gate}",
            case.reported_in_some_period
        );
        assert_eq!(
            plan_gate, rule_gate,
            "case {label:?}: the two delete gates read one stretch of reported periods, but for a \
             record created in {created} and deleted in {deleted} they answered \
             {plan_gate} and {rule_gate}"
        );
    }
}
