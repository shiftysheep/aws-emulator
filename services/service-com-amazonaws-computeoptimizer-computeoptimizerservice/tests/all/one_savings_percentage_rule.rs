// SPDX-License-Identifier: CC0-1.0

//! The ONE savings-percentage rule, read through the two surfaces that report by it, end to
//! end over the wire.
//!
//! Every call goes through the shared wire harness (`tests/all/harness.rs`), i.e. the same
//! `MultiServiceRouter::dispatch` the emulator's front door uses, so what these tests prove
//! is what a client sees — never what the state struct holds.
//!
//! The rule under test: a savings opportunity states what adopting the recommendations would
//! save per month and that saving "as a percentage of monthly cost"
//! (`SavingsOpportunity$savingsOpportunityPercentage`) — the saving divided by what the
//! resources cost today, as a percentage, to two decimal places, and zero where they cost
//! nothing, because no percentage of nothing is defined. Every savings surface of this
//! service answers by that one rule
//! (`service_..._computeoptimizerservice::state::percentage_of`), so the table below drives
//! it through BOTH readers that report it: the roll-up `GetRecommendationSummaries` computes
//! over a group's analysed resources, and the per-resource opportunity
//! `GetIdleRecommendations` reports for a resource nothing is using. Each row states the
//! answer the rule gives for its costs, so a reader that re-implements the rule — with its
//! own zero guard or its own rounding — fails here.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    percentage_of, round_hundredths, service_state, AnalysedResource, IdleResourceAnalysis,
};

use crate::harness::{call, emulator_with_engine, make_analysis_due, opt_in, REGION};

/// One analysed resource of the group under test: what it costs per month today and what the
/// configuration the analysis recommends for it would cost.
#[derive(Debug, Clone, Copy)]
struct Priced {
    current_monthly_cost: f64,
    recommended_monthly_cost: f64,
}

/// One row of the table: a group of priced resources whose roll-up the summary reader states,
/// an idle resource of a known cost whose own opportunity the idle reader states, and the
/// percentage the one rule gives for each.
#[derive(Debug)]
struct Case {
    name: &'static str,
    /// The `RecommendationSourceType` the group is summarised under.
    group: &'static str,
    resources: &'static [Priced],
    /// What the one idle resource this case records costs per month.
    idle_monthly_cost: f64,
    /// `savingsOpportunity$savingsOpportunityPercentage` for the group, by hand from the
    /// rule: the group's saving as a percentage of what it costs, to two decimal places,
    /// and zero where it costs nothing.
    expected_percentage: f64,
    /// `estimatedMonthlySavings$value` for the group, to the cent.
    expected_savings: f64,
    /// The percentage the idle reader states for the recorded idle resource: dropping it
    /// saves the whole of what it costs, so all of it — and nothing at all for one that
    /// costs nothing.
    expected_idle_percentage: f64,
}

/// The `RecommendationSourceType` this suite records its priced resources under
/// (`crate::ops::types::RECOMMENDATION_SOURCE_TYPE_VALUES`): the Amazon Aurora and RDS
/// databases, a group whose analysis this service RECORDS in its findings catalog — the
/// emulator here holds no Amazon RDS inventory, so the rows a case records are exactly the
/// rows the summary prices.
const DATABASES: &str = "RdsDBInstance";

