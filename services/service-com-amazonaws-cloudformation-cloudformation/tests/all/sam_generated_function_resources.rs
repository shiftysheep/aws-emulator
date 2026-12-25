// SPDX-License-Identifier: CC0-1.0

//! The resources the AWS SAM transform GENERATES for a serverless function, read back off the
//! deployed stack and out of the services that own them.
//!
//! RULE under test, in two halves:
//!
//! 1. **A resource the macro synthesizes for a declaration is named by its REFERENCEABLE NAME
//!    `<declaration>.<Property>`** — the generated resource's own logical id carries a content
//!    hash or a name the macro composed, so a template cannot spell it — **and the macro resolves
//!    every such name to that logical id before CloudFormation resolves the processed template's
//!    dependencies**, so an `Outputs` block (or any other section) naming `<Fn>.Alias` or
//!    `<Fn>.Version` deploys rather than being refused as an unresolved dependency.
//! 2. **A `CloudWatchLogs` event source becomes an `AWS::Logs::SubscriptionFilter` on the log
//!    group it names, delivering to the function, plus the `AWS::Lambda::Permission` that lets
//!    CloudWatch Logs invoke it** — so the group's matching events really reach the function
//!    instead of the stack completing with nothing wired.
//!
//! Why it matters: `AutoPublishAlias` is the canonical safe-deployment pattern, and a template
//! that publishes the generated alias — the handle every traffic-shifted caller invokes — is
//! refused outright when the name resolves to nothing, so nothing in the stack is created. A
//! log-driven function whose subscription filter is never created deploys a stack that looks
//! complete while the invocation never happens.
//!
//! Every observation here is one a client makes: the stack's status, its resources and its
//! outputs over the awsQuery wire, the alias and the version over AWS Lambda's own restJson1
//! wire, and the filter over CloudWatch Logs's own awsJson wire — so what is asserted is that the
//! resources are HELD by the services that own them, not merely written into a template.
//!
//! `src/state/sam.rs`'s own tests hold the EXPANSION to the same two rules over the whole table of
//! referenceable names (an api's stage and deployment beside a function's alias and version) and
//! of spellings (`Ref`, both `Fn::GetAtt` forms, an `Fn::Sub` variable, `DependsOn`); the rows
//! here are the deployed halves.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamodb_table_resources::failure_reasons;
use crate::harness::settled_stack_status;
use crate::stack_lifecycle::{call, create_stack, member, output_value, xml_text, REGION};
use crate::stack_resources::wire_resources;

/// The macro the AWS Serverless Application Model is published as.
const TRANSFORM: &str = "AWS::Serverless-2016-10-31";

/// The `StackStatus` every row's stack has to settle on.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The logical id every template below declares its function under, and the one the
/// log-subscription rows declare their log group under.
const FUNCTION_ID: &str = "Fn";
const GROUP_ID: &str = "Source";

/// The runtime, handler and code every row's function is declared with: what the generated
/// resources are is beside the function's own body, so one shape serves every row.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "index.handler";
const INLINE_CODE: &str = "def handler(event, context):\n    return event\n";

