// SPDX-License-Identifier: CC0-1.0

//! Which wire error code this service answers a refused ARGUMENT under.
//!
//! THE RULE UNDER TEST: a request this service's handlers refuse because an argument it
//! carries is invalid is answered at HTTP 400 under the code the REFUSING OPERATION's own
//! model binds for that. `StartPlanExecution` is the one operation here whose model
//! declares `IllegalArgumentException`, "The request processing has an invalid argument"
//! (`smithy_query(query="digest",
//! model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
//! so it answers that shape; `CreatePlan`, `UpdatePlan` and `TagResource` declare no error
//! shape for an invalid argument at all, so each of their refusals goes out under the code
//! this service's request validation answers with, `ValidationException` — the same code
//! the boundary validator and the shared page-marker refusal carry, so a client branching
//! on `__type` sees ONE code for one class of refusal per operation.
//!
//! The rows span what the rule generalises over: the operation (a create, an update, a
//! lifecycle call, a tagging call), the kind of invalid argument (a Region a plan does not
//! cover, a Region pair that names one Region twice, a tag key outside its modelled length,
//! more tags than a plan carries) and the member it arrives in (`primaryRegion`, `regions`,
//! a trigger's `targetRegion`, a workflow's `workflowTargetRegion`, `tags`, `targetRegion`).
//!
//! The second test pins the line the rule stops at: a plan the store does not hold is
//! `ResourceNotFoundException`, and a call the addressed resource's own lifecycle has moved
//! past is `IllegalStateException`. A value the MODEL's own constraints refuse never
//! reaches a handler and carries the boundary validator's `ValidationException`, and a page
//! marker this service could not have issued is refused under that same validation code
//! (see [`crate::pagination_token_refusal`]) — which is the code a handler's own argument
//! refusal carries too. Each keeps the status ITS class carries, which is why the rows
//! state the status beside the code.
//!
//! The request/response helpers are shared with [`crate::plan_lifecycle`]: every case
//! drives the emulator through the same `MultiServiceRouter::dispatch` the router serves on
//! a socket (`awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`).

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state::{
    MAX_TAGS_PER_PLAN, PLAN_READ_NOT_FOUND_STATUS, TAG_KEY_MAX_LENGTH, TAG_VALUE_MAX_LENGTH,
};

use crate::plan_lifecycle::{
    call, create_plan, create_request, default_workflows, error_code, error_message, router,
    workflow, ACCOUNT,
};

/// The Region pair the fixture plan covers, and a Region outside it.
const PLAN_REGIONS: [&str; 2] = ["us-east-1", "us-west-2"];
const UNCOVERED_REGION: &str = "eu-west-1";

/// The code this service answers a request its own validation will not act on with — what
/// an operation whose model declares no shape for an invalid argument refuses one under.
const VALIDATION: &str = "ValidationException";

/// The shape the model declares for an invalid argument, answered by the operations whose
/// own model declares it — of the operations below, `StartPlanExecution` alone.
const MODELLED_INVALID_ARGUMENT: &str = "IllegalArgumentException";

/// A `nextToken` no page of this service ever handed out: its tokens are values it
/// serialises itself, and this is not one.
const UNISSUED_TOKEN: &str = "forged-page-token-never-issued";

/// One trigger designating `region`, in the form `TriggerList`'s member takes
/// (`smithy_query(query="shape", shape="Trigger",
/// model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`:
/// `targetRegion`, `action`, `conditions` and `minDelayMinutesBetweenExecutions` are
/// required).
fn trigger_targeting(region: &str) -> Value {
    json!([{
        "targetRegion": region,
        "action": "activate",
        "conditions": [{"associatedAlarmName": "app-health", "condition": "red"}],
        "minDelayMinutesBetweenExecutions": 30,
    }])
}

/// One workflow designating `region` as the Region it targets.
fn workflow_targeting(region: &str) -> Value {
    let mut entry = workflow("activate", &["only-step"]);
    entry["workflowTargetRegion"] = json!(region);
    json!([entry])
}

/// `count` distinct tags, so a row can carry more of them than a plan takes.
fn bulk_tags(count: usize) -> Value {
    let tags: serde_json::Map<String, Value> = (0..count)
        .map(|index| (format!("key-{index}"), json!("value")))
        .collect();
    Value::Object(tags)
}

