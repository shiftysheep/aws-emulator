// SPDX-License-Identifier: CC0-1.0

//! How this service answers a request it cannot reach its own store for.
//!
//! The rule under test, asserted over EVERY operation this service serves rather than one
//! call: the service's own store being unreachable is a failure of the SERVICE, so every
//! operation reports it with the server-fault shape this service models for it — HTTP 500
//! `InternalServerException`, carrying the same sentence — and never as a refusal of the
//! REQUEST, whose 4xx codes tell a client it sent something wrong. The same requests
//! against an engine that DOES carry the store are judged on their own merits instead, so
//! the 500 is about the store and nothing else.
//!
//! The condition is reproduced by mounting this service on an engine carrying no service
//! store at all, which is what this crate's `state::service_state` answers `None` for.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state;
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::plan_lifecycle::{call, error_code, error_message, router, ACCOUNT};

/// The sentence this service states the condition with, written here as a literal so the
/// test pins the wording rather than reading it from the code under test.
const STORE_UNAVAILABLE: &str = "the Region switch plan store is unavailable";

/// An engine carrying no service store at all: every handler reaches its store through
/// `state::service_state`, which answers `None` for an engine that is not the one holding
/// the stores — the one condition under test.
#[derive(Debug)]
struct StorelessEngine;

/// This one service mounted on an engine that holds no store.
fn storeless_router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // This suite exercises operation behaviour, not request signing.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_arcregionswitch_arcregionswitch::EmulatedService::with_engine(
            Arc::new(StorelessEngine),
        ),
    );
    router
}

/// A well-formed plan ARN, spelled the way `PlanArn`'s pattern requires
/// (`smithy_query(query="operation", operation="GetPlanEvaluationStatus", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
/// so the request passes the boundary validator and reaches the handler. Nothing resolves
/// it: the store it would be looked up in is the one that is not there.
fn plan_arn() -> String {
    format!("arn:aws:arc-region-switch::{ACCOUNT}:plan/store-unavailable:ab12cd")
}

/// One workflow, the shape `CreatePlan` and `UpdatePlan` require of their `workflows`
/// member: the action it performs, and no steps.
fn minimal_workflows() -> Value {
    json!([{"workflowTargetAction": "activate", "steps": []}])
}

/// An execution id of the form this service mints one in, `<region>/<16 hex digits>`.
fn execution_id() -> &'static str {
    "us-west-2/0123456789abcdef"
}

/// Every operation this service serves, with a request the boundary validator accepts, so
/// each one reaches its own store lookup. The rows differ along what the rule generalises
/// over: the kind of call (create, read, listing, mutation of an execution, tagging),
/// whether the operation's own model declares a server fault, and whether it addresses a
/// resource at all.
fn every_operation() -> Vec<(&'static str, Value)> {
    let plan = plan_arn();
    let execution = execution_id();
    vec![
        (
            "CreatePlan",
            json!({
                "name": "store-unavailable",
                "regions": ["us-east-1", "us-west-2"],
                "recoveryApproach": "activePassive",
                "executionRole": format!("arn:aws:iam::{ACCOUNT}:role/ArcRegionSwitchRole"),
                "workflows": minimal_workflows(),
            }),
        ),
        (
            "UpdatePlan",
            json!({
                "arn": plan,
                "executionRole": format!("arn:aws:iam::{ACCOUNT}:role/ArcRegionSwitchRole"),
                "workflows": minimal_workflows(),
            }),
        ),
        ("GetPlan", json!({"arn": plan})),
        ("GetPlanInRegion", json!({"arn": plan})),
        ("DeletePlan", json!({"arn": plan})),
        ("ListPlans", json!({})),
        ("ListPlansInRegion", json!({})),
        ("GetPlanEvaluationStatus", json!({"planArn": plan})),
        ("ListServiceQuotaWarnings", json!({})),
        ("ListRoute53HealthChecks", json!({"arn": plan})),
        ("ListRoute53HealthChecksInRegion", json!({"arn": plan})),
        ("ListTagsForResource", json!({"arn": plan})),
        ("TagResource", json!({"arn": plan, "tags": {"team": "retail"}})),
        (
            "UntagResource",
            json!({"arn": plan, "resourceTagKeys": ["team"]}),
        ),
        (
            "StartPlanExecution",
            json!({"planArn": plan, "targetRegion": "us-west-2", "action": "activate"}),
        ),
        ("ListPlanExecutions", json!({"planArn": plan})),
        (
            "GetPlanExecution",
            json!({"planArn": plan, "executionId": execution}),
        ),
        (
            "ListPlanExecutionEvents",
            json!({"planArn": plan, "executionId": execution}),
        ),
        (
            "CancelPlanExecution",
            json!({"planArn": plan, "executionId": execution}),
        ),
        (
            "UpdatePlanExecution",
            json!({"planArn": plan, "executionId": execution, "action": "pause"}),
        ),
        (
            "UpdatePlanExecutionStep",
            json!({
                "planArn": plan,
                "executionId": execution,
                "stepName": "shift",
                "comment": "the operator skipped it",
                "actionToTake": "skip",
            }),
        ),
        (
            "ApprovePlanExecutionStep",
            json!({
                "planArn": plan,
                "executionId": execution,
                "stepName": "shift",
                "approval": "approve",
            }),
        ),
    ]
}

/// RULE: an unreachable store is a server fault, so every operation answers it with HTTP
/// 500 `InternalServerException` and the same sentence — none of them reports it as a
/// refusal of the request.
#[tokio::test]
async fn an_unreachable_store_is_a_server_fault_for_every_operation() {
    let router = storeless_router();
    for (operation, request) in every_operation() {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 500,
            "case {operation:?}: expected 500, got {status} with {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "InternalServerException",
            "case {operation:?}: expected the error code \"InternalServerException\", got \
             {code:?} in {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, STORE_UNAVAILABLE,
            "case {operation:?}: expected the message {STORE_UNAVAILABLE:?}, got {message:?}"
        );
    }
}

/// RULE, the other way round: the 500 is about the store and nothing else — on an engine
/// that DOES carry this service's store, the same requests are judged on their own merits,
/// so a plan nothing holds is the client's not-found refusal rather than a server fault.
#[tokio::test]
async fn a_reachable_store_answers_the_same_requests_on_their_own_merits() {
    let router = router();
    let plan = plan_arn();
    // Operations that address a plan by ARN, each with the status its own class answers
    // the refusal at: the READS of a plan at the status this service answers a plan read's
    // unresolvable ARN with, the read addressed at an execution at the status the error
    // shape's `@httpError` names. The Region-scoped reads are left out: which ARNs they
    // resolve depends on the Region the call reached, which
    // tests/all/in_region_unresolvable_plan.rs pins.
    let rows: Vec<(&str, Value)> = vec![
        ("GetPlanEvaluationStatus", json!({"planArn": plan})),
        ("GetPlan", json!({"arn": plan})),
        ("ListPlanExecutions", json!({"planArn": plan})),
        ("ListTagsForResource", json!({"arn": plan})),
        (
            "GetPlanExecution",
            json!({"planArn": plan, "executionId": execution_id()}),
        ),
    ];
    for (operation, request) in rows {
        let (status, body) = call(&router, operation, &request).await;
        let expected = state::plan_not_found_status(operation);
        assert_eq!(
            status, expected,
            "case {operation:?}: expected {expected}, got {status} with {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "ResourceNotFoundException",
            "case {operation:?}: expected the error code \"ResourceNotFoundException\", got \
             {code:?} in {body}"
        );
    }
}
