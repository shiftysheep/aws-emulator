// SPDX-License-Identifier: CC0-1.0

//! The endpoint Lambda PUBLISHES for a function URL, used as the backend of a REST method —
//! the pairing this api's `HTTP`/`HTTP_PROXY` integrations are configured by.
//!
//! RULE: an endpoint this emulator publishes for a caller to FETCH
//! (`FunctionUrlConfig$FunctionUrl`, "The HTTP URL endpoint for your function") names an
//! authority this process itself BINDS and admits, so a consumer holding nothing but that
//! value reaches the resource behind it — whether it dials the value directly or configures
//! it as another service's backend `uri` — with the path and query appended to it carried
//! through unchanged. An announced authority nothing on this machine resolves, or a port
//! nothing bound, is no endpoint at all however AWS-shaped it reads, and a `uri` naming one
//! leaves the integration under test unobservable.
//!
//! Each row therefore makes three assertions about ONE published value: that its authority is
//! an address of this emulator's own and the port it names accepts a connection (so the
//! address is bound, not merely composed); that every later read of the configuration reports
//! the same value (so a consumer configured from a read reaches the same backend); and that a
//! deployed method whose integration `uri` is that value reaches the URL's own function, which
//! REPORTS the path and query it was handed.
//!
//! The rows differ along what the rule generalises over: the endpoint the Lambda control-plane
//! create was ADDRESSED at (the emulator's own loopback literal with a port, the same endpoint
//! by its loopback NAME, and Lambda's own AWS endpoint host — a client resolving each of the
//! three), the `IntegrationType` that consumes the published value (`HTTP_PROXY`, which passes
//! the request through, and a standard `HTTP` one, which maps it), the path appended below the
//! announced value (the resource's own, and a nested one), and the query the backend must see
//! (the caller's own passed through, one the integration maps, and two parameters together).
//!
//! Both services are mounted on this suite's own engine, as `core/router/src/lib.rs` mounts
//! them, and the answer is read back out of what the HANDLER reported about the request it was
//! handed — so a row that answered without the request reaching the function fails here.

use std::io::Write as _;
use std::time::Duration;

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to.
const STAGE: &str = "live";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The runtime every function below is created with, and the handler its package exposes.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long one invocation is given, as the function's own `Timeout`.
const FUNCTION_TIMEOUT: u64 = 30;

/// The bounds the model puts on `FunctionUrl`
/// (`smithy_query(query="shape", shape="FunctionUrl")`: `@length(min: 40, max: 100)`).
const FUNCTION_URL_MIN_LEN: usize = 40;
/// See [`FUNCTION_URL_MIN_LEN`].
const FUNCTION_URL_MAX_LEN: usize = 100;


/// How long the condition-waiting loop below may take before it gives up, and how long the
/// dial of a published address may take. Both are generous: what is waited for is a CONDITION,
/// never a span of the host's clock, so a slow or loaded machine only waits longer.
const READY_DEADLINE: Duration = Duration::from_secs(120);
/// See [`READY_DEADLINE`].
const DIAL_DEADLINE: Duration = Duration::from_secs(30);

/// How long the loop below waits between two looks at the state it is waiting for.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The query-string parameter the standard `HTTP` row's integration MAPS onto its request,
/// and the value it states for it.
const MAPPED_PARAMETER: &str = "via";
/// See [`MAPPED_PARAMETER`].
const MAPPED_VALUE: &str = "nonproxy";

/// The handler behind every function URL below: it REPORTS what it was handed — the path
/// within the URL, the query beside it and the method — in the payload-format-2.0 members a
/// function URL event carries.
const HANDLER_SOURCE: &str = r#"
import json


def lambda_handler(event, context):
    context_http = (event.get("requestContext") or {}).get("http") or {}
    return {
        "statusCode": 200,
        "headers": {"content-type": "application/json"},
        "body": json.dumps(
            {
                "rawPath": event.get("rawPath"),
                "rawQueryString": event.get("rawQueryString") or "",
                "method": context_http.get("method"),
            }
        ),
    }
"#;

/// One answered request: its status and its body verbatim.
struct Answer {
    status: u16,
    body: Bytes,
}

impl Answer {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// API Gateway and Lambda over ONE shared engine, as `core/router/src/lib.rs` mounts them: the
/// request the stage passes on is dispatched back into this same router, so the function URL
/// it reaches is the one Lambda published here.
fn emulator() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is never checked here, as in every other suite of this crate; the
    // credential scope is what routes a request.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `service`, which is what routes the
/// request. The signature itself is never checked.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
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
        answer.status, expected,
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {} with {:?}",
        answer.status,
        answer.text()
    );
    answer.json()
}

