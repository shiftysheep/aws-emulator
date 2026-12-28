// SPDX-License-Identifier: CC0-1.0

//! A service told its share of a DIVIDED reservoir is nothing is told so, end to
//! end over the wire.
//!
//! The rule: `SamplingTargetDocument$ReservoirQuota` is "the number of requests
//! per second that X-Ray allocated for this service"
//! (`smithy_query(query="shape",shape="SamplingTargetDocument")`), and the pool
//! it comes out of "applies to all services using the rule collectively"
//! (`smithy_query(query="shape",shape="SamplingRule")`), so it is zero-sum. An
//! ABSENT `ReservoirQuota` therefore means ONE thing — no allocation cycle has
//! divided the rule's pool yet, under which a reporting service borrows from the
//! reservoir — and a quota of ZERO means another: the division that stands
//! allocated this service none of the pool, so it samples at the rule's
//! `FixedRate` alone. Once a rule has a standing division, every service
//! reporting for it is told its share of that division, a share of nothing
//! included, with a future `ReservoirQuotaTTL` and a positive `Interval`; the
//! member is left out only on a report that precedes the rule's first cycle.
//!
//! The rows differ along what the rule generalises over: the size of the pool,
//! how many services claimed it and how much of it their traffic claimed
//! (everything, part of it, none of it), whether the service being told is one
//! that was in the division or one brand new to it, and whether the rule itself
//! has since left the account.

use serde_json::{json, Value};

use service_com_amazonaws_xray_awsxray::state::SAMPLING_TARGET_INTERVAL_SECONDS;

use crate::sampling_targets::{
    client_id, create_rule, get_targets, list, now, statistics, target_for,
};
use crate::xray_wire::{Answer, Xray};

/// The rule every row configures.
const RULE: &str = "zero-sum-pool";

/// The `ClientID` of a service brand new to the division.
const NEWCOMER: u32 = 77;

/// One row: a pool and the traffic the services already in the division
/// reported, beside the share the division leaves a newcomer — written down
/// rather than read back off the service.
struct Case {
    case: &'static str,
    /// The rule's `ReservoirSize`: the pool the division shares out.
    reservoir_size: i64,
    /// The `RequestCount` each service already in the division reported.
    claiming: Vec<i64>,
    /// What the division leaves UNCLAIMED, which is what a newcomer is told:
    /// the pool less the floored share each claiming service's traffic earned it
    /// (services reporting no traffic split the pool evenly).
    unclaimed: i64,
}

/// The table.
fn cases() -> Vec<Case> {
    vec![
        Case {
            // The recorded class: one service holds the WHOLE pool, so the next
            // one to report is told its share is nothing.
            case: "a pool of five wholly claimed by its only service",
            reservoir_size: 5,
            claiming: vec![100],
            unclaimed: 0,
        },
        Case {
            case: "a pool of one wholly claimed",
            reservoir_size: 1,
            claiming: vec![40],
            unclaimed: 0,
        },
        Case {
            case: "a pool of two halved between two services",
            reservoir_size: 2,
            claiming: vec![50, 50],
            unclaimed: 0,
        },
        Case {
            case: "a pool of three left partly unclaimed by floored shares",
            reservoir_size: 10,
            claiming: vec![1, 1, 1],
            // floor(10 / 3) = 3 each, so 9 of 10 are given away.
            unclaimed: 1,
        },
        Case {
            case: "a pool nobody's share rounds up to",
            reservoir_size: 1,
            claiming: vec![90, 10],
            // floor(1 * 0.9) = floor(1 * 0.1) = 0, so the whole pool is free.
            unclaimed: 1,
        },
        Case {
            case: "a rule with no reservoir at all",
            reservoir_size: 0,
            claiming: vec![25],
            // There is no pool, so every share of it is nothing.
            unclaimed: 0,
        },
    ]
}

/// The members a target document reports about the share it carries.
fn reported(answer: &Answer, case: &str) -> (Option<i64>, Option<f64>, Option<i64>) {
    let target = target_for(answer, RULE).unwrap_or_else(|| {
        panic!("case {case:?}: a reported rule must be answered a target, got {answer:?}")
    });
    (
        target.get("ReservoirQuota").and_then(Value::as_i64),
        target.get("ReservoirQuotaTTL").and_then(Value::as_f64),
        target.get("Interval").and_then(Value::as_i64),
    )
}