/// A `CreatePlan` request over the fixture's Region pair, with `break_one` applied to it.
fn create_plan_request(name: &str, break_one: impl FnOnce(&mut Value)) -> Value {
    let mut request = create_request(name, PLAN_REGIONS, "activePassive", default_workflows());
    break_one(&mut request);
    request
}

/// An `UpdatePlan` request carrying the plan's whole mutable configuration, with `break_one`
/// applied to it.
fn update_plan_request(arn: &str, break_one: impl FnOnce(&mut Value)) -> Value {
    let mut request = json!({
        "arn": arn,
        "executionRole": format!("arn:aws:iam::{ACCOUNT}:role/ArcRegionSwitchRole"),
        "workflows": default_workflows(),
    });
    break_one(&mut request);
    request
}

/// Every refusal of an invalid argument this service can be asked for from a store holding
/// one plan: the case, the operation, the request that earns it, and the code that
/// operation's own model binds for it.
fn invalid_argument_rows(arn: &str) -> Vec<(&'static str, &'static str, Value, &'static str)> {
    let too_long_key = "k".repeat(TAG_KEY_MAX_LENGTH + 1);
    vec![
        (
            "CreatePlan with a primary Region the plan does not cover",
            "CreatePlan",
            create_plan_request("uncovered-primary", |request| {
                request["primaryRegion"] = json!(UNCOVERED_REGION);
            }),
            VALIDATION,
        ),
        (
            "CreatePlan with a Region pair that names one Region twice",
            "CreatePlan",
            create_plan_request("duplicate-pair", |request| {
                request["regions"] = json!([PLAN_REGIONS[0], PLAN_REGIONS[0]]);
            }),
            VALIDATION,
        ),
        (
            "CreatePlan with a trigger targeting a Region the plan does not cover",
            "CreatePlan",
            create_plan_request("uncovered-trigger", |request| {
                request["triggers"] = trigger_targeting(UNCOVERED_REGION);
            }),
            VALIDATION,
        ),
        (
            "CreatePlan with a workflow targeting a Region the plan does not cover",
            "CreatePlan",
            create_plan_request("uncovered-workflow", |request| {
                request["workflows"] = workflow_targeting(UNCOVERED_REGION);
            }),
            VALIDATION,
        ),
        (
            "CreatePlan with a tag key one character past its modelled length",
            "CreatePlan",
            create_plan_request("long-tag-key", |request| {
                request["tags"] = json!({ too_long_key.clone(): "value" });
            }),
            VALIDATION,
        ),
        (
            "CreatePlan with one tag more than a plan carries",
            "CreatePlan",
            create_plan_request("too-many-tags", |request| {
                request["tags"] = bulk_tags(MAX_TAGS_PER_PLAN + 1);
            }),
            VALIDATION,
        ),
        (
            "UpdatePlan with a workflow targeting a Region the plan does not cover",
            "UpdatePlan",
            update_plan_request(arn, |request| {
                request["workflows"] = workflow_targeting(UNCOVERED_REGION);
            }),
            VALIDATION,
        ),
        (
            "StartPlanExecution targeting a Region the plan does not cover",
            "StartPlanExecution",
            json!({"planArn": arn, "targetRegion": UNCOVERED_REGION, "action": "activate"}),
            MODELLED_INVALID_ARGUMENT,
        ),
        (
            "TagResource with a tag key one character past its modelled length",
            "TagResource",
            json!({"arn": arn, "tags": { too_long_key.clone(): "value" }}),
            VALIDATION,
        ),
    ]
}

