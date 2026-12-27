// SPDX-License-Identifier: CC0-1.0

//! An `AWS::Serverless::Api` whose `DefinitionBody` is an `Fn::Transform` of `AWS::Include`,
//! end to end over the awsQuery wire.
//!
//! RULE under test: **`AWS::Include` is processed wherever its intrinsic stands, on every path
//! that submits a template — the create of a stack and the create of a CHANGE SET alike — and
//! before the macros the `Transform` section names are performed, so the members the Amazon S3
//! snippet carries are part of the document those macros are given; a snippet that cannot be
//! read fails the operation that submits the template, with the transform's own reason, and
//! provisions nothing.**
//!
//! Where that lands for a serverless API: the included OpenAPI document becomes the
//! `AWS::ApiGateway::RestApi`'s `Body`, so the api API Gateway really holds carries a resource
//! for every path of that document, and the stack reaches `CREATE_COMPLETE`.
//!
//! The rows differ along what the rule generalises over: WHICH operation submits the template
//! (`CreateStack`, `CreateChangeSet` + `ExecuteChangeSet`), the spelling of the snippet (JSON
//! and YAML), and whether the object the `Location` names is there at all.
//!
//! Nothing here waits out a span: every stack and every plan is polled to its settled status,
//! through the waiters `change_set_lifecycle.rs` owns.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_cloudformation_cloudformation::state::{status, CAPABILITY_AUTO_EXPAND};
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_vpc_link_resources::apigateway;
use crate::change_set_lifecycle::{
    create_change_set, describe_change_set, execute_change_set, settle_the_store,
    stack_once_settled,
};
use crate::stack_lifecycle::{call, create_stack, describe_stack, member, router_with_engine,
    xml_text};
use crate::stack_resource_provisioning::s3;

/// The bucket the API definitions live in, as a client's own `PutObject` stored them.
const DEFINITION_BUCKET: &str = "sam-api-definitions";

/// How long a case gives a stack operation or a plan to conclude: generous, because what is
/// waited for is the CONDITION and a loaded machine may take its time reaching it.
const DEADLINE: Duration = Duration::from_secs(30);

/// One `Fn::Transform` directive that includes the object `key` names in that bucket.
fn include(key: &str) -> Value {
    json!({
        "Fn::Transform": {
            "Name": "AWS::Include",
            "Parameters": {"Location": format!("s3://{DEFINITION_BUCKET}/{key}")},
        }
    })
}

/// The `Capabilities` a request submitting this template carries: "if your stack template
/// contains one or more macros […] you must acknowledge this capability. This includes the
/// AWS::Include and AWS::Serverless transforms", and this template names both.
fn acknowledging_the_macros() -> Vec<(String, String)> {
    vec![member("Capabilities.member.1", CAPABILITY_AUTO_EXPAND)]
}

/// A SAM template whose one `AWS::Serverless::Api` takes its definition from `definition`.
fn sam_api_template(definition: Value) -> String {
    json!({
        "Transform": "AWS::Serverless-2016-10-31",
        "Resources": {
            "Web": {
                "Type": "AWS::Serverless::Api",
                "Properties": {"StageName": "prod", "DefinitionBody": definition},
            }
        }
    })
    .to_string()
}

/// One OpenAPI document, as a snippet a client stored: the paths it declares are the resources
/// the imported api must carry.
fn openapi_json(path: &str) -> String {
    json!({
        "openapi": "3.0.1",
        "info": {"title": "included", "version": "1.0"},
        "paths": {
            path: {
                "get": {
                    "responses": {"200": {"description": "ok"}},
                    "x-amazon-apigateway-integration": {
                        "type": "mock",
                        "requestTemplates": {"application/json": "{\"statusCode\": 200}"},
                    },
                }
            }
        },
    })
    .to_string()
}

/// The same document spelled as YAML, which is the other spelling a snippet may be stored in.
fn openapi_yaml(path: &str) -> String {
    format!(
        "openapi: 3.0.1\n\
         info:\n  title: included\n  version: '1.0'\n\
         paths:\n  {path}:\n    get:\n      responses:\n        '200':\n\
         \x20         description: ok\n      x-amazon-apigateway-integration:\n\
         \x20       type: mock\n"
    )
}

/// Store one snippet in the bucket a client created for it.
async fn seed_definition(router: &MultiServiceRouter, key: &str, body: &str) {
    let created = s3(router, "PUT", &format!("/{DEFINITION_BUCKET}"), b"").await;
    assert!(
        created.status == 200,
        "setup: the definition bucket must be created, got {} {}",
        created.status,
        created.body
    );
    let stored = s3(
        router,
        "PUT",
        &format!("/{DEFINITION_BUCKET}/{key}"),
        body.as_bytes(),
    )
    .await;
    assert!(
        stored.status == 200,
        "setup: the definition {key} must be stored, got {} {}",
        stored.status,
        stored.body
    );
}

/// The paths of the api the stack published for `logical_id`, as API Gateway reports them.
async fn api_paths(router: &MultiServiceRouter, stack: &str, logical_id: &str) -> Vec<String> {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "DescribeStackResource({logical_id}) must answer 200, got {code} {body}"
    );
    let api_id = xml_text(&body, "PhysicalResourceId")
        .unwrap_or_else(|| panic!("no PhysicalResourceId for {logical_id} in {body}"));
    let (code, reported) = apigateway(router, "GET", &format!("/restapis/{api_id}/resources")).await;
    assert_eq!(
        code, 200,
        "GetResources({api_id}) must answer 200, got {code} {reported}"
    );
    let mut paths: Vec<String> = reported
        .get("item")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("path").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    paths.sort();
    paths
}