/// One Lambda `restJson1` call, ADDRESSED at the endpoint `host` names — the endpoint the
/// client making it is configured with — that has to answer `expected`.
async fn lambda_at(
    router: &MultiServiceRouter,
    case: &str,
    host: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let answer = dispatch(
        router,
        method,
        host,
        path,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization("lambda")),
        ],
        Bytes::from(payload),
    )
    .await;
    assert_eq!(
        answer.status, expected,
        "setup {case:?}: expected HTTP {expected} from Lambda at {host}, got {} with {:?}",
        answer.status,
        answer.text()
    );
    answer.json()
}

/// The member `name` of a JSON object, as text.
fn member(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup {case:?}: no {name:?} in {body}"))
        .to_string()
}

/// A .zip deployment package holding `source` as `lambda_function.py`.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// One row: the endpoint the create is addressed at, the integration that consumes the value
/// it publishes, and what the backend then has to report.
struct Row {
    case: &'static str,
    /// The function the row's URL is attached to, which is also the api resource's path part.
    function: &'static str,
    /// The `Host` the Lambda control-plane calls carry — the endpoint the client is
    /// configured with.
    created_at: &'static str,
    /// The `IntegrationType` the published value is consumed as.
    integration_type: &'static str,
    /// The path appended below the announced value in the integration `uri`.
    appended: &'static str,
    /// The query string the CLIENT sends to the stage, empty for a row that sends none.
    client_query: &'static str,
    /// The path within the URL the backend must report having been handed.
    reached: &'static str,
    /// The query string the backend must report having been handed.
    query: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the recorded case: published to a client configured with the emulator's \
                   own loopback endpoint, consumed by an HTTP_PROXY integration",
            function: "loopback",
            created_at: "127.0.0.1:9297",
            integration_type: "HTTP_PROXY",
            appended: "echo",
            client_query: "tag=a",
            reached: "/echo",
            query: "tag=a",
        },
        Row {
            case: "published to a client naming the same endpoint by its loopback NAME, \
                   consumed by a standard HTTP integration that maps a query parameter",
            function: "byname",
            created_at: "localhost:9297",
            integration_type: "HTTP",
            appended: "echo",
            client_query: "",
            reached: "/echo",
            query: "via=nonproxy",
        },
        Row {
            case: "published to a client that resolves AWS's own hosts, consumed by an \
                   HTTP_PROXY integration at a nested path below the announced value",
            function: "awshost",
            created_at: "lambda.us-east-1.amazonaws.com",
            integration_type: "HTTP_PROXY",
            appended: "deep/one/two",
            client_query: "page=2&tag=b",
            reached: "/deep/one/two",
            query: "page=2&tag=b",
        },
    ]
}

/// Create the row's function from a package running [`HANDLER_SOURCE`].
async fn given_function(router: &MultiServiceRouter, row: &Row) {
    lambda_at(
        router,
        row.case,
        row.created_at,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": row.function,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        })),
        201,
    )
    .await;
}

