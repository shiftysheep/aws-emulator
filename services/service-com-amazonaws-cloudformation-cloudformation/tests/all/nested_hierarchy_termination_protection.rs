// SPDX-License-Identifier: CC0-1.0

//! TERMINATION PROTECTION over a NESTING HIERARCHY, and the deletion cascade that follows from
//! it, end to end over the awsQuery wire.
//!
//! RULE: termination protection belongs to the stack at the TOP of a nesting hierarchy. "For
//! nested stacks, termination protection is set on the root stack and can't be changed directly
//! on the nested stack"
//! (`smithy_query(query="doc",shape="Stack",member="EnableTerminationProtection")`, the same
//! sentence `UpdateTerminationProtection` carries), so a request that asks to change the flag on
//! a stack another stack's `AWS::CloudFormation::Stack` resource created is refused `400
//! ValidationError` and writes nothing, what such a stack REPORTS for
//! `EnableTerminationProtection` is the root stack's value, and deleting an unprotected root
//! therefore CASCADES: every stack below it is deleted, and so are the resources those stacks
//! created in the services that own them.
//!
//! The rows differ along what the rule generalises over: the DEPTH of the stack the request
//! names (the first level of nesting and the second), whether it names that stack by NAME or by
//! STACK ID, and whether it asks to ENABLE or to DISABLE protection. The root stack of the same
//! hierarchy is the row that must be accepted, which is what keeps the refusal from being a
//! refusal of every stack.
//!
//! The deletion cascade over a parent and ONE level of children, deployed both ways a client
//! deploys a template, is `nested_stack_cascade_delete.rs`; what this suite adds is the SECOND
//! level — the flag read and refused at a grandchild, and a cascade that has to reach the
//! bottom of a hierarchy two levels deep.
//!
//! Nothing here sleeps for a span the emulator owes: the store's due instants are pulled into
//! the past and an ordinary read settles them ([`settle_the_store`]), and every status is read
//! through the harness's poll-for-the-condition waiter.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::settle_the_store;
use crate::harness::{
    call, create_stack, member, physical_resource_id, refusal, router_with_engine, settled_stack,
    xml_blocks, xml_text, REGION,
};
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::stack_outputs::{output_for, wire_outputs};
use crate::template_by_reference::{create_staging_bucket, stage};
use crate::update_rollback_recovery::ssm;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The keys the two child templates are staged under.
const CHILD_KEY: &str = "nested-protection-child.json";
const GRANDCHILD_KEY: &str = "nested-protection-grandchild.json";

/// The root stack of the hierarchy every row is about.
const ROOT_STACK: &str = "nested-protection-root";

/// The logical id each level declares the level below it under.
const CHILD_ID: &str = "Child";
const GRANDCHILD_ID: &str = "Kid";

/// The output key every level publishes the parameter name under.
const PARAM_NAME_OUTPUT: &str = "ParamName";

/// The error code every awsQuery refusal of this service carries.
const VALIDATION_ERROR: &str = "ValidationError";

/// The error AWS Systems Manager refuses a read of a parameter it does not hold with, which is
/// what says the parameter the deepest stack created is gone.
const PARAMETER_NOT_FOUND: &str = "ParameterNotFound";

/// The deepest template: one Systems Manager parameter, whose generated name it publishes.
///
/// The parameter is what says the cascade reached the bottom of the hierarchy: it lives in the
/// service that OWNS it, so a read of that service decides whether it is still there.
fn grandchild_template() -> String {
    json!({
        "Resources": {
            "Param": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {"Type": "String", "Value": "nested-protection"}
            }
        },
        "Outputs": {PARAM_NAME_OUTPUT: {"Value": {"Ref": "Param"}}}
    })
    .to_string()
}

/// The middle template: one nested stack of its own, whose published name it passes upward.
fn child_template() -> String {
    json!({
        "Resources": {
            GRANDCHILD_ID: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": staged_url(GRANDCHILD_KEY)}
            }
        },
        "Outputs": {
            PARAM_NAME_OUTPUT: {
                "Value": {
                    "Fn::GetAtt": [GRANDCHILD_ID, format!("Outputs.{PARAM_NAME_OUTPUT}")]
                }
            }
        }
    })
    .to_string()
}

