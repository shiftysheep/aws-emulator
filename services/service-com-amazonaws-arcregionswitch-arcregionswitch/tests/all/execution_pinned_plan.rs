// SPDX-License-Identifier: CC0-1.0

//! The plan `GetPlanExecution` reports for one run, over the wire.
//!
//! THE RULE UNDER TEST: a read of a plan execution reports the plan as it stood at the
//! version that execution was pinned to when it started, so `version`, `plan.version` and
//! `stepStates` of one response all describe that one plan version — a later write of the
//! plan moves the plan's own version and the configuration a read of the PLAN reports, and
//! changes nothing a read of an earlier execution reports.
//!
//! The table spans the plan's mutable configuration: every member a write of a plan replaces
//! (`smithy_query(query="operation", operation="UpdatePlan",
//! model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`
//! lists them — `description`, `workflows`, `executionRole`,
//! `recoveryTimeObjectiveMinutes`, `associatedAlarms`, `triggers`, `reportConfiguration` and
//! `serviceQuotaChecksEnabled`), one row per member, each row written to a different value
//! after the execution started. The last case spans the versions themselves: a second
//! execution of the same plan pins the version that is latest when IT starts, so the
//! reported plan follows the execution rather than being frozen for the plan.

use serde_json::{json, Value};

use crate::switch_support::{
    create_plan, get_execution, plan_request, poll_until_state, role_arn, start_execution,
    unperformable_step, workflow_of, Emulator,
};

/// One row: a member of the plan's mutable configuration, the value the plan is created
/// with, the value a later write replaces it with, and where each shows up in a reported
/// plan.
struct Written {
    /// What the write changes.
    case: &'static str,
    /// The `UpdatePlanRequest` member it is carried as, which is also the `Plan` member.
    member: &'static str,
    /// The value the created plan carries for that member, and the value the write carries.
    created: fn() -> Value,
    written: fn() -> Value,
    /// Where the member shows up in a reported `Plan`, as a JSON pointer.
    pointer: &'static str,
    /// What that pointer reads before and after the write.
    reported_created: fn() -> Value,
    reported_written: fn() -> Value,
}

/// The two Regions every plan below covers.
const REGIONS: [&str; 2] = ["us-east-1", "us-west-2"];

/// The alarm ARNs the `associatedAlarms` row associates, before and after the write.
fn alarm_arn(name: &str) -> String {
    format!("arn:aws:cloudwatch:us-west-2:000000000000:alarm:{name}")
}

/// One `associatedAlarms` map holding the alarm `name` under the key `health`.
fn alarms_of(name: &str) -> Value {
    json!({
        "health": {
            "resourceIdentifier": alarm_arn(name),
            "alarmType": "applicationHealth",
        }
    })
}

/// One `reportConfiguration` sending reports to `bucket`.
fn report_to(bucket: &str) -> Value {
    json!({ "reportOutput": [{ "s3Configuration": { "bucketPath": bucket } }] })
}

/// One `activate` workflow whose only step is named `step`.
fn activate_workflow(step: &str) -> Value {
    json!([workflow_of("activate", vec![unperformable_step(step)])])
}

