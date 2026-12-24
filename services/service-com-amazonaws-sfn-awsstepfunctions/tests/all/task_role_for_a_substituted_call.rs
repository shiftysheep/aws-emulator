// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the actions a `Task` state's execution role is judged for when
//! this service performs the state's work through a call of its OWN, driven over both
//! services' wire protocols through the production `MultiServiceRouter` with Step
//! Functions and IAM mounted on ONE engine — the shape `core/router/src/lib.rs` mounts
//! them in — so the policies the decision reads are the documents IAM's own handlers
//! wrote.
//!
//! The rule under test: a `Task` state's integration call is judged against the IAM
//! actions THAT INTEGRATION publishes, over the resource its request names — and a call
//! this emulator substitutes internally to perform the very same work asks the execution
//! role for nothing further. The nested-execution run-a-job (`.sync`) pattern is the case:
//! an EXPRESS child has no execution-scoped read for the pattern's reporting call to poll,
//! so this service runs that child to completion in one call of its own API, and a role
//! that holds the pattern's own `states:StartExecution` on the child runs it — exactly as
//! it runs a STANDARD child, which the same pattern performs through the integration's own
//! calls. A role the documents in force do NOT grant that action to is refused, naming that
//! action and the child the request named, whichever workflow type the child is: the
//! substitution changes how the work is performed, not what the role is asked for.
//!
//! The rows differ along what the rule generalises over: the workflow type of the child
//! (EXPRESS, which is performed by the substituted call, and STANDARD, which is not), the
//! revision of the pattern the `Resource` asks for (`.sync` and `.sync:2`), and what the
//! role's documents say about starting that child (a grant over it, and a grant over
//! another state machine only).
//!
//! The harness (`Chain`, the trust document, the refusal metadata and the masking of a
//! refused request's id) is `tests/all/task_execution_role.rs`'s and the session a refusal
//! blames is read by `tests/all/task_refusal_session_principal.rs`'s reader;
//! `tests/all/main.rs` picks this file up, so each is reached through `crate::<suite>`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::string;
use crate::task_execution_role::Chain;

/// A child that answers the `seed` it was handed, so the record the parent reads back is
/// the child's own work and not a document this suite wrote.
const CHILD: &str = r#"{"StartAt":"Echo","States":{"Echo":{"Type":"Pass","Parameters":{"value.$":"$.seed"},"End":true}}}"#;

/// The two revisions of the nested-execution run-a-job pattern, as a `Resource` names them.
const NESTED_SYNC: &str = "arn:aws:states:::states:startExecution.sync";
/// See [`NESTED_SYNC`].
const NESTED_SYNC_2: &str = "arn:aws:states:::states:startExecution.sync:2";

/// The action AWS publishes for the nested-execution integration, which is the one the
/// state's `Resource` asks the execution role for.
const START_ACTION: &str = "states:StartExecution";

/// The error a `Task` state reports when Step Functions refuses the call it made: this
/// service's base SDK exception, which is what an error the invoked operation does not
/// model is reported under.
const REFUSAL_ERROR: &str = "StepFunctions.AWSStepFunctionsException";

/// One row: the child's workflow type, the `Resource` its parent names and what the role's
/// documents say about starting that child.
struct Row {
    case: &'static str,
    express_child: bool,
    resource: &'static str,
    /// Whether the grant on the start is over the child this parent names, rather than over
    /// another state machine only.
    grants_this_child: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an Express child through the pattern's first revision",
            express_child: true,
            resource: NESTED_SYNC,
            grants_this_child: true,
        },
        Row {
            case: "an Express child through its second revision",
            express_child: true,
            resource: NESTED_SYNC_2,
            grants_this_child: true,
        },
        Row {
            case: "a Standard child, which the integration's own calls perform",
            express_child: false,
            resource: NESTED_SYNC_2,
            grants_this_child: true,
        },
        Row {
            case: "an Express child the grant does not cover",
            express_child: true,
            resource: NESTED_SYNC,
            grants_this_child: false,
        },
        Row {
            case: "a Standard child the grant does not cover",
            express_child: false,
            resource: NESTED_SYNC_2,
            grants_this_child: false,
        },
    ]
}

/// A parent whose one `Task` state runs `child_arn` through `resource` and reports what
/// the pattern answered.
fn parent_definition(child_arn: &str, resource: &str) -> String {
    json!({
        "StartAt": "RunChild",
        "States": {
            "RunChild": {
                "Type": "Task",
                "Resource": resource,
                "Parameters": { "StateMachineArn": child_arn, "Input": { "seed": "pass-me-on" } },
                "End": true,
            }
        }
    })
    .to_string()
}

