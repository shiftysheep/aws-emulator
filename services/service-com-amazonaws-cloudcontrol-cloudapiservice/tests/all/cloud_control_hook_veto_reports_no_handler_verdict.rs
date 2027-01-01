// SPDX-License-Identifier: CC0-1.0

//! What a request a `FAIL`-mode Hook REFUSED reports, end to end over the wire.
//!
//! RULE: a Hook invoked at `PRE_PROVISION` runs "before … resource provisioning"
//! (`HookInvocationPoint`) and a `FAIL`-mode refusal "will fail the Hook invocation and the
//! request associated with it" (`HookProgressEvent$FailureMode`), so the request is failed
//! before the resource type's handler is entered: its terminal `ProgressEvent` reports
//! `OperationStatus` `FAILED` with the Hook's sentence in `StatusMessage` and NOTHING a handler
//! would have produced — no `ErrorCode`, which targets `HandlerErrorCode` and reports "for
//! requests with a status of FAILED, the associated error code … see Handler error codes", i.e.
//! the code a RESOURCE TYPE HANDLER returned; no `Identifier` for a create, "the primary
//! identifier for the resource" having no resource to identify; and no `ResourceModel`, no
//! change having been applied. The resource is left exactly as the request found it, which is
//! what the service that OWNS the type is asked.
//!
//! Why a client cares: a client tells a policy veto from a bad request by the presence of a
//! handler error code. A veto reported as one is read by provisioning tooling as malformed
//! input — rewritten, dropped and retried instead of surfaced as the guardrail it is — and a
//! vetoed create that still names an identifier, or a vetoed patch that reports the refused
//! value, tells that client the opposite of what happened.
//!
//! The rows differ along what the rule generalises over: WHICH action the Hook vetoes — a
//! `CREATE`, whose resource never came into existence, an `UPDATE`, whose resource exists and
//! keeps its pre-patch model, and a `DELETE`, whose resource exists and stays.
//!
//! Every case drives three services through one router: CloudFormation over its awsQuery wire
//! (the stack that ACTIVATES the Hook, and the registry read that reports its invocations),
//! Amazon S3 as a client's own `PutObject` does (the Guard rules the Hook evaluates), and the
//! service that OWNS the resource type (AWS Systems Manager), so what the request left behind
//! is read where the resource really lives.
//!
//! [`crate::cloud_control_hooks`] holds the same estate to WHICH Hooks a request invokes and
//! what each invocation reports; what only this suite pins is what the REQUEST a `FAIL`-mode
//! Hook refused reports, and that it changed nothing.
//!
//! Nothing here waits out a span: each request is polled to its terminal status.

use serde_json::{json, Value};

use crate::emulator::{element, progress, properties_of, text, Emulator, STATUS_FAILED};

/// The resource type every row acts on, which is what the Hook's `TargetNames` selects.
const TYPE_NAME: &str = "AWS::SSM::Parameter";

/// The bucket the rule set is staged in, and the key it is staged under.
const RULES_BUCKET: &str = "ccveto-guard-rules";
const RULES_KEY: &str = "allowed-value.guard";

/// The Hook's own type-name alias, which is the name its refusal names it by.
const ALIAS: &str = "Private::Veto::ParameterValue";

/// The fixed text CloudFormation words a Hook refusal with, whose only variable parts are the
/// Hook's own type name and the message its handler returned.
const REFUSAL_PREFIX: &str = "The following hook(s) failed: [";

/// The `HookStatus` an invocation that ran and REFUSED its target reports.
const HOOK_FAILED: &str = "HOOK_COMPLETE_FAILED";

/// The parameter value the rule set REFUSES, and the one it admits.
///
/// Source for the member: `AWS::SSM::Parameter`'s own `Value` ("the parameter value"), which
/// the type's schema declares neither create-only nor write-only — so one request can ask for
/// it and the next read reports what is really stored.
const REFUSED_VALUE: &str = "refused-value";
const ALLOWED_VALUE: &str = "allowed-value";

/// The rule set every row evaluates: it selects the parameters of the document the request acts
/// on and refuses the value above.
const RULES: &str = r"
let parameters = Resources.*[ Type == 'AWS::SSM::Parameter' ]

rule parameter_value_is_allowed when %parameters !empty {
  %parameters {
    Properties.Value != 'refused-value'
  }
}
";

/// The three actions a Hook's `Actions` filter selects on, which are the resource operations
/// this API performs.
const CREATE: &str = "CREATE";
const UPDATE: &str = "UPDATE";
const DELETE: &str = "DELETE";