/// The table: rows differing in what the group costs (nothing, cents, hundreds), in how much
/// of that cost the recommendation saves (none of it, a repeating fraction of it, half of it,
/// less than a cent of it), in how many resources are summed into one group, and in what the
/// idle resource beside them costs.
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "a group that costs nothing states no percentage",
            group: DATABASES,
            resources: &[Priced {
                current_monthly_cost: 0.0,
                recommended_monthly_cost: 0.0,
            }],
            idle_monthly_cost: 0.0,
            expected_percentage: 0.0,
            expected_savings: 0.0,
            expected_idle_percentage: 0.0,
        },
        Case {
            name: "a group whose recommendation costs no less saves nothing",
            group: DATABASES,
            resources: &[Priced {
                current_monthly_cost: 42.0,
                recommended_monthly_cost: 42.0,
            }],
            idle_monthly_cost: 42.0,
            expected_percentage: 0.0,
            expected_savings: 0.0,
            expected_idle_percentage: 100.0,
        },
        Case {
            // 2 of 3 saved is 66.666…%, reported to the cent.
            name: "a saving that is a repeating fraction of the cost is stated to the cent",
            group: DATABASES,
            resources: &[Priced {
                current_monthly_cost: 3.0,
                recommended_monthly_cost: 1.0,
            }],
            idle_monthly_cost: 0.07,
            expected_percentage: 66.67,
            expected_savings: 2.0,
            expected_idle_percentage: 100.0,
        },
        Case {
            // 5.01 + 99.99 saved of 10.01 + 199.99 + 0.00 spent is 105.00 of 210.00: half.
            name: "a group is its resources summed, resources that save nothing included",
            group: DATABASES,
            resources: &[
                Priced {
                    current_monthly_cost: 10.01,
                    recommended_monthly_cost: 5.0,
                },
                Priced {
                    current_monthly_cost: 199.99,
                    recommended_monthly_cost: 100.0,
                },
                Priced {
                    current_monthly_cost: 0.0,
                    recommended_monthly_cost: 0.0,
                },
            ],
            idle_monthly_cost: 1_234.56,
            expected_percentage: 50.0,
            expected_savings: 105.0,
            expected_idle_percentage: 100.0,
        },
        Case {
            // A tenth of a cent saved of 100.00 is 0.001%: both figures round to zero.
            name: "a saving smaller than a cent rounds away",
            group: DATABASES,
            resources: &[Priced {
                current_monthly_cost: 100.0,
                recommended_monthly_cost: 99.999,
            }],
            idle_monthly_cost: 0.004,
            expected_percentage: 0.0,
            expected_savings: 0.0,
            expected_idle_percentage: 0.0,
        },
        Case {
            // 20.01 saved of 80.00 is 25.0125%, reported to the cent.
            name: "a quarter of the cost saved is a quarter stated to the cent",
            group: DATABASES,
            resources: &[Priced {
                current_monthly_cost: 80.0,
                recommended_monthly_cost: 59.99,
            }],
            idle_monthly_cost: 9.999,
            expected_percentage: 25.01,
            expected_savings: 20.01,
            expected_idle_percentage: 100.0,
        },
    ]
}

/// The ARN of the idle resource a case records, as the endpoint in [`REGION`] reports it.
fn idle_resource_arn() -> String {
    format!(
        "arn:aws:dynamodb:{REGION}:{}:table/{IDLE_TABLE}",
        ::engine::emulator_account_id()
    )
}

/// The Amazon DynamoDB table each case records as idle, named once so the reader can be
/// asked for exactly that resource.
const IDLE_TABLE: &str = "one-savings-percentage-rule";

/// Record a case's analysis the way Compute Optimizer's own analysis of an observed workload
/// would: no operation of this API creates a finding or an idle recommendation.
fn record(engine: &Arc<engine::InMemoryEngine>, case: &Case) {
    let state = service_state(&**engine).expect("the engine bears this service's state");
    let mut guard = state.lock();
    for (index, priced) in case.resources.iter().enumerate() {
        guard.analysed_resources.push(AnalysedResource {
            account_id: ::engine::emulator_account_id().to_string(),
            resource_type: case.group.to_string(),
            // The catalog records a resource's REGION-FREE identity; the ARN reported for it
            // names the region of the endpoint that reports it.
            arn_service: "rds".to_string(),
            arn_resource: format!("db:one-rule-{index}"),
            finding: "Overprovisioned".to_string(),
            finding_reason_codes: Vec::new(),
            current_performance_risk: "Low".to_string(),
            current_monthly_cost: priced.current_monthly_cost,
            recommended_monthly_cost: priced.recommended_monthly_cost,
            inferred_workload_types: Vec::new(),
            rds_database: None,
        });
    }
    guard.idle_recommendations.insert(IdleResourceAnalysis {
        account_id: ::engine::emulator_account_id().to_string(),
        arn_service: "dynamodb".to_string(),
        arn_resource: format!("table/{IDLE_TABLE}"),
        finding: "Idle".to_string(),
        utilization_metrics: Vec::new(),
        days_observed: 30.0,
        monthly_cost: case.idle_monthly_cost,
        tags: Vec::new(),
    });
}

/// A number member of a response, which the wire carries as a JSON number.
fn number(case: &str, member: &str, value: &Value) -> f64 {
    value
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a number at {member}, got {value}"))
}

/// Two figures of the cent are the same figure: both sides are rounded to two decimal
/// places, so they agree to far better than a cent.
fn same_figure(left: f64, right: f64) -> bool {
    (left - right).abs() < 1e-9
}

/// One savings opportunity of a response: its percentage and its estimated monthly saving.
fn opportunity(case: &str, member: &str, block: &Value) -> (f64, f64) {
    (
        number(
            case,
            &format!("{member}/savingsOpportunityPercentage"),
            &block["savingsOpportunityPercentage"],
        ),
        number(
            case,
            &format!("{member}/estimatedMonthlySavings"),
            &block["estimatedMonthlySavings"]["value"],
        ),
    )
}

