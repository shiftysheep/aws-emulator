// SPDX-License-Identifier: CC0-1.0

//! The `issuer` a user pool's OpenID Connect discovery document STATES, over the addresses
//! this emulator serves that document at.
//!
//! The RULE the rows assert, one level above the recorded case (a pool holding a prefix
//! domain whose document, fetched on the endpoint under test, named a host that endpoint is
//! not, so a relying party rejected the provider before reading anything else):
//!
//! > A provider's discovery document states as its `issuer` the URL it was itself fetched
//! > under: "the `issuer` value returned MUST be identical to the issuer URL that was used as
//! > the prefix to `/.well-known/openid-configuration` to retrieve the configuration
//! > information" (RFC 8414 §3.3, repeated by OpenID Connect Discovery 1.0 §4.3), which is the
//! > first thing a relying party checks. Every locator in the document is rooted at that same
//! > base, which is an address this emulator answers on, because the request that fetched the
//! > document just arrived there. The issuer a document states NAMES the pool whose document
//! > it is, so a party that bootstrapped from it accepts that pool's tokens — whose own `iss`
//! > claim is the base that pool publishes those documents under, which names that same pool,
//! > as does the pool's documented provider name.
//!
//! Neither the discovery document nor the `iss` claim is a modelled shape — the surrounding
//! control-plane call is `CreateUserPoolDomain{Domain, UserPoolId, ManagedLoginVersion?,
//! CustomDomainConfig?, Routing?} -> {CloudFrontDomain, ManagedLoginVersion, Routing}`
//! (`smithy_query(query="operation",operation="CreateUserPoolDomain")`), and
//! `IssuerConfigurationType.Type`
//! (`smithy_query(query="shape",shape="IssuerConfigurationType")`) is the only place the model
//! states an issuer at all: "Original issuers have the format of
//! `https://cognito-idp.[region].amazonaws.com/[userPoolId]`". That host answers nowhere near
//! this process, which is why the DOCUMENTS under an issuer are fetched — and therefore
//! stated — at an address a client already dialled.
//!
//! The rows span what the rule generalises over: the ADDRESS the document is fetched at (an
//! IPv4 loopback literal with a port, the loopback NAME on another port, a bracketed IPv6
//! literal, a name an operator serves this emulator under with no port at all, and this
//! service's own published regional host), WHETHER the pool holds a hosted-UI prefix domain
//! — whose authorization server's endpoints the document names too — and WHETHER the pool was
//! created through the very address the document is fetched at.
//!
//! `pool_issuer_address`, `pool_issuer_is_reachable_when_served` and `token_issuer_host_form`
//! hold the rule for the `iss` claim a token carries; this suite is about the document's own
//! `issuer`. The wire prefix, the credential scope and the JOSE reading are
//! `crate::pool_issuer_address`'s `pub(crate)` ones rather than a second copy here.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

use crate::pool_issuer_address::{
    authorization, documented_issuer, header_and_claims, member, GOOD_PASSWORD, JWKS,
    OPENID_CONFIGURATION, TARGET_PREFIX, TOKEN_MEMBERS,
};

/// The Region every pool of this suite lives in, which is what its id carries and what the
/// documented issuer host of its Region names.
const REGION: &str = "us-west-2";

/// The user each signed-in pool holds.
const USERNAME: &str = "wren";

/// The five endpoints of a pool's hosted authorization server, which a client that
/// bootstrapped from the document drives, and the path each carries under the host that
/// server answers on (recorded behaviour of a pool's hosted domain; the paths are the ones
/// `CreateUserPoolDomain`'s own server serves).
const HOSTED_ENDPOINTS: [(&str, &str); 5] = [
    ("authorization_endpoint", "/oauth2/authorize"),
    ("token_endpoint", "/oauth2/token"),
    ("userinfo_endpoint", "/oauth2/userInfo"),
    ("revocation_endpoint", "/oauth2/revoke"),
    ("end_session_endpoint", "/logout"),
];

/// The endpoints a pool that hosts NO authorization server names instead, under the base its
/// own documents are served at.
const UNHOSTED_ENDPOINTS: [(&str, &str); 5] = [
    ("authorization_endpoint", "/authorize"),
    ("token_endpoint", "/token"),
    ("userinfo_endpoint", "/userInfo"),
    ("revocation_endpoint", "/revoke"),
    ("end_session_endpoint", "/logout"),
];

