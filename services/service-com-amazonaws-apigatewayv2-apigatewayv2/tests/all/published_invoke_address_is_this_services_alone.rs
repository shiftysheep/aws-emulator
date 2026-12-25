// SPDX-License-Identifier: CC0-1.0

//! WHICH service the front door resolves a request to at the address an HTTP api PUBLISHES,
//! with another service that draws a claim over an ADDRESS of this emulator mounted beside
//! this one.
//!
//! RULE: **the address an api's `ApiEndpoint` publishes is resolved to this service's
//! `execute-api` data plane from the ADDRESS alone — never from the browser-set fields
//! (`Origin`, `Sec-Fetch-Site`) a request happens to carry — so every request made there is
//! answered by the api's own records, and the only Origin-dependent difference is the
//! `Access-Control-*` decoration the api's `CorsConfiguration` owns. The address is one a
//! client DIALS (`Api$ApiEndpoint`, "the URI of the API … the stage name is typically appended
//! to this URI to form a complete path to a deployed API stage"), so nobody can read a service
//! off it: this service records the address it published in the engine-wide register of
//! published data-plane addresses, which is the one place another service's address-drawn
//! claim can read whose request it is.**
//!
//! Why a service of this emulator would claim such a request at all: a surface published on an
//! address rather than on a service NAME is claimed by its own `Service::can_handle` over that
//! address, because the router resolves no routing key from a loopback `host:port`
//! (`emulator_server::resolve_route_key` answers `None` for one). Amazon EC2 serves exactly
//! such a surface — the AWS-owned host a client reads its own public address off, whose whole
//! surface is a `GET /` — so it is the peer mounted here, and the control below shows its claim
//! is live on this very emulator. With two claimants and neither naming an operation for the
//! request, the router answers its own `500 AmbiguousService`, which is no answer of an api's
//! data plane at all: a client that dialled the published invoke URL gets an unparseable 5xx
//! where the `$default` route's integration answered, and because the browser-set fields are
//! what decide whether this service NAMES an operation for an invoke
//! (`crate::service::front_door_refuses_as_cross_site`), it got that 5xx for exactly the
//! requests a browser makes and the integration's answer for a `curl`-style one.
//!
//! The rows span what the rule generalises over: which browser-set fields the request carries
//! (none at all, an origin the configuration admits, that origin with the classification a
//! browser states beside it, a classification with no origin, the `null` origin a sandboxed
//! document sends, and an origin the configuration does not admit) and the method the request
//! is made with — `GET` and `HEAD`, which are the methods an address read is made with and so
//! the ones a peer's claim is drawn over. The recorded case is ONE row: a simple `GET /`
//! carrying an allowed `Origin`.
//!
//! What a `CorsConfiguration` decides about an answer — every `Cors` member, the wildcard, a
//! preflight, an api carrying no configuration — is `http_api_cors_data_plane`'s subject, and
//! the same table over a REAL connection to the published socket is
//! `published_endpoint_cors_browser_fields`'s. This suite is about the step before either: that
//! the request reaches this service's data plane at all when another service's claim is drawn
//! over the same address.

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::api_lifecycle::{as_str, call_at_host, REGION};
use crate::published_endpoint_documented_host::{published_parts, EMULATOR_HOST};
use crate::websocket_handshake_data_plane::{send, Answer};

/// The endpoint this emulator is taken to be served at, which is what makes it publish a
/// dialable address for an api's data plane at all: the api's own endpoint then lands on a
/// loopback socket of this service's own.
const SERVED_AT: &str = "https://127.0.0.1:9297";

/// The SigV4 signing name this service's control plane signs under, which is what the register
/// of published data-plane addresses records an address of this service under
/// (`crate::state::invoke_plane_transport::InvokePlaneTransport::remember_own_endpoint`). It is
/// this service's identity to every reader of that register.
const SIGNING_NAME: &str = "apigateway";

/// The status an `HTTP_PROXY` route answers: the upstream is a URI the CALLER can reach, so the
/// caller is sent there — `307`, with the integration's own `IntegrationUri` in `Location`.
/// Reaching it is what proves the request was resolved all the way to the route's integration.
const SERVED: u16 = 307;

/// The upstream the api's one integration fronts.
const UPSTREAM: &str = "https://upstream.example.com/items";

/// The route the api carries: the catch-all key that matches every method and path, which is
/// what the recorded api's `$default` route is.
const DEFAULT_ROUTE_KEY: &str = "$default";

/// The reserved stage "that serves an api's root", reached with no stage segment at all — so
/// the published endpoint on its own is the whole invoke URL.
const DEFAULT_STAGE: &str = "$default";

