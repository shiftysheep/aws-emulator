// SPDX-License-Identifier: CC0-1.0

//! The rotation function the Secrets Manager transform HOSTS, and the one rotation schedule a
//! secret may carry — read back off the deployed stack and out of the services that own what it
//! made.
//!
//! RULE under test, in two halves:
//!
//! 1. **A transform AWS itself owns is APPLIED by this service rather than refused as a
//!    customer's macro**, so a template declaring `Transform: AWS::SecretsManager-2024-09-16`
//!    with a `HostedRotationLambda` deploys: the hosted rotation function it asks for is really
//!    created in AWS Lambda — with the execution role it runs as and the grant that lets Secrets
//!    Manager invoke it — and the secret reports rotation enabled with the rules the declaration
//!    states.
//! 2. **A secret carries ONE rotation configuration**, so a second
//!    `AWS::SecretsManager::RotationSchedule` for a secret that already has one asks for a
//!    resource that is already there: the resource fails with CloudFormation's own
//!    already-exists sentence and the deployment does not complete.
//!
//! Why it matters: hosted rotation is the documented way to attach rotation without writing a
//! rotation function, so a template using it could not be deployed at all; and a stack that
//! accepted two schedules for one secret would report a rotation configuration AWS never
//! holds — two functions and two schedules on a secret that has one of each.
//!
//! Every observation here is one a client makes: the stack's status, its resources and its
//! events over the awsQuery wire, the function and its resource-based policy over AWS Lambda's
//! own restJson1 wire, and the secret over Secrets Manager's own awsJson wire — so what is
//! asserted is that the resources are HELD by the services that own them rather than merely
//! written into a template.
//!
//! `src/state/hosted_rotation.rs`'s own tests hold the EXPANSION to the first rule over the
//! whole table of members the property publishes; the rows here are the deployed halves. The
//! rows below span what the rules generalise over: a declaration that leaves the function's
//! name and runtime to the transform beside one that states both, and a second schedule
//! declared for a secret whose schedule is already in force.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::hosted_rotation::TRANSFORM;

use crate::dynamodb_table_resources::failure_reasons;
use crate::harness::settled_stack_status;
use crate::stack_lifecycle::{call, create_stack, member, xml_text, REGION};
use crate::stack_owned_secret_teardown::secretsmanager;

/// The statuses a stack settles in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_ROLLBACK_COMPLETE: &str = "UPDATE_ROLLBACK_COMPLETE";

/// The logical ids every template below declares, so the resources a case is about are
/// unambiguous.
const SECRET_ID: &str = "Secret";
const SCHEDULE_ID: &str = "Schedule";
const SECOND_SCHEDULE_ID: &str = "SecondSchedule";

/// The logical ids the transform composes beside the declared schedule, which is where the
/// generated role, function and grant are read back from.
const GENERATED_FUNCTION_ID: &str = "ScheduleRotationLambda";
const GENERATED_ROLE_ID: &str = "ScheduleRotationLambdaRole";
const GENERATED_PERMISSION_ID: &str = "ScheduleRotationLambdaPermission";

/// The service principal the generated grant admits, which is who Secrets Manager invokes a
/// rotation function as.
const SERVICE_PRINCIPAL: &str = "secretsmanager.amazonaws.com";

/// A router carrying CloudFormation and the services the deployed resources really live in,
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
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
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

/// One declared schedule asking the transform for a hosted rotation function, beside the
/// secret it rotates.
///
/// The rotation is NOT started by the deployment (`RotateImmediatelyOnUpdate` false,
/// "specifies whether to rotate the secret immediately or wait until the next scheduled
/// rotation window"), so what each case asserts is the CONFIGURATION the stack put in force.
fn template(secret_name: &str, hosted: Value, second: bool) -> String {
    let mut resources = json!({
        SECRET_ID: {
            "Type": "AWS::SecretsManager::Secret",
            "Properties": {
                "Name": secret_name,
                "Description": "the credential the hosted rotation rotates",
                "GenerateSecretString": {
                    "SecretStringTemplate": "{\"username\":\"admin\"}",
                    "GenerateStringKey": "password",
                    "PasswordLength": 24,
                },
            },
        },
        SCHEDULE_ID: {
            "Type": "AWS::SecretsManager::RotationSchedule",
            "Properties": {
                "SecretId": {"Ref": SECRET_ID},
                "RotationRules": {"AutomaticallyAfterDays": 30},
                "RotateImmediatelyOnUpdate": false,
                "HostedRotationLambda": hosted,
            },
        },
    });
    if second {
        resources[SECOND_SCHEDULE_ID] = json!({
            "Type": "AWS::SecretsManager::RotationSchedule",
            "Properties": {
                "SecretId": {"Ref": SECRET_ID},
                "RotationRules": {"AutomaticallyAfterDays": 7},
                "RotateImmediatelyOnUpdate": false,
                "RotationLambdaARN": {"Fn::GetAtt": [GENERATED_FUNCTION_ID, "Arn"]},
            },
        });
    }
    json!({ "Transform": TRANSFORM, "Resources": resources }).to_string()
}