/// The `ClientID` of the n-th service already in the division.
fn claimant(index: usize) -> String {
    client_id(u32::try_from(index).expect("the index fits a u32") + 1)
}

#[tokio::test]
async fn a_divided_reservoir_tells_every_reporting_service_its_share_zero_included() {
    for case in cases() {
        // The same row is driven with the rule left in place and with it
        // deleted: the share is computed from the DIVISION, which deleting a
        // rule does not reach into.
        for deleted in [false, true] {
            let label = format!("{} (deleted: {deleted})", case.case);
            let xray = Xray::new();
            let at = now();
            let created =
                create_rule(&xray, RULE, 100, 0.1, case.reservoir_size, None).await;
            assert_eq!(
                created.status, 200,
                "case {label:?}: CreateSamplingRule must succeed, got {created:?}"
            );

            // The FIRST report precedes the rule's first cycle, so the answer
            // reports no share at all — the state an absent member stands for.
            let claims: Vec<Value> = case
                .claiming
                .iter()
                .enumerate()
                .map(|(index, count)| statistics(RULE, &claimant(index), at, *count, 0, 0))
                .collect();
            let opening = get_targets(&xray, &claims).await;
            assert_eq!(
                opening.status, 200,
                "case {label:?}: GetSamplingTargets must succeed, got {opening:?}"
            );
            for document in list(&opening, "SamplingTargetDocuments") {
                for member in ["ReservoirQuota", "ReservoirQuotaTTL", "Interval"] {
                    assert!(
                        document.get(member).is_none_or(Value::is_null),
                        "case {label:?}: no cycle has divided the pool yet, so {member} must be absent, got {document:?}"
                    );
                }
            }

            if deleted {
                let removed = xray
                    .call("/DeleteSamplingRule", &json!({"RuleName": RULE}))
                    .await;
                assert_eq!(
                    removed.status, 200,
                    "case {label:?}: DeleteSamplingRule must succeed, got {removed:?}"
                );
            }

            // A service BRAND NEW to the standing division is told what the
            // zero-sum pool left unclaimed, which the rows above make nothing
            // for a fully claimed pool.
            let asked_at = now();
            let newcomer =
                get_targets(&xray, &[statistics(RULE, &client_id(NEWCOMER), at, 7, 1, 0)]).await;
            assert_eq!(
                newcomer.status, 200,
                "case {label:?}: GetSamplingTargets must succeed, got {newcomer:?}"
            );
            assert!(
                list(&newcomer, "UnprocessedStatistics").is_empty(),
                "case {label:?}: a division stands for the rule, so the report is answered rather than declined, got {newcomer:?}"
            );
            let (quota, ttl, interval) = reported(&newcomer, &label);
            assert_eq!(
                quota,
                Some(case.unclaimed),
                "case {label:?}: a service new to the division is told the {} the pool of {} left it, got {quota:?}",
                case.unclaimed,
                case.reservoir_size
            );
            let span = f64::from(SAMPLING_TARGET_INTERVAL_SECONDS);
            assert!(
                ttl.is_some_and(|ttl| ttl > asked_at && ttl - asked_at <= span + 1.0),
                "case {label:?}: a reported share expires in the future, within {span}s of the call at {asked_at}, got {ttl:?}"
            );
            assert!(
                interval.is_some_and(|interval| interval > 0),
                "case {label:?}: a reported share comes with a positive cadence to come back at, got {interval:?}"
            );

            // And every service that WAS in the division is told its own share,
            // so the shares the rule hands out still add up to no more than the
            // pool: the newcomer's zero took none of it.
            let mut claimed = case.unclaimed;
            for index in 0..case.claiming.len() {
                let answer =
                    get_targets(&xray, &[statistics(RULE, &claimant(index), at, 7, 1, 0)]).await;
                let (share, ..) = reported(&answer, &label);
                assert!(
                    share.is_some(),
                    "case {label:?}: a service in the division is told its share, got {answer:?}"
                );
                claimed += share.unwrap_or_default();
            }
            assert!(
                claimed <= case.reservoir_size,
                "case {label:?}: the shares of a zero-sum pool of {} must never add up past it, got {claimed}",
                case.reservoir_size
            );
        }
    }
}