/// The origin the api's `CorsConfiguration` admits, and one it does not.
const ALLOWED_ORIGIN: &str = "https://example.test";
const FOREIGN_ORIGIN: &str = "https://other.example.invalid";

/// The origin a sandboxed document, a `file://` page and some redirects send; an origin like
/// any other to a configuration that does not list it.
const NULL_ORIGIN: &str = "null";

/// The classification a browser states for a request it sent from another site, and the one it
/// states for a request to the page's own origin.
const CROSS_SITE: &str = "cross-site";
const SAME_ORIGIN: &str = "same-origin";

/// The one method the configuration's `AllowMethods` admits, which is also the method the rows
/// invoke with.
const ALLOWED_METHOD: &str = "GET";

/// The response field that names the origin an answer may be read by.
const ALLOW_ORIGIN_FIELD: &str = "access-control-allow-origin";

/// The front door's own refusals. Neither is an answer of an api's data plane: one says no
/// service claimed the address, the other that several did, and the published invoke address
/// must earn neither.
const ROUTER_REFUSALS: [&str; 2] = ["UnknownService", "AmbiguousService"];

/// The media type the peer's own address read answers under, which the control below reads to
/// show that peer's claim is live on this emulator.
const PEER_CONTENT_TYPE: &str = "text/plain";

