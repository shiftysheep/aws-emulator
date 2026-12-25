// SPDX-License-Identifier: CC0-1.0

//! The fan-out a start's `TargetMaps` names, and what the parent reports about it.
//!
//! The rule under test, end to end through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol"): "a key-value mapping of document
//! parameters to target resources" (`StartAutomationExecutionRequest$TargetMaps`) is a
//! rate-controlled start — one child execution per MAP, each running the runbook with the
//! parameters that map binds — so the parent walks no step of the runbook itself, its own
//! `StepExecutions` are the fan-out, and the read of it carries "a summary of the child
//! executions that a rate control execution started for its targets"
//! (`AutomationExecution$TargetsSummary`).
//!
//! The rows differ along what the rule generalises over: how many maps the start names, how
//! many parameters each map binds, how many values it binds them to, and how many of the
//! children run at once (`MaxConcurrency`).
//!
//! An automation is `Pending` until the service picks it up, so the cases move the clock to
//! that instant through the service's own state ([`pick_up`]) and then read until the parent
//! has come to rest, rather than waiting for a span to pass.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{automation, ComAmazonawsSsmAmazonssmState};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router_with_engine, REGION};

/// The Automation action a rate-controlled parent's fan-out steps perform, from the Systems
/// Manager Automation action reference.
const EXECUTE_AUTOMATION: &str = "aws:executeAutomation";

/// How many reads a case makes before giving up on the fan-out settling: the parent releases
/// its children in batches of `MaxConcurrency`, and each read materialises what the clock owes
/// at that instant, so a case reads until the parent is terminal rather than waiting for a
/// span.
const READS_UNTIL_SETTLED: usize = 200;

/// A string member of a response body.
fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or("<unset>").to_string()
}

