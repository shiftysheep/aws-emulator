// SPDX-License-Identifier: CC0-1.0

//! The three `AWS::Lambda::*` resource types a stack declares that this emulator creates
//! through AWS Lambda's own endpoint, policy and grant calls — `AWS::Lambda::Url`,
//! `AWS::Lambda::ResourcePolicy` and `AWS::Lambda::LayerVersionPermission` — end to end over the
//! awsQuery wire with AWS Lambda mounted beside CloudFormation on one engine.
//!
//! RULE: a resource type a template declares is CREATED in the service that owns it, so what
//! that service reports about it is what the declaration asked for, the identifiers and
//! addresses it minted are what the stack publishes, and deleting the stack takes it away again.
//! For these three that is the function URL `CreateFunctionUrlConfig` publishes (read back
//! through `GetFunctionUrlConfig`), the document `PutResourcePolicy` holds against a Lambda
//! resource (read back through `GetResourcePolicy`) and the statement
//! `AddLayerVersionPermission` adds to a layer version's policy (read back through
//! `GetLayerVersionPolicy`). A declaration the stack merely records is none of those: nothing
//! would answer at the URL, and no principal would really be admitted.
//!
//! Why it matters: a client that deploys a function URL by template gets a stack claiming
//! success with no endpoint behind it, and templates whose Outputs export the URL export
//! nothing.
//!
//! The rows of the first table differ along what the rule generalises over: the `AuthType` the
//! URL is published under (both values the member admits), whether the declaration states an
//! `InvokeMode` and a `Cors` block, and WHICH qualifier of the function the URL belongs to (the
//! unpublished version, and an alias the same template publishes). Beside it, four tests over
//! the rest of these resources' lives: a second URL on the same function and qualifier is
//! refused, removing the URL from the template leaves the function without one, and each of the
//! two policy types reads back and is gone once the stack is deleted.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{
    call, create_stack, member, physical_resource_id, router, settled_stack, settled_stack_status,
    stack_event_reasons, wait_for_the_transition, xml_text, REGION,
};
use crate::stack_lifecycle::{acknowledging_iam, form_encode, output_value};
use crate::stack_resource_provisioning::s3;

/// The logical ids the templates below declare their resources under.
const ROLE_ID: &str = "HandlerRole";
const FUNCTION_ID: &str = "Handler";
const URL_ID: &str = "Endpoint";
const VERSION_ID: &str = "Published";
const ALIAS_ID: &str = "Live";
const LAYER_ID: &str = "Shared";
const GRANT_ID: &str = "LayerGrant";
const POLICY_ID: &str = "Access";

/// The alias the qualified row publishes the URL on.
const ALIAS_NAME: &str = "live";

/// The inline source every function here is declared with.
const HANDLER_SOURCE: &str = "def handler(event, context):\n    return {}\n";

/// The error code AWS Lambda answers for a configuration or a policy it does not hold
/// (`ResourceNotFoundException`, httpError 404), which is what says a delete took it away.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The error code it answers for a second function URL on a qualifier that already has one
/// (`ResourceConflictException`, httpError 409). The fixed text of the sentence it carries
/// names what the create was for and why it was refused; the function ARN inside it is this
/// run's own, so only the fixed part is asserted.
const CONFLICT: &str = "FunctionUrlConfig exists for this Lambda function";

/// The bucket the layer archive is staged in, and the key it is staged under: AWS Lambda READS
/// the archive out of the object a `Content` names, so the object has to be there.
const LAYER_BUCKET: &str = "layer-packages";
const LAYER_KEY: &str = "shared.zip";

/// Stage that archive in Amazon S3, the way a client uploads it before deploying.
async fn stage_the_layer_archive(router: &MultiServiceRouter, case: &str) {
    let created = s3(router, "PUT", &format!("/{LAYER_BUCKET}"), b"").await;
    assert!(
        (200..300).contains(&created.status),
        "case {case:?}: the archive's bucket must be created first, got {} {}",
        created.status,
        created.body
    );
    let archive = crate::hotswapped_function_code::package("python/shared.py", "SHARED = 1\n");
    let staged = s3(
        router,
        "PUT",
        &format!("/{LAYER_BUCKET}/{LAYER_KEY}"),
        &archive,
    )
    .await;
    assert!(
        (200..300).contains(&staged.status),
        "case {case:?}: the archive must be staged first, got {} {}",
        staged.status,
        staged.body
    );
}

/// Call one AWS Lambda operation over its restJson1 wire, signed for this suite's Region.
async fn lambda(router: &MultiServiceRouter, method: &str, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://lambda.{REGION}.amazonaws.com{uri}"))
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
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answered)
}

