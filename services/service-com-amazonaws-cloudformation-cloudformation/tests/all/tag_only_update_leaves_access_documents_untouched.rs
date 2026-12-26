// SPDX-License-Identifier: CC0-1.0

//! Which of a stack's resources a TAGS-ONLY update acts on, where the stack declares access
//! documents beside the resources they are written on.
//!
//! RULE: a stack's `Tags` are propagated to the resources in it through each owning service's
//! own tagging, so they reach only the resources that service holds a tag set ON — a resource
//! type whose resource is the access policy of another resource, or ONE statement or grant of
//! such a policy, holds no tag set for them to land in. A tags-only update therefore acts on
//! the taggable resources alone: those report `UPDATE_*` events, and a resource no tag can
//! reach is left exactly as it is, with no event of its own and nothing asked of its service.
//!
//! The rows of [`DECLARED`] span the shapes an access document is declared in — one statement
//! of a function's resource-based policy (`AWS::Lambda::Permission`, what `AddPermission`
//! adds) and an inline document embedded in an identity (`AWS::IAM::Policy`, what
//! `PutRolePolicy` writes) — beside the two taggable resources they are written on, each owned
//! by a different service (`AWS::IAM::Role` and `AWS::Lambda::Function`). Both halves are read
//! back where they really live: the event stream for what the update touched, and AWS Lambda's
//! own `GetPolicy` for the grant the untouched resource still carries.
//!
//! Nothing here waits out a span: the stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::inline_policy_replacement_and_retagging::updated_logical_ids;
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, member, router, settled_stack, xml_text, REGION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The stack this suite deploys.
const STACK: &str = "tag-only-access-documents";

/// The function the grant is made on.
const FUNCTION: &str = "tag-only-access-documents-fn";

/// The `Sid`-less statement's principal, which is what says the grant is still in force.
const GRANTED_PRINCIPAL: &str = "apigateway.amazonaws.com";

/// One resource of the template: its logical id, the type declared under it and whether its
/// owning service holds tags on a resource of that type.
///
/// Source for each `taggable`: the type's own entry in the "AWS resource and property types
/// reference". `AWS::IAM::Role` and `AWS::Lambda::Function` each publish a `Tags` property;
/// `AWS::Lambda::Permission` and `AWS::IAM::Policy` publish none, their resource being a
/// statement of a function's resource-based policy and a document embedded in the identities
/// the declaration names.
struct Declared {
    logical_id: &'static str,
    resource_type: &'static str,
    taggable: bool,
}

const DECLARED: &[Declared] = &[
    Declared {
        logical_id: "Assume",
        resource_type: "AWS::IAM::Role",
        taggable: true,
    },
    Declared {
        logical_id: "Target",
        resource_type: "AWS::Lambda::Function",
        taggable: true,
    },
    Declared {
        logical_id: "Grant",
        resource_type: "AWS::Lambda::Permission",
        taggable: false,
    },
    Declared {
        logical_id: "Embedded",
        resource_type: "AWS::IAM::Policy",
        taggable: false,
    },
];

/// The template the case deploys: a role, a function, the grant admitting a service principal
/// to invoke it and the inline document embedded in the role.
fn template() -> String {
    json!({
        "Resources": {
            "Assume": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "lambda.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                },
            },
            "Target": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": FUNCTION,
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": {"Fn::GetAtt": ["Assume", "Arn"]},
                    "Code": {"ZipFile": "def handler(event, context):\n    return {}\n"},
                },
            },
            "Grant": {
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "FunctionName": {"Fn::GetAtt": ["Target", "Arn"]},
                    "Action": "lambda:InvokeFunction",
                    "Principal": GRANTED_PRINCIPAL,
                },
            },
            "Embedded": {
                "Type": "AWS::IAM::Policy",
                "Properties": {
                    "PolicyName": "tag-only-access-documents-inline",
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": "logs:PutLogEvents",
                            "Resource": "*",
                        }],
                    },
                    "Roles": [{"Ref": "Assume"}],
                },
            },
        },
    })
    .to_string()
}

/// The `Tags.member.*` form members one stack-level tag is submitted as.
fn tag_members(key: &str, value: &str) -> Vec<(String, String)> {
    vec![
        member("Tags.member.1.Key", key),
        member("Tags.member.1.Value", value),
    ]
}

/// The principals AWS Lambda reports statements for on the function's resource-based policy —
/// read through that service's own wire, so what it answers is what the grant really is there.
async fn granted_principals(case: &str, router: &MultiServiceRouter) -> Vec<String> {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("/2015-03-31/functions/{FUNCTION}/policy"))
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/lambda/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed Lambda request");
    let response = router.dispatch(request).await;
    let code = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        code, 200,
        "case {case:?}: expected AWS Lambda to report the function's policy, got {code} \
         {answered}"
    );
    let document: Value = answered
        .get("Policy")
        .and_then(Value::as_str)
        .and_then(|policy| serde_json::from_str(policy).ok())
        .unwrap_or(Value::Null);
    document
        .get("Statement")
        .and_then(Value::as_array)
        .map(|statements| {
            statements
                .iter()
                .filter_map(|statement| {
                    statement
                        .pointer("/Principal/Service")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a tags-only update acts on the taggable resources alone — an access document declared
/// beside them is left exactly as it is, with no event of its own.
#[tokio::test]
async fn a_tags_only_update_leaves_the_declared_access_documents_untouched() {
    let case = "a tags-only update of a stack declaring a grant and an inline document";
    let router = router();
    let body = template();

    let (code, created) = create_stack(
        &router,
        STACK,
        &body,
        &acknowledging_iam(&tag_members("owner", "platform")),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let described = settled_stack(&router, case, STACK).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {settled:?} ({described})"
    );
    let before = updated_logical_ids(&router, case, STACK).await;
    assert!(
        before.is_empty(),
        "case {case:?}: expected no resource to have been updated yet, got {before:?}"
    );
    let granted = granted_principals(case, &router).await;
    assert_eq!(
        granted,
        vec![GRANTED_PRINCIPAL.to_string()],
        "case {case:?}: expected the create to leave exactly the declared grant on the function"
    );

    // The SAME template body with one changed stack tag: no resource's declaration moves.
    let mut members = vec![member("StackName", STACK), member("TemplateBody", &body)];
    members.extend(tag_members("owner", "orders"));
    let (code, updated) = call(&router, "UpdateStack", &acknowledging_iam(&members)).await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack must answer 200, got {code} {updated}"
    );
    let described = settled_stack(&router, case, STACK).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the update to complete, got {settled:?} ({described})"
    );

    let touched = updated_logical_ids(&router, case, STACK).await;
    let mut expected: Vec<String> = DECLARED
        .iter()
        .filter(|declared| declared.taggable)
        .map(|declared| declared.logical_id.to_string())
        .collect();
    expected.sort();
    assert_eq!(
        touched, expected,
        "case {case:?}: expected the tags-only update to touch the taggable resources alone \
         ({expected:?}), got {touched:?}; the untaggable ones are {:?}",
        DECLARED
            .iter()
            .filter(|declared| !declared.taggable)
            .map(|declared| (declared.logical_id, declared.resource_type))
            .collect::<Vec<_>>()
    );

    // ...and the grant the update reported nothing about is still in force on the function,
    // read back through the service that holds it.
    let after = granted_principals(case, &router).await;
    assert_eq!(
        after, granted,
        "case {case:?}: expected the grant to be left exactly as it was, got {after:?}"
    );
}
