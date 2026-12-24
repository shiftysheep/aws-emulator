// SPDX-License-Identifier: CC0-1.0

//! What a harness hook decides when its Lambda target CANNOT ANSWER AT ALL — the function
//! holds no readable deployment package, or Lambda holds no such function.
//!
//! RULE: a Lambda hook target "invokes an Amazon Web Services Lambda function synchronously
//! and waits for its response", and `failureMode` is "the behavior when the Lambda function
//! times out, returns an error, or returns an invalid response. The default is DENY"
//! (`smithy_query(query="shape", shape="HarnessHookLambdaTarget,HarnessHookFailureMode")` on
//! the control plane's model). So an invocation that produced NO decision is settled by the
//! mode in force — never reported as an allow nobody gave — and the decision that mode
//! applies is reported as a `hookEvent` like any other and acted on.
//!
//! The sibling suite [`crate::harness_lambda_hooks`] pins the same rule for a target that
//! RUNS and answers something the model does not declare; the rows here span the two ways a
//! target answers nothing at all (a package that cannot be read, a function that does not
//! exist) under each value `HarnessHookFailureMode` declares and under the default a target
//! that states none gets. Everything the rows drive — the router over the three services,
//! the harness create and the invocation — is that suite's harness, shared rather than
//! written twice.

use serde_json::{json, Value};

use crate::harness_lambda_hooks::{
    call, conversation, create_harness, event_kinds, hook, hook_events, invoke_harness,
    lambda_target, stop_reasons, router, FAILURE_MODE_REASON, ROLE_ARN, STOP_END_TURN,
    STOP_HOOK_STOPPED,
};

/// A deployment package as `Code.ZipFile` carries it: base64 in a `restJson1` JSON body.
/// These bytes are no readable archive, so the function they deploy cannot run — which is
/// one of the two ways a hook target answers nothing.
const UNREADABLE_PACKAGE: &str = "UEsDBAoAAAAAAAAAAAA=";

/// A function ARN inside `HarnessLambdaFunctionArn`'s pattern that nothing creates: the
/// other way a hook target answers nothing.
const ABSENT_FUNCTION: &str = "arn:aws:lambda:us-west-2:000000000000:function:no-such-hook";

/// Create a function whose deployment package cannot be read, and answer the ARN Lambda
/// minted for it.
///
/// The sibling suite's `create_function` deploys a readable archive and waits for the
/// function to report itself invocable; this one deliberately deploys bytes that are no
/// archive, so there is nothing to wait for.
async fn create_unrunnable_function(
    router: &::smithy_server_runtime::MultiServiceRouter,
    name: &str,
) -> String {
    let (status, created) = call(
        router,
        "lambda",
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": name,
            "Role": ROLE_ARN,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": {"ZipFile": UNREADABLE_PACKAGE},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected HTTP 201 from Lambda CreateFunction, got {status} ({created})"
    );
    created["FunctionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: the create reports a FunctionArn, got {created}"))
        .to_string()
}

/// RULE (see the module docs): a hook target that answers nothing is settled by the
/// `failureMode` in force, and the decision that mode applies is reported and acted on.
#[tokio::test]
async fn a_hook_target_that_answers_nothing_is_settled_by_its_failure_mode() {
    let router = router();
    let unrunnable = create_unrunnable_function(&router, "unrunnable-hook").await;

    // (case, the function the hook names, the mode in force, the decision applied, the stop
    // reason the turn ends on)
    let rows: Vec<(&str, &str, Option<&str>, &str, &str)> = vec![
        (
            "a function that cannot run, under the documented default",
            unrunnable.as_str(),
            None,
            "deny",
            STOP_HOOK_STOPPED,
        ),
        (
            "a function that cannot run, under a mode that continues",
            unrunnable.as_str(),
            Some("allow"),
            "allow",
            STOP_END_TURN,
        ),
        (
            "a function that cannot run, under a mode that denies",
            unrunnable.as_str(),
            Some("deny"),
            "deny",
            STOP_HOOK_STOPPED,
        ),
        (
            "a function nothing created, under the documented default",
            ABSENT_FUNCTION,
            None,
            "deny",
            STOP_HOOK_STOPPED,
        ),
        (
            "a function nothing created, under a mode that continues",
            ABSENT_FUNCTION,
            Some("allow"),
            "allow",
            STOP_END_TURN,
        ),
    ];

    for (index, (case, arn, mode, decision, stop)) in rows.into_iter().enumerate() {
        let hooks: Value = json!([hook(
            "beforeInvocation",
            "screen",
            lambda_target(arn, mode)
        )]);
        let harness = create_harness(&router, &format!("settled{index}"), hooks, None).await;
        let frames = invoke_harness(&router, case, &harness, conversation()).await;
        let kinds = event_kinds(&frames);
        assert_eq!(
            hook_events(&frames),
            vec![(
                "screen".to_string(),
                "before_invocation".to_string(),
                decision.to_string(),
                FAILURE_MODE_REASON.to_string(),
            )],
            "case {case:?}: expected the mode's own decision to be reported, got the event \
             kinds {kinds:?}"
        );
        assert_eq!(
            stop_reasons(&frames),
            vec![stop.to_string()],
            "case {case:?}: expected the turn to end on {stop:?}, got the event kinds {kinds:?}"
        );
    }
}
