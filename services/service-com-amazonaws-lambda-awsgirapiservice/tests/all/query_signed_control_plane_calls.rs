// SPDX-License-Identifier: CC0-1.0

//! WHICH SigV4 presentation this service's modelled API authenticates a request by.
//!
//! RULE: the Lambda API endpoint authenticates a control-plane or invoking request by its
//! `Authorization` header; a request that presents its SigV4 credential in the QUERY STRING
//! instead — the presigned presentation — has presented that endpoint no authentication it
//! reads, so it is answered `403` `MissingAuthenticationTokenException` with the fixed sentence
//! `Missing Authentication Token` and NOTHING of any resource, before the request is resolved
//! to one. The two surfaces this service hands presigned URLs out for are not that API — a
//! download location behind `Code$Location` and a function URL — and a request following one
//! of those keeps being served exactly as it was.
//!
//! Why it matters to a caller: a query-signed call answered out of the store reports on a
//! RESOURCE to a caller the endpoint never authenticated, so a client that retries a `404` by
//! creating the resource does the wrong thing and whether a resource exists is told to an
//! unauthenticated caller. The refusal says the request carried no authentication token, which
//! is what sends a client to sign it the way the endpoint accepts.
//!
//! The rows differ along what the rule generalises over: WHICH operation the request names (a
//! read of one function, a read of its configuration, an account-wide listing, an invocation,
//! a destructive delete and a create), the METHOD and the body each takes, whether the resource
//! it addresses EXISTS, and whether the emulator is verifying signatures at all — the endpoint
//! answers the same either way, because the presentation is what it reads and not the signature
//! value. The controls are the same calls presented in the `Authorization` header, which must
//! be served, and a fetch of the presigned download location this service announced, which must
//! still serve the stored bytes.

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The regional endpoint every call below is addressed to.
const SERVICE_HOST: &str = "lambda.us-east-1.amazonaws.com";

/// The base URL this emulator is reached at, which an announced address leads back to.
const BASE: &str = "https://lambda.us-east-1.amazonaws.com";

/// The Region every call is signed for, which that endpoint names.
const REGION: &str = "us-east-1";

/// The signing name the emulator verifies a request to this service under.
const SIGNING_NAME: &str = "lambda";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The exception shape a request this endpoint reads no authentication of is answered as, and
/// the fixed sentence beside it — written out here rather than imported, so the assertions pin
/// the published text.
const MISSING_TOKEN_CLASS: &str = "MissingAuthenticationTokenException";
/// See [`MISSING_TOKEN_CLASS`].
const MISSING_TOKEN_MESSAGE: &str = "Missing Authentication Token";

/// The function the control rows address, which exists throughout.
const FUNCTION: &str = "query-signature-probe";

/// What a dispatched request answered.
struct Answered {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Answered {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn summary(&self) -> String {
        format!("{} {}", self.status, self.text())
    }

    /// One response header, or the empty string for one the answer does not carry.
    fn header(&self, name: &str) -> String {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    }

