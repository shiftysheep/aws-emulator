// SPDX-License-Identifier: CC0-1.0

//! The EXECUTION ROLE an A/B test runs as.
//!
//! THE RULE under test: an A/B test runs as the role the request names — `roleArn` is "the
//! IAM role ARN that grants permissions for the A/B test to access gateway and evaluation
//! resources" (source: `smithy_query(query="operation", operation="CreateABTest")`) — so the
//! role is resolved against this account's IAM when the test is WRITTEN: a value naming a
//! role the account does not hold, or one whose trust policy does not let this service assume
//! it, is refused with the operation's modelled `ValidationException` (HTTP 400) and no test
//! is created or changed.
//!
//! The rows span what the rule generalises over: whether IAM holds the role at all, whether
//! the trust policy it carries admits this service's principal, and which of the two
//! operations that store a role makes the call.
//!
//! IAM is mounted beside this service, so the verdict is the one the service that OWNS roles
//! gave rather than a reading of the ARN's shape.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_iam_awsidentitymanagementv20100508 as iam;

use super::ab_test_support::{
    error_code, minimal_request, text, variant, target_configuration, EVALUATION_CONFIG_ARN,
    GATEWAY_ARN,
};

/// The region every call signs for.
const REGION: &str = "us-east-1";

/// The service principal an execution role of this plane has to admit.
const SERVICE_PRINCIPAL: &str = "bedrock-agentcore.amazonaws.com";

/// The emulator: this service, plus the IAM the execution role is resolved against.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(iam::EmulatedService::new(engine));
    router
}

/// Send one request of this service.
async fn send(router: &MultiServiceRouter, method: &str, path: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.{REGION}.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        serde_json::from_slice(response.body()).unwrap_or(Value::Null),
    )
}

/// Create an IAM role whose trust policy admits `principal`, and answer its ARN.
async fn create_role(router: &MultiServiceRouter, name: &str, principal: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": principal},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let body = format!(
        "Action=CreateRole&Version=2010-05-08&RoleName={name}&AssumeRolePolicyDocument={}",
        percent_encoding::utf8_percent_encode(&trust, percent_encoding::NON_ALPHANUMERIC)
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("https://iam.amazonaws.com/")
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iam/aws4_request, \
                 SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "setup: creating the role {name:?} must succeed, got {status} with {answered}"
    );
    format!("arn:aws:iam::{}:role/{name}", engine::EMULATOR_ACCOUNT_ID)
}

/// A request creating the test `name` with `role_arn` as its execution role.
fn request_with_role(name: &str, role_arn: &str) -> Value {
    let mut body = minimal_request(name);
    body["roleArn"] = json!(role_arn);
    body
}

#[tokio::test]
async fn an_ab_test_is_created_only_with_a_role_this_service_can_assume() {
    let router = emulator();
    let assumable = create_role(&router, "AgentCoreABTestRole", SERVICE_PRINCIPAL).await;
    // A role of this account whose trust policy admits ANOTHER service: it exists, and this
    // service still cannot assume it.
    let elsewhere = create_role(&router, "SomebodyElsesRole", "lambda.amazonaws.com").await;
    // A role ARN of the published form that no create ever made.
    let absent = format!(
        "arn:aws:iam::{}:role/NeverCreated",
        engine::EMULATOR_ACCOUNT_ID
    );

    // (case, the role the create names, whether a test is created)
    let rows: Vec<(&str, &str, bool)> = vec![
        ("a role whose trust policy admits this service", &assumable, true),
        ("a role the account does not hold", &absent, false),
        (
            "a role whose trust policy admits another service",
            &elsewhere,
            false,
        ),
    ];

    let mut created = 0;
    for (index, (case, role_arn, accepted)) in rows.iter().enumerate() {
        let name = format!("roleProbe{index}");
        let (status, answered) = send(
            &router,
            "POST",
            "/ab-tests",
            request_with_role(&name, role_arn),
        )
        .await;
        if *accepted {
            assert_eq!(
                status, 202,
                "case {case:?}: expected HTTP 202, got {status} with {answered:?}"
            );
            created += 1;
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the create to be refused, got {status} with \
                 {answered:?}"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected a ValidationException, got {answered:?}"
            );
            assert_eq!(
                text(&answered, "message"),
                format!(
                    "Unable to assume the provided IAM role. Verify the role exists and its \
                     trust policy allows {SERVICE_PRINCIPAL} to assume it."
                ),
                "case {case:?}: expected the plane's role refusal, got {answered:?}"
            );
            assert_eq!(
                answered["fieldList"][0]["name"].as_str().unwrap_or_default(),
                "roleArn",
                "case {case:?}: expected the refusal to name the member that failed, got \
                 {answered:?}"
            );
        }

        // Only the accepted creates are there to list.
        let (status, listed) = send(&router, "GET", "/ab-tests", json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: listing the tests must answer HTTP 200, got {status} with {listed:?}"
        );
        let held = listed["abTests"].as_array().map_or(0, Vec::len);
        assert_eq!(
            held, created,
            "case {case:?}: expected {created} test(s) to exist, got {held}"
        );
    }

    // The SAME rule on the update: a test that exists keeps the role it has when the update
    // names one this service cannot assume.
    let (status, made) = send(
        &router,
        "POST",
        "/ab-tests",
        json!({
            "name": "roleProbeUpdate",
            "gatewayArn": GATEWAY_ARN,
            "roleArn": assumable,
            "variants": [
                variant("C", 50, target_configuration("control")),
                variant("T1", 50, target_configuration("treatment")),
            ],
            "evaluationConfig": {"onlineEvaluationConfigArn": EVALUATION_CONFIG_ARN},
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: the test the update acts on must be created, got {status} with {made:?}"
    );
    let ab_test_id = text(&made, "abTestId").to_string();
    let (status, refused) = send(
        &router,
        "PUT",
        &format!("/ab-tests/{ab_test_id}"),
        json!({"roleArn": absent}),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, "ValidationException"),
        "an update naming a role this service cannot assume is refused, got {status} with \
         {refused:?}"
    );
    let (status, read) = send(&router, "GET", &format!("/ab-tests/{ab_test_id}"), json!({})).await;
    assert_eq!(
        (status, text(&read, "roleArn")),
        (200, assumable.as_str()),
        "the refused update must leave the role the test had, got {status} with {read:?}"
    );
}
