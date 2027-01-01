// SPDX-License-Identifier: CC0-1.0

//! The TRANSPORT an announced `DataEndpoint` names, and what answers over it.
//!
//! RULE: an address an AWS API announces for a caller to dial is announced as an absolute
//! `https://<authority>` origin, and that address terminates TLS — so a client that takes the
//! announced value as its endpoint reaches the plane over the transport the value promises.
//!
//! `DataEndpoint` is "The endpoint value. To read data from the stream or to write data to it,
//! specify this endpoint in your application", so the string is fed to a client as its endpoint
//! verbatim; the scheme is the part of it that decides whether a connection is opened at all,
//! and an endpoint AWS publishes is published over TLS. A value with a plaintext scheme is
//! rejected outright by every client and transport that requires an `https` endpoint, and tells
//! the ones that accept it to send signed requests and media in the clear.
//!
//! What the address answers a handshake WITH is the core's own certificate — the one every
//! listener of this process presents, and the one a client that reached the control plane has
//! already accepted — so the client of these cases trusts exactly that certificate and nothing
//! else. The same address answers a request sent in the CLEAR too, because which of the two a
//! client opened with is read from the connection's first byte
//! (`service_common::in_band_tls`), so a client holding no trust material of this emulator is
//! not locked out of a plane it can reach on the machine the emulator runs on.
//!
//! The rows differ along what the rule generalises over: which `APIName` was discovered (every
//! value the model publishes, which spans both of the family's media endpoints), which form
//! names the stream, and — for what is served there — which plane the dialled route belongs to
//! and which transport the client opened the connection with.
//!
//! Two of the family's planes are mounted beside the control plane here, as
//! `core/router/src/lib.rs` mounts them, so a dialled route is answered by the service that
//! binds it rather than by a refusal; the suite lives in this crate's own test target because
//! those three crates are all it needs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as kv_media;

/// The region every control call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The control-plane address the discovery calls arrive on.
const CONTROL_AUTHORITY: &str = "127.0.0.1:9297";

/// The stream whose endpoints the cases discover, created with retention so the archive reads
/// of its plane are served rather than refused for retaining nothing.
const STREAM: &str = "kvs-announced-transport";

/// The media type the stream is created with.
const MEDIA_TYPE: &str = "video/h264";

/// The emulator the suite drives: the control plane that announces the addresses, and the two
/// media endpoints that bind the routes announced for them, on ONE engine exactly as the router
/// mounts them. Request authentication is off, so a call carries the credential scope that names
/// its Region and service without a computed signature.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(kvs::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(kv_media::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// The SigV4 credential scope that routes a control call to this service and names its Region.
fn credential_scope() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/kinesisvideo/aws4_request, \
         SignedHeaders=host, Signature=0"
    )
}