/// One request a `FAIL`-mode Hook refuses.
struct Row {
    case: &'static str,
    /// The action the Hook's `Actions` filter admits, which is the action its veto stops.
    action: &'static str,
    /// Whether the resource the request acts on EXISTS when the request is made — which is
    /// whether the terminal event has a resource to name.
    resource_exists: bool,
    /// The value the parameter carries once the request has been refused, for a row whose
    /// resource exists: the one it carried before it, no request having changed anything.
    value_in_force: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a create the Hook refuses",
        action: CREATE,
        resource_exists: false,
        value_in_force: "",
    },
    Row {
        case: "a patch the Hook refuses",
        action: UPDATE,
        resource_exists: true,
        value_in_force: ALLOWED_VALUE,
    },
    Row {
        case: "a delete the Hook refuses",
        action: DELETE,
        resource_exists: true,
        value_in_force: REFUSED_VALUE,
    },
];

/// The template that activates a `FAIL`-mode Hook filtered to `action`.
fn hook_template(action: &str) -> String {
    json!({
        "Resources": {
            "Hook": {
                "Type": "AWS::CloudFormation::GuardHook",
                "Properties": {
                    "Alias": ALIAS,
                    "ExecutionRole": "arn:aws:iam::000000000000:role/hook-execution",
                    "RuleLocation": { "Uri": format!("s3://{RULES_BUCKET}/{RULES_KEY}") },
                    "FailureMode": "FAIL",
                    "HookStatus": "ENABLED",
                    "TargetOperations": ["CLOUD_CONTROL"],
                    "TargetFilters": {
                        "Actions": [action],
                        "InvocationPoints": ["PRE_PROVISION"],
                        "TargetNames": [TYPE_NAME],
                    },
                },
            },
        },
    })
    .to_string()
}

/// Stage the rule set as a client stages the Guard rules a Hook reads, and activate the Hook
/// that vetoes `action`.
async fn hook_estate(case: &str, action: &str) -> Emulator {
    let emulator = Emulator::with_hook_estate();
    let (status, _) = emulator
        .s3("PUT", &format!("/{RULES_BUCKET}"), "application/xml", b"")
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the rules bucket must be created, got {status}"
    );
    let (status, _) = emulator
        .s3(
            "PUT",
            &format!("/{RULES_BUCKET}/{RULES_KEY}"),
            "text/plain",
            RULES.as_bytes(),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the rule set must be staged, got {status}"
    );

    let stack = "ccveto-activation";
    let body = emulator
        .cfn_ok(
            "CreateStack",
            &[
                ("StackName", stack),
                ("TemplateBody", &hook_template(action)),
            ],
        )
        .await;
    assert!(
        !element(&body, "StackId").is_empty(),
        "case {case:?}: the Hook stack must be created, got {body}"
    );
    // Wait for the CONDITION — the stack holding the Hook has reached a terminal status — and
    // never for a span.
    let started = ::std::time::Instant::now();
    loop {
        let described = emulator
            .cfn_ok("DescribeStacks", &[("StackName", stack)])
            .await;
        let reached = element(&described, "StackStatus");
        if reached == "CREATE_COMPLETE" {
            break;
        }
        assert!(
            reached.ends_with("_IN_PROGRESS"),
            "case {case:?}: expected the Hook stack to complete, it reached {reached:?}"
        );
        assert!(
            started.elapsed() < ::std::time::Duration::from_secs(120),
            "case {case:?}: the Hook stack is still {reached:?}"
        );
        tokio::time::sleep(::std::time::Duration::from_millis(50)).await;
    }
    emulator
}

/// The desired state a row submits: a parameter of `name` carrying `value`.
fn desired_state(name: &str, value: &str) -> Value {
    json!({ "Name": name, "Type": "String", "Value": value })
}

/// The value AWS Systems Manager holds for the parameter `name`, as that service's own API
/// reports it — `None` when it holds no such parameter.
async fn held_value(emulator: &Emulator, name: &str) -> Option<String> {
    let (status, read) = emulator.ssm("GetParameter", json!({ "Name": name })).await;
    match status {
        200 => Some(text(&read["Parameter"], "Value")),
        _ => None,
    }
}