/// A state machine of the row's workflow type on `definition`, as its ARN: the harness has
/// one create per type ([`Chain::machine`], [`Chain::express_machine`]).
async fn machine(
    chain: &Chain,
    name: &str,
    definition: &str,
    role_arn: &str,
    express: bool,
) -> String {
    match express {
        true => chain.express_machine(name, definition, role_arn).await,
        false => chain.machine(name, definition, role_arn).await,
    }
}

/// The documents a role running the pattern over `start_on` carries: the integration's own
/// `states:StartExecution` over that state machine, and the two actions the pattern's own
/// reporting and stopping calls are taken under.
fn policy(start_on: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            { "Effect": "Allow", "Action": START_ACTION, "Resource": start_on },
            {
                "Effect": "Allow",
                "Action": ["states:DescribeExecution", "states:StopExecution"],
                "Resource": "*",
            },
        ]
    })
}

/// A role that holds the pattern's published action over the child runs the pattern,
/// whichever workflow type that child is; a role that does not is refused, naming that
/// action and that child.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_role_is_judged_for_the_action_the_integration_publishes() {
    let chain = Chain::new();
    let unused = "arn:aws:iam::000000000000:role/unused";
    // The state machine every row's grant is written over when it does NOT cover the child
    // the parent names: a real resource of the account, so the policy is a grant and not a
    // reference to nothing.
    let elsewhere = machine(&chain, "sync-role-elsewhere", CHILD, unused, false).await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let child = machine(
            &chain,
            &format!("sync-role-child-{index}"),
            CHILD,
            unused,
            row.express_child,
        )
        .await;
        let start_on = match row.grants_this_child {
            true => child.clone(),
            false => elsewhere.clone(),
        };
        let role = chain
            .role(&format!("SyncChildRole{index}"), &policy(&start_on))
            .await;
        let parent = machine(
            &chain,
            &format!("sync-role-parent-{index}"),
            &parent_definition(&child, row.resource),
            &role,
            false,
        )
        .await;
        let (execution, described) = chain.ran(&parent, "only", case).await;

        if !row.grants_this_child {
            assert_eq!(
                (
                    described.get("status").and_then(Value::as_str),
                    described.get("error").and_then(Value::as_str),
                ),
                (Some("FAILED"), Some(REFUSAL_ERROR)),
                "case {case:?}: expected the refusal of a call the role may not make, got \
                 {described:?}"
            );
            let cause = string(&described, "cause");
            assert!(
                cause.contains(&format!("to perform: {START_ACTION} on resource: {child} ")),
                "case {case:?}: expected the refusal to name {START_ACTION} on the child the \
                 request named, got {cause:?}"
            );
            // And it blames the SESSION of the execution role, which is the identity the
            // call would have been made as.
            let principal = crate::task_refusal_session_principal::session_principal(&role, &cause);
            assert!(
                cause.contains(&principal),
                "case {case:?}: expected the refusal to blame {principal}, got {cause:?}"
            );
            continue;
        }

        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the pattern the role is granted to run, got {described:?}"
        );
        // The child really ran: the task's result is the record of the child's own run,
        // carrying the output its one state produced from the input the parent handed it.
        let reported: Value = serde_json::from_str(&string(&described, "output"))
            .unwrap_or_else(|why| panic!("case {case:?}: the output is JSON: {why}"));
        assert_eq!(
            reported.get("Status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the child's own status in the result, got {reported}"
        );
        let output = reported
            .get("Output")
            .and_then(Value::as_str)
            .map(|text| {
                serde_json::from_str::<Value>(text)
                    .unwrap_or_else(|why| panic!("case {case:?}: the child's output is JSON: {why}"))
            })
            .or_else(|| reported.get("Output").cloned())
            .unwrap_or_else(|| panic!("case {case:?}: expected the child's output in {reported}"));
        assert_eq!(
            output,
            json!({ "value": "pass-me-on" }),
            "case {case:?}: expected the document the child's own state produced, got {output}"
        );
        assert!(
            reported
                .get("ExecutionArn")
                .and_then(Value::as_str)
                .is_some_and(|arn| arn.contains(&format!("sync-role-child-{index}"))),
            "case {case:?}: expected the child execution's own ARN in the result, got {reported}"
        );
        assert!(
            !execution.is_empty(),
            "case {case:?}: expected the parent execution's ARN"
        );
    }
}