/// `GetFunctionUrlConfig` on one function, optionally on one of its aliases.
async fn held_url(
    router: &MultiServiceRouter,
    function: &str,
    qualifier: Option<&str>,
) -> (u16, Value) {
    let uri = match qualifier {
        Some(qualifier) => format!(
            "/2021-10-31/functions/{}/url?Qualifier={}",
            form_encode(function),
            form_encode(qualifier)
        ),
        None => format!("/2021-10-31/functions/{}/url", form_encode(function)),
    };
    lambda(router, "GET", &uri).await
}

/// The `__type` an AWS Lambda refusal carries, as the code alone.
fn refused_as(answered: &Value) -> String {
    answered
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The execution role every template declares, which AWS Lambda assumes to run the function.
fn role() -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "AssumeRolePolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": "lambda.amazonaws.com" },
                    "Action": "sts:AssumeRole",
                }],
            },
        },
    })
}

/// The function every template declares.
fn function() -> Value {
    json!({
        "Type": "AWS::Lambda::Function",
        "Properties": {
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Role": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
            "Code": { "ZipFile": HANDLER_SOURCE },
        },
    })
}

/// One row of the function-URL table.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The properties the `AWS::Lambda::Url` declares beside the function it targets.
    declared: fn() -> Value,
    /// The alias the URL belongs to, where the row publishes one.
    qualifier: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a public URL on the unpublished version",
            stack: "lambda-url-public",
            declared: || json!({ "AuthType": "NONE" }),
            qualifier: None,
        },
        Row {
            case: "a signed, streaming URL with cross-origin settings",
            stack: "lambda-url-signed",
            declared: || {
                json!({
                    "AuthType": "AWS_IAM",
                    "InvokeMode": "RESPONSE_STREAM",
                    "Cors": {
                        "AllowOrigins": ["https://example.test"],
                        "AllowMethods": ["GET", "POST"],
                        "MaxAge": 600,
                    },
                })
            },
            qualifier: None,
        },
        Row {
            case: "a URL on an alias the same template publishes",
            stack: "lambda-url-aliased",
            declared: || json!({ "AuthType": "NONE", "Qualifier": ALIAS_NAME }),
            qualifier: Some(ALIAS_NAME),
        },
    ]
}

/// The template one row deploys: the role, the function, the row's URL, and — for the aliased
/// row — the version and alias the URL is held against. The outputs export both values the URL
/// type publishes.
fn url_template(row: &Row) -> String {
    let mut resources = json!({
        ROLE_ID: role(),
        FUNCTION_ID: function(),
    });
    let mut url = (row.declared)();
    url["TargetFunctionArn"] = json!({ "Fn::GetAtt": [FUNCTION_ID, "Arn"] });
    let mut declared_url = json!({ "Type": "AWS::Lambda::Url", "Properties": url });
    if row.qualifier.is_some() {
        resources[VERSION_ID] = json!({
            "Type": "AWS::Lambda::Version",
            "Properties": { "FunctionName": { "Ref": FUNCTION_ID } },
        });
        resources[ALIAS_ID] = json!({
            "Type": "AWS::Lambda::Alias",
            "Properties": {
                "FunctionName": { "Ref": FUNCTION_ID },
                "Name": ALIAS_NAME,
                "FunctionVersion": { "Fn::GetAtt": [VERSION_ID, "Version"] },
            },
        });
        declared_url["DependsOn"] = json!([ALIAS_ID]);
    }
    resources[URL_ID] = declared_url;
    json!({
        "Resources": resources,
        "Outputs": {
            "Url": { "Value": { "Fn::GetAtt": [URL_ID, "FunctionUrl"] } },
            "Qualified": { "Value": { "Fn::GetAtt": [URL_ID, "FunctionArn"] } },
        },
    })
    .to_string()
}

