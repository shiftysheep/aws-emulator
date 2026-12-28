// SPDX-License-Identifier: CC0-1.0

//! How a CODE-BASED evaluator whose configuration names a Lambda function that does not exist
//! is refused.
//!
//! THE RULE UNDER TEST, one level above the recorded call:
//!
//! > A code-based evaluator is evaluated by INVOKING the function its configuration names, so
//! > a create or an update naming a function this account and Region hold none of is refused
//! > with the service's `ValidationException` (HTTP 400), worded in the sentence THIS surface
//! > states for that class — `Lambda function '<lambdaArn>' does not exist. Verify the ARN and
//! > try again.`, whose only variable part is the function the request named, single-quoted —
//! > and the `fieldList` reports the MEMBER PATH the request carried that function in, so a
//! > caller reads which function is missing, and which member named it, out of the refusal
//! > rather than out of a log.
//!
//! The rows differ along what the rule generalises over: which operation asked (the create and
//! the update), which function was named (each row a different ARN, so a message that did not
//! come from the request could not satisfy every row), and whether the function EXISTS — the
//! one case that is served.
//!
//! Lambda is mounted beside this service, because "the function does not exist" is Lambda's
//! answer and not this service's opinion: the row whose function exists created it through
//! Lambda's own API on the one shared engine.

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern, for the function the served row creates.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/evaluator-exec";

/// The member a code-based evaluator carries the function in, which the refusal names.
const LAMBDA_MEMBER: &str = "evaluatorConfig.codeBased.lambdaConfig.lambdaArn";

/// How long the setup waits for the clock-owed `Pending` -> `Active` transition of a created
/// function, and how long it pauses between two looks. Generous: it waits for the CONDITION.
const ACTIVE_DEADLINE: Duration = Duration::from_secs(60);
/// See [`ACTIVE_DEADLINE`].
const ACTIVE_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A handler that answers nothing in particular: the row that creates a function needs the
/// function to EXIST, not to run.
const HANDLER: &str = r#"
def handler(event, context):
    return {"score": 1}
"#;

type Lambda =
    service_com_amazonaws_lambda_awsgirapiservice::EmulatedService<engine::InMemoryEngine>;

