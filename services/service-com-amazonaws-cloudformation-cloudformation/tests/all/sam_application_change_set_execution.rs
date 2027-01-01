// SPDX-License-Identifier: CC0-1.0

//! A SAM application deployed THROUGH A CHANGE SET: the whole expansion, not only the resource
//! the declaration is named after.
//!
//! RULE: CloudFormation plans and deploys the transform's OUTPUT, so executing a change set whose
//! transform succeeded creates EVERY resource the macro wrote out — the AWS AppSync estate an
//! `AWS::Serverless::GraphQLApi` stands for and the AWS Lambda estate an
//! `AWS::Serverless::Function` stands for alike, each through the service that owns it — and the
//! stack settles `CREATE_COMPLETE` with no resource failed and nothing rolled back. Deleting the
//! stack takes that estate away again.
//!
//! RULE: a declaration missing a property the SAM schema requires is a document the transform
//! FAILS on, so only the work that submitted it ends in that failure: its change set settles
//! `FAILED`, nothing can execute it, and an otherwise identical template that states the property
//! deploys cleanly — the refusal is attributable to the property alone.
//!
//! The rows differ along what the rules generalise over: how many of the serverless types one
//! template declares together, which authorization the API admits requests under, whether it
//! carries an API key, which shape the pipeline function's definition takes (code written inline
//! or the mapping templates a function with no code runs), whether a resolver is declared at all,
//! which shape the Lambda function's package takes (written inline or staged in Amazon S3), and
//! whether the function declares an event that makes the macro add a whole API of its own beside
//! it.
//!
//! No expected value is read out of the answer being checked: each id is the one the expansion's
//! documented naming gives it, and each resource is read back through the service that OWNS it —
//! the CloudFormation calls over its awsQuery wire, the AppSync and Lambda reads over those
//! services' own `restJson1` wires, through the one router `harness.rs` builds.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_set_status, change_set_type, status,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::appsync_event_and_merged_api_resources::appsync;
use crate::change_set_lifecycle::{
    create_change_set, describe_change_set, execute_change_set, settle_the_store,
    stack_once_settled,
};
use crate::harness::{
    call, member, reported_failures, router_with_engine, xml_blocks, xml_text, xml_unescape, REGION,
};
use crate::hotswapped_function_code::lambda;
use crate::stack_resource_provisioning::{physical_id, stage_code_objects};

/// The capability a client acknowledges to deploy a template that invokes a MACRO: "if your stack
/// template contains macros… you must acknowledge this capability" — the SAM transform is one, so
/// every submission below states it.
const AUTO_EXPAND: &str = "CAPABILITY_AUTO_EXPAND";

/// The capability a client acknowledges for a template whose expansion writes out IAM resources:
/// the execution role the macro synthesizes for a function that names none is one.
const IAM_CAPABILITY: &str = "CAPABILITY_IAM";

/// How long a wait for a settled change set or a settled stack may take before the case gives up.
///
/// Each transition is owed on the service's own clock, so every wait below looks for the
/// CONDITION — a status that is no longer an operation in flight — and never for a span of time.
/// The deadline is generous enough for a loaded host running every suite of the workspace beside
/// this one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);
/// See [`SETTLE_DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The bucket one row's deployment package is staged in, as `sam package` uploads it before the
/// application is submitted.
const CODE_BUCKET: &str = "sam-gql-application-code";

/// One row of the deployment table: a template, and the resources the expansion must then have
/// created.
struct Row {
    case: &'static str,
    stack: &'static str,
    change_set: &'static str,
    template: String,
    /// The logical ids the expansion's naming gives the resources this row's declarations stand
    /// for, each of which must be reported created. A row may deploy MORE than these (the macro
    /// names a deployment after a digest of its own); what every row asserts of the whole set is
    /// that none of it failed.
    expanded: &'static [&'static str],
    /// The logical id of the `AWS::Lambda::Function` the row's `AWS::Serverless::Function`
    /// becomes, read back through AWS Lambda itself.
    function: &'static str,
    /// The name of the pipeline function AppSync must hold on the expanded API.
    pipeline_function: &'static str,
}