    /// The sentence the answer states, wherever the error shape puts it.
    fn message(&self) -> String {
        let body = self.json();
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// One service on its own engine, on a router that VERIFIES every request signature — the
/// `--auth on` path a developer runs the emulator on.
fn verifying_router(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.set_url_base(
        smithy_server_runtime::EndpointUrl::parse(BASE).expect("the test base URL must parse"),
    );
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// The same service on a router that verifies NO signature, which is what lets a query-signed
/// request reach dispatch at all: the endpoint still answers it the same way.
fn open_router(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.set_url_base(
        smithy_server_runtime::EndpointUrl::parse(BASE).expect("the test base URL must parse"),
    );
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// The keys this emulator process publishes, which a caller signs with and the emulator
/// verifies against.
fn published_keys() -> (String, String) {
    let keys = ::emulator_server::request_authentication::SigV4Authenticator::for_this_process();
    (keys.access_key_id.clone(), keys.secret_access_key.clone())
}

/// One call signed the way the endpoint authenticates a request: SigV4 in the `Authorization`
/// header, computed by the workspace's own signer.
async fn signed(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> Answered {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{SERVICE_HOST}{uri}"))
        .header("content-type", "application/json")
        .body(payload)
        .expect("the test request must build");
    let (key_id, secret) = published_keys();
    ::service_common::in_process_sigv4::sign_in_process_request_as(
        &mut request,
        SIGNING_NAME,
        REGION,
        &key_id,
        &secret,
    )
    .await
    .expect("the test request must sign");
    let (parts, body) = request.into_parts();
    dispatched(router, http::Request::from_parts(parts, bytes::Bytes::from(body))).await
}

/// The same call presented the OTHER way SigV4 travels: the whole query-string presentation,
/// and no `Authorization` header at all.
async fn query_presented(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &Value,
) -> Answered {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let (key_id, _secret) = published_keys();
    let credential = format!("{key_id}%2F20260101%2F{REGION}%2F{SIGNING_NAME}%2Faws4_request");
    let presentation = format!(
        "X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential={credential}\
         &X-Amz-Date=20260101T000000Z&X-Amz-Expires=900&X-Amz-SignedHeaders=host\
         &X-Amz-Signature=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
    );
    let separator = if uri.contains('?') { '&' } else { '?' };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{SERVICE_HOST}{uri}{separator}{presentation}"))
        .header("host", SERVICE_HOST)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("the presigned test request must build");
    dispatched(router, request).await
}

/// Follow an announced address the way a client follows a presigned URL: at the address it
/// names, carrying no credential of its own.
async fn follow(router: &MultiServiceRouter, url: &str) -> Answered {
    let host = url
        .split_once("://")
        .and_then(|(_, rest)| rest.split('/').next())
        .unwrap_or_default()
        .to_string();
    let request = http::Request::builder()
        .method("GET")
        .uri(url)
        .header("host", host)
        .body(bytes::Bytes::new())
        .expect("the download request must build");
    dispatched(router, request).await
}

async fn dispatched(
    router: &MultiServiceRouter,
    request: http::Request<bytes::Bytes>,
) -> Answered {
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answered {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// A deployment package's bytes, which the download control must serve back byte for byte.
fn package_bytes() -> Vec<u8> {
    (0..512u32)
        .map(|index| u8::try_from((index * 7 + 11) % 251).unwrap_or_default())
        .collect()
}

/// Create the function the control rows address, through the API, on a router that verifies.
async fn given_function(router: &MultiServiceRouter) {
    let created = signed(
        router,
        "POST",
        "/2015-03-31/functions",
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "lambda_function.lambda_handler",
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package_bytes()),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "the control function must be created, got {}",
        created.summary()
    );
}

/// One row: the case and the modelled call it names.
struct Row {
    case: &'static str,
    method: &'static str,
    uri: &'static str,
    body: Value,
}

/// Every modelled call the rows drive, spanning the read, the listing, the invocation, the
/// destructive delete and the create.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a read of one function, which exists",
            method: "GET",
            uri: "/2015-03-31/functions/query-signature-probe",
            body: Value::Null,
        },
        Row {
            case: "a read of a function that does not exist",
            method: "GET",
            uri: "/2015-03-31/functions/no-such-function",
            body: Value::Null,
        },
        Row {
            case: "a read of a function's configuration",
            method: "GET",
            uri: "/2015-03-31/functions/query-signature-probe/configuration",
            body: Value::Null,
        },
        Row {
            case: "an account-wide listing",
            method: "GET",
            uri: "/2015-03-31/functions",
            body: Value::Null,
        },
        Row {
            case: "an invocation",
            method: "POST",
            uri: "/2015-03-31/functions/query-signature-probe/invocations",
            body: json!({}),
        },
        Row {
            case: "a destructive delete",
            method: "DELETE",
            uri: "/2015-03-31/functions/query-signature-probe/aliases/live",
            body: Value::Null,
        },
        Row {
            case: "a create",
            method: "POST",
            uri: "/2015-03-31/event-source-mappings",
            body: json!({
                "FunctionName": FUNCTION,
                "EventSourceArn": "arn:aws:sqs:us-east-1:000000000000:order-intake",
            }),
        },
    ]
}

/// RULE: see the module header — a request presenting its SigV4 credential in the query alone
/// is answered `403` `Missing Authentication Token`, whatever operation it names and whether or
/// not the emulator is verifying signatures.
#[tokio::test]
async fn a_query_signed_call_of_the_modelled_api_is_refused_as_carrying_no_authentication() {
    for verifying in [true, false] {
        let engine = Arc::new(engine::InMemoryEngine::new());
        // The function is created through the API on a router that verifies, so both passes
        // address a store holding the same function.
        let creating = verifying_router(&engine);
        given_function(&creating).await;
        let router = if verifying {
            verifying_router(&engine)
        } else {
            open_router(&engine)
        };

        for Row {
            case,
            method,
            uri,
            body,
        } in rows()
        {
            let answered = query_presented(&router, method, uri, &body).await;
            let stated = (
                answered.status,
                answered.header("x-amzn-errortype"),
                answered.message(),
            );
            assert_eq!(
                stated,
                (
                    403,
                    MISSING_TOKEN_CLASS.to_string(),
                    MISSING_TOKEN_MESSAGE.to_string()
                ),
                "case {case:?} (verifying signatures: {verifying}): expected 403 \
                 {MISSING_TOKEN_CLASS} stating {MISSING_TOKEN_MESSAGE:?}, got {}",
                answered.summary()
            );
            // ... and NOTHING of the resource it addressed: a caller this endpoint read no
            // authentication of is told about its own request and not about this account.
            assert!(
                !answered.text().contains(FUNCTION),
                "case {case:?} (verifying signatures: {verifying}): the refusal must name no \
                 resource of this account, got {}",
                answered.summary()
            );
        }
    }
}

/// RULE's other side: the SAME calls presented in the `Authorization` header are served, so the
/// refusal is about the presentation and not about the path, the method or the operation.
#[tokio::test]
async fn the_same_calls_presented_in_the_authorization_header_are_served() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = verifying_router(&engine);
    given_function(&router).await;

    // (case, method, uri, the status a served call answers)
    let served: &[(&str, &str, &str, u16)] = &[
        (
            "a read of one function, which exists",
            "GET",
            "/2015-03-31/functions/query-signature-probe",
            200,
        ),
        (
            "a read of a function's configuration",
            "GET",
            "/2015-03-31/functions/query-signature-probe/configuration",
            200,
        ),
        ("an account-wide listing", "GET", "/2015-03-31/functions", 200),
        (
            // Served means ANSWERED BY THE OPERATION: this one answers that the alias is
            // already in the state the request asks for.
            "a destructive delete",
            "DELETE",
            "/2015-03-31/functions/query-signature-probe/aliases/live",
            204,
        ),
        (
            // The resource is reported as missing, which is the operation's own answer rather
            // than an authentication refusal.
            "a read of a function that does not exist",
            "GET",
            "/2015-03-31/functions/no-such-function",
            404,
        ),
    ];
    for (case, method, uri, expected) in served {
        let answered = signed(&router, method, uri, &Value::Null).await;
        assert_eq!(
            answered.status, *expected,
            "case {case:?}: a header-signed call is served, expected {expected}, got {}",
            answered.summary()
        );
        assert_ne!(
            answered.message(),
            MISSING_TOKEN_MESSAGE,
            "case {case:?}: a header-signed call presents authentication this endpoint reads, \
             got {}",
            answered.summary()
        );
    }
}

/// RULE's boundary: the PRESIGNED surface this service hands out is not the modelled API, so a
/// fetch of an announced download location — whose credential travels in exactly that query
/// string — still serves the stored bytes.
#[tokio::test]
async fn an_announced_presigned_download_location_is_still_served() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = verifying_router(&engine);
    given_function(&router).await;

    let read = signed(
        &router,
        "GET",
        "/2015-03-31/functions/query-signature-probe",
        &Value::Null,
    )
    .await;
    let location = read
        .json()
        .pointer("/Code/Location")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected an announced download location, got {}",
                "the announced location",
                read.summary()
            )
        });
    assert!(
        location.contains("X-Amz-Signature="),
        "case {:?}: the announced location is presigned, got {location:?}",
        "the announced location"
    );

    let fetched = follow(&router, &location).await;
    assert_eq!(
        (fetched.status, fetched.body.to_vec()),
        (200, package_bytes()),
        "case {:?}: following the announced address serves the stored package, got {}",
        "the announced location",
        fetched.status
    );
}