/// Wait for the row's function to report the `State` the clock owes it, by LOOKING AGAIN until
/// it is `Active` or [`READY_DEADLINE`] passes.
async fn awaited_active(router: &MultiServiceRouter, row: &Row) {
    let deadline = tokio::time::Instant::now() + READY_DEADLINE;
    loop {
        let reported = lambda_at(
            router,
            row.case,
            row.created_at,
            "GET",
            &format!("/2015-03-31/functions/{}/configuration", row.function),
            None,
            200,
        )
        .await;
        let state = reported
            .get("State")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if state == "Active" {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {:?}: the function never reached Active, last reported {state:?}",
            row.case
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `CreateFunctionUrlConfig` on the row's function, answering the endpoint Lambda published,
/// and grant the public the invocation such a `NONE` endpoint admits a caller under.
async fn given_function_url(router: &MultiServiceRouter, row: &Row) -> String {
    let created = lambda_at(
        router,
        row.case,
        row.created_at,
        "POST",
        &format!("/2021-10-31/functions/{}/url", row.function),
        Some(json!({ "AuthType": "NONE" })),
        201,
    )
    .await;
    // An anonymous request through a function URL is performed under the endpoint's own
    // action AND the invoke action behind it, so the public is granted both.
    for (sid, action) in [
        ("public-url", "lambda:InvokeFunctionUrl"),
        ("public-invoke", "lambda:InvokeFunction"),
    ] {
        lambda_at(
            router,
            row.case,
            row.created_at,
            "POST",
            &format!("/2015-03-31/functions/{}/policy", row.function),
            Some(json!({
                "StatementId": sid,
                "Action": action,
                "Principal": "*",
                "FunctionUrlAuthType": "NONE",
            })),
            201,
        )
        .await;
    }
    member(row.case, &created, "FunctionUrl")
}

/// The announced value split into the authority a client resolves and dials and the path it
/// then requests.
fn announced_parts(case: &str, announced: &str) -> (String, String) {
    let rest = announced.strip_prefix("https://").unwrap_or_else(|| {
        panic!("case {case:?}: a function URL is an https endpoint, got {announced:?}")
    });
    match rest.find('/') {
        Some(at) => (rest[..at].to_string(), rest[at..].to_string()),
        None => (rest.to_string(), "/".to_string()),
    }
}

/// Assert the published value names an authority THIS emulator answers at, and answer the
/// authority and the base path a consumer appends its own path to.
fn assert_an_own_address(case: &str, announced: &str) -> (String, String) {
    assert!(
        announced.len() >= FUNCTION_URL_MIN_LEN && announced.len() <= FUNCTION_URL_MAX_LEN,
        "case {case:?}: the published FunctionUrl must fit the modelled \
         {FUNCTION_URL_MIN_LEN}..{FUNCTION_URL_MAX_LEN} length, got {} in {announced:?}",
        announced.len()
    );
    let (authority, base) = announced_parts(case, announced);
    let host = ::service_common::data_plane_addressing::host_only(&authority).to_string();
    // None of the zones AWS publishes its own endpoints in: a client on the machine this
    // emulator runs on resolves no name in any of them, so the canonical list is iterated rather
    // than a subset of it copied here.
    for zone in ::service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES {
        assert!(
            !host.ends_with(zone),
            "case {case:?}: the published host must not sit in a zone AWS serves ({zone}), got \
             {announced:?}"
        );
    }
    // A PORT within the range a TCP port is numbered in and a HOST naming the interface the core
    // binds on, which is the one reading of "an address this process answers at" this workspace
    // has.
    assert!(
        ::service_common::data_plane_addressing::authority_names_a_bound_socket(&authority),
        "case {case:?}: the published value must name a socket of this emulator's own, got \
         {announced:?}"
    );
    assert!(
        base.starts_with('/') && base.ends_with('/'),
        "case {case:?}: the published value must address the URL's own root, got {announced:?}"
    );
    (authority, base)
}

/// Open a connection to the authority the published value names, as a consumer configured with
/// it does: the PORT is the one the announced authority carries, and the interface is the
/// loopback one [`assert_an_own_address`] has already proved that host is a spelling of. A port
/// nothing bound fails here, which is what separates an address this emulator BINDS from one it
/// merely composed.
///
/// This dial is deliberately the discriminating assertion of the suite: a host under the
/// `localhost` domain is a name a resolver here answers with the loopback interface, so the
/// static reading above admits an AWS-shaped vanity host written in that zone — which is exactly
/// the form a function URL's own identity has to be written in. Only opening the socket says
/// whether anything answers there, so nothing may weaken this step into a reading of the string.
async fn assert_the_authority_is_bound(case: &str, authority: &str) {
    let port = ::service_common::data_plane_addressing::addressed_port(Some(authority))
        .and_then(|port| u16::try_from(port).ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the published address {authority:?} carries no port to dial")
        });
    let connected = tokio::time::timeout(
        DIAL_DEADLINE,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
    )
    .await
    .unwrap_or_else(|_| {
        panic!("case {case:?}: the published address {authority:?} did not accept a connection")
    });
    assert!(
        connected.is_ok(),
        "case {case:?}: the published address {authority:?} could not be dialled as published, \
         got {:?}",
        connected.err()
    );
}

/// One resource of `api` whose `GET` method's integration consumes `uri` as the row states.
async fn given_resource(
    router: &MultiServiceRouter,
    api: &str,
    root: &str,
    row: &Row,
    uri: &str,
) {
    let created = apigw(
        router,
        row.case,
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": row.function })),
        201,
    )
    .await;
    let resource = member(row.case, &created, "id");
    apigw(
        router,
        row.case,
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    // A standard `HTTP` integration forwards only what it is told to, so the row that reads
    // one MAPS the query parameter its backend must see; an `HTTP_PROXY` one passes the
    // client's request through as-is and maps nothing. `integrationHttpMethod` travels under
    // its `jsonName`, which is what
    // `smithy_query(query="operation",operation="PutIntegration")` reports.
    let mut request_parameters = serde_json::Map::new();
    if row.integration_type == "HTTP" {
        request_parameters.insert(
            format!("integration.request.querystring.{MAPPED_PARAMETER}"),
            Value::String(format!("'{MAPPED_VALUE}'")),
        );
    }
    let request_parameters = Value::Object(request_parameters);
    apigw(
        router,
        row.case,
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
        Some(json!({
            "type": row.integration_type,
            "httpMethod": "GET",
            "uri": uri,
            "requestParameters": request_parameters,
        })),
        201,
    )
    .await;
    if row.integration_type == "HTTP" {
        // A standard integration answers through the method response its integration response
        // selects, so both are declared for the `200` the backend answers.
        apigw(
            router,
            row.case,
            "PUT",
            &format!("/restapis/{api}/resources/{resource}/methods/GET/responses/200"),
            Some(json!({})),
            201,
        )
        .await;
        apigw(
            router,
            row.case,
            "PUT",
            &format!(
                "/restapis/{api}/resources/{resource}/methods/GET/integration/responses/200"
            ),
            Some(json!({ "statusCode": "200" })),
            201,
        )
        .await;
    }
}

/// RULE: the address Lambda publishes for a function URL is an authority this emulator binds
/// and admits, so a REST integration whose `uri` is that published value reaches the URL's own
/// function, with the path and query appended to it carried through unchanged.
#[tokio::test]
async fn a_published_function_url_is_the_backend_an_integration_uri_reaches() {
    let router = emulator();
    let rows = rows();

    // Every function is created first and then waited for: the provisioning window of one is
    // the window of all, so the suite waits once for the condition rather than once per row.
    for row in &rows {
        given_function(&router, row).await;
    }
    for row in &rows {
        awaited_active(&router, row).await;
    }

    let created = apigw(
        &router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "published-function-url-backend" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &created, "id");
    let root = member("CreateRestApi", &created, "rootResourceId");

    let mut published: Vec<String> = Vec::new();
    for row in &rows {
        let announced = given_function_url(&router, row).await;
        let (authority, base) = assert_an_own_address(row.case, &announced);
        assert_the_authority_is_bound(row.case, &authority).await;

        // Every later read of the configuration reports the SAME value, which is what lets a
        // consumer configured from a read reach the same backend as one configured from the
        // create.
        let read = lambda_at(
            &router,
            row.case,
            row.created_at,
            "GET",
            &format!("/2021-10-31/functions/{}/url", row.function),
            None,
            200,
        )
        .await;
        assert_eq!(
            member(row.case, &read, "FunctionUrl"),
            announced,
            "case {:?}: GetFunctionUrlConfig must report the published endpoint, got {read}",
            row.case
        );

        // The announced value ends in the `/` a function URL's own root is addressed by, so
        // the path a consumer appends is what follows it.
        given_resource(
            &router,
            &api,
            &root,
            row,
            &format!("https://{authority}{base}{}", row.appended),
        )
        .await;
        published.push(announced);
    }

    // Each URL is published at an address of its own, which is what lets an integration
    // configured with one reach that URL and no other.
    for (index, address) in published.iter().enumerate() {
        for (other, another) in published.iter().enumerate() {
            assert!(
                index == other || address != another,
                "case \"one address per function URL\": expected every URL to be published at \
                 an address of its own, got {address:?} twice"
            );
        }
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
        let query = if row.client_query.is_empty() {
            String::new()
        } else {
            format!("?{}", row.client_query)
        };
        let answered = dispatch(
            &router,
            "GET",
            &format!("{api}.execute-api.{REGION}.amazonaws.com"),
            &format!("/{STAGE}/{}{query}", row.function),
            &[],
            Bytes::new(),
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {:?}: expected the backend's own 200, got {} with {:?}",
            row.case,
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.json(),
            json!({
                "rawPath": row.reached,
                "rawQueryString": row.query,
                "method": "GET",
            }),
            "case {:?}: expected the handler's report of the request it was handed, got {:?}",
            row.case,
            answered.text()
        );
    }
}
