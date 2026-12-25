// SPDX-License-Identifier: CC0-1.0

//! The bootstrap a relying party running IN A PAGE performs: it reads a token, fetches the
//! discovery document this emulator publishes for the pool, follows that document's own
//! `jwks_uri` to the key set, and verifies the token against the key its `kid` names — every
//! fetch cross-origin.
//!
//! The rule the rows assert:
//!
//! > The anonymous documents a user pool publishes under its token issuer — the OpenID Connect
//! > discovery document and the key set the `jwks_uri` IN that document names — carry only
//! > public values and are served unauthenticated, so each answer states that it is shared with
//! > every origin: the permission is this endpoint's standing statement, the same one its CORS
//! > preflight makes, rather than an echo of whatever origin asked, and it is stated whether or
//! > not the fetch carried an `Origin` at all.
//!
//! Neither document is a modelled shape: no operation of this service binds these URIs
//! (`smithy_query(query="list_operations")` names none, and
//! `smithy_query(query="shape",shape="IssuerConfigurationType")` is the only place the model
//! mentions an issuer at all), so the documents and the addresses they are published at are
//! recorded behaviour of the federation endpoints a pool serves.
//!
//! The rows span what the rule generalises over: the ORIGIN the fetch states (an https site, a
//! page served over plain http on a port of its own, the opaque `null` a sandboxed document
//! sends, and no origin at all), and the ADDRESS of this emulator the page dereferences the
//! locators at. The permission does not vary along either, which is the point: each row reads
//! both documents, follows the second from the first, and ends by matching the key set against
//! the token that started the bootstrap.
//!
//! `cors_preflight` holds the preflight a browser sends before a call to this API, and the
//! same permission on the two documents' paths as fetched directly;
//! `discovery_document_states_its_own_address` holds the `issuer` a document states. This
//! suite is the page's whole round trip: token -> published base -> document -> `jwks_uri` ->
//! key.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use crate::pool_issuer_address::{
    authorization, header_and_claims, member, GOOD_PASSWORD, OPENID_CONFIGURATION, TARGET_PREFIX,
};

/// The response header a browser hands a cross-origin answer to a page by, and the one value
/// this endpoint states in it — every origin, because the documents are public.
const ALLOW_ORIGIN: &str = "access-control-allow-origin";
const EVERY_ORIGIN: &str = "*";

/// The media type both documents are served in.
const JSON: &str = "application/json";

/// The Region the pool of this suite lives in, which its credential scope names.
const REGION: &str = "us-west-2";

/// The user the pool holds, signed in to mint the token a page bootstraps from.
const USERNAME: &str = "kestrel";

/// The endpoint the pool is created through, which is the base it publishes its documents at.
const CREATED_AT: &str = "127.0.0.1:39820";

/// One row: the case, the `Origin` the fetches state (`None` for a fetch that states none),
/// and the authority of this emulator the page dereferences the locators at.
struct Row {
    case: &'static str,
    origin: Option<&'static str>,
    fetched_at: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "an SPA served over https, reading the pool at the address it was created through",
        origin: Some("https://spa.example.com"),
        fetched_at: CREATED_AT,
    },
    Row {
        case: "a page served over plain http on a development port of its own",
        origin: Some("http://localhost:3000"),
        fetched_at: CREATED_AT,
    },
    Row {
        case: "a sandboxed document, whose origin is the opaque one",
        origin: Some("null"),
        fetched_at: CREATED_AT,
    },
    Row {
        case: "a verifier that is no browser and states no origin at all",
        origin: None,
        fetched_at: CREATED_AT,
    },
    Row {
        case: "a page reading the pool at this service's own published regional host",
        origin: Some("https://spa.example.com"),
        fetched_at: "cognito-idp.us-west-2.amazonaws.com",
    },
    Row {
        case: "a page reading the pool at the loopback name on another port",
        origin: Some("https://console.example.com"),
        fetched_at: "localhost:4566",
    },
];

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    // Signature verification belongs to the emulator, not to this check.
    router.set_request_authentication(false);
    router
}

/// Call `operation` through the endpoint `CREATED_AT`, requiring success, and answer its body.
async fn ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let response = router
        .dispatch(
            http::Request::builder()
                .method("POST")
                .uri("/")
                .header("content-type", "application/x-amz-json-1.1")
                .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
                .header("authorization", authorization(REGION))
                .header("host", CREATED_AT)
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: {operation} answered a body that is not JSON ({error}): {:?}",
            String::from_utf8_lossy(response.body())
        )
    });
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// What one cross-origin fetch of a published document answered: its status, its media type,
/// the origins it states it is shared with, and its body.
struct Answered {
    status: u16,
    media_type: Option<String>,
    allowed_origin: Option<String>,
    body: Value,
}