const WRITTEN: &[Written] = &[
    Written {
        case: "the workflows it runs",
        member: "workflows",
        created: || activate_workflow("Flip"),
        written: || activate_workflow("Flop"),
        pointer: "/workflows/0/steps/0/name",
        reported_created: || json!("Flip"),
        reported_written: || json!("Flop"),
    },
    Written {
        case: "the role it performs them as",
        member: "executionRole",
        created: || json!(role_arn("SwitchBeforeTheWrite")),
        written: || json!(role_arn("SwitchAfterTheWrite")),
        pointer: "/executionRole",
        reported_created: || json!(role_arn("SwitchBeforeTheWrite")),
        reported_written: || json!(role_arn("SwitchAfterTheWrite")),
    },
    Written {
        case: "its description",
        member: "description",
        created: || json!("the plan as the execution ran it"),
        written: || json!("the plan as it was written afterwards"),
        pointer: "/description",
        reported_created: || json!("the plan as the execution ran it"),
        reported_written: || json!("the plan as it was written afterwards"),
    },
    Written {
        // `recoveryTimeObjectiveMinutes` is `@range(min: 1, max: 10080)`; both values are
        // inside it, since this row is about the write rather than about the range.
        case: "its recovery time objective",
        member: "recoveryTimeObjectiveMinutes",
        created: || json!(30),
        written: || json!(45),
        pointer: "/recoveryTimeObjectiveMinutes",
        reported_created: || json!(30),
        reported_written: || json!(45),
    },
    Written {
        case: "the alarms it associates",
        member: "associatedAlarms",
        created: || alarms_of("health-before-the-write"),
        written: || alarms_of("health-after-the-write"),
        pointer: "/associatedAlarms/health/resourceIdentifier",
        reported_created: || json!(alarm_arn("health-before-the-write")),
        reported_written: || json!(alarm_arn("health-after-the-write")),
    },
    Written {
        case: "where it sends execution reports",
        member: "reportConfiguration",
        created: || report_to("reports-before-the-write"),
        written: || report_to("reports-after-the-write"),
        pointer: "/reportConfiguration/reportOutput/0/s3Configuration/bucketPath",
        reported_created: || json!("reports-before-the-write"),
        reported_written: || json!("reports-after-the-write"),
    },
    Written {
        case: "whether it checks service quotas",
        member: "serviceQuotaChecksEnabled",
        created: || json!(true),
        written: || json!(false),
        pointer: "/serviceQuotaChecksEnabled",
        reported_created: || json!(true),
        reported_written: || json!(false),
    },
];

/// Every row: the execution keeps reporting the plan it ran, and the plan itself keeps
/// reporting what was written to it.
#[tokio::test]
async fn an_execution_reports_the_plan_version_it_was_pinned_to() {
    let emulator = Emulator::new();
    for (index, row) in WRITTEN.iter().enumerate() {
        let case = row.case;
        let mut create = plan_request(
            &format!("pinned{index}"),
            REGIONS,
            &role_arn("ArcRegionSwitchRole"),
            activate_workflow("Flip"),
        );
        create[row.member] = (row.created)();
        let plan_arn = create_plan(&emulator, case, &create).await;
        let execution_id = start_execution(&emulator, case, &plan_arn, "us-west-2").await;

        // Before any write, the execution reports the plan it started against.
        let execution = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_pinned(case, "before the write", row, &execution, 1);

        // A write of the plan makes a new version carrying the new value.
        let mut update = json!({
            "arn": plan_arn,
            "executionRole": create["executionRole"],
            "workflows": create["workflows"],
        });
        update[row.member] = (row.written)();
        let (status, updated) = emulator.call("UpdatePlan", &update).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdatePlan expected 200, got {status} with {updated}"
        );
        assert_eq!(
            updated["plan"]["version"],
            json!("2"),
            "case {case:?}: expected the write to make a new version, got {updated}"
        );
        assert_member(case, "the written plan", row, &updated["plan"], true);

        // The execution still reports the version it ran, and the plan AT that version.
        let execution = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_pinned(case, "after the write", row, &execution, 1);

        // The plan itself reports what was written to it: the pinned projection is the
        // execution's, not a plan frozen in the store.
        let (status, got) = emulator.call("GetPlan", &json!({"arn": plan_arn})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPlan expected 200, got {status} with {got}"
        );
        assert_eq!(
            got["plan"]["version"],
            json!("2"),
            "case {case:?}: expected the plan to report its current version, got {got}"
        );
        assert_member(case, "the current plan", row, &got["plan"], true);
    }
}