/// Make the request a row's Hook refuses, answering the `ProgressEvent` the accepting call
/// reported — having first put the resource there for a row that acts on one.
async fn vetoed_request(emulator: &Emulator, row: &Row, name: &str) -> Value {
    let (status, body) = match row.action {
        // A create of a model the rule set refuses: the resource exists nowhere beforehand.
        CREATE => {
            emulator
                .create(TYPE_NAME, &desired_state(name, REFUSED_VALUE), None)
                .await
        }
        // A patch that would put the refused value on a parameter that carries the admitted
        // one. The Hook targets the UPDATE alone, so the create that put the resource there
        // went ahead.
        UPDATE => {
            emulator
                .provision(TYPE_NAME, &desired_state(name, ALLOWED_VALUE))
                .await;
            emulator
                .update(
                    TYPE_NAME,
                    name,
                    &json!([{ "op": "replace", "path": "/Value", "value": REFUSED_VALUE }]),
                    None,
                )
                .await
        }
        // A delete of a parameter whose model IN FORCE — what a delete hands the Hook, there
        // being no desired state for one — the rule set refuses. The Hook targets the DELETE
        // alone, so the create that put the resource there went ahead.
        _ => {
            emulator
                .provision(TYPE_NAME, &desired_state(name, REFUSED_VALUE))
                .await;
            emulator.delete(TYPE_NAME, name).await
        }
    };
    assert_eq!(
        status, 200,
        "case {:?}: expected the {} request to be accepted, got {status} {body:?}",
        row.case, row.action
    );
    progress(&body)
}

#[tokio::test]
async fn a_hook_veto_fails_the_request_with_no_handler_verdict() {
    for row in ROWS {
        let case = row.case;
        let emulator = hook_estate(case, row.action).await;
        let name = format!("/ccveto/{}", row.action.to_ascii_lowercase());
        let accepted = vetoed_request(&emulator, row, &name).await;
        let request_token = text(&accepted, "RequestToken");
        let terminal = emulator.reaching(&request_token, &[STATUS_FAILED]).await;

        // The request is FAILED, and the reason is the Hook's own sentence.
        assert_eq!(
            text(&terminal, "OperationStatus"),
            STATUS_FAILED,
            "case {case:?}: expected the refused request to fail, got {terminal:?}"
        );
        assert_eq!(
            text(&terminal, "Operation"),
            row.action,
            "case {case:?}: expected the event to report the action it refused, got {terminal:?}"
        );
        let status_message = text(&terminal, "StatusMessage");
        assert!(
            status_message.starts_with(REFUSAL_PREFIX) && status_message.contains(ALIAS),
            "case {case:?}: expected the status message to name the Hook that stopped the \
             request, got {status_message:?}"
        );

        // ...and that is ALL it reports: no handler error code, because no handler ran.
        assert!(
            terminal.get("ErrorCode").is_none(),
            "case {case:?}: expected a vetoed request to carry no handler error code, got {:?}",
            terminal.get("ErrorCode")
        );
        // ...no resource model, because nothing was applied...
        assert!(
            terminal.get("ResourceModel").is_none(),
            "case {case:?}: expected a vetoed request to report no resource model, got {:?}",
            terminal.get("ResourceModel")
        );
        // ...and no primary identifier where the request would have been what brought the
        // resource into existence, while a request acting on one that is already there names it.
        match row.resource_exists {
            true => assert_eq!(
                text(&terminal, "Identifier"),
                name,
                "case {case:?}: expected the event to name the resource it acted on, got \
                 {terminal:?}"
            ),
            false => assert!(
                terminal.get("Identifier").is_none(),
                "case {case:?}: expected a vetoed create to name no resource, got {:?}",
                terminal.get("Identifier")
            ),
        }

        // Where the reason really lives besides the status message: the invocation that refused
        // the request.
        let (_, status_body) = emulator.status(&request_token).await;
        let reported = status_body
            .get("HooksProgressEvent")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            reported
                .iter()
                .map(|invocation| text(invocation, "HookStatus"))
                .collect::<Vec<String>>(),
            vec![HOOK_FAILED.to_string()],
            "case {case:?}: expected one invocation reporting the refusal, got {reported:?}"
        );

        // And the resource itself: the request left it exactly as it found it, which is what
        // the service that OWNS the type answers...
        let held = held_value(&emulator, &name).await;
        match row.resource_exists {
            true => assert_eq!(
                held.as_deref(),
                Some(row.value_in_force),
                "case {case:?}: expected the parameter to still carry the value in force when \
                 the request was made, got {held:?}"
            ),
            false => assert!(
                held.is_none(),
                "case {case:?}: expected a vetoed create to have provisioned nothing, got \
                 {held:?}"
            ),
        }

        // ...and what this API's own read of the resource answers.
        let (status, read) = emulator.get(TYPE_NAME, &name).await;
        match row.resource_exists {
            true => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the resource to still be readable, got {status} \
                     {read:?}"
                );
                let model = properties_of(&read["ResourceDescription"]);
                assert_eq!(
                    model.get("Value").and_then(Value::as_str),
                    Some(row.value_in_force),
                    "case {case:?}: expected the read model to carry the value in force, got \
                     {model:?}"
                );
            }
            false => assert_ne!(
                status, 200,
                "case {case:?}: expected the vetoed create's resource to be unreadable, got \
                 {read:?}"
            ),
        }
    }
}
