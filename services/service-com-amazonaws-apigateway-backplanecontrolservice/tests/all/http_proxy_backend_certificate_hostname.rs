// SPDX-License-Identifier: CC0-1.0

//! Whether a deployed `HTTP_PROXY` method reaches an HTTPS backend at all, decided by the one
//! thing a TLS client decides it by: whether the certificate the endpoint presents NAMES the
//! host the integration's `uri` addresses.
//!
//! RULE: a certificate name whose leftmost label is `*` covers exactly ONE label in that
//! position (RFC 6125), and an endpoint's certificate is issued for the endpoint's own domain
//! name and that wildcard above it — so a host carrying at most one label in front of the
//! endpoint is named by it and a host carrying two or more is named by no certificate there.
//! The handshake then cannot complete, the integration reaches no backend, and API Gateway
//! answers the call as an integration it could not perform: `500`, `x-amzn-ErrorType:
//! InternalServerErrorException` and `{"message": "Internal server error"}` — the very answer
//! an address nothing answers at earns. `tlsConfig.insecureSkipVerification` does not change
//! it: `TlsConfig$insecureSkipVerification` is documented as skipping "verification that the
//! certificate for an integration endpoint is issued by a supported certificate authority",
//! with API Gateway still performing "basic certificate validation, which includes checking
//! the certificate's expiration date, hostname, and presence of a root certificate authority",
//! so it waives the authority check alone and never the HOSTNAME one.
//!
//! The rows differ along what the rule generalises over: how many labels the name in front of
//! the endpoint spans — none (the object addressed in the path, at the endpoint's own host),
//! one (the name as a single label of the host) and two (a name carrying a dot, which is one
//! name spread over two labels) — and along what the integration states about TLS
//! verification. Every row addresses the SAME object of the same account through the same
//! endpoint, so what decides whether the backend is reached is the host's labels and nothing
//! else.
//!
//! The backend is the Amazon S3 emulator mounted beside API Gateway on this suite's own
//! engine, and a row that reaches it is answered by that service's OWN answer to the unsigned
//! request a proxy integration passes on — its status, its headers and its XML body, reported
//! to the caller as they arrived — which is what makes "the backend answered" tellable from
//! "the gateway could not reach one".

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and the one the backend endpoint is in.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to.
const STAGE: &str = "live";

/// The bucket whose name is ONE label of a host, and the bucket whose name carries a dot and
/// so spans TWO labels of one. Both are names Amazon S3 admits ("a bucket name can consist of
/// lowercase letters, numbers, dots (.), and hyphens (-)").
const SINGLE_LABEL_BUCKET: &str = "apigw-cert-plain";
const DOTTED_BUCKET: &str = "apigw-cert.dotted";

/// The object every row addresses, and the bytes it holds.
const OBJECT_KEY: &str = "probe.txt";
const OBJECT_BODY: &str = "reached";

/// What the backend itself answers the unsigned request a proxy integration passes on: Amazon
/// S3's own refusal of an anonymous read, in that service's own XML. A row that reaches the
/// backend is answered with it, and no answer the GATEWAY renders carries it.
const BACKEND_STATUS: u16 = 403;
const BACKEND_REFUSAL: &str = "<Code>AccessDenied</Code>";

/// The answer API Gateway gives a call whose integration it could not perform: the status, the
/// class it names itself by and the whole fixed text of the body.
const FAILURE_STATUS: u16 = 500;
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";
const FAILURE_ERROR_TYPE: &str = "InternalServerErrorException";
const FAILURE_BODY: &str = r#"{"message": "Internal server error"}"#;

/// One answered request: its status, its headers and its body verbatim.
struct Answer {
    status: u16,
    headers: http::HeaderMap,
    body: Bytes,
}

impl Answer {
    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// API Gateway and Amazon S3 over ONE shared engine, as `core/router/src/lib.rs` mounts them:
/// the integration request the stage passes on is dispatched back into this same router, so
/// the endpoint it reaches is the one Amazon S3 answers at here.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: a control-plane call carries a credential
    // scope so the router can name the target service, and an invoke carries no credential at
    // all, as a client of a published invoke URL sends none.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`, which is what routes
/// the request. The signature itself is never checked here.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// Dispatch one request as it arrives on the wire.
async fn dispatch(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Bytes,
) -> Answer {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .dispatch(builder.body(body).expect("a well-formed request"))
        .await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// One API Gateway control-plane call that has to answer `expected`.
async fn apigw(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let answer = dispatch(
        router,
        method,
        &format!("apigateway.{REGION}.amazonaws.com"),
        path,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization("apigateway")),
        ],
        Bytes::from(payload),
    )
    .await;
    assert_eq!(
        answer.status,
        expected,
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {} with {:?}",
        answer.status,
        answer.text()
    );
    serde_json::from_slice(&answer.body).unwrap_or(Value::Null)
}