/// The `AWS::Serverless::GraphQLApi` declaration a row deploys: `auth` written under its `Auth`
/// property where the row states one, and `extra` whatever else it declares around the schema.
///
/// The negative arm below states NO authorization, which is the only difference between it and
/// its control twin — so both are written by this one builder.
fn graphql_api(auth: Option<&str>, extra: &str) -> String {
    let stated = match auth {
        Some(kind) => format!("      Auth:\n        Type: {kind}\n"),
        None => String::new(),
    };
    format!(
        concat!(
            "  Api:\n",
            "    Type: AWS::Serverless::GraphQLApi\n",
            "    Properties:\n",
            "      SchemaInline: \"type Query {{ ping: String }}\"\n",
            "{stated}{extra}",
        ),
        stated = stated,
        extra = extra
    )
}

/// The pipeline function and the resolver that runs it, both defined by code and both reading the
/// data source that stands for no backend at all.
const CODE_PIPELINE: &str = concat!(
    "      Functions:\n",
    "        pingFn:\n",
    "          DataSource: NONE\n",
    "          Runtime:\n",
    "            Name: APPSYNC_JS\n",
    "            Version: \"1.0.0\"\n",
    "          InlineCode: \"export function request() { return {} }\"\n",
    "      Resolvers:\n",
    "        Query:\n",
    "          ping:\n",
    "            Runtime:\n",
    "              Name: APPSYNC_JS\n",
    "              Version: \"1.0.0\"\n",
    "            Pipeline:\n",
    "              - pingFn\n",
    "            InlineCode: \"export function request() { return {} }\"\n",
);

/// An API key beside the schema, and a pipeline function that runs its MAPPING TEMPLATES rather
/// than code — the other shape a function's definition may take — with no resolver at all.
const KEY_AND_TEMPLATE_FUNCTION: &str = concat!(
    "      ApiKeys:\n",
    "        keyOne:\n",
    "          Description: the suite's key\n",
    "      Functions:\n",
    "        pingFn:\n",
    "          DataSource: NONE\n",
);

/// The `AWS::Serverless::Function` one row declares with its code written INLINE and no execution
/// role of its own, so the macro writes out the role beside the function.
const INLINE_FUNCTION: &str = concat!(
    "  Ping:\n",
    "    Type: AWS::Serverless::Function\n",
    "    Properties:\n",
    "      Handler: index.handler\n",
    "      Runtime: python3.12\n",
    "      InlineCode: \"def handler(event, context): pass\"\n",
);

/// The same function with its package STAGED IN AMAZON S3 and an `Api` event, which is what makes
/// the macro add a REST API, a deployment and a stage of its own beside the function.
fn staged_function() -> String {
    format!(
        concat!(
            "  Ping:\n",
            "    Type: AWS::Serverless::Function\n",
            "    Properties:\n",
            "      Handler: index.handler\n",
            "      Runtime: python3.12\n",
            "      CodeUri: s3://{bucket}/ping.zip\n",
            "      Timeout: 30\n",
            "      Events:\n",
            "        Hello:\n",
            "          Type: Api\n",
            "          Properties:\n",
            "            Path: /ping\n",
            "            Method: get\n",
        ),
        bucket = CODE_BUCKET
    )
}

/// One row's whole template: the transform, the two declarations and the output that publishes the
/// API's own id.
fn application(api: &str, function: &str) -> String {
    format!(
        concat!(
            "Transform: AWS::Serverless-2016-10-31\n",
            "Resources:\n",
            "{api}{function}",
            "Outputs:\n",
            "  ApiIdOut:\n",
            "    Value: !GetAtt Api.ApiId\n",
        ),
        api = api,
        function = function
    )
}