#[tokio::test]
async fn a_declared_function_url_is_created_in_lambda_and_published_by_the_stack() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration.
        let router = router();
        let (code, created) = create_stack(
            &router,
            row.stack,
            &url_template(&row),
            &acknowledging_iam(&[]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {settled:?} ({:?})",
            stack_event_reasons(&router, REGION, row.stack).await
        );

        // The ROUND TRIP: AWS Lambda itself holds the URL the stack declared, with the settings
        // the declaration asked for.
        let name = physical_resource_id(&router, case, row.stack, FUNCTION_ID).await;
        let (code, held) = held_url(&router, &name, row.qualifier).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected AWS Lambda to report the URL the stack declared, got \
             {code} {held}"
        );
        let declared = (row.declared)();
        for property in ["AuthType", "InvokeMode", "Cors"] {
            if let Some(expected) = declared.get(property) {
                assert_eq!(
                    held.get(property),
                    Some(expected),
                    "case {case:?}: expected the URL's {property} to be {expected}, got {held}"
                );
            }
        }

        // ...and both values the type publishes are the ones that service answered: the stack's
        // outputs carry the published address and the qualified function ARN, which is also the
        // identifier the resource reports.
        let published = output_value(&described, "Url").unwrap_or_default();
        assert_eq!(
            Some(published.as_str()),
            held.get("FunctionUrl").and_then(Value::as_str),
            "case {case:?}: expected the exported URL to be the one AWS Lambda published, got \
             {published:?} against {held}"
        );
        let qualified = output_value(&described, "Qualified").unwrap_or_default();
        assert_eq!(
            Some(qualified.as_str()),
            held.get("FunctionArn").and_then(Value::as_str),
            "case {case:?}: expected the exported function ARN to be the one AWS Lambda \
             answered, got {qualified:?} against {held}"
        );
        let identity = physical_resource_id(&router, case, row.stack, URL_ID).await;
        assert_eq!(
            identity, qualified,
            "case {case:?}: expected the resource to publish the qualified function ARN as its \
             identifier, got {identity:?}"
        );
    }
}

#[tokio::test]
async fn a_second_url_on_the_same_qualifier_is_refused_and_rolls_the_stack_back() {
    let case = "two function URLs declared on one function's unpublished version";
    let stack = "lambda-url-duplicate";
    let router = router();
    let template = json!({
        "Resources": {
            ROLE_ID: role(),
            FUNCTION_ID: function(),
            URL_ID: {
                "Type": "AWS::Lambda::Url",
                "Properties": {
                    "AuthType": "NONE",
                    "TargetFunctionArn": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] },
                },
            },
            "SecondEndpoint": {
                "Type": "AWS::Lambda::Url",
                "DependsOn": [URL_ID],
                "Properties": {
                    "AuthType": "AWS_IAM",
                    "TargetFunctionArn": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] },
                },
            },
        },
    })
    .to_string();
    let (code, created) =
        create_stack(&router, stack, &template, &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::ROLLBACK_COMPLETE,
        "case {case:?}: expected the stack to roll back, got {settled:?}"
    );
    let reported = stack_event_reasons(&router, REGION, stack).await;
    assert!(
        reported.iter().any(|reason| reason.contains(CONFLICT)),
        "case {case:?}: expected an event carrying {CONFLICT}, got {reported:?}"
    );
}

#[tokio::test]
async fn removing_the_url_from_the_template_leaves_the_function_without_one() {
    let case = "the URL taken out of the template the stack deploys";
    let stack = "lambda-url-removed";
    let router = router();
    let declared = Row {
        case,
        stack,
        declared: || json!({ "AuthType": "NONE" }),
        qualifier: None,
    };
    let (code, created) = create_stack(
        &router,
        stack,
        &url_template(&declared),
        &acknowledging_iam(&[]),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {settled:?}"
    );
    let name = physical_resource_id(&router, case, stack, FUNCTION_ID).await;
    let (code, _) = held_url(&router, &name, None).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the URL must be published before the revision"
    );

    // The revision declares the same function and no URL at all, so the resource is deleted.
    let without = json!({ "Resources": { ROLE_ID: role(), FUNCTION_ID: function() } }).to_string();
    let (code, answered) = call(
        &router,
        "UpdateStack",
        &acknowledging_iam(&[member("StackName", stack), member("TemplateBody", &without)]),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected UpdateStack to be accepted, got {code} {answered}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the revision to complete, got {settled:?} ({:?})",
        stack_event_reasons(&router, REGION, stack).await
    );

    let (code, held) = held_url(&router, &name, None).await;
    assert_eq!(
        code, 404,
        "case {case:?}: expected the function to be left without a URL, got {code} {held}"
    );
    assert_eq!(
        refused_as(&held),
        NOT_FOUND,
        "case {case:?}: expected the refusal {NOT_FOUND}, got {held}"
    );
}

