// SPDX-License-Identifier: CC0-1.0

//! The steps a workflow holds, read through the two projections that both depend on them.
//!
//! The rule under test: a `Parallel` execution block configures no work of its own, only
//! the steps it nests (`ParallelExecutionBlockConfiguration` is "Configuration for steps
//! that should be executed in parallel during a Region switch", `smithy_query(query="shape",
//! shape="ParallelExecutionBlockConfiguration",
//! model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
//! so every step nested in one, at any depth, is a step of the workflow. Every projection
//! of a workflow's steps therefore reads the SAME set of steps: the plan's evaluation
//! (`GetPlanEvaluationStatus`) warns about a nested step that leaves one of the plan's
//! Regions unconfigured, and the health-check projection
//! (`ListRoute53HealthChecks`) reports the triples a nested `Route53HealthCheck` block
//! configures — for the same plan, in the same call.
//!
//! Each case puts both kinds of block at the same nesting depth, so the two reads disagree
//! about which steps belong to the workflow the moment either of them walks the nesting
//! differently.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use serde_json::{json, Value};

use crate::route53_health_checks::{
    expected_triples, health_check_step, parallel_step, record_sets, reported_triples,
};
use crate::switch_support::{given_role, plan_with_steps, unperformable_step, Emulator};

/// The role every plan here is performed as — recorded in IAM before the plan is created,
/// so the evaluation under test is the one about the workflow's STEPS and not the one
/// about a plan whose `executionRole` resolves to no role of the account
/// ([`crate::plan_execution_role_evaluation`]'s subject).
const EXECUTION_ROLE: &str = "ArcRegionSwitchRole";

/// The two Regions [`plan_with_steps`] has every plan cover.
const PLAN_REGIONS: [&str; 2] = ["us-east-1", "us-west-2"];

/// The hosted zone every health-check block below names.
const ZONE: &str = "Z1EXAMPLEZONEID";

/// `steps` wrapped in `depth` `Parallel` blocks, each nested in the next: at depth 0 they
/// are the workflow's own top-level steps.
fn nested(depth: usize, steps: Vec<Value>) -> Vec<Value> {
    (0..depth).fold(steps, |inner, level| {
        vec![parallel_step(&format!("fan-out-{level}"), inner)]
    })
}

/// A `Route53HealthCheck` step watching `record` in both of the plan's Regions — a block
/// the health-check projection has to report and the evaluation has nothing to warn
/// about, since it configures a record set in each Region the plan covers.
fn watched(record: &str) -> Value {
    health_check_step(
        &format!("hc-{record}"),
        ZONE,
        &record_name(record),
        record_sets(&PLAN_REGIONS),
    )
}

/// The record name the health-check block for `record` carries.
fn record_name(record: &str) -> String {
    format!("{record}.example.com")
}

/// One row of the nesting table.
struct Row {
    case: &'static str,
    /// The `activate` workflow's top-level steps.
    steps: Vec<Value>,
    /// The records whose health checks `ListRoute53HealthChecks` has to report, each in
    /// both of the plan's Regions.
    records: &'static [&'static str],
    /// The steps the evaluation's warnings have to name.
    warned_steps: &'static [&'static str],
}

/// The triples `records` are expected to yield: each record of [`ZONE`] in each Region the
/// plan covers, through the reading [`crate::route53_health_checks`] computes a row's
/// expectation with.
fn expected_of(records: &[&str]) -> Vec<(String, String, String)> {
    let names: Vec<String> = records.iter().map(|record| record_name(record)).collect();
    let blocks: Vec<(&str, &str, &[&str])> = names
        .iter()
        .map(|name| (ZONE, name.as_str(), &PLAN_REGIONS[..]))
        .collect();
    expected_triples(&blocks)
}

/// The steps the warnings of an evaluation name, in ascending order. A warning about the
/// plan itself rather than about one step names none, so it is left out.
fn warned_steps(body: &Value) -> Vec<String> {
    let mut named: Vec<String> = body["warnings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|warning| Some(warning["stepName"].as_str()?.to_string()))
        .collect();
    named.sort();
    named
}

/// Both projections of a workflow's steps reach every step a `Parallel` block nests, at
/// whatever depth it nests it.
#[tokio::test]
async fn both_step_projections_read_the_same_nested_steps() {
    // The rows differ along what the rule generalises over: how deeply the blocks nest,
    // how many steps one block nests, whether the two kinds of block sit at the same depth
    // or at different ones, and whether a nesting block holds nothing at all.
    let rows = vec![
        Row {
            case: "both kinds of block at the top level",
            steps: nested(0, vec![watched("top"), unperformable_step("flip-top")]),
            records: &["top"],
            warned_steps: &["flip-top"],
        },
        Row {
            case: "both kinds of block nested one Parallel block deep",
            steps: nested(1, vec![watched("one"), unperformable_step("flip-one")]),
            records: &["one"],
            warned_steps: &["flip-one"],
        },
        Row {
            case: "both kinds of block nested two Parallel blocks deep",
            steps: nested(2, vec![watched("two"), unperformable_step("flip-two")]),
            records: &["two"],
            warned_steps: &["flip-two"],
        },
        Row {
            case: "both kinds of block nested three Parallel blocks deep",
            steps: nested(3, vec![watched("three"), unperformable_step("flip-three")]),
            records: &["three"],
            warned_steps: &["flip-three"],
        },
        Row {
            case: "the two kinds of block at different depths of the same nesting",
            steps: nested(
                1,
                vec![
                    watched("shallow"),
                    parallel_step(
                        "deeper",
                        vec![watched("deep"), unperformable_step("flip-deep")],
                    ),
                ],
            ),
            records: &["deep", "shallow"],
            warned_steps: &["flip-deep"],
        },
        Row {
            case: "a nesting block holding nothing beside a nesting block holding both",
            steps: vec![
                parallel_step("empty", Vec::new()),
                parallel_step(
                    "full",
                    vec![watched("beside"), unperformable_step("flip-beside")],
                ),
            ],
            records: &["beside"],
            warned_steps: &["flip-beside"],
        },
        Row {
            case: "a nesting that reaches no health-check block at all",
            steps: nested(2, vec![unperformable_step("flip-alone")]),
            records: &[],
            warned_steps: &["flip-alone"],
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            steps,
            records,
            warned_steps: expected_steps,
        } = row;
        let emulator = Emulator::new();
        given_role(&emulator.engine, EXECUTION_ROLE);
        let plan_arn =
            plan_with_steps(&emulator, case, &format!("nested-walk-{index}"), steps).await;

        let (status, checks) = emulator
            .call("ListRoute53HealthChecks", &json!({"arn": plan_arn}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListRoute53HealthChecks expected 200, got {status} with {checks}"
        );
        let expected = expected_of(records);
        let reported = reported_triples(&checks);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected health checks {expected:?}, got {reported:?} in {checks}"
        );

        let (status, evaluation) = emulator
            .call("GetPlanEvaluationStatus", &json!({"planArn": plan_arn}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPlanEvaluationStatus expected 200, got {status} with {evaluation}"
        );
        let named = warned_steps(&evaluation);
        assert_eq!(
            named,
            expected_steps.to_vec(),
            "case {case:?}: expected the warnings to name the steps {expected_steps:?}, got \
             {named:?} in {evaluation}"
        );
    }
}