/// The logical ids the expansion of the inline application below gives the resources its two
/// declarations stand for: the API, the schema it serves, the data source that stands for no
/// backend, the pipeline function, the resolver that runs it, the Lambda function the
/// `AWS::Serverless::Function` becomes and the execution role the macro writes out beside it.
///
/// Named because BOTH tests deploy that application: the second one's control arm is the first
/// one's inline row with nothing but its `Auth` in question.
const INLINE_APPLICATION_RESOURCES: &[&str] = &[
    "Api",
    "ApiSchema",
    "ApiNoneDataSource",
    "ApipingFn",
    "ApiQueryping",
    "Ping",
    "PingRole",
];

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a GraphQL API with a NONE data source, a pipeline function and a resolver, \
                   beside a function whose code is written inline",
            stack: "sam-application-inline",
            change_set: "sam-application-inline-cs",
            template: application(
                &graphql_api(Some("AWS_IAM"), CODE_PIPELINE),
                INLINE_FUNCTION,
            ),
            expanded: INLINE_APPLICATION_RESOURCES,
            function: "Ping",
            pipeline_function: "pingFn",
        },
        Row {
            case: "a GraphQL API with an API key and a mapping-template function, beside a \
                   function whose package is staged in Amazon S3 and routed through an API the \
                   macro adds",
            stack: "sam-application-staged",
            change_set: "sam-application-staged-cs",
            template: application(
                &graphql_api(Some("API_KEY"), KEY_AND_TEMPLATE_FUNCTION),
                &staged_function(),
            ),
            expanded: &[
                "Api",
                "ApiSchema",
                "ApiNoneDataSource",
                "ApipingFn",
                "ApikeyOne",
                "Ping",
                "PingRole",
                "PingHelloPermissionProd",
                "ServerlessRestApi",
                "ServerlessRestApiProdStage",
            ],
            function: "Ping",
            pipeline_function: "pingFn",
        },
    ]
}