/// One row: the authority the document is fetched at, whether the pool holds a prefix domain,
/// and whether the pool was created through that same authority.
struct Row {
    case: &'static str,
    /// The `host[:port]` the fetch addresses, which is the authority its answer must state.
    fetched_at: &'static str,
    /// The `Host` the CREATING request carried, so a row can separate the address a pool was
    /// created through from the address its document is read at.
    created_at: &'static str,
    /// The base URL this emulator reports as its own endpoint, for a deployment an operator
    /// serves under a name of their own — the only way such a name is an address of this
    /// process at all. `None` for one served on no port, which is every other row.
    served_base: Option<&'static str>,
    /// Whether `CreateUserPoolDomain` gave the pool a hosted-UI prefix domain.
    domain: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the recorded case: a pool with a prefix domain, read on the endpoint under test",
        fetched_at: "127.0.0.1:39819",
        created_at: "127.0.0.1:39819",
        served_base: None,
        domain: true,
    },
    Row {
        case: "the same endpoint, for a pool that holds no domain at all",
        fetched_at: "127.0.0.1:39819",
        created_at: "127.0.0.1:39819",
        served_base: None,
        domain: false,
    },
    Row {
        case: "the loopback NAME on another port",
        fetched_at: "localhost:4566",
        created_at: "localhost:4566",
        served_base: None,
        domain: true,
    },
    Row {
        case: "a bracketed IPv6 loopback literal",
        fetched_at: "[::1]:8443",
        created_at: "[::1]:8443",
        served_base: None,
        domain: true,
    },
    Row {
        case: "a name an operator serves this emulator under, on no port at all",
        fetched_at: "emulator.internal",
        created_at: "emulator.internal",
        served_base: Some("https://emulator.internal"),
        domain: false,
    },
    Row {
        case: "this service's own published regional host, which such a client resolves",
        fetched_at: "cognito-idp.us-west-2.amazonaws.com",
        created_at: "cognito-idp.us-west-2.amazonaws.com",
        served_base: None,
        domain: true,
    },
    Row {
        case: "a pool created elsewhere, read on the endpoint this caller reached",
        fetched_at: "localhost:4566",
        created_at: "127.0.0.1:39819",
        served_base: None,
        domain: true,
    },
];

/// One emulator with just this service mounted, served as `served_base` says, beside the
/// engine its state lives in.
fn router_and_engine(
    served_base: Option<&str>,
) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    // Signature verification belongs to the emulator, not to this check.
    router.set_request_authentication(false);
    if let Some(base) = served_base {
        router.set_url_base(EndpointUrl::parse(base).expect("the row's base URL must parse"));
    }
    (router, engine)
}

