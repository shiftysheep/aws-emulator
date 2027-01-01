// SPDX-License-Identifier: CC0-1.0

//! How the codegen-job read resolves the APP its request addresses.
//!
//! The RULE under test: `GetCodegenJob` resolves its `appId` label against the apps the
//! account holds BEFORE the label is weighed against the form `AppId` declares (`@length`
//! 1..20, `@pattern ^d[a-z0-9]+$`). An appId outside that form is one no app can carry — it
//! is the form every Amplify app id is minted in — so it resolves to nothing, and a value
//! that resolves to no app is a LOOKUP MISS: HTTP 404 with the fixed sentence
//! `Invalid app ID`, naming nothing of the request.
//!
//! Why the distinction matters: a client tells "does not exist" (404, retrying is pointless)
//! from "malformed request" (400) by status, and an SDK maps the two onto different modelled
//! exceptions.
//!
//! The rows span what the rule generalises over: which part of the published form the appId
//! breaks (its expression, its length ceiling), and the boundary — an appId OF that form
//! naming no job is the service's own not-found sentence, and the same malformed label on
//! another operation keeps the invalid-parameter document.
//!
//! Each suite in this crate carries its own request harness, so this one does too.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::state::ITEM_NOT_FOUND_MESSAGE;
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The backend environment every case addresses, and an app id OF the published form.
const ENVIRONMENT: &str = "staging";
const APP_ID: &str = "d1234abcd";

/// The published maximum length of `AppId` (`smithy_query(query="shape",shape="AppId")`).
const APP_ID_MAX_LENGTH: usize = 20;

/// The sentence a codegen-job read states for an appId that resolves to no app, in full.
const INVALID_APP_ID: &str = "Invalid app ID";

/// The response header restJson1 resolves an error shape from.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status, the JSON body and the error-type header.
struct Answer {
    status: u16,
    body: Value,
    error_type_header: Option<String>,
}

impl Answer {
    fn message(&self) -> &str {
        ["message", "Message"]
            .iter()
            .find_map(|member| self.body[*member].as_str())
            .unwrap_or_default()
    }

    fn names_an_error_type(&self) -> bool {
        self.error_type_header.is_some()
            || ["__type", "code", "Code"]
                .iter()
                .any(|member| self.body[*member].is_string())
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "amplifyuibuilder.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_AMPLIFYUIBUILDER);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type_header = response
        .headers()
        .get(ERROR_TYPE_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer {
        status,
        body,
        error_type_header,
    }
}

/// The address of one codegen job.
fn job_uri(app_id: &str, id: &str) -> String {
    format!("/app/{app_id}/environment/{ENVIRONMENT}/codegen-jobs/{id}")
}

/// A `Uuid`-shaped job id the store will not hold.
const UNKNOWN_JOB: &str = "11111111-2222-3333-4444-555555555555";

/// RULE: an appId that cannot name an app resolves to nothing, so a codegen-job read answers
/// the lookup miss — 404 with the fixed sentence — whichever part of the published form it
/// broke.
#[tokio::test]
async fn an_app_id_that_names_no_app_is_a_lookup_miss() {
    let router = emulator();

    // (case, the appId the request carried)
    let rows: Vec<(&str, String)> = vec![
        ("an initial outside the form", "qd34s1vsnvtocqb".to_string()),
        ("an upper-case letter in it", "dABC123".to_string()),
        ("a character outside the form", "d12-34".to_string()),
        ("the initial alone", "d".to_string()),
        (
            "one longer than the published maximum",
            format!("d{}", "a".repeat(APP_ID_MAX_LENGTH)),
        ),
    ];

    for (case, app_id) in rows {
        let answer = call(&router, "GET", &job_uri(&app_id, UNKNOWN_JOB), None).await;
        assert_eq!(
            answer.status, 404,
            "case {case:?} ({app_id:?}): an appId naming no app must answer HTTP 404, got {} \
             with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.message(),
            INVALID_APP_ID,
            "case {case:?} ({app_id:?}): expected {INVALID_APP_ID:?}, got {:?}",
            answer.body
        );
        assert!(
            !answer.names_an_error_type(),
            "case {case:?}: the refusal must name no error type, got header {:?} and body {:?}",
            answer.error_type_header,
            answer.body
        );
        assert!(
            answer.body["errors"].is_null(),
            "case {case:?}: a lookup miss states no rejection envelope, got {:?}",
            answer.body
        );
    }
}

/// The boundary of that rule: an appId OF the published form resolves to an app, so a job id
/// it does not hold is the service's own not-found sentence — a different 404 — and a job the
/// store DOES hold under it is reported.
#[tokio::test]
async fn an_app_id_of_the_published_form_resolves_to_its_app() {
    let router = emulator();

    let absent = call(&router, "GET", &job_uri(APP_ID, UNKNOWN_JOB), None).await;
    assert_eq!(
        absent.status, 404,
        "an unknown job of a known app must answer HTTP 404, got {} with {:?}",
        absent.status, absent.body
    );
    assert_eq!(
        absent.message(),
        ITEM_NOT_FOUND_MESSAGE,
        "an unknown job must answer this service's own not-found sentence, got {:?}",
        absent.body
    );

    let started = call(
        &router,
        "POST",
        &format!("/app/{APP_ID}/environment/{ENVIRONMENT}/codegen-jobs"),
        Some(json!({"renderConfig": {"react": {}}})),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "a codegen job must start under a well-formed appId, got {} with {:?}",
        started.status, started.body
    );
    let id = started.body["id"].as_str().unwrap_or_default().to_string();
    let read = call(&router, "GET", &job_uri(APP_ID, &id), None).await;
    assert_eq!(
        read.status, 200,
        "the started job must be reported, got {} with {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.body["id"],
        json!(id),
        "the read must report the job that was started, got {:?}",
        read.body
    );
}

/// The other boundary: the same malformed label on an operation this rule is not about keeps
/// the document this service answers an invalid input value with.
#[tokio::test]
async fn another_operation_keeps_the_invalid_parameter_document() {
    let router = emulator();

    let answer = call(
        &router,
        "POST",
        &format!("/app/NotAnAppId/environment/{ENVIRONMENT}/codegen-jobs"),
        Some(json!({"renderConfig": {"react": {}}})),
    )
    .await;
    assert_eq!(
        answer.status, 400,
        "a malformed label on a start must stay an invalid parameter, got {} with {:?}",
        answer.status, answer.body
    );
    let message = answer.message();
    assert!(
        message.contains("at 'appId'"),
        "the message must name the member it refused, got {message:?}"
    );
    assert_ne!(
        message, INVALID_APP_ID,
        "the start must not answer the read's lookup-miss sentence, got {message:?}"
    );
}
