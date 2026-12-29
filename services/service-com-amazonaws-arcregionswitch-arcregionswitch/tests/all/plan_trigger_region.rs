// SPDX-License-Identifier: CC0-1.0

//! Every Region a plan's own configuration designates is one of the Regions that plan
//! covers.
//!
//! The rule under test: a plan's `regions` is the WHOLE set of Amazon Web Services Regions
//! it covers (`RegionList`, `@length(min: 2, max: 2)`), so every Region the plan's stored
//! configuration designates — its `primaryRegion`, the `targetRegion` of each of its
//! triggers, and the `workflowTargetRegion` of each of its workflows — has to be one of
//! them, on the write that stores it (`CreatePlan`) and on the write that replaces it
//! (`UpdatePlan`, which cannot change `regions`). A trigger "defines a condition that can
//! automatically trigger the execution of a Region switch plan" and a workflow's target
//! Region is "the Amazon Web Services Region that the workflow targets", so a designation
//! outside the pair stores a plan whose only execution is the one `StartPlanExecution`
//! refuses as an invalid argument.
//!
//! The `Region` shape's pattern (`^[a-z]{2}-[a-z-]+-\d+$`) says what a Region LOOKS like
//! and nothing about which Regions a plan covers, so the boundary validator cannot refuse
//! one the plan does not cover: each such designation is refused with a 400
//! `IllegalArgumentException` naming the member, and nothing is written. An accepted one
//! leaves a plan whose triggers are coherent — the execution each of them would ask for is
//! one the service serves.
//!
//! The request/response helpers are shared with [`crate::plan_lifecycle`]: every case
//! drives the emulator through the same `MultiServiceRouter::dispatch` the router serves on
//! a socket (`awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`).

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::ops::types::{Trigger, Workflow};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state;

use crate::plan_lifecycle::{
    call, create_request, error_code, error_message, router, workflow, ACCOUNT,
};

/// One row of the table: the Regions a plan covers, the Region each trigger of its
/// configuration designates, the Region each of its workflows targets, and the refusal the
/// write is answered with — the member the sentence names and the Region it carries — or
/// `None` when every designation is covered and the write is accepted.
///
/// Every Region below is a value of the model's `Region` shape (pattern
/// `^[a-z]{2}-[a-z-]+-\d+$`, from `smithy_query(query="shape", shape="Region",
/// model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
struct Row {
    case: &'static str,
    regions: [&'static str; 2],
    trigger_regions: &'static [&'static str],
    workflow_regions: &'static [Option<&'static str>],
    expected: Option<(&'static str, &'static str)>,
}