/// Fetch the URL `url` anonymously, at the authority the URL itself names, stating `origin`
/// when the row has one — exactly the request a page makes for a locator it read.
async fn fetch(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    origin: Option<&str>,
) -> Answered {
    let rest = url
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("case {case:?}: {url:?} must be an https URL"));
    let (authority, path) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    let mut request = http::Request::builder()
        .method("GET")
        .uri(path)
        .header("host", authority);
    if let Some(origin) = origin {
        request = request.header("origin", origin);
    }
    let response = router
        .dispatch(
            request
                .body(Bytes::new())
                .expect("the request is well formed"),
        )
        .await;
    let stated = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    };
    let status = response.status().as_u16();
    let body = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: {url} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    Answered {
        status,
        media_type: stated("content-type"),
        allowed_origin: stated(ALLOW_ORIGIN),
        body,
    }
}

/// Assert that `answered` is a JSON document a page may read, whatever origin asked for it.
fn readable_by_a_page(case: &str, url: &str, origin: Option<&str>, answered: &Answered) {
    assert_eq!(
        (
            answered.status,
            answered.media_type.as_deref(),
            answered.allowed_origin.as_deref(),
        ),
        (200, Some(JSON), Some(EVERY_ORIGIN)),
        "case {case:?}: {url} fetched from {origin:?} must answer a JSON document shared with \
         every origin, got {} / {:?} / {:?} with {}",
        answered.status,
        answered.media_type,
        answered.allowed_origin,
        answered.body
    );
    // The permission is this endpoint's standing statement, not an echo of the asker: a page
    // whose origin was echoed back would read a document that claims to be about it alone.
    if let Some(origin) = origin {
        assert_ne!(
            answered.allowed_origin.as_deref(),
            Some(origin),
            "case {case:?}: {url} must not echo the requesting origin {origin:?} back"
        );
    }
}

/// A page holding one of this pool's tokens completes the whole OIDC bootstrap cross-origin:
/// the discovery document under the token's issuer and the key set that document names are both
/// answered to it, and the key set holds the key the token's `kid` names.
#[tokio::test]
async fn a_page_bootstraps_from_a_token_through_both_published_documents() {
    let fixture = "the pool a page bootstraps from";
    let router = router();
    let user_pool_id = member(
        fixture,
        &ok(
            &router,
            fixture,
            "CreateUserPool",
            &json!({ "PoolName": "page-bootstrap-pool" }),
        )
        .await["UserPool"],
        "Id",
    );
    let client_id = member(
        fixture,
        &ok(
            &router,
            fixture,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientName": "page-bootstrap-client",
                "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH"],
            }),
        )
        .await["UserPoolClient"],
        "ClientId",
    );
    ok(
        &router,
        fixture,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        &router,
        fixture,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let authenticated = ok(
        &router,
        fixture,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await["AuthenticationResult"]
        .clone();
    let id_token = member(fixture, &authenticated, "IdToken");
    let (token_header, claims) = header_and_claims(fixture, &id_token);
    let issuer = member(fixture, &claims, "iss");
    let signing_key = member(fixture, &token_header, "kid");
    assert_eq!(
        issuer,
        format!("https://{CREATED_AT}/{user_pool_id}"),
        "case {fixture:?}: the token must name the base the pool publishes its documents \
         under as its issuer, got {issuer:?}"
    );

    for row in ROWS {
        let case = row.case;
        // A page dereferences the pool's published base, at the address of this emulator it
        // reached.
        let base = format!("https://{}/{user_pool_id}", row.fetched_at);
        let discovery_url = format!("{base}{OPENID_CONFIGURATION}");
        let discovery = fetch(&router, case, &discovery_url, row.origin).await;
        readable_by_a_page(case, &discovery_url, row.origin, &discovery);
        let stated = member(case, &discovery.body, "issuer");
        assert_eq!(
            stated, base,
            "case {case:?}: the document must state the base it was fetched under ({base:?}), \
             got {stated:?}"
        );

        // The key set is followed from the document itself, not from a path this test knows:
        // what a page reads is what the document announced.
        let jwks_uri = member(case, &discovery.body, "jwks_uri");
        let key_set = fetch(&router, case, &jwks_uri, row.origin).await;
        readable_by_a_page(case, &jwks_uri, row.origin, &key_set);

        // What the bootstrap was for: the key the token's `kid` names is in the set the page
        // just read, so the page can verify the token it holds.
        let keys = key_set.body["keys"].as_array().unwrap_or_else(|| {
            panic!("case {case:?}: expected a keys array in {}", key_set.body)
        });
        let named: Vec<String> = keys
            .iter()
            .filter_map(|key| key["kid"].as_str().map(str::to_string))
            .collect();
        assert!(
            named.contains(&signing_key),
            "case {case:?}: the key set at {jwks_uri} must hold the key {signing_key:?} the \
             token names, got {named:?}"
        );
    }
}