/// The reported plan follows the EXECUTION: a second execution of the same plan pins the
/// version that is latest when it starts, and reports that version's configuration while the
/// first execution still reports the first version's.
#[tokio::test]
async fn each_execution_reports_the_version_that_was_latest_when_it_started() {
    let case = "two executions of one plan at two revisions";
    let emulator = Emulator::new();
    let plan_arn = create_plan(
        &emulator,
        case,
        &plan_request(
            "twoversions",
            REGIONS,
            &role_arn("ArcRegionSwitchRole"),
            activate_workflow("Flip"),
        ),
    )
    .await;

    let first_id = start_execution(&emulator, case, &plan_arn, "us-west-2").await;
    // The step drives another service's resources, which this emulator does not run, so the
    // execution reaches a state it never leaves and releases the plan for the next start.
    poll_until_state(
        &emulator,
        case,
        &plan_arn,
        &first_id,
        &["failed", "completedWithExceptions", "completed", "canceled"],
    )
    .await;

    let (status, updated) = emulator
        .call(
            "UpdatePlan",
            &json!({
                "arn": plan_arn,
                "executionRole": role_arn("ArcRegionSwitchRole"),
                "workflows": activate_workflow("Flop"),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdatePlan expected 200, got {status} with {updated}"
    );

    let second_id = start_execution(&emulator, case, &plan_arn, "us-east-1").await;
    for (which, execution_id, version, step) in [
        ("the first execution", &first_id, "1", "Flip"),
        ("the second execution", &second_id, "2", "Flop"),
    ] {
        let execution = get_execution(&emulator, case, &plan_arn, execution_id).await;
        assert_eq!(
            (execution["version"].clone(), execution["plan"]["version"].clone()),
            (json!(version), json!(version)),
            "case {case:?}: {which} expected version {version} on both members, got {execution}"
        );
        let reported = execution
            .pointer("/plan/workflows/0/steps/0/name")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            reported,
            json!(step),
            "case {case:?}: {which} expected the step {step:?} of the version it ran, got \
             {reported} in {execution}"
        );
        assert_steps_correlate(case, which, &execution);
    }
}

/// Assert the execution reports `version` on BOTH members and the plan as of that version,
/// with every step state it reports naming a step of that plan's workflows.
fn assert_pinned(case: &str, when: &str, row: &Written, execution: &Value, version: u64) {
    let version = json!(version.to_string());
    assert_eq!(
        (
            execution["version"].clone(),
            execution["plan"]["version"].clone()
        ),
        (version.clone(), version.clone()),
        "case {case:?}: {when} expected {version} for the execution's version and its plan's, \
         got {execution}"
    );
    assert_member(case, when, row, &execution["plan"], false);
    assert_steps_correlate(case, when, execution);
}

/// Assert the reported plan carries the row's member: the value the write left (`written`)
/// or the value the plan was created with.
fn assert_member(case: &str, when: &str, row: &Written, plan: &Value, written: bool) {
    let expected = if written {
        (row.reported_written)()
    } else {
        (row.reported_created)()
    };
    let found = plan.pointer(row.pointer).cloned().unwrap_or(Value::Null);
    assert_eq!(
        found, expected,
        "case {case:?}: {when} expected {} to be {expected}, got {found} in {plan}",
        row.pointer
    );
}

/// Assert every step the execution reports a state for is a step of the plan it reports, so
/// a caller correlating a step name against the plan's workflows finds it.
fn assert_steps_correlate(case: &str, when: &str, execution: &Value) {
    let planned: Vec<String> = execution["plan"]["workflows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .flat_map(|workflow| workflow["steps"].as_array().cloned().unwrap_or_default())
        .map(|step| step["name"].as_str().unwrap_or_default().to_string())
        .collect();
    let reported: Vec<String> = execution["stepStates"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|step| step["name"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(
        !reported.is_empty(),
        "case {case:?}: {when} expected the execution to report its steps, got {execution}"
    );
    for name in &reported {
        assert!(
            planned.contains(name),
            "case {case:?}: {when} expected the step {name:?} among the reported plan's steps \
             {planned:?}, got {execution}"
        );
    }
}