/// The member `name` of a JSON object, as text.
fn member(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup {case:?}: no {name:?} in {body}"))
        .to_string()
}

/// One Amazon S3 call over that service's own (REST, path-style) wire, which has to answer
/// `expected`.
async fn s3(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Bytes,
    expected: u16,
) {
    let answer = dispatch(
        router,
        method,
        &format!("s3.{REGION}.amazonaws.com"),
        path,
        &[("authorization", &authorization("s3"))],
        body,
    )
    .await;
    assert_eq!(
        answer.status,
        expected,
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {} with {:?}",
        answer.status,
        answer.text()
    );
}

/// The bucket `name`, holding [`OBJECT_KEY`], created through Amazon S3's own wire — so every
/// row below addresses an object that service really holds.
async fn given_object_in(router: &MultiServiceRouter, name: &str) {
    s3(
        router,
        &format!("CreateBucket({name})"),
        "PUT",
        &format!("/{name}"),
        Bytes::new(),
        200,
    )
    .await;
    s3(
        router,
        &format!("PutObject({name}/{OBJECT_KEY})"),
        "PUT",
        &format!("/{name}/{OBJECT_KEY}"),
        Bytes::from_static(OBJECT_BODY.as_bytes()),
        200,
    )
    .await;
}

/// An api of `name`, as its id and its root resource id.
async fn given_api(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let created = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({
            "name": name,
            "endpointConfiguration": { "types": ["REGIONAL"] },
        })),
        201,
    )
    .await;
    (
        member("CreateRestApi", &created, "id"),
        member("CreateRestApi", &created, "rootResourceId"),
    )
}