/// The capabilities a deployment of those templates acknowledges: the macro the template
/// invokes, and the IAM role its expansion creates.
fn acknowledgements() -> Vec<(String, String)> {
    vec![
        member("Capabilities.member.1", "CAPABILITY_IAM"),
        member("Capabilities.member.2", "CAPABILITY_AUTO_EXPAND"),
    ]
}

/// The `(logical id, physical id)` pairs the deployed stack reports.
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
    crate::harness::xml_blocks(&body, "member")
        .into_iter()
        .filter_map(|block| {
            Some((
                xml_text(&block, "LogicalResourceId")?,
                xml_text(&block, "PhysicalResourceId").unwrap_or_default(),
            ))
        })
        .collect()
}

/// The physical id the stack reports for one of its resources.
fn reported(case: &str, resources: &[(String, String)], logical_id: &str) -> String {
    resources
        .iter()
        .find(|(reported, _)| reported == logical_id)
        .map(|(_, physical)| physical.clone())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the stack to report {logical_id}, got {resources:?}")
        })
}

/// What Secrets Manager itself reports for the secret.
async fn described(router: &MultiServiceRouter, case: &str, secret_id: &str) -> Value {
    let (code, answered) =
        secretsmanager(router, "DescribeSecret", &json!({"SecretId": secret_id})).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeSecret({secret_id}) must answer 200, got {code} {answered}"
    );
    answered
}

/// Deploy one template and answer the resources the settled stack reports, failing with the
/// reasons it recorded where it did not complete.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    body: &str,
) -> Vec<(String, String)> {
    let (code, answered) = create_stack(router, stack, body, &acknowledgements()).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} {answered}"
    );
    let status = settled_stack_status(case, router, REGION, stack).await;
    if status != CREATE_COMPLETE {
        let reasons = failure_reasons(router, stack).await;
        panic!(
            "case {case:?}: expected the hosted rotation to be deployed, got {status} with \
             {reasons:?}"
        );
    }
    deployed_resources(router, case, stack).await
}

/// One row: what the declaration leaves to the transform, and what the generated function must
/// then carry.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `HostedRotationLambda` the schedule declares.
    hosted: fn() -> Value,
    /// The function name the stack must report, or `None` where CloudFormation names it.
    function_name: Option<&'static str>,
    /// The runtime AWS Lambda must report for the function.
    runtime: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape: the rotation alone, with the function's name and runtime
            // left to the transform.
            case: "a hosted rotation stating only its type",
            stack: "sm-hosted-rotation-default",
            hosted: || json!({"RotationType": "MySQLSingleUser"}),
            function_name: None,
            runtime: "python3.13",
        },
        Row {
            case: "a hosted rotation naming its function and its runtime",
            stack: "sm-hosted-rotation-named",
            hosted: || {
                json!({
                    "RotationType": "PostgreSQLSingleUser",
                    "RotationLambdaName": "sm-hosted-rotation-named-rotator",
                    "Runtime": "python3.12",
                    "ExcludeCharacters": "/@\"'\\",
                })
            },
            function_name: Some("sm-hosted-rotation-named-rotator"),
            runtime: "python3.12",
        },
    ]
}