/// POST one control call through the router and answer its status and parsed body.
async fn control(router: &MultiServiceRouter, path: &str, body: &Value) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{CONTROL_AUTHORITY}{path}"))
        .header("host", CONTROL_AUTHORITY)
        .header("content-type", "application/json")
        .header("authorization", credential_scope())
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Create the suite's stream and answer its `StreamARN`.
async fn create_stream(router: &MultiServiceRouter) -> String {
    let (status, body) = control(
        router,
        "/createStream",
        &json!({
            "StreamName": STREAM,
            "MediaType": MEDIA_TYPE,
            "DataRetentionInHours": 1,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateStream expected HTTP 200, got {status} with {body:?}"
    );
    body.get("StreamARN")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateStream returned no StreamARN: {body:?}"))
        .to_string()
}

/// Wait until the control plane reports the stream as `ACTIVE`, which is what a client does
/// before reading a stream it just created ("CreateStream is an asynchronous operation").
///
/// Waits for the CONDITION, not for a span: it looks again until the status holds, under a
/// deadline far longer than the transition needs.
async fn await_active(router: &MultiServiceRouter) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut last = String::new();
    while Instant::now() < deadline {
        let (_, body) = control(router, "/describeStream", &json!({ "StreamName": STREAM })).await;
        last = body["StreamInfo"]["Status"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if last == "ACTIVE" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("DescribeStream expected Status ACTIVE before the deadline, got {last:?}");
}

/// `GetDataEndpoint` for one identifier and `APIName`, asserting the 200 and answering the
/// `DataEndpoint` value.
async fn data_endpoint(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &Value,
    api_name: &str,
) -> String {
    let mut request = identifier.clone();
    request
        .as_object_mut()
        .expect("the identifier is a JSON object")
        .insert("APIName".to_string(), json!(api_name));
    let (status, body) = control(router, "/getDataEndpoint", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetDataEndpoint expected HTTP 200, got {status} with {body:?}"
    );
    body.get("DataEndpoint")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no DataEndpoint in {body:?}"))
        .to_string()
}

/// A client in the position of one that was handed a discovered endpoint by THIS emulator: it
/// trusts the certificate this process's listeners present — the very certificate the control
/// call that announced the endpoint was served under — and nothing else, with the ambient proxy
/// environment ignored so a loopback origin is dialled directly.
///
/// `pub(crate)` because the sibling suites that dial an announced origin
/// ([`crate::archived_media_discovered_endpoint`],
/// [`crate::announced_api_authority_serves_its_route`]) are in the same position and read the
/// trust material the same way rather than keeping a second copy of it.
pub(crate) fn client_trusting_this_emulator() -> reqwest::Client {
    let certificate = reqwest::Certificate::from_der(
        ::emulator_server::TlsCertificateAuthority::for_this_process()
            .der()
            .as_ref(),
    )
    .expect("the emulator's own certificate loads as a trust anchor");
    reqwest::Client::builder()
        .no_proxy()
        .add_root_certificate(certificate)
        .build()
        .expect("an HTTP client trusting this emulator's own certificate")
}

/// RULE: every announced `DataEndpoint` is an absolute `https://<authority>` origin — the one
/// scheme an AWS endpoint is announced under — carrying a host and port and no path, whichever
/// API was discovered and however the stream was named.
#[tokio::test(flavor = "multi_thread")]
async fn every_announced_data_endpoint_is_an_https_origin() {
    let router = emulator();
    let arn = create_stream(&router).await;
    await_active(&router).await;

    // The identifier forms a stream is named by: "You must specify either this parameter or a
    // StreamName in the request" (`GetDataEndpointInput$StreamARN`).
    let identifiers: &[(&str, Value)] = &[
        ("by name", json!({ "StreamName": STREAM })),
        ("by ARN", json!({ "StreamARN": arn })),
    ];
    // Every value the model's `APIName` enum publishes, read off the catalog this crate mirrors
    // it in (`smithy_query(query="shape",shape="APIName")`), so an API added to it is covered
    // here without a second list to update. It spans both of the family's media endpoints.
    for api_name in kvs::ops::types::A_P_I_NAME_VALUES {
        for (form, identifier) in identifiers {
            let case = format!("{api_name} discovered {form}");
            let endpoint = data_endpoint(&router, &case, identifier, api_name).await;
            let authority = endpoint.strip_prefix("https://").unwrap_or_else(|| {
                panic!(
                    "case {case:?}: an announced endpoint must be an https origin, got \
                     {endpoint:?}"
                )
            });
            assert!(
                !authority.is_empty()
                    && !authority.contains('/')
                    && !authority.contains('?')
                    && !authority.contains('#'),
                "case {case:?}: expected scheme and host only with no path, got {endpoint:?}"
            );
            assert!(
                authority.rsplit_once(':').is_some_and(|(host, port)| {
                    !host.is_empty() && port.parse::<u16>().is_ok()
                }),
                "case {case:?}: expected an authority carrying the port it is served on, got \
                 {endpoint:?}"
            );
        }
    }
}

/// RULE, from the client's side: the announced origin is DIALLED as announced — the address
/// completes a TLS handshake under the certificate this emulator's own listeners present — and
/// the plane's route answers there. The same address also answers a client that opens the
/// connection in the clear, so a client holding no trust material of this emulator reaches the
/// plane too.
///
/// The rows differ in the plane the dialled route belongs to, so the transport is a property of
/// every announced origin rather than of one plane.
#[tokio::test(flavor = "multi_thread")]
async fn an_announced_origin_is_served_over_the_scheme_it_announces() {
    let router = emulator();
    create_stream(&router).await;
    await_active(&router).await;

    // (case, the API discovered, the route asked for on the origin announced for it, the body
    // that route is asked with) — one API of each of the family's two media endpoints.
    let rows: &[(&str, &str, &str, Value)] = &[
        (
            "the live media endpoint",
            "GET_MEDIA",
            "/getMedia",
            json!({
                "StreamName": STREAM,
                "StartSelector": { "StartSelectorType": "EARLIEST" },
            }),
        ),
        (
            "the archived-media endpoint",
            "LIST_FRAGMENTS",
            "/listFragments",
            json!({
                "StreamName": STREAM,
                // `ListFragments` requires a selector on a first page ("This is only required
                // when the NextToken isn't passed in the API"); this one covers the whole
                // archive.
                "FragmentSelector": {
                    "FragmentSelectorType": "SERVER_TIMESTAMP",
                    "TimestampRange": { "StartTimestamp": 0, "EndTimestamp": 4_000_000_000_i64 },
                },
            }),
        ),
    ];
    let client = client_trusting_this_emulator();
    for (case, api_name, path, body) in rows {
        let endpoint = data_endpoint(&router, case, &json!({ "StreamName": STREAM }), api_name).await;
        let announced = format!("{endpoint}{path}");
        let status = post(&client, case, &announced, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the announced origin {endpoint:?} must serve {path:?} over the \
             scheme it announces, got HTTP {status}"
        );

        // The same authority, dialled in the clear: the encryption of a connection here is
        // negotiated in band, so the client that holds no certificate of this emulator is
        // served at the very address the announced value names.
        let authority = endpoint
            .strip_prefix("https://")
            .unwrap_or_else(|| panic!("case {case:?}: expected an https origin, got {endpoint:?}"));
        let in_the_clear = format!("http://{authority}{path}");
        let status = post(&client, case, &in_the_clear, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {in_the_clear:?} must be served at the same address, got HTTP \
             {status}"
        );
    }
}

/// POST one JSON body to `url` and answer the status it was given, failing the case by name
/// when the connection could not be made at all — which is what a scheme the address does not
/// serve produces, before any request is sent.
async fn post(client: &reqwest::Client, case: &str, url: &str, body: &Value) -> u16 {
    client
        .post(url)
        .header("content-type", "application/json")
        .header("authorization", credential_scope())
        .body(serde_json::to_vec(body).expect("the request body serializes"))
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: {url:?} must be reached, got {error}"))
        .status()
        .as_u16()
}