/// `(LogicalResourceId, ResourceStatus)` for every resource of a stack, as `DescribeStackResources`
/// reports them.
///
/// Local rather than shared: the one other reader of these pairs
/// ([`crate::rds_export_chain_client_read_budget::resource_statuses`]) takes that suite's own
/// multi-wire `Door` rather than this target's router caller, so there is nothing to call here.
async fn resource_statuses(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> BTreeMap<String, String> {
    let (status, body) = call(
        router,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStackResources must answer 200, got {status} with body {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter_map(|block| {
            Some((
                xml_text(block, "LogicalResourceId")?,
                xml_text(block, "ResourceStatus")?,
            ))
        })
        .collect()
}

/// Assert the WHOLE output of the transform came up: the stack reports resources at all, every one
/// it reports is created, and each id the expansion's naming gives the declarations is among them.
///
/// Shared by both tests of this suite — the second one's control arm asserts exactly what the first
/// one's rows do, that being what makes it a control.
async fn assert_every_expanded_resource_created(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    expanded: &[&str],
    failures: &[(String, String, String)],
) {
    let statuses = resource_statuses(router, case, stack).await;
    assert!(
        !statuses.is_empty(),
        "case {case:?}: expected the stack to report the resources it created, got none"
    );
    for (logical_id, reported) in &statuses {
        assert_eq!(
            reported,
            status::CREATE_COMPLETE,
            "case {case:?}: expected every expanded resource to be created, {logical_id} is \
             {reported} (failures: {failures:?})"
        );
    }
    for expected in expanded {
        assert!(
            statuses.contains_key(*expected),
            "case {case:?}: expected the expansion to deploy {expected}, got {statuses:?}"
        );
    }
}

/// Submit `template` as a `CREATE` change set, wait for the creation to settle and answer the
/// read that found it settled.
///
/// The wait INTERLEAVES the store's settling the way
/// [`crate::change_set_lifecycle::awaiting_execution_status`] and
/// [`crate::change_set_lifecycle::stack_once_settled`] do — which is why it is not
/// [`crate::s3_staged_deploy_in_the_callers_region::change_set_once_created`], the waiter for the
/// same condition that sleeps past each due instant instead: a case here drives four of these
/// transitions and asserts the settled state of each.
async fn submitted(
    case: &str,
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    stack: &str,
    change_set: &str,
    template: &str,
) -> String {
    let (status, body) = create_change_set(
        router,
        stack,
        change_set,
        &[
            member("ChangeSetType", change_set_type::CREATE),
            member("TemplateBody", template),
            member("Capabilities.member.1", AUTO_EXPAND),
            member("Capabilities.member.2", IAM_CAPABILITY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the submission to be accepted, got {status} with body {body}"
    );
    let giving_up = Instant::now() + SETTLE_DEADLINE;
    loop {
        settle_the_store(router, engine).await;
        let (status, body) = describe_change_set(router, change_set, Some(stack)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeChangeSet must answer 200, got {status} with body {body}"
        );
        let reported = xml_text(&body, "Status").unwrap_or_default();
        if reported != change_set_status::CREATE_PENDING
            && reported != change_set_status::CREATE_IN_PROGRESS
        {
            return body;
        }
        assert!(
            Instant::now() < giving_up,
            "case {case:?}: expected the change set to settle, last read {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every row: the transform succeeds, the change set reaches `CREATE_COMPLETE`, executing it
/// settles the stack `CREATE_COMPLETE` with every resource the expansion wrote out created, each
/// owning service holds what the declaration asked for, and deleting the stack takes it away.
#[tokio::test]
async fn executing_a_sam_application_creates_every_resource_the_transform_wrote_out() {
    let (router, engine) = router_with_engine();

    for row in rows() {
        let case = row.case;
        // The package one row's function reads, staged the way `sam package` uploads it before
        // the application is submitted. A row whose code is written inline names no object, so
        // this stages nothing for it.
        stage_code_objects(&router, case, &row.template).await;

        let described = submitted(
            case,
            &router,
            &engine,
            row.stack,
            row.change_set,
            &row.template,
        )
        .await;
        assert_eq!(
            xml_text(&described, "Status").as_deref(),
            Some(change_set_status::CREATE_COMPLETE),
            "case {case:?}: expected the transform to succeed and the change set to be \
             executable, got {described}"
        );

        let (status, body) = execute_change_set(&router, row.change_set, Some(row.stack)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the execution to be accepted, got {status} with body {body}"
        );

        let settled = stack_once_settled(case, &router, &engine, row.stack, SETTLE_DEADLINE).await;
        let failures = reported_failures(&router, REGION, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the expanded application to be created, got {settled} after \
             {failures:?}"
        );

        // Every resource of the expansion is created — the rule is about the WHOLE output of the
        // transform, so a row asserts the status of everything the stack reports, not only of the
        // ids it names.
        assert_every_expanded_resource_created(
            &router,
            case,
            row.stack,
            row.expanded,
            &failures,
        )
        .await;

        // ...and each one really exists in the service that owns it: the API and its pipeline
        // function in AWS AppSync, the function the `AWS::Serverless::Function` became in AWS
        // Lambda.
        let api_id = crate::stack_resource_provisioning::output_value(&settled, "ApiIdOut");
        assert!(
            !api_id.is_empty(),
            "case {case:?}: expected the stack to publish the API's id, got {settled}"
        );
        let (status, read) = appsync(&router, &format!("/v1/apis/{api_id}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AppSync to hold the API the stack published ({api_id:?}), \
             got {status} with body {read}"
        );
        let (status, read) = appsync(&router, &format!("/v1/apis/{api_id}/functions")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListFunctions to answer, got {status} with body {read}"
        );
        let named: Vec<String> = read
            .get("functions")
            .and_then(Value::as_array)
            .map(|functions| {
                functions
                    .iter()
                    .filter_map(|function| function.get("name").and_then(Value::as_str))
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            named.iter().any(|held| held == row.pipeline_function),
            "case {case:?}: expected AppSync to hold the declared pipeline function {:?}, got \
             {named:?}",
            row.pipeline_function
        );

        let function_name = physical_id(&router, row.stack, row.function).await;
        let answered = lambda(
            &router,
            "GET",
            &format!("/2015-03-31/functions/{function_name}"),
            b"",
            &[],
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected AWS Lambda to hold the function the expansion created \
             ({function_name:?}), got {} with body {}",
            answered.status, answered.body
        );

        // ...and deleting the stack takes the estate away again.
        let (status, body) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        let giving_up = Instant::now() + SETTLE_DEADLINE;
        loop {
            settle_the_store(&router, &engine).await;
            let (api_status, read) = appsync(&router, &format!("/v1/apis/{api_id}")).await;
            let gone = lambda(
                &router,
                "GET",
                &format!("/2015-03-31/functions/{function_name}"),
                b"",
                &[],
            )
            .await;
            if api_status == 404 && gone.status == 404 {
                break;
            }
            assert!(
                Instant::now() < giving_up,
                "case {case:?}: expected the deleted stack to leave neither the API \
                 ({api_status} {read}) nor the function ({} {}) behind",
                gone.status,
                gone.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// The sentence the SAM validator reports a declaration missing a required property in, as the
/// transform's aggregate diagnostic words it.
const MISSING_AUTH: &str = "Resource with id [Api] is invalid. Missing required property 'Auth'.";

/// The negative check's two arms: the SAME application with and without the one property, so the
/// refusal is attributable to that property alone — the arm that states no `Auth` is refused by
/// the transform and nothing can execute it, and its control twin deploys to `CREATE_COMPLETE`
/// with every expanded resource created.
#[tokio::test]
async fn only_the_arm_missing_a_required_property_is_refused() {
    let (router, engine) = router_with_engine();
    let case = "a SAM GraphQL application whose API states no Auth";
    const STACK: &str = "sam-application-no-auth";
    const CHANGE_SET: &str = "sam-application-no-auth-cs";

    let refused = application(&graphql_api(None, CODE_PIPELINE), INLINE_FUNCTION);
    let described = submitted(case, &router, &engine, STACK, CHANGE_SET, &refused).await;
    assert_eq!(
        xml_text(&described, "Status").as_deref(),
        Some(change_set_status::FAILED),
        "case {case:?}: expected the change set to fail on the transform, got {described}"
    );
    let reason = xml_unescape(&xml_text(&described, "StatusReason").unwrap_or_default());
    assert!(
        reason.contains(MISSING_AUTH),
        "case {case:?}: expected the reason to carry {MISSING_AUTH:?}, got {reason:?}"
    );
    let (status, body) = execute_change_set(&router, CHANGE_SET, Some(STACK)).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the execution to be refused, got {status} with body {body}"
    );
    assert!(
        body.contains("InvalidChangeSetStatus"),
        "case {case:?}: expected the refusal to name the change set's status, got {body}"
    );

    // The control twin: the same application WITH the property, which must deploy cleanly.
    let control = "the control twin of that application, with the authorization stated";
    const CONTROL_STACK: &str = "sam-application-control";
    const CONTROL_SET: &str = "sam-application-control-cs";
    let valid = application(&graphql_api(Some("AWS_IAM"), CODE_PIPELINE), INLINE_FUNCTION);
    let described = submitted(
        control,
        &router,
        &engine,
        CONTROL_STACK,
        CONTROL_SET,
        &valid,
    )
    .await;
    assert_eq!(
        xml_text(&described, "Status").as_deref(),
        Some(change_set_status::CREATE_COMPLETE),
        "case {control:?}: expected the transform to succeed, got {described}"
    );
    let (status, body) = execute_change_set(&router, CONTROL_SET, Some(CONTROL_STACK)).await;
    assert_eq!(
        status, 200,
        "case {control:?}: expected the execution to be accepted, got {status} with body {body}"
    );
    let settled =
        stack_once_settled(control, &router, &engine, CONTROL_STACK, SETTLE_DEADLINE).await;
    let failures = reported_failures(&router, REGION, CONTROL_STACK).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {control:?}: expected the control arm to be created, got {settled} after \
         {failures:?}"
    );
    assert_every_expanded_resource_created(
        &router,
        control,
        CONTROL_STACK,
        INLINE_APPLICATION_RESOURCES,
        &failures,
    )
    .await;
}