/// The change set as it reads once its creation has settled, and the status it settled in.
async fn settled_plan(
    case: &str,
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    stack: &str,
    change_set: &str,
) -> (String, String) {
    settle_the_store(router, engine).await;
    let (code, body) = describe_change_set(router, change_set, Some(stack)).await;
    assert_eq!(
        code, 200,
        "case {case:?}: a created change set must be describable, got {code} {body}"
    );
    let settled = xml_text(&body, "Status").unwrap_or_default();
    (settled, body)
}

/// One row of the table: how the template is submitted, and the snippet it includes.
struct Row {
    case: &'static str,
    stack: &'static str,
    key: &'static str,
    snippet: String,
    /// The path the included document declares, which the imported api must carry.
    path: &'static str,
    /// Whether the template is deployed through a change set rather than by `CreateStack`.
    through_a_change_set: bool,
}

#[tokio::test]
async fn an_included_definition_becomes_the_rest_apis_body() {
    let rows: Vec<Row> = vec![
        Row {
            case: "a JSON definition included by CreateStack",
            stack: "sam-include-json",
            key: "openapi.json",
            snippet: openapi_json("/items"),
            path: "/items",
            through_a_change_set: false,
        },
        Row {
            case: "a YAML definition included by CreateStack",
            stack: "sam-include-yaml",
            key: "openapi.yaml",
            snippet: openapi_yaml("/orders"),
            path: "/orders",
            through_a_change_set: false,
        },
        Row {
            case: "a JSON definition included through a change set",
            stack: "sam-include-change-set",
            key: "openapi.json",
            snippet: openapi_json("/items"),
            path: "/items",
            through_a_change_set: true,
        },
    ];

    for row in rows {
        let case = row.case;
        // A router of its own per row: what each case is about is its own template.
        let (router, engine) = router_with_engine();
        seed_definition(&router, row.key, &row.snippet).await;
        let template = sam_api_template(include(row.key));

        if row.through_a_change_set {
            let mut extra = vec![
                member("TemplateBody", &template),
                member("ChangeSetType", "CREATE"),
            ];
            extra.extend(acknowledging_the_macros());
            let (code, body) = create_change_set(&router, row.stack, "included", &extra).await;
            assert_eq!(
                code, 200,
                "case {case:?}: CreateChangeSet must answer 200, got {code} {body}"
            );
            // The plan is executed only once its creation has settled, which is the condition
            // an execution waits on — never a span of time.
            let (settled, described) =
                settled_plan(case, &router, &engine, row.stack, "included").await;
            assert_eq!(
                settled, "CREATE_COMPLETE",
                "case {case:?}: the plan over the spliced template must be executable, got \
                 {described}"
            );
            let (code, body) = execute_change_set(&router, "included", Some(row.stack)).await;
            assert_eq!(
                code, 200,
                "case {case:?}: ExecuteChangeSet must answer 200, got {code} {body}"
            );
        } else {
            let (code, body) =
                create_stack(&router, row.stack, &template, &acknowledging_the_macros()).await;
            assert_eq!(
                code, 200,
                "case {case:?}: CreateStack must answer 200, got {code} {body}"
            );
        }

        let described = stack_once_settled(case, &router, &engine, row.stack, DEADLINE).await;
        let reason = xml_text(&described, "StackStatusReason").unwrap_or_default();
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: the stack must reach CREATE_COMPLETE, got {described} ({reason})",
        );

        let paths = api_paths(&router, row.stack, "Web").await;
        assert!(
            paths.contains(&row.path.to_string()),
            "case {case:?}: the imported api must carry the path the snippet declares, got \
             {paths:?}",
        );
    }
}

#[tokio::test]
async fn an_absent_definition_fails_the_change_set_naming_the_key() {
    let case = "an include whose object Amazon S3 does not hold";
    let (router, engine) = router_with_engine();
    seed_definition(&router, "openapi.json", &openapi_json("/items")).await;
    let template = sam_api_template(include("absent.json"));

    let mut extra = vec![
        member("TemplateBody", &template),
        member("ChangeSetType", "CREATE"),
    ];
    extra.extend(acknowledging_the_macros());
    let (code, body) = create_change_set(&router, "sam-include-absent", "absent", &extra).await;
    assert_eq!(
        code, 200,
        "CreateChangeSet must answer 200, got {code} {body}"
    );

    // The creation settles FAILED with the transform's own reason, naming the object it
    // could not read: there is no plan over a document nobody spliced.
    let (settled, described) =
        settled_plan(case, &router, &engine, "sam-include-absent", "absent").await;
    assert_eq!(
        settled, "FAILED",
        "the change set must settle FAILED, got {described}"
    );
    let reason = xml_text(&described, "StatusReason").unwrap_or_default();
    assert!(
        reason.contains("Transform AWS::Include failed with:") && reason.contains("absent.json"),
        "the reason must name the transform and the object it could not read, got {reason:?}"
    );

    // ...so the execution is refused on that status, and nothing of the stack was created.
    let (code, refused) = execute_change_set(&router, "absent", Some("sam-include-absent")).await;
    assert_eq!(
        code, 400,
        "ExecuteChangeSet must be refused, got {code} {refused}"
    );
    assert!(
        refused.contains("InvalidChangeSetStatus") && refused.contains("FAILED"),
        "the refusal must be the modelled one for a plan that cannot be executed, got {refused}"
    );
    settle_the_store(&router, &engine).await;
    let (code, described) = describe_stack(&router, "sam-include-absent").await;
    assert_eq!(
        code, 200,
        "DescribeStacks must answer 200, got {code} {described}"
    );
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::REVIEW_IN_PROGRESS),
        "the stack the plan was created for provisions nothing, got {described}"
    );
}