/// Both readers of a savings opportunity state the saving as a percentage of monthly cost by
/// the SAME rule: the saving over the cost, as a percentage, to the cent, and zero where
/// there is no cost. The summary reader rolls a group of analysed resources up, the idle
/// reader states one resource's own opportunity, and each row of the table pins the answer
/// the rule gives for its costs.
#[tokio::test]
async fn every_savings_percentage_follows_the_one_rule() {
    for case in cases() {
        let name = case.name;
        // The table states the rule's own answers, so a row and the rule cannot drift apart.
        let spent: f64 = case
            .resources
            .iter()
            .map(|priced| priced.current_monthly_cost)
            .sum();
        let saved: f64 = case
            .resources
            .iter()
            .map(|priced| (priced.current_monthly_cost - priced.recommended_monthly_cost).max(0.0))
            .sum();
        assert!(
            same_figure(case.expected_percentage, percentage_of(saved, spent)),
            "case {name:?}: the row expects {}, the rule gives {}",
            case.expected_percentage,
            percentage_of(saved, spent)
        );
        assert!(
            same_figure(case.expected_savings, round_hundredths(saved)),
            "case {name:?}: the row expects a saving of {}, the rule gives {}",
            case.expected_savings,
            round_hundredths(saved)
        );

        let (router, engine) = emulator_with_engine();
        opt_in(&router).await;
        record(&engine, &case);
        // The service owes the analysis its enrollment started one analysis delay after the
        // enrollment is written; the due instant is derived from the stored record, so it is
        // moved rather than waited for.
        make_analysis_due(&engine);

        // The roll-up reader.
        let (status, body) = call(&router, "GetRecommendationSummaries", json!({})).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected 200 from the summaries, got {status}: {body}"
        );
        let summaries = body["recommendationSummaries"]
            .as_array()
            .unwrap_or_else(|| panic!("case {name:?}: expected a list of summaries, got {body}"));
        let summary = summaries
            .iter()
            .find(|summary| summary["recommendationResourceType"] == json!(case.group))
            .unwrap_or_else(|| {
                panic!(
                    "case {name:?}: expected a summary of the {} group, got {body}",
                    case.group
                )
            });
        let (percentage, savings) =
            opportunity(name, "savingsOpportunity", &summary["savingsOpportunity"]);
        assert!(
            same_figure(percentage, case.expected_percentage),
            "case {name:?}: expected a savings percentage of {}, got {percentage}",
            case.expected_percentage
        );
        assert!(
            same_figure(savings, case.expected_savings),
            "case {name:?}: expected an estimated monthly saving of {}, got {savings}",
            case.expected_savings
        );
        // The aggregated opportunity is the same rule over the rightsizing saving AND the
        // idle one: what the group's idle resources cost is both what they cost and what
        // dropping them saves, so the two parts add on each side of the division.
        let (_, idle_part) = opportunity(
            name,
            "idleSavingsOpportunity",
            &summary["idleSavingsOpportunity"],
        );
        let (aggregated, aggregated_savings) = opportunity(
            name,
            "aggregatedSavingsOpportunity",
            &summary["aggregatedSavingsOpportunity"],
        );
        let expected_aggregated = percentage_of(saved + idle_part, spent + idle_part);
        assert!(
            same_figure(aggregated, expected_aggregated)
                && same_figure(aggregated_savings, round_hundredths(saved + idle_part)),
            "case {name:?}: expected the aggregated opportunity to be {} at {expected_aggregated}%, \
             got {aggregated_savings} at {aggregated}%",
            round_hundredths(saved + idle_part)
        );

        // The per-resource reader of the same rule.
        let arn = idle_resource_arn();
        let (status, body) = call(
            &router,
            "GetIdleRecommendations",
            json!({"resourceArns": [arn]}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected 200 from the idle reader, got {status}: {body}"
        );
        let idle = body["idleRecommendations"]
            .as_array()
            .and_then(|reported| reported.first().cloned())
            .unwrap_or_else(|| {
                panic!("case {name:?}: expected the recorded idle resource {arn}, got {body}")
            });
        let (idle_percentage, idle_savings) =
            opportunity(name, "idle/savingsOpportunity", &idle["savingsOpportunity"]);
        assert!(
            same_figure(idle_percentage, case.expected_idle_percentage),
            "case {name:?}: expected an idle savings percentage of {}, got {idle_percentage}",
            case.expected_idle_percentage
        );
        assert!(
            same_figure(idle_savings, round_hundredths(case.idle_monthly_cost)),
            "case {name:?}: expected the idle reader to save the whole of the {} the resource \
             costs, got {idle_savings}",
            round_hundredths(case.idle_monthly_cost)
        );
    }
}