/// The rows differ along what the rule generalises over: the Region pair and its order, how
/// many triggers and workflows the configuration carries, which of them designates an
/// uncovered Region, and how far that Region sits from the pair (a neighbour, another
/// continent, another partition's naming space, a label with another number of segments).
const ROWS: &[Row] = &[
    Row {
        case: "no trigger and no workflow Region at all",
        regions: ["us-east-1", "us-west-2"],
        trigger_regions: &[],
        workflow_regions: &[None],
        expected: None,
    },
    Row {
        case: "a trigger targeting the first Region of the pair",
        regions: ["us-east-1", "us-west-2"],
        trigger_regions: &["us-east-1"],
        workflow_regions: &[None, None],
        expected: None,
    },
    Row {
        case: "a trigger targeting the second Region of a pair given in the other order",
        regions: ["us-west-2", "us-east-1"],
        trigger_regions: &["us-east-1"],
        workflow_regions: &[None],
        expected: None,
    },
    Row {
        case: "one trigger for each Region the plan covers",
        regions: ["ap-southeast-2", "sa-east-1"],
        trigger_regions: &["ap-southeast-2", "sa-east-1"],
        workflow_regions: &[None, None],
        expected: None,
    },
    Row {
        case: "every workflow targeting a Region the plan covers",
        regions: ["eu-west-1", "eu-central-1"],
        trigger_regions: &["eu-west-1"],
        workflow_regions: &[Some("eu-west-1"), Some("eu-central-1")],
        expected: None,
    },
    Row {
        case: "a trigger targeting a Region neighbouring the pair",
        regions: ["eu-west-1", "eu-central-1"],
        trigger_regions: &["eu-west-2"],
        workflow_regions: &[None],
        expected: Some(("triggers[0].targetRegion", "eu-west-2")),
    },
    Row {
        case: "the second of two triggers targeting another continent",
        regions: ["us-east-1", "us-west-2"],
        trigger_regions: &["us-east-1", "eu-west-1"],
        workflow_regions: &[None, None],
        expected: Some(("triggers[1].targetRegion", "eu-west-1")),
    },
    Row {
        case: "a trigger targeting another partition's naming space",
        regions: ["us-east-1", "us-west-2"],
        trigger_regions: &["us-gov-west-1"],
        workflow_regions: &[None],
        expected: Some(("triggers[0].targetRegion", "us-gov-west-1")),
    },
    Row {
        case: "a trigger targeting a Region with another label number than either of the pair",
        regions: ["ap-southeast-2", "sa-east-1"],
        trigger_regions: &["ap-southeast-4"],
        workflow_regions: &[None],
        expected: Some(("triggers[0].targetRegion", "ap-southeast-4")),
    },
    Row {
        case: "the second workflow targeting a Region the plan does not cover",
        regions: ["us-east-1", "us-west-2"],
        trigger_regions: &["us-west-2"],
        workflow_regions: &[Some("us-east-1"), Some("eu-central-1")],
        expected: Some(("workflows[1].workflowTargetRegion", "eu-central-1")),
    },
    Row {
        case: "an uncovered trigger Region and an uncovered workflow Region together",
        regions: ["us-east-1", "us-west-2"],
        trigger_regions: &["eu-west-1"],
        workflow_regions: &[Some("eu-west-2"), None],
        expected: Some(("triggers[0].targetRegion", "eu-west-1")),
    },
    Row {
        case: "the workflows of a reversed pair targeting one covered Region each, crosswise",
        regions: ["us-east-2", "ca-central-1"],
        trigger_regions: &["ca-central-1", "us-east-2"],
        workflow_regions: &[Some("ca-central-1"), Some("us-east-2")],
        expected: None,
    },
    Row {
        case: "the first of two workflows targeting a Region the plan does not cover",
        regions: ["eu-central-1", "eu-west-1"],
        trigger_regions: &["eu-west-1"],
        workflow_regions: &[Some("ap-northeast-1"), Some("eu-west-1")],
        expected: Some(("workflows[0].workflowTargetRegion", "ap-northeast-1")),
    },
    Row {
        case: "the only workflow targeting an uncovered Region, with no triggers at all",
        regions: ["us-east-1", "us-west-2"],
        trigger_regions: &[],
        workflow_regions: &[Some("ap-south-1")],
        expected: Some(("workflows[0].workflowTargetRegion", "ap-south-1")),
    },
];

/// The trigger list a row designates, in the form `TriggerList`'s member takes
/// (`smithy_query(query="shape", shape="Trigger",
/// model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`:
/// `targetRegion`, `action`, `conditions` and `minDelayMinutesBetweenExecutions` are
/// required).
fn triggers_for(trigger_regions: &[&str]) -> Value {
    let triggers: Vec<Value> = trigger_regions
        .iter()
        .map(|region| {
            json!({
                "description": format!("shift to {region} when the alarm is red"),
                "targetRegion": region,
                "action": "activate",
                "conditions": [{"associatedAlarmName": "app-health", "condition": "red"}],
                "minDelayMinutesBetweenExecutions": 30,
            })
        })
        .collect();
    json!(triggers)
}

/// One workflow per entry of `workflow_regions`, each carrying the Region that entry
/// designates (and none where it designates none).
fn workflows_for(workflow_regions: &[Option<&str>]) -> Value {
    let workflows: Vec<Value> = workflow_regions
        .iter()
        .enumerate()
        .map(|(index, region)| {
            let action = if index % 2 == 0 {
                "activate"
            } else {
                "deactivate"
            };
            let mut entry = workflow(action, &["only-step"]);
            if let Some(region) = region {
                entry["workflowTargetRegion"] = json!(region);
            }
            entry
        })
        .collect();
    json!(workflows)
}

/// The sentence a refused designation is answered with.
fn expected_message(member: &str, region: &str, regions: [&str; 2]) -> String {
    format!(
        "{member} {region} is not one of the plan's Regions ({})",
        regions.join(", ")
    )
}