#[tokio::test]
async fn a_hosted_rotation_declaration_deploys_the_function_it_asks_for() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own deployment, not what
        // another row left behind.
        let router = deployed_router();
        let secret_name = format!("{}-secret", row.stack);
        let resources = deployed(
            &router,
            case,
            row.stack,
            &template(&secret_name, (row.hosted)(), false),
        )
        .await;

        // The stack holds the resources the hosted function IS, beside the two the template
        // declared.
        for logical_id in [
            SECRET_ID,
            SCHEDULE_ID,
            GENERATED_ROLE_ID,
            GENERATED_FUNCTION_ID,
            GENERATED_PERMISSION_ID,
        ] {
            assert!(
                resources.iter().any(|(reported, _)| reported == logical_id),
                "case {case:?}: expected the stack to hold {logical_id}, got {resources:?}"
            );
        }

        // AWS Lambda HOLDS that function, under the name the declaration asked for where it
        // asked for one, on the runtime it states.
        let function = reported(case, &resources, GENERATED_FUNCTION_ID);
        if let Some(declared) = row.function_name {
            assert_eq!(
                function, declared,
                "case {case:?}: expected the function to be created as {declared:?}, got \
                 {function:?}"
            );
        }
        let (code, configuration) = lambda(
            &router,
            &format!("/2015-03-31/functions/{function}/configuration"),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected AWS Lambda to hold the rotation function, got {code} \
             {configuration}"
        );
        assert_eq!(
            configuration.get("Runtime").and_then(Value::as_str),
            Some(row.runtime),
            "case {case:?}: expected the function on {:?}, got {configuration}",
            row.runtime
        );

        // ...and its own resource-based policy admits the service that invokes it, which is
        // what `RotateSecret` is refused without.
        let (code, policy) =
            lambda(&router, &format!("/2015-03-31/functions/{function}/policy")).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the function to hold a policy, got {code} {policy}"
        );
        let document = policy.get("Policy").and_then(Value::as_str).unwrap_or("");
        assert!(
            document.contains(SERVICE_PRINCIPAL),
            "case {case:?}: expected the grant to admit {SERVICE_PRINCIPAL}, got {document:?}"
        );

        // ...and the SECRET reports the rotation the stack configured: enabled, through that
        // function, on the rules the declaration states.
        let secret = reported(case, &resources, SECRET_ID);
        let described = described(&router, case, &secret).await;
        assert_eq!(
            described.get("RotationEnabled").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: expected the secret to report rotation enabled, got {described}"
        );
        let reported_function = described
            .get("RotationLambdaARN")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            reported_function.ends_with(&format!(":function:{function}")),
            "case {case:?}: expected the secret to rotate through {function:?}, got \
             {reported_function:?}"
        );
        assert_eq!(
            described
                .get("RotationRules")
                .and_then(|rules| rules.get("AutomaticallyAfterDays"))
                .and_then(Value::as_i64),
            Some(30),
            "case {case:?}: expected the declared rotation frequency, got {described}"
        );
    }
}

#[tokio::test]
async fn a_second_rotation_schedule_for_one_secret_is_refused() {
    let case = "a second schedule declared for the secret the first one rotates";
    let stack = "sm-hosted-rotation-second-schedule";
    let router = deployed_router();
    let secret_name = format!("{stack}-secret");
    let hosted = json!({"RotationType": "MySQLSingleUser"});
    let resources = deployed(
        &router,
        case,
        stack,
        &template(&secret_name, hosted.clone(), false),
    )
    .await;
    let secret = reported(case, &resources, SECRET_ID);

    let (code, answered) = call(
        &router,
        "UpdateStack",
        &[
            vec![
                member("StackName", stack),
                member(
                    "TemplateBody",
                    &template(&secret_name, hosted.clone(), true),
                ),
            ],
            acknowledgements(),
        ]
        .concat(),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected UpdateStack to be accepted, got {code} {answered}"
    );
    let status = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        status, UPDATE_ROLLBACK_COMPLETE,
        "case {case:?}: expected the second schedule to fail the update, got {status} with {:?}",
        failure_reasons(&router, stack).await
    );

    // The refusal names the resource that is already there: CloudFormation's own sentence for
    // a create whose identifier is in use, carrying the type and the secret the schedule IS.
    let reasons = failure_reasons(&router, stack).await;
    let expected = format!(
        "Resource of type 'AWS::SecretsManager::RotationSchedule' with identifier '{secret}' \
         already exists."
    );
    assert!(
        reasons.iter().any(|reason| reason.contains(&expected)),
        "case {case:?}: expected a failure reading {expected:?}, got {reasons:?}"
    );

    // ...and the rotation the FIRST schedule put in force is the one the secret still holds.
    let described = described(&router, case, &secret).await;
    assert_eq!(
        described.get("RotationEnabled").and_then(Value::as_bool),
        Some(true),
        "case {case:?}: expected the secret to keep its rotation, got {described}"
    );
    assert_eq!(
        described
            .get("RotationRules")
            .and_then(|rules| rules.get("AutomaticallyAfterDays"))
            .and_then(Value::as_i64),
        Some(30),
        "case {case:?}: expected the first schedule's frequency to stand, got {described}"
    );
}
