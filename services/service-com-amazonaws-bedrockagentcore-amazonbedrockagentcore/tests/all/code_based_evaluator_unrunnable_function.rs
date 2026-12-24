// SPDX-License-Identifier: CC0-1.0

//! What an on-demand evaluation reports when the evaluator's own function CANNOT RUN: the
//! function AWS Lambda holds for the evaluator the AgentCore control plane holds carries no
//! readable deployment package, so nothing ever rates the unit.
//!
//! RULE: the verdict of a code-based evaluation is the FUNCTION's, so a unit whose function
//! produced no verdict reports why instead — it is never a rating nothing produced, and never
//! a success that hides the failure — while the result still names the unit it was asked
//! about.
//!
//! The sibling suite [`crate::code_based_evaluator`] pins what an evaluator whose function
//! DOES answer reports, over every level and every kind of answer; this row is the one its
//! function cannot reach, and it shares that suite's harness (the three services on one
//! engine, the evaluator create and the `Evaluate` call) rather than writing it twice.

use serde_json::{json, Value};

use crate::code_based_evaluator::{call, create_evaluator, evaluate, router, ROLE_ARN, SESSION};

/// A deployment package as `Code.ZipFile` carries it: base64 in a `restJson1` JSON body.
/// These bytes are no readable archive, so the function they deploy cannot run — which is
/// exactly the case this suite is about.
const UNREADABLE_PACKAGE: &str = "UEsDBAoAAAAAAAAAAAA=";

/// The `errorCode` a result carries when the evaluator's function never answered.
const NOT_INVOKED: &str = "LambdaInvocationFailed";

/// RULE (see the module docs): an evaluation whose evaluator function did not answer carries
/// no rating — the result says the function was not invoked, and `Evaluate` reports the
/// context it was asked about rather than a score nothing produced.
#[tokio::test]
async fn an_evaluator_whose_function_cannot_run_is_reported_unrated() {
    let router = router();

    // A function Lambda HOLDS — so the create of the evaluator naming it is accepted — and
    // cannot execute, so the evaluation reaches no verdict.
    let (status, created) = call(
        &router,
        "lambda",
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": "unrunnable-evaluator",
            "Role": ROLE_ARN,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": {"ZipFile": UNREADABLE_PACKAGE},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: Lambda must hold the function, got {status} with {created}"
    );
    let function = created["FunctionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the create reports a FunctionArn, got {created}"))
        .to_string();

    let evaluator_id = create_evaluator(&router, "unrunnableeval", "SESSION", &function).await;
    let (status, answered) = evaluate(&router, &evaluator_id, None, Vec::new()).await;
    assert_eq!(
        status, 200,
        "Evaluate must be served, got {status} with {answered}"
    );
    let result = answered["evaluationResults"][0].clone();
    assert_eq!(
        (
            result["errorCode"].as_str(),
            result["label"].clone(),
            result["value"].clone(),
            result.pointer("/context/spanContext/sessionId").cloned(),
        ),
        (
            Some(NOT_INVOKED),
            Value::Null,
            Value::Null,
            Some(json!(SESSION))
        ),
        "an evaluation whose function did not answer must report that rather than a rating, \
         got {result}"
    );
    assert!(
        result["errorMessage"]
            .as_str()
            .unwrap_or_default()
            .contains("was not invoked"),
        "the result must say the function was not invoked, got {result}"
    );
}