/// The root template: the first level of nesting, and the name the hierarchy published.
fn root_template() -> String {
    json!({
        "Resources": {
            CHILD_ID: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": staged_url(CHILD_KEY)}
            }
        },
        "Outputs": {
            "ChildParamName": {
                "Value": {"Fn::GetAtt": [CHILD_ID, format!("Outputs.{PARAM_NAME_OUTPUT}")]}
            }
        }
    })
    .to_string()
}

/// How a row's request names the stack it is about.
#[derive(Clone, Copy, Debug)]
enum Named {
    /// `StackName` carrying the stack's own name.
    ByName,
    /// `StackName` carrying the stack's id, which the member also accepts.
    ById,
}

/// Which stack of the hierarchy a row is about — one of the NESTED ones, since the row is about
/// the refusal; the root is the case the test makes on its own below.
#[derive(Clone, Copy, Debug)]
enum Level {
    /// The first level of nesting.
    Child,
    /// The second level of nesting.
    Grandchild,
}

/// One row: the stack the request names, how it names it, and what it asks for.
#[derive(Debug)]
struct Row {
    case: &'static str,
    level: Level,
    named: Named,
    enable: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the first level of nesting, named by its stack id, asked to enable",
        level: Level::Child,
        named: Named::ById,
        enable: true,
    },
    Row {
        case: "the first level of nesting, named by name, asked to disable",
        level: Level::Child,
        named: Named::ByName,
        enable: false,
    },
    Row {
        case: "the second level of nesting, named by its stack id, asked to enable",
        level: Level::Grandchild,
        named: Named::ById,
        enable: true,
    },
    Row {
        case: "the second level of nesting, named by name, asked to enable",
        level: Level::Grandchild,
        named: Named::ByName,
        enable: true,
    },
];

/// The sentence a refusal must read, which is the RULE with the substack's own id filled in.
///
/// Spelled out here rather than imported from the crate, because the sentence IS the
/// requirement: a reworded message must fail this suite. It names ONE stack — the substack the
/// request addressed — and no other stack of the hierarchy.
fn expected_refusal(stack_id: &str) -> String {
    format!("Termination protection cannot be updated due to stack [{stack_id}] being a substack")
}

/// Make every transition the hierarchy owes due, then poll one stack until it reports a status
/// that is not `*_IN_PROGRESS`, and answer that status with the answer it was read from.
///
/// `None` where this service no longer reports the stack at all, which is what a deletion
/// addressed by NAME leaves behind.
async fn settled(
    case: &str,
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    stack: &str,
) -> Option<(String, String)> {
    // The hierarchy settles level by level, each level's transition due an instant after the
    // call that started it: three levels, each with its own operation to conclude.
    for _ in 0..6 {
        settle_the_store(router, engine).await;
    }
    let body = settled_stack(case, router, REGION, stack).await;
    if body.is_empty() {
        return None;
    }
    let status = xml_text(&body, "StackStatus").unwrap_or_default();
    Some((status, body))
}

/// The `DescribeStacks` answer for one stack, which must be there.
async fn described(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStacks({stack}) must answer, got {code} {body}"
    );
    body
}

/// The stack id one stack reports for the nested stack under `logical_id`.
async fn nested_stack_id(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let id = physical_resource_id(router, case, stack, logical_id).await;
    assert!(
        id.starts_with("arn:"),
        "case {case:?}: expected {logical_id} of {stack} to report the nested stack's id, got \
         {id:?}"
    );
    id
}

/// Every resource the stack reports a FAILED status for, with the reason it gave.
///
/// `pub(crate)` because the sibling suite moved out of the router's target beside this one
/// (`nested_stack_parent_publishes_resolved_outputs.rs`) names the same account of a deployment
/// in its own diagnostics, so there is ONE reading of it.
pub(crate) async fn reported_failures(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    if code != 200 {
        return Vec::new();
    }
    xml_blocks(&body, "member")
        .into_iter()
        .filter(|event| {
            xml_text(event, "ResourceStatus").is_some_and(|status| status.contains("FAILED"))
        })
        .map(|event| {
            format!(
                "{}={}",
                xml_text(&event, "LogicalResourceId").unwrap_or_default(),
                xml_text(&event, "ResourceStatusReason").unwrap_or_default()
            )
        })
        .collect()
}