/// Call `operation` on the endpoint `host` addresses, requiring success, and answer its
/// response body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    host: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let response = router
        .dispatch(
            http::Request::builder()
                .method("POST")
                .uri("/")
                .header("content-type", "application/x-amz-json-1.1")
                .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
                .header("authorization", authorization(REGION))
                .header("host", host)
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

/// An ANONYMOUS GET of `path` addressed to `authority`, as a relying party makes it: the
/// status, the media type and the body.
async fn get(
    router: &MultiServiceRouter,
    authority: &str,
    path: &str,
) -> (u16, Option<String>, Value) {
    let response = router
        .dispatch(
            http::Request::builder()
                .method("GET")
                .uri(path)
                .header("host", authority)
                .body(Bytes::new())
                .expect("the request is well formed"),
        )
        .await;
    let media_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let status = response.status().as_u16();
    let body = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "GET https://{authority}{path} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, media_type, body)
}

/// The discovery document of `user_pool_id` as fetched under `https://{authority}`, with the
/// status and media type it was served with.
async fn discovery(
    router: &MultiServiceRouter,
    authority: &str,
    user_pool_id: &str,
) -> (u16, Option<String>, Value) {
    get(
        router,
        authority,
        &format!("/{user_pool_id}{OPENID_CONFIGURATION}"),
    )
    .await
}

/// Create a pool through the endpoint `created_at`, with an app client, a confirmed user and
/// — when `domain` is set — a hosted-UI prefix domain, and answer its id.
async fn pool(
    router: &MultiServiceRouter,
    case: &str,
    created_at: &str,
    index: usize,
    domain: bool,
) -> String {
    let user_pool_id = member(
        case,
        &ok(
            router,
            case,
            created_at,
            "CreateUserPool",
            &json!({ "PoolName": format!("discovery-issuer-pool-{index}") }),
        )
        .await["UserPool"],
        "Id",
    );
    if domain {
        ok(
            router,
            case,
            created_at,
            "CreateUserPoolDomain",
            &json!({
                "UserPoolId": user_pool_id,
                "Domain": format!("discovery-issuer-{index}"),
                "ManagedLoginVersion": 1,
            }),
        )
        .await;
    }
    user_pool_id
}

/// One admin sign-in of a pool created by [`pool`]: its app client and the
/// `AuthenticationResult` it answers, so a row can read the `iss` claim the pool stamps
/// beside the `issuer` its document states.
async fn signed_in(
    router: &MultiServiceRouter,
    case: &str,
    host: &str,
    user_pool_id: &str,
) -> (String, Value) {
    let client_id = member(
        case,
        &ok(
            router,
            case,
            host,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientName": "discovery-issuer-client",
                "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH"],
            }),
        )
        .await["UserPoolClient"],
        "ClientId",
    );
    ok(
        router,
        case,
        host,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        router,
        case,
        host,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let result = sign_in(router, case, host, user_pool_id, &client_id).await;
    (client_id, result)
}

/// Sign the fixture user in again, through the endpoint `host`, with the app client
/// `client_id` the pool already holds.
async fn sign_in(
    router: &MultiServiceRouter,
    case: &str,
    host: &str,
    user_pool_id: &str,
    client_id: &str,
) -> Value {
    ok(
        router,
        case,
        host,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await["AuthenticationResult"]
        .clone()
}

/// Whether the pool `user_pool_id` of this emulator ANSWERS for `issuer` — the reading every
/// verifier of a user-pool token resolves a token's `iss` through
/// (`UserPool::publishes_issuer`), read off the stored pool.
fn publishes_issuer(engine: &engine::InMemoryEngine, user_pool_id: &str, issuer: &str) -> bool {
    let store = state::service_state(engine).expect("this service's own store");
    let guard = store.lock();
    guard
        .pool(user_pool_id)
        .expect("the created pool is stored")
        .publishes_issuer(issuer)
}

/// Every address this emulator serves a pool's discovery document at answers a document whose
/// `issuer` is that very address, with every locator in it rooted there.
#[tokio::test]
async fn a_discovery_document_states_the_base_it_was_fetched_under() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (router, engine) = router_and_engine(row.served_base);
        let user_pool_id = pool(&router, case, row.created_at, index, row.domain).await;

        // The base the fetch itself used, which the answer has to state back.
        let dereferenced = format!("https://{}/{user_pool_id}", row.fetched_at);
        let (status, media_type, document) =
            discovery(&router, row.fetched_at, &user_pool_id).await;
        assert_eq!(
            (status, media_type.as_deref()),
            (200, Some("application/json")),
            "case {case:?}: {dereferenced}{OPENID_CONFIGURATION} must be served as JSON, got \
             {status} / {media_type:?} with {document}"
        );
        let stated = member(case, &document, "issuer");
        assert_eq!(
            stated, dereferenced,
            "case {case:?}: the document must state the base it was fetched under \
             ({dereferenced:?}) as its issuer, got {stated:?}"
        );

        // The issuer it states NAMES this pool for every verifier of a user-pool token, so a
        // party that bootstrapped from this document resolves the pool's own tokens.
        assert!(
            publishes_issuer(&engine, &user_pool_id, &stated),
            "case {case:?}: the stated issuer {stated:?} must name the pool {user_pool_id}"
        );

        // The key set sits beside the document, under the same base, and is served there.
        let jwks_uri = member(case, &document, "jwks_uri");
        assert_eq!(
            jwks_uri,
            format!("{dereferenced}{JWKS}"),
            "case {case:?}: the key set must sit under the stated issuer, got {jwks_uri:?}"
        );
        let (status, _, key_set) = get(
            &router,
            row.fetched_at,
            &format!("/{user_pool_id}{JWKS}"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the key set at {jwks_uri} must be served, got {status} with \
             {key_set}"
        );

        // Every endpoint the document names is rooted at the stated issuer: at the ORIGIN of
        // it for a pool whose hosted authorization server answers at the root of a host, and
        // under the pool's own base for a pool that hosts none.
        let origin = format!("https://{}", row.fetched_at);
        let endpoints = match row.domain {
            true => HOSTED_ENDPOINTS,
            false => UNHOSTED_ENDPOINTS,
        };
        for (endpoint, path) in endpoints {
            let published = member(case, &document, endpoint);
            let expected = match row.domain {
                true => format!("{origin}{path}"),
                false => format!("{dereferenced}{path}"),
            };
            assert_eq!(
                published, expected,
                "case {case:?}: {endpoint} must be published as {expected:?}, got {published:?}"
            );
        }
    }
}