/// A router carrying CloudFormation and the three services the estates below really live in,
/// all on ONE engine — the shape `core/router/src/lib.rs` mounts every service in.
fn deployed_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// One AWS Lambda read through the same router over its restJson1 wire: the status and the
/// parsed answer.
async fn lambda(router: &MultiServiceRouter, path: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://lambda.{REGION}.amazonaws.com{path}"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/lambda/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed AWS Lambda request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = response.into_body().to_vec();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

/// One Amazon CloudWatch Logs call through the same router over its awsJson wire: the status and
/// the parsed answer.
async fn logs(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri(format!("https://logs.{REGION}.amazonaws.com/"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("Logs_20140328.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/logs/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(request.to_string()))
        .expect("a well-formed CloudWatch Logs request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let body = response.into_body().to_vec();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

/// Deploy one template and answer the settled stack's `DescribeStacks` body, failing with the
/// reasons the stack recorded where it did not complete.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> String {
    let (code, answered) = create_stack(
        router,
        stack,
        template,
        &[
            member("Capabilities.member.1", "CAPABILITY_IAM"),
            member("Capabilities.member.2", "CAPABILITY_AUTO_EXPAND"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} {answered}"
    );
    let status = settled_stack_status(case, router, REGION, stack).await;
    if status != CREATE_COMPLETE {
        let reasons = failure_reasons(router, stack).await;
        panic!(
            "case {case:?}: expected the stack to deploy what the transform generated, got \
             {status} with {reasons:?}"
        );
    }
    let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStacks to answer, got {code} {body}"
    );
    body
}

/// The `(logical id, type)` pairs the deployed stack reports.
async fn deployed_resources(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String)> {
    let (code, body) = call(
        router,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStackResources to answer, got {code} {body}"
    );
    wire_resources(&body)
        .into_iter()
        .map(|resource| {
            (
                resource.logical_id.unwrap_or_default(),
                resource.resource_type.unwrap_or_default(),
            )
        })
        .collect()
}

/// The physical id the stack published for one of its logical resources.
async fn physical_id(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical: &str,
) -> String {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DescribeStackResource({logical:?}) to answer, got {code} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_else(|| {
        panic!("case {case:?}: expected a physical id for {logical:?}, got {body}")
    })
}

/// One output of the settled stack, which every row publishes.
fn published(case: &str, described: &str, key: &str) -> String {
    output_value(described, key)
        .unwrap_or_else(|| panic!("case {case:?}: expected the stack to publish {key:?}"))
}

/// One row of the referenceable-name table: the alias a function publishes, and how the
/// declaration decides when a new version is published — which is what the generated version's
/// logical id is composed from, and so what the referenceable name has to resolve across.
struct AliasRow {
    case: &'static str,
    stack: &'static str,
    alias: &'static str,
    /// The `AutoPublishCodeSha256` the declaration states, where it states one at all.
    code_sha: Option<&'static str>,
}

/// The output keys the alias rows publish the generated resources under, one per spelling a
/// template names a resource by.
const ALIAS_REF: &str = "AliasRef";
const ALIAS_ATTRIBUTE: &str = "AliasAttribute";
const ALIAS_PATH: &str = "AliasPath";
const ALIAS_SUB: &str = "AliasSub";
const VERSION_REF: &str = "VersionRef";
const VERSION_NUMBER: &str = "VersionNumber";

fn alias_rows() -> Vec<AliasRow> {
    vec![
        AliasRow {
            case: "an alias published over a hash of the function's own code",
            stack: "sam-generated-alias-hashed-code",
            alias: "live",
            code_sha: None,
        },
        AliasRow {
            // A declaration may decide the publication itself, which gives the generated
            // version a logical id composed from that value instead — the referenceable name
            // resolves to it all the same.
            case: "an alias whose version is published on a stated digest",
            stack: "sam-generated-alias-stated-digest",
            alias: "blue-green",
            code_sha: Some(
                "9f2c3b7a1d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8",
            ),
        },
    ]
}

/// The template one alias row deploys: a function that publishes an alias, with every output
/// naming the generated alias or version by its referenceable name.
fn alias_template(row: &AliasRow) -> String {
    let mut properties = json!({
        "Handler": HANDLER,
        "Runtime": RUNTIME,
        "InlineCode": INLINE_CODE,
        "AutoPublishAlias": row.alias,
    });
    if let (Some(sha), Some(members)) = (row.code_sha, properties.as_object_mut()) {
        members.insert("AutoPublishCodeSha256".to_string(), json!(sha));
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Transform": TRANSFORM,
        "Resources": {
            FUNCTION_ID: { "Type": "AWS::Serverless::Function", "Properties": properties },
        },
        "Outputs": {
            ALIAS_REF: { "Value": { "Ref": format!("{FUNCTION_ID}.Alias") } },
            ALIAS_ATTRIBUTE: {
                "Value": { "Fn::GetAtt": [format!("{FUNCTION_ID}.Alias"), "AliasArn"] },
            },
            ALIAS_PATH: { "Value": { "Fn::GetAtt": format!("{FUNCTION_ID}.Alias.AliasArn") } },
            ALIAS_SUB: { "Value": { "Fn::Sub": format!("${{{FUNCTION_ID}.Alias}}") } },
            VERSION_REF: { "Value": { "Ref": format!("{FUNCTION_ID}.Version") } },
            VERSION_NUMBER: {
                "Value": { "Fn::GetAtt": [format!("{FUNCTION_ID}.Version"), "Version"] },
            },
        },
    })
    .to_string()
}

/// A template naming the alias and the version `AutoPublishAlias` generates deploys, and every
/// such reference resolves to the resource AWS Lambda really holds.
#[tokio::test]
async fn a_generated_alias_and_version_are_referenceable_and_really_published() {
    let router = deployed_router();
    for row in alias_rows() {
        let case = row.case;
        let described = deployed(&router, case, row.stack, &alias_template(&row)).await;

        // The function the stack deployed, and the alias AWS Lambda holds on it: the handle
        // every caller of the published alias invokes.
        let function = physical_id(&router, case, row.stack, FUNCTION_ID).await;
        let (code, alias) = lambda(
            &router,
            &format!("/2015-03-31/functions/{function}/aliases/{}", row.alias),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected AWS Lambda to hold the generated alias, got {code} {alias}"
        );
        let alias_arn = alias["AliasArn"].as_str().unwrap_or_default().to_string();
        let invoked_version = alias["FunctionVersion"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            alias["Name"].as_str(),
            Some(row.alias),
            "case {case:?}: expected the alias the declaration named, got {alias}"
        );
        assert!(
            !alias_arn.is_empty() && alias_arn.ends_with(&format!(":{}", row.alias)),
            "case {case:?}: expected the alias's ARN to qualify the function with its name, \
             got {alias_arn:?}"
        );

        // ...and the version it invokes is one AWS Lambda really published.
        let (code, published_version) = lambda(
            &router,
            &format!("/2015-03-31/functions/{function}/configuration?Qualifier={invoked_version}"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected AWS Lambda to hold version {invoked_version:?}, got {code} \
             {published_version}"
        );

        // Every spelling of the alias's referenceable name resolved to that alias...
        for key in [ALIAS_REF, ALIAS_ATTRIBUTE, ALIAS_PATH, ALIAS_SUB] {
            let reported = published(case, &described, key);
            assert_eq!(
                reported, alias_arn,
                "case {case:?}/{key:?}: expected the output to name the generated alias \
                 {alias_arn:?}, got {reported:?}"
            );
        }
        // ...and the version's to the version the alias invokes, whose `Ref` is that version's
        // own qualified ARN.
        let reported = published(case, &described, VERSION_NUMBER);
        assert_eq!(
            reported, invoked_version,
            "case {case:?}: expected the published version number {invoked_version:?}, got \
             {reported:?}"
        );
        let function_arn = alias_arn
            .strip_suffix(&format!(":{}", row.alias))
            .unwrap_or_default();
        let reported = published(case, &described, VERSION_REF);
        assert_eq!(
            reported,
            format!("{function_arn}:{invoked_version}"),
            "case {case:?}: expected the version's own qualified ARN, got {reported:?}"
        );
    }
}

/// One row of the log-subscription table: where the subscribed group comes from, and what the
/// event source states.
struct LogRow {
    case: &'static str,
    stack: &'static str,
    group: &'static str,
    /// Whether the template declares the group itself (and so names it by reference) or
    /// subscribes a group that already exists, named outright.
    declared_in_the_template: bool,
    /// The key the function's `Events` map carries the source under, which the generated
    /// resources' logical ids are composed from.
    event: &'static str,
    /// The `FilterPattern` the source states.
    pattern: &'static str,
}

fn log_rows() -> Vec<LogRow> {
    vec![
        LogRow {
            case: "a group of the same template, named by reference",
            stack: "sam-logs-event-declared-group",
            group: "/aws/sam/declared-source",
            declared_in_the_template: true,
            event: "FromLogs",
            pattern: "ERROR",
        },
        LogRow {
            // "" is a pattern — the one that matches every event — and a source may subscribe a
            // group the stack does not own, named outright.
            case: "a group that already exists, named outright, and the pattern that matches \
                   everything",
            stack: "sam-logs-event-existing-group",
            group: "/aws/sam/existing-source",
            declared_in_the_template: false,
            event: "Ingest",
            pattern: "",
        },
    ]
}

/// The template one log row deploys: the function whose `CloudWatchLogs` source subscribes the
/// row's group, and the group itself where the row declares it.
fn log_template(row: &LogRow) -> String {
    let group: Value = if row.declared_in_the_template {
        json!({ "Ref": GROUP_ID })
    } else {
        json!(row.group)
    };
    let mut resources = json!({
        FUNCTION_ID: {
            "Type": "AWS::Serverless::Function",
            "Properties": {
                "Handler": HANDLER,
                "Runtime": RUNTIME,
                "InlineCode": INLINE_CODE,
                "Events": {
                    row.event: {
                        "Type": "CloudWatchLogs",
                        "Properties": {
                            "LogGroupName": group,
                            "FilterPattern": row.pattern,
                        },
                    },
                },
            },
        },
    });
    if let (true, Some(members)) = (row.declared_in_the_template, resources.as_object_mut()) {
        members.insert(
            GROUP_ID.to_string(),
            json!({
                "Type": "AWS::Logs::LogGroup",
                "Properties": { "LogGroupName": row.group, "RetentionInDays": 1 },
            }),
        );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Transform": TRANSFORM,
        "Resources": resources,
    })
    .to_string()
}

/// A `CloudWatchLogs` event source deploys the subscription filter that delivers the group's
/// matching events to the function, and CloudWatch Logs really holds it.
#[tokio::test]
async fn a_cloudwatch_logs_event_source_subscribes_the_group_to_the_function() {
    let router = deployed_router();
    for row in log_rows() {
        let case = row.case;
        if !row.declared_in_the_template {
            // The group the stack does not own has to exist before the filter is put on it,
            // exactly as it does in an account.
            let (code, created) = logs(
                &router,
                "CreateLogGroup",
                &json!({ "logGroupName": row.group }),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected the existing group to be created, got {code} {created}"
            );
        }
        deployed(&router, case, row.stack, &log_template(&row)).await;

        // The two resources the event source generates, under the ids the macro composes from
        // the function's logical id and the event's key.
        let filter_id = format!("{FUNCTION_ID}{}", row.event);
        let permission_id = format!("{filter_id}Permission");
        let resources = deployed_resources(&router, case, row.stack).await;
        for (logical, resource_type) in [
            (&filter_id, "AWS::Logs::SubscriptionFilter"),
            (&permission_id, "AWS::Lambda::Permission"),
        ] {
            assert!(
                resources
                    .iter()
                    .any(|held| held.0 == *logical && held.1 == resource_type),
                "case {case:?}: expected the stack to hold {logical:?} as a {resource_type}, \
                 got {resources:?}"
            );
        }

        // ...and CloudWatch Logs really holds the filter, delivering to the function the stack
        // deployed.
        let function = physical_id(&router, case, row.stack, FUNCTION_ID).await;
        let (code, described) = logs(
            &router,
            "DescribeSubscriptionFilters",
            &json!({ "logGroupName": row.group }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected DescribeSubscriptionFilters to answer, got {code} \
             {described}"
        );
        let filters = described["subscriptionFilters"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let held = filters
            .iter()
            .find(|filter| {
                filter["destinationArn"]
                    .as_str()
                    .is_some_and(|arn| arn.ends_with(&format!(":function:{function}")))
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a filter delivering to {function:?}, got {filters:?}"
                )
            });
        assert_eq!(
            held["filterPattern"].as_str(),
            Some(row.pattern),
            "case {case:?}: expected the pattern the source states, got {held}"
        );
        assert_eq!(
            held["logGroupName"].as_str(),
            Some(row.group),
            "case {case:?}: expected the filter on the subscribed group, got {held}"
        );
    }
}