/// Ask `UpdateTerminationProtection` for one stack.
async fn protect(router: &MultiServiceRouter, stack: &str, enable: bool) -> (u16, String) {
    call(
        router,
        "UpdateTerminationProtection",
        &[
            member("StackName", stack),
            member(
                "EnableTerminationProtection",
                if enable { "true" } else { "false" },
            ),
        ],
    )
    .await
}

/// What `DescribeStacks` reports for one stack's `EnableTerminationProtection`.
async fn reported_protection(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let body = described(router, case, stack).await;
    xml_text(&body, "EnableTerminationProtection").unwrap_or_default()
}

/// One Systems Manager `GetParameter`, answered with the HTTP status, the error code the answer
/// carries and the answer itself.
async fn read_parameter(router: &MultiServiceRouter, name: &str) -> (u16, String, Value) {
    let (code, body) = ssm(router, "GetParameter", &json!({"Name": name})).await;
    let error_code = body
        .get("__type")
        .and_then(Value::as_str)
        .map(|code| code.rsplit(['#', '/']).next().unwrap_or(code).to_string())
        .unwrap_or_default();
    (code, error_code, body)
}

#[tokio::test]
async fn termination_protection_is_the_root_stacks_and_an_unprotected_root_cascades() {
    let (router, engine) = router_with_engine();
    create_staging_bucket(&router).await;
    stage(&router, GRANDCHILD_KEY, &grandchild_template()).await;
    stage(&router, CHILD_KEY, &child_template()).await;

    let (code, body) = create_stack(&router, ROOT_STACK, &root_template(), &[]).await;
    assert_eq!(
        code, 200,
        "setup: CreateStack must be accepted, got {code} {body}"
    );
    let (status, body) = settled("the hierarchy", &router, &engine, ROOT_STACK)
        .await
        .expect("the root stack just created");
    assert_eq!(
        status,
        status::CREATE_COMPLETE,
        "setup: the root stack must come up, got {status} {body}; failures {:?}",
        reported_failures(&router, ROOT_STACK).await
    );

    // The hierarchy, read the way a client follows it: each level's nested-stack resource
    // reports the stack below it by that stack's own id.
    let root_id = xml_text(&body, "StackId").unwrap_or_default();
    let child_id = nested_stack_id(&router, "the hierarchy", ROOT_STACK, CHILD_ID).await;
    let grandchild_id = nested_stack_id(&router, "the hierarchy", &child_id, GRANDCHILD_ID).await;
    let child_name = xml_text(
        &described(&router, "the hierarchy", &child_id).await,
        "StackName",
    )
    .unwrap_or_default();
    let grandchild_body = described(&router, "the hierarchy", &grandchild_id).await;
    let grandchild_name = xml_text(&grandchild_body, "StackName").unwrap_or_default();
    // The parameter the deepest stack created, read from the stack that created it: what says
    // the cascade reached the bottom is that Systems Manager no longer holds it.
    let parameter_name = output_for(&wire_outputs(&grandchild_body), PARAM_NAME_OUTPUT)
        .and_then(|output| output.value.clone())
        .unwrap_or_else(|| {
            panic!(
                "setup: the deepest stack must publish its parameter name, got {grandchild_body}"
            )
        });
    let (code, error_code, read) = read_parameter(&router, &parameter_name).await;
    assert_eq!(
        (code, error_code.as_str()),
        (200, ""),
        "setup: the parameter {parameter_name:?} the deepest stack created must be held, got \
         {code} with {read}"
    );

    for row in ROWS {
        let case = row.case;
        let (stack_id, stack_name) = match row.level {
            Level::Child => (child_id.clone(), child_name.clone()),
            Level::Grandchild => (grandchild_id.clone(), grandchild_name.clone()),
        };
        let named = match row.named {
            Named::ById => stack_id.clone(),
            Named::ByName => stack_name.clone(),
        };
        let (code, body) = protect(&router, &named, row.enable).await;
        assert_eq!(
            code, 400,
            "case {case:?}: the change must be refused, got {code} {body}"
        );
        let expected = expected_refusal(&stack_id);
        assert_eq!(
            refusal(&body),
            (VALIDATION_ERROR.to_string(), expected.clone()),
            "case {case:?}: expected the refusal to read {expected:?}, got {:?}",
            refusal(&body)
        );
        // That the refusal WROTE nothing is not observable through this operation's own read —
        // what a nested stack reports is the root's value either way — so it is asserted where
        // it can be: on the record itself, by the owning crate's unit table
        // (`state::stack_nesting`), and by the cascade at the end of this test, which a flag
        // written onto either child would have refused.
    }

    // The ROOT is where the flag lives, so the same call on it is carried out — and every stack
    // of the hierarchy then reports the value it was set to.
    let (code, body) = protect(&router, ROOT_STACK, true).await;
    assert_eq!(
        code, 200,
        "case \"the root stack, asked to enable\": the change must be carried out, got {code} \
         {body}"
    );
    for (level, stack) in [
        ("the root stack", root_id.as_str()),
        ("the first level of nesting", child_id.as_str()),
        ("the second level of nesting", grandchild_id.as_str()),
    ] {
        let reported = reported_protection(&router, level, stack).await;
        assert_eq!(
            reported, "true",
            "case \"a protected hierarchy\": expected {level} to report the root's protection, \
             got {reported:?}"
        );
    }
    // ...and the protection is in force: "if a user attempts to delete a stack with termination
    // protection enabled, the operation fails and the stack remains unchanged".
    let (code, body) = call(&router, "DeleteStack", &[member("StackName", ROOT_STACK)]).await;
    assert_eq!(
        code, 400,
        "case \"a protected hierarchy\": the root's deletion must be refused, got {code} {body}"
    );
    assert_eq!(
        refusal(&body),
        (
            VALIDATION_ERROR.to_string(),
            format!(
                "Stack [{ROOT_STACK}] cannot be deleted while TerminationProtection is enabled"
            )
        ),
        "case \"a protected hierarchy\": expected the documented refusal, got {:?}",
        refusal(&body)
    );

    let (code, body) = protect(&router, ROOT_STACK, false).await;
    assert_eq!(
        code, 200,
        "case \"the root stack, asked to disable\": the change must be carried out, got {code} \
         {body}"
    );
    for (level, stack) in [
        ("the root stack", root_id.as_str()),
        ("the first level of nesting", child_id.as_str()),
        ("the second level of nesting", grandchild_id.as_str()),
    ] {
        let reported = reported_protection(&router, level, stack).await;
        assert_eq!(
            reported, "false",
            "case \"an unprotected hierarchy\": expected {level} to report the root's cleared \
             protection, got {reported:?}"
        );
    }

    // The CASCADE: with nothing of the hierarchy protected, the root's deletion deletes every
    // stack below it, and the resources those stacks created.
    let case = "an unprotected hierarchy";
    let (code, body) = call(&router, "DeleteStack", &[member("StackName", ROOT_STACK)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DeleteStack must be accepted, got {code} {body}"
    );
    let (status, body) = settled(case, &router, &engine, &root_id)
        .await
        .expect("a deleted stack is still read by its id");
    assert_eq!(
        status,
        status::DELETE_COMPLETE,
        "case {case:?}: expected the root to be deleted, got {status} {body}; failures {:?}",
        reported_failures(&router, &root_id).await
    );
    // A stack whose deletion completed is no longer addressable by NAME.
    let (code, refused) = call(
        &router,
        "DescribeStacks",
        &[member("StackName", ROOT_STACK)],
    )
    .await;
    assert_eq!(
        code, 400,
        "case {case:?}: the deleted root must not be found by name, got {code} {refused}"
    );
    for (level, stack) in [
        ("the first level of nesting", child_id.as_str()),
        ("the second level of nesting", grandchild_id.as_str()),
    ] {
        let (status, body) = settled(case, &router, &engine, stack)
            .await
            .expect("a deleted stack is still read by its id");
        assert_eq!(
            status,
            status::DELETE_COMPLETE,
            "case {case:?}: expected {level} to be deleted with the root, got {status} {body}; \
             failures {:?}",
            reported_failures(&router, stack).await
        );
    }
    let (code, error_code, read) = read_parameter(&router, &parameter_name).await;
    assert_eq!(
        (code, error_code.as_str()),
        (400, PARAMETER_NOT_FOUND),
        "case {case:?}: expected the parameter {parameter_name:?} the deepest stack created to \
         be gone, got {code} with {read}"
    );
}