/// ONE pool, read at several addresses in turn: each answer states the address of its own
/// fetch, the reads change nothing the pool holds, and the `iss` claim its tokens carry stays
/// the base the pool publishes its documents under — the two values a relying party joins.
#[tokio::test]
async fn one_pool_states_each_address_it_is_read_at_and_keeps_its_token_issuer() {
    let case = "one pool read at every address this emulator answers on";
    let (router, engine) = router_and_engine(None);
    let created_at = "127.0.0.1:39819";
    let user_pool_id = pool(&router, case, created_at, 500, true).await;
    let (client_id, result) = signed_in(&router, case, created_at, &user_pool_id).await;

    // The issuer BOTH signed tokens of that sign-in name: the base this pool publishes its
    // documents under, which is the endpoint the create reached and stays that base whatever
    // address a later caller reads the pool at.
    let published = format!("https://{created_at}/{user_pool_id}");
    for token_member in TOKEN_MEMBERS {
        let token = member(case, &result, token_member);
        let announced = member(case, &header_and_claims(case, &token).1, "iss");
        assert_eq!(
            announced, published,
            "case {case:?}: {token_member} must name iss {published:?}, got {announced:?}"
        );
    }

    // The pool's documented PROVIDER NAME names the pool too, whatever address its documents
    // are read at.
    let provider_name = documented_issuer(REGION, None, &user_pool_id);
    assert!(
        publishes_issuer(&engine, &user_pool_id, &provider_name),
        "case {case:?}: the provider name {provider_name:?} must name the pool {user_pool_id}"
    );

    // The addresses a later caller reaches this emulator at, with the first one read again at
    // the end: a read states the address of its own fetch and moves nothing, so the same
    // address answers the same base after every other one has been read.
    let read_at = [
        created_at,
        "localhost:4566",
        "[::1]:8443",
        "cognito-idp.us-west-2.amazonaws.com",
        created_at,
    ];
    for authority in read_at {
        let case = format!("{case} / {authority}");
        let dereferenced = format!("https://{authority}/{user_pool_id}");
        let (status, _, document) = discovery(&router, authority, &user_pool_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the document must be served, got {status} with {document}"
        );
        let stated = member(&case, &document, "issuer");
        assert_eq!(
            stated, dereferenced,
            "case {case:?}: the document must state {dereferenced:?} as its issuer, got \
             {stated:?}"
        );
        assert!(
            publishes_issuer(&engine, &user_pool_id, &stated),
            "case {case:?}: the stated issuer {stated:?} must name the pool {user_pool_id}"
        );
    }

    // The pool still names the same issuer, unmoved by any read above — so a verifier that
    // bootstrapped from the document served at any of those addresses resolves the pool its
    // tokens name through the reading they share.
    let again = sign_in(&router, case, "localhost:4566", &user_pool_id, &client_id).await;
    for token_member in TOKEN_MEMBERS {
        let token = member(case, &again, token_member);
        let claimed = member(case, &header_and_claims(case, &token).1, "iss");
        assert_eq!(
            claimed, published,
            "case {case:?}: {token_member}'s issuer must be unmoved by the reads above, got \
             {claimed:?}"
        );
    }
}