#[tokio::test]
async fn a_declared_resource_policy_reads_back_and_is_removed_on_delete() {
    let case = "the resource-based policy a stack declares on its function";
    let stack = "lambda-resource-policy";
    let router = router();
    let statement_id = "allow-account-invoke";
    let template = json!({
        "Resources": {
            ROLE_ID: role(),
            FUNCTION_ID: function(),
            POLICY_ID: {
                "Type": "AWS::Lambda::ResourcePolicy",
                "Properties": {
                    "ResourceArn": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] },
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": statement_id,
                            "Effect": "Allow",
                            "Principal": { "AWS": "arn:aws:iam::000000000000:root" },
                            "Action": "lambda:InvokeFunction",
                        }],
                    },
                },
            },
        },
    })
    .to_string();
    let (code, created) =
        create_stack(&router, stack, &template, &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200 — AWS accepts a template declaring this \
         type — got {code} {created}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {settled:?} ({:?})",
        stack_event_reasons(&router, REGION, stack).await
    );

    // The ROUND TRIP: AWS Lambda holds the document the declaration stated, against the resource
    // the stack publishes as the policy's identifier.
    let arn = physical_resource_id(&router, case, stack, POLICY_ID).await;
    let (code, held) = lambda(
        &router,
        "GET",
        &format!("/2026-07-09/resource-policy/{}", form_encode(&arn)),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected AWS Lambda to report the policy the stack wrote, got \
         {code} {held}"
    );
    let document = held.get("Policy").and_then(Value::as_str).unwrap_or_default();
    assert!(
        document.contains(statement_id),
        "case {case:?}: expected the held policy to carry the declared statement, got {held}"
    );

    let (code, answered) = call(&router, "DeleteStack", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DeleteStack to be accepted, got {code} {answered}"
    );
    wait_for_the_transition().await;
    let (code, held) = lambda(
        &router,
        "GET",
        &format!("/2026-07-09/resource-policy/{}", form_encode(&arn)),
    )
    .await;
    assert_eq!(
        code, 404,
        "case {case:?}: expected the policy to be gone, got {code} {held}"
    );
}

#[tokio::test]
async fn a_declared_layer_version_permission_reads_back_and_is_removed_on_delete() {
    let case = "the grant a stack declares on the layer version it publishes";
    let stack = "lambda-layer-grant";
    let router = router();
    let layer_name = "shared-deps";
    stage_the_layer_archive(&router, case).await;
    let template = json!({
        "Resources": {
            LAYER_ID: {
                "Type": "AWS::Lambda::LayerVersion",
                "Properties": {
                    "LayerName": layer_name,
                    "Content": { "S3Bucket": LAYER_BUCKET, "S3Key": LAYER_KEY },
                    "CompatibleRuntimes": ["python3.12"],
                },
            },
            GRANT_ID: {
                "Type": "AWS::Lambda::LayerVersionPermission",
                "Properties": {
                    "Action": "lambda:GetLayerVersion",
                    "LayerVersionArn": { "Ref": LAYER_ID },
                    "Principal": "000000000000",
                },
            },
        },
        "Outputs": { "LayerArn": { "Value": { "Ref": LAYER_ID } } },
    })
    .to_string();
    let (code, created) = create_stack(&router, stack, &template, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let described = settled_stack(case, &router, REGION, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {settled:?} ({:?})",
        stack_event_reasons(&router, REGION, stack).await
    );

    // The ROUND TRIP: AWS Lambda holds a policy on the layer version the stack published, and the
    // grant's own identifier names that version and the statement added to it.
    let (code, policy) = lambda(
        &router,
        "GET",
        &format!("/2018-10-31/layers/{layer_name}/versions/1/policy"),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected AWS Lambda to report the layer version's policy, got \
         {code} {policy}"
    );
    let document = policy
        .get("Policy")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(
        document.contains("lambda:GetLayerVersion"),
        "case {case:?}: expected the policy to carry the declared action, got {policy}"
    );
    let layer_arn = output_value(&described, "LayerArn").unwrap_or_default();
    let identity = physical_resource_id(&router, case, stack, GRANT_ID).await;
    let (named_version, statement) = identity
        .rsplit_once('#')
        .unwrap_or_else(|| panic!("case {case:?}: expected the grant's id to name a statement of \
                                   a layer version, got {identity:?}"));
    assert_eq!(
        named_version, layer_arn,
        "case {case:?}: expected the grant to name the layer version the stack published, got \
         {identity:?}"
    );
    assert!(
        !statement.is_empty(),
        "case {case:?}: expected the grant's id to carry a statement id, got {identity:?}"
    );

    let (code, answered) = call(&router, "DeleteStack", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DeleteStack to be accepted, got {code} {answered}"
    );
    wait_for_the_transition().await;
    let (code, policy) = lambda(
        &router,
        "GET",
        &format!("/2018-10-31/layers/{layer_name}/versions/1/policy"),
    )
    .await;
    assert_eq!(
        code, 404,
        "case {case:?}: expected the grant to be gone with the stack, got {code} {policy}"
    );
}