/// The `targetRegion` of every trigger a read of the plan reports.
fn reported_trigger_regions(plan: &Value) -> Vec<String> {
    plan["triggers"]
        .as_array()
        .map(|triggers| {
            triggers
                .iter()
                .map(|trigger| {
                    trigger["targetRegion"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `workflowTargetRegion` of every workflow a read of the plan reports, with the
/// workflows that designate none left out of the list, in the order the plan carries them.
fn reported_workflow_regions(plan: &Value) -> Vec<String> {
    plan["workflows"]
        .as_array()
        .map(|workflows| {
            workflows
                .iter()
                .filter_map(|workflow| {
                    workflow["workflowTargetRegion"]
                        .as_str()
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The Regions a row designates for its workflows, as a read of the stored plan reports
/// them.
fn designated_workflow_regions(workflow_regions: &[Option<&str>]) -> Vec<String> {
    workflow_regions
        .iter()
        .flatten()
        .map(|region| (*region).to_string())
        .collect()
}

/// The execution role every request here names.
fn role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/ArcRegionSwitchRole")
}

/// `CreatePlan` stores a plan whose triggers and workflows designate only Regions the plan
/// covers, and refuses one designating any other — naming the member, with nothing stored.
#[tokio::test]
async fn create_plan_accepts_only_designated_regions_the_plan_covers() {
    let router = router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("trigger-{index}");
        let mut request = create_request(
            &name,
            row.regions,
            "activePassive",
            workflows_for(row.workflow_regions),
        );
        request["triggers"] = triggers_for(row.trigger_regions);
        let (status, body) = call(&router, "CreatePlan", &request).await;

        let Some((member, region)) = row.expected else {
            assert_eq!(
                status, 200,
                "case {case:?}: CreatePlan expected 200, got {status} with {body}"
            );
            let expected_regions: Vec<String> = row
                .trigger_regions
                .iter()
                .map(|region| (*region).to_string())
                .collect();
            assert_eq!(
                reported_trigger_regions(&body["plan"]),
                expected_regions,
                "case {case:?}: expected the designated trigger Regions {expected_regions:?}, \
                 got {body}"
            );
            // Read back through the implemented reader: what was stored is what a later
            // caller sees.
            let arn = body["plan"]["arn"].as_str().unwrap_or_default().to_string();
            let (status, fetched) = call(&router, "GetPlan", &json!({"arn": arn})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetPlan expected 200, got {status} with {fetched}"
            );
            assert_eq!(
                reported_trigger_regions(&fetched["plan"]),
                expected_regions,
                "case {case:?}: expected GetPlan to report the stored trigger Regions \
                 {expected_regions:?}, got {fetched}"
            );
            let expected_workflow_regions = designated_workflow_regions(row.workflow_regions);
            assert_eq!(
                reported_workflow_regions(&fetched["plan"]),
                expected_workflow_regions,
                "case {case:?}: expected GetPlan to report the stored workflow Regions \
                 {expected_workflow_regions:?}, got {fetched}"
            );

            // The stored plan is coherent: the execution its first trigger would ask for is
            // one the service serves.
            if let Some(target) = row.trigger_regions.first() {
                let (status, started) = call(
                    &router,
                    "StartPlanExecution",
                    &json!({"planArn": arn, "targetRegion": target, "action": "activate"}),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: StartPlanExecution targeting the trigger's Region \
                     {target} expected 200, got {status} with {started}"
                );
            }
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case:?}: CreatePlan expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "IllegalArgumentException",
            "case {case:?}: expected IllegalArgumentException, got {body}"
        );
        let expected = expected_message(member, region, row.regions);
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {body}"
        );

        // Nothing was stored: the refused name is in no listing.
        let (status, page) = call(&router, "ListPlans", &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListPlans expected 200, got {status} with {page}"
        );
        let listed: Vec<String> = page["plans"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| entry["name"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            !listed.contains(&name),
            "case {case:?}: expected {name:?} to be stored nowhere, got {listed:?}"
        );
    }
}

/// `UpdatePlan` reads the same rule for the configuration it replaces: a trigger or a
/// workflow designating a Region the plan does not cover is refused with the same sentence,
/// and the plan keeps what it had.
#[tokio::test]
async fn update_plan_accepts_only_designated_regions_the_plan_covers() {
    let router = router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // The plan the row's update is applied to designates no Region beyond its own pair.
        let request = create_request(
            &format!("updated-{index}"),
            row.regions,
            "activePassive",
            workflows_for(&[None]),
        );
        let (status, created) = call(&router, "CreatePlan", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreatePlan expected 200, got {status} with {created}"
        );
        let arn = created["plan"]["arn"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        let update = json!({
            "arn": arn,
            "executionRole": role(),
            "workflows": workflows_for(row.workflow_regions),
            "triggers": triggers_for(row.trigger_regions),
        });
        let (status, body) = call(&router, "UpdatePlan", &update).await;

        let Some((member, region)) = row.expected else {
            assert_eq!(
                status, 200,
                "case {case:?}: UpdatePlan expected 200, got {status} with {body}"
            );
            let expected_regions: Vec<String> = row
                .trigger_regions
                .iter()
                .map(|region| (*region).to_string())
                .collect();
            assert_eq!(
                reported_trigger_regions(&body["plan"]),
                expected_regions,
                "case {case:?}: expected the updated trigger Regions {expected_regions:?}, \
                 got {body}"
            );
            // The accepted update is what a later reader sees: the Regions its workflows
            // designate read back through `GetPlan`, member for member.
            let expected_workflow_regions = designated_workflow_regions(row.workflow_regions);
            let (status, fetched) = call(&router, "GetPlan", &json!({"arn": arn})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetPlan expected 200, got {status} with {fetched}"
            );
            assert_eq!(
                reported_workflow_regions(&fetched["plan"]),
                expected_workflow_regions,
                "case {case:?}: expected GetPlan to report the updated workflow Regions \
                 {expected_workflow_regions:?}, got {fetched}"
            );
            assert_eq!(
                reported_trigger_regions(&fetched["plan"]),
                expected_regions,
                "case {case:?}: expected GetPlan to report the updated trigger Regions \
                 {expected_regions:?}, got {fetched}"
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case:?}: UpdatePlan expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "IllegalArgumentException",
            "case {case:?}: expected IllegalArgumentException, got {body}"
        );
        let expected = expected_message(member, region, row.regions);
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {body}"
        );

        // Nothing was written: the plan still carries the configuration it was created
        // with, at the version it was created at.
        let (status, fetched) = call(&router, "GetPlan", &json!({"arn": arn})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPlan expected 200, got {status} with {fetched}"
        );
        for member in ["triggers", "workflows", "version", "updatedAt", "executionRole"] {
            assert_eq!(
                fetched["plan"][member], created["plan"][member],
                "case {case:?}: expected {member} to be unchanged by the refused update, \
                 expected {}, got {}",
                created["plan"][member], fetched["plan"][member]
            );
        }
    }
}

/// The one reading of the rule, exercised directly: it reads the plan's primary Region
/// first, then each trigger, then each workflow, and names the member of the request the
/// caller has to fix.
#[test]
fn the_uncovered_plan_region_violation_names_the_designating_member() {
    for row in ROWS {
        let case = row.case;
        let covered: Vec<String> = row.regions.iter().map(|r| (*r).to_string()).collect();
        let triggers: Vec<Trigger> = row
            .trigger_regions
            .iter()
            .map(|region| Trigger {
                target_region: (*region).to_string(),
                ..Trigger::default()
            })
            .collect();
        let workflows: Vec<Workflow> = row
            .workflow_regions
            .iter()
            .map(|region| Workflow {
                workflow_target_region: region.map(str::to_string),
                ..Workflow::default()
            })
            .collect();

        let violation = state::uncovered_plan_region_violation(
            Some(row.regions[0]),
            Some(&triggers),
            &workflows,
            &covered,
        );
        let expected = row
            .expected
            .map(|(member, region)| expected_message(member, region, row.regions));
        assert_eq!(
            violation, expected,
            "case {case:?}: expected {expected:?}, got {violation:?}"
        );

        // The primary Region is read first, whatever the triggers and workflows designate.
        let uncovered_primary = state::uncovered_plan_region_violation(
            Some("eu-north-1"),
            Some(&triggers),
            &workflows,
            &covered,
        );
        assert_eq!(
            uncovered_primary,
            Some(expected_message("primaryRegion", "eu-north-1", row.regions)),
            "case {case:?}: expected the primary Region to be named first, got \
             {uncovered_primary:?}"
        );
    }
}