/// One resource of `api` under `root`, carrying a `GET` method whose `HTTP_PROXY` integration
/// passes the request on to `uri` — with `tls_config` as its `tlsConfig`, where a row states
/// one. Answers the resource's own id, so the integration can be read back.
async fn given_proxy_resource(
    router: &MultiServiceRouter,
    api: &str,
    root: &str,
    path_part: &str,
    uri: &str,
    tls_config: Option<Value>,
) -> String {
    let created = apigw(
        router,
        &format!("CreateResource({path_part})"),
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": path_part })),
        201,
    )
    .await;
    let resource = member(&format!("CreateResource({path_part})"), &created, "id");
    apigw(
        router,
        &format!("PutMethod({path_part})"),
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    // `integrationHttpMethod` travels under its `jsonName`, which is what
    // `smithy_query(query="operation",operation="PutIntegration")` reports.
    let mut request = json!({
        "type": "HTTP_PROXY",
        "httpMethod": "GET",
        "uri": uri,
        "timeoutInMillis": 5_000,
    });
    if let Some(tls_config) = tls_config {
        request
            .as_object_mut()
            .expect("the request is an object")
            .insert("tlsConfig".to_string(), tls_config);
    }
    apigw(
        router,
        &format!("PutIntegration({path_part})"),
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
        Some(request),
        201,
    )
    .await;
    resource
}

/// One request to the deployed stage, as a client of the api sends it: unsigned, which is what
/// a method whose `authorizationType` is `NONE` is reached with.
async fn invoke(router: &MultiServiceRouter, api: &str, path: &str) -> Answer {
    dispatch(
        router,
        "GET",
        &format!("{api}.execute-api.{REGION}.amazonaws.com"),
        &format!("/{STAGE}{path}"),
        &[],
        Bytes::new(),
    )
    .await
}

/// One row: the resource whose integration names a backend host, and whether the certificate
/// at the endpoint that host addresses NAMES it — which is whether the backend is reached.
struct Reached {
    case: &'static str,
    path_part: &'static str,
    /// The integration's `uri`, built from the Region's own endpoint.
    uri: String,
    /// The integration's `tlsConfig`, for the rows that state one.
    tls_config: Option<Value>,
    /// Whether the handshake with that endpoint can be completed, and so whether the object
    /// behind the integration is served.
    reached: bool,
}

/// RULE: an endpoint's certificate names its own domain and one label in front of it, so an
/// HTTPS integration whose host carries a longer name in that position reaches no backend and
/// is answered `500` / `InternalServerErrorException` / `{"message": "Internal server
/// error"}` — and `insecureSkipVerification`, which waives the certificate-authority check
/// alone, does not admit it.
#[tokio::test]
async fn an_https_integration_reaches_only_a_backend_whose_certificate_names_its_host() {
    let router = emulator();
    given_object_in(&router, SINGLE_LABEL_BUCKET).await;
    given_object_in(&router, DOTTED_BUCKET).await;
    let (api, root) = given_api(&router, "http-proxy-backend-certificate").await;

    let endpoint = format!("s3.{REGION}.amazonaws.com");
    let rows: [Reached; 4] = [
        Reached {
            case: "the endpoint's own host, with the name addressed in the path",
            path_part: "pathstyle",
            uri: format!("https://{endpoint}/{DOTTED_BUCKET}/{OBJECT_KEY}"),
            tls_config: None,
            reached: true,
        },
        Reached {
            case: "a name spanning ONE label in front of the endpoint",
            path_part: "singlelabel",
            uri: format!("https://{SINGLE_LABEL_BUCKET}.{endpoint}/{OBJECT_KEY}"),
            tls_config: None,
            reached: true,
        },
        Reached {
            case: "a name spanning TWO labels in front of the endpoint",
            path_part: "mismatched",
            uri: format!("https://{DOTTED_BUCKET}.{endpoint}/{OBJECT_KEY}"),
            tls_config: None,
            reached: false,
        },
        Reached {
            case: "the same two labels, with insecureSkipVerification set",
            path_part: "skipverify",
            uri: format!("https://{DOTTED_BUCKET}.{endpoint}/{OBJECT_KEY}"),
            tls_config: Some(json!({ "insecureSkipVerification": true })),
            reached: false,
        },
    ];
    let mut resources = Vec::new();
    for row in &rows {
        resources.push(
            given_proxy_resource(
                &router,
                &api,
                &root,
                row.path_part,
                &row.uri,
                row.tls_config.clone(),
            )
            .await,
        );
    }
    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    for row in &rows {
        let answered = invoke(&router, &api, &format!("/{}", row.path_part)).await;
        if row.reached {
            assert_eq!(
                answered.status,
                BACKEND_STATUS,
                "case {:?}: expected the backend's own answer (HTTP {BACKEND_STATUS}), got {} \
                 with {:?}",
                row.case,
                answered.status,
                answered.text()
            );
            assert!(
                answered.text().contains(BACKEND_REFUSAL),
                "case {:?}: expected the backend's own {BACKEND_REFUSAL} answer, got {:?}",
                row.case,
                answered.text()
            );
            assert_ne!(
                answered.header(ERROR_TYPE_HEADER).as_deref(),
                Some(FAILURE_ERROR_TYPE),
                "case {:?}: expected no integration failure, got {:?}",
                row.case,
                answered.headers
            );
        } else {
            assert_eq!(
                answered.status,
                FAILURE_STATUS,
                "case {:?}: expected HTTP {FAILURE_STATUS}, got {} with {:?}",
                row.case,
                answered.status,
                answered.text()
            );
            assert_eq!(
                answered.header(ERROR_TYPE_HEADER).as_deref(),
                Some(FAILURE_ERROR_TYPE),
                "case {:?}: expected the {FAILURE_ERROR_TYPE} class, got {:?}",
                row.case,
                answered.headers
            );
            assert_eq!(
                answered.text(),
                FAILURE_BODY,
                "case {:?}: expected the body {FAILURE_BODY:?}, got {:?}",
                row.case,
                answered.text()
            );
            assert!(
                !answered.text().contains(BACKEND_REFUSAL),
                "case {:?}: expected nothing of the backend's own answer, got {:?}",
                row.case,
                answered.text()
            );
        }
    }

    // What the integration RECORDS is untouched by any of it: the TLS configuration a caller
    // stated round-trips through `GetIntegration`, because what the data plane does with a
    // certificate is no part of the record.
    let case = "the tlsConfig of the integration that states one";
    let stored = apigw(
        &router,
        case,
        "GET",
        &format!(
            "/restapis/{api}/resources/{}/methods/GET/integration",
            resources[3]
        ),
        None,
        200,
    )
    .await;
    assert_eq!(
        stored.get("tlsConfig"),
        Some(&json!({ "insecureSkipVerification": true })),
        "case {case:?}: expected the stated tlsConfig, got {stored}"
    );
}