/// Create an Automation runbook of `name` declaring `parameters`, asserting it succeeded.
async fn runbook(router: &MultiServiceRouter, name: &str, parameters: &Value) {
    let content = json!({
        "schemaVersion": "0.3",
        "description": "one step, walked once per target map",
        "parameters": parameters,
        "mainSteps": [
            {"name": "only", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
        ],
    });
    let (status, created) = call(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": content.to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the runbook {name} must be created first, got {status} with {created}"
    );
}

/// Start an automation, asserting it succeeded, and answering the id it minted.
async fn started(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    let (status, response) = call(router, "StartAutomationExecution", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the start, got {status} with {response}"
    );
    text(&response, "AutomationExecutionId")
}

/// Read one execution back, asserting the read succeeded.
async fn read(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Value {
    let (status, response) = call(
        router,
        "GetAutomationExecution",
        &json!({"AutomationExecutionId": execution_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetAutomationExecution, got {status} with \
         {response}"
    );
    response["AutomationExecution"].clone()
}

/// Let the clock reach the pickup every execution of [`REGION`] is waiting for.
fn pick_up(engine: &Arc<engine::InMemoryEngine>) {
    let long_ago = SystemTime::now() - Duration::from_secs(3_600);
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    for ((held, _), execution) in store.automation_executions.iter_mut() {
        if held == REGION && execution.runnable_at.is_some() {
            execution.runnable_at = Some(long_ago);
        }
    }
}

/// The ids of the executions `parent_id` started, in the order the parent holds them.
fn children_of(engine: &Arc<engine::InMemoryEngine>, parent_id: &str) -> Vec<String> {
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let store = state.lock();
    store
        .automation_execution(REGION, parent_id)
        .map(|parent| parent.children.clone())
        .unwrap_or_default()
}

/// Read `parent_id`, releasing the children the clock owes, until it has come to rest.
async fn settled(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    parent_id: &str,
) -> Value {
    let mut last = Value::Null;
    for _ in 0..READS_UNTIL_SETTLED {
        pick_up(engine);
        last = read(router, case, parent_id).await;
        if automation::TERMINAL_STATUSES.contains(&text(&last, "AutomationExecutionStatus").as_str())
        {
            return last;
        }
        ::tokio::task::yield_now().await;
    }
    panic!("case {case:?}: the rate-controlled automation never settled, last read {last}")
}

/// RULE: a start naming `TargetMaps` fans the runbook out over those maps — one child
/// execution per map, each running the runbook with the parameters that map binds — so the
/// parent reports one fan-out step per map and the summary of the children it started.
///
/// The rows differ along how many maps the start names, how many parameters each binds, how
/// many values it binds them to, and how many children run at once.
#[tokio::test]
async fn a_start_naming_target_maps_runs_one_child_per_map() {
    let (router, engine) = router_with_engine();
    // `Label` is a `StringList` so a map may bind SEVERAL values for one parameter, which is
    // one of the axes the rows below differ along.
    runbook(
        &router,
        "PerMap",
        &json!({
            "Hold": {"type": "String", "default": "PT0S"},
            "Label": {"type": "StringList", "default": ["none"]},
        }),
    )
    .await;

    // (case, the maps the start names, the MaxConcurrency it names)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "one map binding one parameter",
            json!([{"Hold": ["PT0S"]}]),
            None,
        ),
        (
            "two maps binding one parameter each",
            json!([{"Hold": ["PT0S"]}, {"Hold": ["PT1S"]}]),
            None,
        ),
        (
            "maps binding two parameters each",
            json!([
                {"Hold": ["PT0S"], "Label": ["left"]},
                {"Hold": ["PT1S"], "Label": ["right"]},
            ]),
            None,
        ),
        (
            "a map binding several values for one parameter",
            json!([{"Label": ["left", "right"]}]),
            None,
        ),
        (
            "three maps released one at a time",
            json!([{"Hold": ["PT0S"]}, {"Hold": ["PT1S"]}, {"Hold": ["PT2S"]}]),
            Some("1"),
        ),
    ];

    for (case, maps, concurrency) in rows {
        let mut start = json!({"DocumentName": "PerMap", "TargetMaps": maps.clone()});
        if let Some(concurrency) = concurrency {
            start["MaxConcurrency"] = json!(concurrency);
        }
        let declared = maps.as_array().cloned().unwrap_or_default();
        let parent_id = started(&router, case, &start).await;

        // One child per map, each carrying that map's parameters as its own.
        let children = children_of(&engine, &parent_id);
        assert_eq!(
            children.len(),
            declared.len(),
            "case {case:?}: expected one child per target map, got {children:?}"
        );
        for (child_id, map) in children.iter().zip(declared.iter()) {
            let child = read(&router, case, child_id).await;
            for (parameter, values) in map.as_object().cloned().unwrap_or_default() {
                assert_eq!(
                    child["Parameters"][&parameter], values,
                    "case {case:?}: expected the child to run with {parameter}={values}, got \
                     {child}"
                );
            }
            assert_eq!(
                text(&child, "ParentAutomationExecutionId"),
                parent_id,
                "case {case:?}: expected the child to name its parent, got {child}"
            );
            assert_eq!(
                child["StepExecutions"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|step| text(step, "StepName"))
                    .collect::<Vec<String>>(),
                vec!["only".to_string()],
                "case {case:?}: expected the child to walk the runbook's own step, got {child}"
            );
        }

        // The parent walks no step of the runbook: its own steps are the fan-out, one per map.
        let parent = settled(&router, &engine, case, &parent_id).await;
        assert_eq!(
            parent["StepExecutions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|step| (text(step, "Action"), text(step, "StepStatus")))
                .collect::<Vec<(String, String)>>(),
            declared
                .iter()
                .map(|_| (EXECUTE_AUTOMATION.to_string(), "Success".to_string()))
                .collect::<Vec<(String, String)>>(),
            "case {case:?}: expected one fan-out step per map, each where its child got to, \
             got {parent}"
        );

        // "A summary of the child executions that a rate control execution started for its
        // targets": every child started, completed and succeeded.
        let counted = i64::try_from(declared.len()).expect("the row names a few maps");
        assert_eq!(
            parent["TargetsSummary"],
            json!({
                "TotalCount": counted,
                "StartedCount": counted,
                "CompletedCount": counted,
                "SuccessfulCount": counted,
                "FailedCount": 0,
            }),
            "case {case:?}: expected the summary of the children the start began, got {parent}"
        );
    }
}

/// RULE, the negative control: an execution that fans out over nothing is not a rate control
/// execution, so the read of it carries no `TargetsSummary` — "this field is returned only for
/// rate control executions".
#[tokio::test]
async fn an_execution_that_fans_out_over_nothing_reports_no_targets_summary() {
    let (router, engine) = router_with_engine();
    runbook(&router, "PerMap", &json!({"Hold": {"type": "String", "default": "PT0S"}})).await;

    let case = "a start that names no target member at all";
    let id = started(
        &router,
        case,
        &json!({"DocumentName": "PerMap", "Parameters": {"Hold": ["PT0S"]}}),
    )
    .await;
    pick_up(&engine);
    let execution = read(&router, case, &id).await;
    assert_eq!(
        execution["TargetsSummary"],
        Value::Null,
        "case {case:?}: expected no summary for an execution that started no child, got \
         {execution}"
    );
    assert!(
        children_of(&engine, &id).is_empty(),
        "case {case:?}: expected an execution that fanned out over nothing to have started no \
         child"
    );
    // And the parent's own steps are the runbook's, because it walks them itself.
    assert_eq!(
        execution["StepExecutions"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|step| text(step, "StepName"))
            .collect::<Vec<String>>(),
        vec!["only".to_string()],
        "case {case:?}: expected the execution to walk the runbook's own steps, got {execution}"
    );
}

/// The parameters a target map binds are the child's own, whichever order the map's keys
/// arrive in: a read of the child reports every one of them.
#[tokio::test]
async fn a_childs_parameters_carry_every_binding_of_its_map() {
    let (router, engine) = router_with_engine();
    runbook(
        &router,
        "PerMap",
        &json!({
            "Hold": {"type": "String", "default": "PT0S"},
            "Label": {"type": "StringList", "default": ["none"]},
        }),
    )
    .await;

    let case = "a map binding both of the runbook's parameters";
    let parent_id = started(
        &router,
        case,
        &json!({
            "DocumentName": "PerMap",
            "TargetMaps": [{"Label": ["only"], "Hold": ["PT0S"]}],
        }),
    )
    .await;
    let children = children_of(&engine, &parent_id);
    assert_eq!(
        children.len(),
        1,
        "case {case:?}: expected the one map to start one child, got {children:?}"
    );
    let child = read(&router, case, &children[0]).await;
    let bound: BTreeMap<String, Value> = child["Parameters"]
        .as_object()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .collect();
    assert_eq!(
        bound,
        BTreeMap::from([
            ("Hold".to_string(), json!(["PT0S"])),
            ("Label".to_string(), json!(["only"])),
        ]),
        "case {case:?}: expected the child to carry every binding of its map, got {child}"
    );
}

/// Every value every map of `maps` binds, which is what a fan-out step's identity must NOT
/// carry.
fn bound_values(maps: &[Value]) -> Vec<String> {
    maps.iter()
        .flat_map(|map| map.as_object().cloned().unwrap_or_default())
        .flat_map(|(_parameter, values)| values.as_array().cloned().unwrap_or_default())
        .map(|value| value.as_str().unwrap_or_default().to_string())
        .filter(|value| !value.is_empty())
        .collect()
}

/// What the parent's fan-out step for the map at `position` is named: the fixed text
/// `Target_` and the map's 1-based place in the list the start submitted.
///
/// SOURCE: the form AWS names a target-map fan-out's parent steps in — fixed text plus the
/// index, where the index is the only part that varies with the request.
fn fan_out_step_name(position: usize) -> String {
    format!("Target_{}", position + 1)
}

/// RULE: a target map is identified in the parent by its own PLACE in the submitted
/// `TargetMaps` list — the fan-out step for the map at index n is named `Target_<n+1>`, and
/// its `StepExecutionId` is the id of the child execution that invocation began — so what the
/// map BINDS belongs to the child alone: the keys and values a map names appear in the
/// child's `Parameters` and in no part of the parent's step identity.
///
/// The rows differ along what the rule generalises over: how many maps the start names, how
/// many parameters each binds, how many values it binds them to, the order the keys arrive
/// in, and maps that bind the very same values as each other — which a name read off the
/// payload could not tell apart at all.
///
/// (The other way a start fans out — `Targets` bound to a `TargetParameterName`, where ONE
/// value identifies each unit — names its steps by that value, which
/// `all/rate_control_fan_out_steps.rs` asserts.)
#[tokio::test]
async fn a_fan_out_steps_identity_is_its_maps_place_and_the_child_it_began() {
    let (router, engine) = router_with_engine();
    runbook(
        &router,
        "PerMap",
        &json!({
            "Hold": {"type": "String", "default": "PT0S"},
            "Label": {"type": "StringList", "default": ["none"]},
        }),
    )
    .await;

    // (case, the maps the start names)
    let rows: Vec<(&str, Value)> = vec![
        ("one map binding one parameter", json!([{"Hold": ["PT0S"]}])),
        (
            "two maps binding one parameter each",
            json!([{"Hold": ["PT0S"]}, {"Hold": ["PT1S"]}]),
        ),
        (
            "maps binding two parameters each",
            json!([
                {"Hold": ["PT0S"], "Label": ["first"]},
                {"Hold": ["PT1S"], "Label": ["second"]},
            ]),
        ),
        (
            "maps binding several values for one parameter",
            json!([{"Label": ["left", "right"]}, {"Label": ["only"]}]),
        ),
        (
            "maps whose keys arrive in the other order",
            json!([
                {"Label": ["second"], "Hold": ["PT1S"]},
                {"Hold": ["PT0S"], "Label": ["first"]},
            ]),
        ),
        (
            "three maps binding the very same values",
            json!([{"Hold": ["PT0S"]}, {"Hold": ["PT0S"]}, {"Hold": ["PT0S"]}]),
        ),
    ];

    for (case, maps) in rows {
        let declared = maps.as_array().cloned().unwrap_or_default();
        let expected_names: Vec<String> = (0..declared.len()).map(fan_out_step_name).collect();
        let parent_id = started(
            &router,
            case,
            &json!({"DocumentName": "PerMap", "TargetMaps": maps.clone()}),
        )
        .await;

        let parent = read(&router, case, &parent_id).await;
        let steps = parent["StepExecutions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let names: Vec<String> = steps.iter().map(|step| text(step, "StepName")).collect();
        assert_eq!(
            names, expected_names,
            "case {case:?}: expected one fan-out step per map, named for its place in the \
             submitted list, got {parent}"
        );
        // Nothing a map binds is part of the parent's step identity.
        for value in bound_values(&declared) {
            for name in &names {
                assert!(
                    !name.contains(&value),
                    "case {case:?}: expected no fan-out step name to carry the bound value \
                     {value:?}, got {name:?}"
                );
            }
        }

        // Each step's `StepExecutionId` is the child execution that invocation began, in the
        // one fan-out order.
        let children = children_of(&engine, &parent_id);
        assert_eq!(
            steps
                .iter()
                .map(|step| text(step, "StepExecutionId"))
                .collect::<Vec<String>>(),
            children,
            "case {case:?}: expected each fan-out step to name the child it began, got {parent}"
        );
        for (position, (step, map)) in steps.iter().zip(declared.iter()).enumerate() {
            let followed = text(step, "StepExecutionId");
            let child = read(&router, case, &followed).await;
            assert_eq!(
                text(&child, "ParentAutomationExecutionId"),
                parent_id,
                "case {case:?}: expected the run {followed} the step {} began to name its \
                 parent, got {child}",
                fan_out_step_name(position)
            );
            for (parameter, values) in map.as_object().cloned().unwrap_or_default() {
                assert_eq!(
                    child["Parameters"][&parameter], values,
                    "case {case:?}: expected the map's binding {parameter}={values} to be the \
                     child's own parameter, got {child}"
                );
            }
        }

        // The identity is the map's place, not a status: the walk leaves the names where they
        // were once every child has run.
        let settled = settled(&router, &engine, case, &parent_id).await;
        assert_eq!(
            settled["StepExecutions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|step| text(step, "StepName"))
                .collect::<Vec<String>>(),
            expected_names,
            "case {case:?}: expected the fan-out steps to keep their names once the children \
             ran, got {settled}"
        );
    }
}