/// This service and Lambda over ONE shared engine, so the reference check reads the functions
/// Lambda itself holds.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(Lambda::new(engine));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// One call to the service whose signing name is `signing_name`.
async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(signing_name));
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A .zip deployment package holding `source` as the handler module.
fn package(source: &str) -> String {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("index.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    ::aws_smithy_types::base64::encode(buffer.into_inner())
}

/// Create a function and answer its ARN once Lambda reports it in the state an invocation
/// needs.
async fn create_function(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        router,
        "lambda",
        "POST",
        "/2015-03-31/functions",
        Some(&json!({
            "FunctionName": name,
            "Role": ROLE_ARN,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": {"ZipFile": package(HANDLER)},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected HTTP 201 from Lambda CreateFunction, got {status} ({created})"
    );
    let deadline = Instant::now() + ACTIVE_DEADLINE;
    loop {
        let (_, read) = call(
            router,
            "lambda",
            "GET",
            &format!("/2015-03-31/functions/{name}"),
            None,
        )
        .await;
        if read["Configuration"]["State"].as_str() == Some("Active") {
            return read["Configuration"]["FunctionArn"]
                .as_str()
                .unwrap_or_default()
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "setup {name:?}: Lambda must report the function Active, last read {read}"
        );
        tokio::time::sleep(ACTIVE_POLL_INTERVAL).await;
    }
}

/// A code-based evaluator configuration naming `lambda_arn`.
fn code_based(lambda_arn: &str) -> Value {
    json!({"codeBased": {"lambdaConfig": {"lambdaArn": lambda_arn}}})
}

/// The sentence this surface refuses a configuration naming `lambda_arn` with: fixed text
/// around the function the request named, which is the refusal's one variable part.
fn absent_function_message(lambda_arn: &str) -> String {
    format!("Lambda function '{lambda_arn}' does not exist. Verify the ARN and try again.")
}

/// RULE: a code-based evaluator naming a function Lambda does not hold is refused, by the
/// create and by the update alike, with a `ValidationException` naming the member the request
/// carries the function in and the function it named.
#[tokio::test]
async fn a_code_based_evaluator_naming_an_absent_function_is_refused() {
    let router = router();
    // The function that DOES exist, for the row the service serves.
    let present = create_function(&router, "evalpresent").await;

    // (case, the function the request names, whether the create is served)
    //
    // Each refused row names a DIFFERENT function, so a refusal whose message did not come
    // from the request could not satisfy them all.
    let rows: [(&str, &str, bool); 4] = [
        ("a function that exists", present.as_str(), true),
        (
            "a function of this account and Region that nothing created",
            "arn:aws:lambda:us-east-1:000000000000:function:evalabsent",
            false,
        ),
        (
            "another absent function, named differently",
            "arn:aws:lambda:us-east-1:000000000000:function:evalmissing",
            false,
        ),
        (
            "an absent function at a version qualifier",
            "arn:aws:lambda:us-east-1:000000000000:function:evalabsent:7",
            false,
        ),
    ];
    for (index, (case, lambda_arn, served)) in rows.into_iter().enumerate() {
        let (status, answered) = call(
            &router,
            "bedrock-agentcore",
            "POST",
            "/evaluators/create",
            Some(&json!({
                "evaluatorName": format!("codeevaluator{index}"),
                "evaluatorConfig": code_based(lambda_arn),
                "level": "TOOL_CALL",
            })),
        )
        .await;
        if served {
            assert_eq!(
                status, 202,
                "case {case:?}: a configuration naming a function that exists must be accepted, \
                 got {status} with {answered}"
            );
            continue;
        }
        let message = answered["message"].as_str().unwrap_or_default();
        let expected = absent_function_message(lambda_arn);
        assert_eq!(
            (
                status,
                answered["__type"].as_str().unwrap_or_default(),
                message,
                answered["fieldList"][0]["name"].as_str(),
            ),
            (
                400,
                "ValidationException",
                expected.as_str(),
                Some(LAMBDA_MEMBER)
            ),
            "case {case:?}: expected (400, ValidationException, {expected:?}, {LAMBDA_MEMBER:?}), \
             got {status} with {answered}"
        );
    }

    // The UPDATE is held to the same rule: an evaluator that exists cannot be pointed at a
    // function that does not.
    let (status, created) = call(
        &router,
        "bedrock-agentcore",
        "POST",
        "/evaluators/create",
        Some(&json!({
            "evaluatorName": "codeevaluatorupdate",
            "evaluatorConfig": code_based(&present),
            "level": "TOOL_CALL",
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: the evaluator the update addresses must be created, got {status} with {created}"
    );
    let evaluator_id = created["evaluatorId"].as_str().unwrap_or_default().to_string();
    let absent = "arn:aws:lambda:us-east-1:000000000000:function:evalupdatemissing";
    let (status, refused) = call(
        &router,
        "bedrock-agentcore",
        "PUT",
        &format!("/evaluators/{evaluator_id}"),
        Some(&json!({"evaluatorConfig": code_based(absent)})),
    )
    .await;
    let message = refused["message"].as_str().unwrap_or_default();
    let expected = absent_function_message(absent);
    assert_eq!(
        (
            status,
            refused["__type"].as_str().unwrap_or_default(),
            message,
            refused["fieldList"][0]["name"].as_str(),
        ),
        (
            400,
            "ValidationException",
            expected.as_str(),
            Some(LAMBDA_MEMBER)
        ),
        "case \"an update naming an absent function\": expected (400, ValidationException, \
         {expected:?}, {LAMBDA_MEMBER:?}), got {status} with {refused}"
    );
}