/// One emulator holding this service and the peer whose claim is drawn over an ADDRESS of this
/// emulator, served at [`SERVED_AT`] so the api's data plane is published on a socket of its
/// own, together with the engine both services share — read for the register the published
/// address is recorded in.
fn emulator_beside_an_address_claiming_peer() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not this suite's subject; the control-plane calls still carry the SigV4
    // credential scope, which is what routes them and names the Region.
    router.set_request_authentication(false);
    router.set_url_base(
        EndpointUrl::parse(SERVED_AT).expect("the endpoint base is a URL this emulator serves"),
    );
    router.register_service(
        service_com_amazonaws_apigatewayv2_apigatewayv2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// Create the api the rows invoke — the configuration above, an `HTTP_PROXY` integration, the
/// catch-all route that fronts it and an auto-deploying root stage — and answer the
/// `ApiEndpoint` `CreateApi` published.
async fn deploy(emulator: &MultiServiceRouter) -> String {
    let (status, api) = call_at_host(
        emulator,
        EMULATOR_HOST,
        REGION,
        "POST",
        "/v2/apis",
        Some(json!({
            "name": "published-invoke-address-claim",
            "protocolType": "HTTP",
            "corsConfiguration": {
                "allowOrigins": [ALLOWED_ORIGIN],
                "allowMethods": [ALLOWED_METHOD]
            }
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "CreateApi must answer 201, got {status} {api}"
    );
    let api_id = as_str(&api, "apiId");
    let published = as_str(&api, "apiEndpoint");

    let (status, integration) = call_at_host(
        emulator,
        EMULATOR_HOST,
        REGION,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(json!({
            "integrationType": "HTTP_PROXY",
            "integrationMethod": ALLOWED_METHOD,
            "integrationUri": UPSTREAM,
            "payloadFormatVersion": "1.0"
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "CreateIntegration must answer 201, got {status} {integration}"
    );
    let integration_id = as_str(&integration, "integrationId");

    let (status, route) = call_at_host(
        emulator,
        EMULATOR_HOST,
        REGION,
        "POST",
        &format!("/v2/apis/{api_id}/routes"),
        Some(json!({
            "routeKey": DEFAULT_ROUTE_KEY,
            "target": format!("integrations/{integration_id}")
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "CreateRoute must answer 201, got {status} {route}"
    );

    let (status, stage) = call_at_host(
        emulator,
        EMULATOR_HOST,
        REGION,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": DEFAULT_STAGE, "autoDeploy": true })),
    )
    .await;
    assert_eq!(
        status, 201,
        "CreateStage must answer 201, got {status} {stage}"
    );

    published
}

/// One request made at the published invoke address.
struct Row {
    case: &'static str,
    method: &'static str,
    /// The browser-set fields the request carries, which decide the decoration alone.
    headers: &'static [(&'static str, &'static str)],
    /// The origin the answer's `access-control-allow-origin` must name, and `None` for a
    /// request the configuration states nothing for.
    allow_origin: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "no browser-set field at all, which is what a curl-style client sends",
        method: ALLOWED_METHOD,
        headers: &[],
        allow_origin: None,
    },
    Row {
        case: "the recorded case: an Origin the configuration admits",
        method: ALLOWED_METHOD,
        headers: &[("origin", ALLOWED_ORIGIN)],
        allow_origin: Some(ALLOWED_ORIGIN),
    },
    Row {
        case: "that Origin with the classification a browser states beside it",
        method: ALLOWED_METHOD,
        headers: &[("origin", ALLOWED_ORIGIN), ("sec-fetch-site", CROSS_SITE)],
        allow_origin: Some(ALLOWED_ORIGIN),
    },
    Row {
        case: "that Origin on a request the browser calls the page's own",
        method: ALLOWED_METHOD,
        headers: &[("origin", ALLOWED_ORIGIN), ("sec-fetch-site", SAME_ORIGIN)],
        allow_origin: Some(ALLOWED_ORIGIN),
    },
    Row {
        case: "a classification with no Origin beside it",
        method: ALLOWED_METHOD,
        headers: &[("sec-fetch-site", CROSS_SITE)],
        allow_origin: None,
    },
    Row {
        case: "the null origin a sandboxed document sends",
        method: ALLOWED_METHOD,
        headers: &[("origin", NULL_ORIGIN)],
        allow_origin: None,
    },
    Row {
        case: "an Origin the configuration does not admit",
        method: ALLOWED_METHOD,
        headers: &[("origin", FOREIGN_ORIGIN), ("sec-fetch-site", CROSS_SITE)],
        allow_origin: None,
    },
    Row {
        case: "HEAD, the other method an address read is made with, from the admitted origin",
        method: "HEAD",
        headers: &[("origin", ALLOWED_ORIGIN), ("sec-fetch-site", CROSS_SITE)],
        allow_origin: Some(ALLOWED_ORIGIN),
    },
];

/// Assert `answer` is an answer of a service rather than the front door declining to resolve
/// the request to one.
fn assert_not_a_routing_failure(case: &str, answer: &Answer) {
    for refusal in ROUTER_REFUSALS {
        assert!(
            answer.error_type.as_deref() != Some(refusal) && !answer.text.contains(refusal),
            "case {case:?}: the published invoke address must be resolved to exactly one \
             service, so the answer must not be the front door's {refusal}, got {}",
            answer.summary()
        );
    }
}

/// RULE: with a peer whose claim is drawn over an address of this emulator mounted beside it,
/// every request to an api's published invoke address is still resolved to this service's data
/// plane and answered by the api's `$default` route — whatever browser-set fields it carries —
/// and the address is recorded as this service's in the register such a peer reads.
#[tokio::test]
async fn the_published_invoke_address_is_resolved_to_this_services_data_plane() {
    let (emulator, engine) = emulator_beside_an_address_claiming_peer();

    // The control: the peer's claim is LIVE on this emulator, so a row below passing is the
    // register at work rather than the peer being absent. Its surface is a `GET /` at an
    // address this emulator published nothing for — its own endpoint — which it answers under
    // its own media type.
    let peer = send(&emulator, EMULATOR_HOST, ALLOWED_METHOD, "/", &[]).await;
    assert_not_a_routing_failure("the control: the peer's own surface", &peer);
    assert_eq!(
        (peer.status, peer.content_type.as_str()),
        (200, PEER_CONTENT_TYPE),
        "the control: the peer mounted beside this service must claim and answer a GET / at an \
         address nothing published, got {}",
        peer.summary()
    );

    let published = deploy(&emulator).await;
    let (authority, path) = published_parts(&published);
    assert_eq!(
        path, "",
        "the api's own endpoint carries no path of the emulator's own, so the published value \
         on its own is the invoke URL, got {published:?}"
    );

    // The fact that makes the address this service's to every reader: nobody can read a
    // service off a `host:port`, so the one register such a reader looks in says who answers
    // there.
    let planes = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
        .expect("the shared engine vends the register of published data-plane addresses");
    let answering = planes.answering_service(&authority);
    assert_eq!(
        answering.as_deref(),
        Some(SIGNING_NAME),
        "the address {authority:?} published for the api's data plane must be recorded as this \
         service's, got {answering:?}"
    );

    for row in ROWS {
        let case = row.case;
        let answer = send(&emulator, &authority, row.method, "/", row.headers).await;
        assert_not_a_routing_failure(case, &answer);
        assert_eq!(
            answer.status,
            SERVED,
            "case {case:?}: expected the route's integration to answer {SERVED}, got {}",
            answer.summary()
        );
        assert_eq!(
            answer.location.as_deref(),
            Some(UPSTREAM),
            "case {case:?}: expected the upstream {UPSTREAM:?} the matched route fronts, got \
             {:?}",
            answer.location
        );
        let carried = answer.header(ALLOW_ORIGIN_FIELD);
        assert_eq!(
            carried.as_deref(),
            row.allow_origin,
            "case {case:?}: expected {ALLOW_ORIGIN_FIELD} {:?}, got {carried:?}",
            row.allow_origin
        );
    }
}