/// RULE: every refusal of an invalid argument carries HTTP 400 and the code the refusing
/// operation's own model binds for that, whichever member earned it.
#[tokio::test]
async fn every_refused_argument_carries_the_code_its_operation_binds() {
    let router = router();
    let arn = create_plan(&router, "argument-code", PLAN_REGIONS).await;

    for (case, operation, request, expected_code) in invalid_argument_rows(&arn) {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {operation} expected 400, got {status} with {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, expected_code,
            "case {case:?}: {operation} expected {expected_code}, got {code:?} in {body}"
        );
        let message = error_message(&body);
        assert!(
            !message.is_empty(),
            "case {case:?}: {operation} expected a refusal the caller can act on, got {body}"
        );
    }

    // The refused writes left the store exactly as the fixture made it: one plan, at the
    // revision it was created at, carrying no tags and no triggers of its own.
    let (status, plans) = call(&router, "ListPlans", &json!({})).await;
    assert_eq!(
        status, 200,
        "case \"the refusals stored nothing\": ListPlans expected 200, got {status} with {plans}"
    );
    let stored: Vec<String> = plans["plans"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|plan| plan["arn"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        stored,
        vec![arn.clone()],
        "case \"the refusals stored nothing\": expected only the fixture plan, got {plans}"
    );
    let (status, fetched) = call(&router, "GetPlan", &json!({"arn": &arn})).await;
    assert_eq!(
        status, 200,
        "case \"the refusals wrote nothing\": GetPlan expected 200, got {status} with {fetched}"
    );
    assert_eq!(
        fetched["plan"]["version"],
        json!("1"),
        "case \"the refusals wrote nothing\": expected the plan still at version 1, got {fetched}"
    );
    let (status, tags) = call(&router, "ListTagsForResource", &json!({"arn": &arn})).await;
    assert_eq!(
        status, 200,
        "case \"the refusals tagged nothing\": ListTagsForResource expected 200, got {tags}"
    );
    assert_eq!(
        tags["resourceTags"],
        json!({}),
        "case \"the refusals tagged nothing\": expected no tags, got {tags}"
    );
}

/// RULE, the other side: the validation code is the code for a request this service's own
/// validation will not act on, so a refusal of another class keeps the code ITS class
/// carries — and a value the model's own constraints refuse never reaches a handler at all.
#[tokio::test]
async fn a_refusal_of_another_class_keeps_its_own_code() {
    let router = router();
    let arn = create_plan(&router, "other-classes", PLAN_REGIONS).await;
    // A plan nothing holds: the ARN above with another plan's name and seed, so it is of
    // the form `PlanArn`'s pattern admits and no plan is stored under it.
    let absent_arn = format!("arn:aws:arc-region-switch::{ACCOUNT}:plan/absent:zzzzzz");

    // Start an execution of the fixture plan: it holds the plan, which is what makes the
    // delete below a call the plan's own lifecycle does not allow.
    let (status, started) = call(
        &router,
        "StartPlanExecution",
        &json!({"planArn": &arn, "targetRegion": PLAN_REGIONS[1], "action": "activate"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the holding execution\": StartPlanExecution expected 200, got {started}"
    );

    // (case, operation, request, the status and code the refusal carries)
    let rows: Vec<(&str, &str, Value, u16, &str)> = vec![
        (
            "a recovery approach outside the enum the model declares",
            "CreatePlan",
            create_plan_request("bad-approach", |request| {
                request["recoveryApproach"] = json!("activeStandby");
            }),
            400,
            "ValidationException",
        ),
        (
            "a tag value one character past its modelled length",
            "TagResource",
            json!({"arn": &arn, "tags": {"key": "v".repeat(TAG_VALUE_MAX_LENGTH + 1)}}),
            400,
            "ValidationException",
        ),
        (
            "a page marker no page of this service ever handed out",
            "ListPlanExecutions",
            json!({"planArn": &arn, "nextToken": UNISSUED_TOKEN}),
            400,
            "ValidationException",
        ),
        (
            "the same marker on an account-wide listing",
            "ListPlans",
            json!({"nextToken": UNISSUED_TOKEN}),
            400,
            "ValidationException",
        ),
        (
            "a plan the store does not hold",
            "GetPlan",
            json!({"arn": &absent_arn}),
            PLAN_READ_NOT_FOUND_STATUS,
            "ResourceNotFoundException",
        ),
        (
            "a plan an execution of its own still holds",
            "DeletePlan",
            json!({"arn": &arn}),
            400,
            "IllegalStateException",
        ),
    ];

    for (case, operation, request, expected_status, expected_code) in rows {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: {operation} expected {expected_status}, got {status} with {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, expected_code,
            "case {case:?}: {operation} expected {expected_code}, got {code:?} in {body}"
        );
    }
}
