// SPDX-License-Identifier: CC0-1.0

//! The WIRE FORM of the answers a user pool's hosted OAuth2 endpoints give: the media type
//! every JSON answer of the token endpoint carries, the challenge every refusal of the
//! user-info endpoint carries, and the issuer the access token of a `client_credentials` grant
//! names.
//!
//! The RULES the rows assert, each one level above the case it was reported for:
//!
//! > 1. Every answer of a pool's hosted token endpoint is a JSON document typed
//! >    `Content-Type: application/json;charset=UTF-8` — the grants and the refusals alike,
//! >    since both carry a JSON document — so a client that selects its parser from the
//! >    response media type, and a browser reading the exchange, can read it. The value is
//! >    fixed text: nothing in it comes from the request or the pool.
//! > 2. Every refusal of the hosted user-info endpoint carries the bearer challenge of RFC
//! >    6750 §3, `WWW-Authenticate: Bearer realm=<the pool's issuer>, error=<ERROR>`: the
//! >    realm is the issuer of the pool whose authorization server refused the request, and
//! >    the error token is the `error` code of the body beside it spelled in upper case, so a
//! >    client learns which realm refused it and whether refreshing its credential recovers.
//! > 3. The access token a `client_credentials` grant mints names as its `iss` the URL the
//! >    pool publishes its OpenID Connect documents under — the very base the discovery
//! >    document that named the token endpoint was fetched at — so a resource server that
//! >    reads `iss` and fetches `<iss>/.well-known/jwks.json` finds the key the token's `kid`
//! >    names and can verify it.
//!
//! None of these three endpoints is a modelled operation: `smithy_query` on this service
//! describes the control plane that configures them (`CreateUserPoolClient`'s
//! `AllowedOAuthFlows` — "`client_credentials` Issue the access token from the /oauth2/token
//! endpoint directly to a non-person user" — and `CreateUserPoolDomain`, which "hosts managed
//! login, an authorization server and web server for authentication in your application"),
//! while the answers themselves are the OAuth2 wire (RFC 6749 §3.2, RFC 6750 §3) and recorded
//! behaviour. `IssuerConfigurationType.Type`
//! (`smithy_query(query="shape",shape="IssuerConfigurationType")`) is the only place the model
//! states an issuer at all.
//!
//! The rows span what each rule generalises over: WHICH grant or refusal the token endpoint
//! answered (rule 1), WHICH credential the user-info request failed on and WHICH address named
//! the pool — the domain-prefixed path of this emulator's endpoint and the pool's own hosted
//! domain as the `Host` (rule 2) — and WHICH endpoint of this emulator the pool was created
//! through (rule 3).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

// The credential scope, the anonymous fetch of a published locator, the JOSE reading and the
// string-member helper are `crate::pool_issuer_address`'s own, imported rather than written a
// second time.
use crate::pool_issuer_address::{
    authorization, fetch, header_and_claims, member, GOOD_PASSWORD, JWKS, OPENID_CONFIGURATION,
    TARGET_PREFIX,
};

/// The Region every call of this suite is signed for, and so the Region of its pools.
const REGION: &str = "us-west-2";

/// The endpoint of THIS emulator the suite's calls are addressed at, which is the address a
/// client configured with the emulator's own endpoint reaches it on.
const LOCAL_HOST: &str = "127.0.0.1:9297";

/// This service's published regional endpoint host, which is what a client that resolves
/// AWS's own hostnames dials.
const PUBLISHED_HOST: &str = "cognito-idp.us-west-2.amazonaws.com";

/// The media type a client sends an OAuth2 request's form-encoded body as (RFC 6749 §3.2).
const FORM_MEDIA_TYPE: &str = "application/x-www-form-urlencoded";

/// The media type every JSON answer of these endpoints is typed with — RULE 1, written out in
/// full so the row states the whole value rather than re-deriving it the way the code under
/// test does.
const JSON_MEDIA_TYPE: &str = "application/json;charset=UTF-8";

/// The resource server and the scope the machine-to-machine app client is permitted, so the
/// `client_credentials` grant has a scope of this pool to authorize.
const RESOURCE_SERVER: &str = "orders";
const GRANTED_SCOPE: &str = "orders/read";

/// The user the sign-ins of this suite authenticate.
const USERNAME: &str = "wren";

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

/// What one request to an OAuth2 endpoint answered.
struct Answered {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answered {
    /// The answer's JSON document, or `Null` for an empty body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "an OAuth2 endpoint answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    /// The `error` code the answer carries, or `<none>` when it carries none.
    fn error(&self) -> String {
        self.json()
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("<none>")
            .to_string()
    }

    /// The one value the header `name` carries, or `None` when the answer states no such
    /// header.
    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(stated, _)| stated.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }
}

/// Send one request to an OAuth2 endpoint of this emulator: `method path` addressed at `host`,
/// with `headers` and `body`.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Answered {
    let mut request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", host);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router
        .dispatch(
            request
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
    Answered {
        status: response.status().as_u16(),
        headers: response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().unwrap_or_default().to_string(),
                )
            })
            .collect(),
        body: response.body().to_vec(),
    }
}

/// POST a form to the OAuth2 endpoint at `path`, addressed at `host`.
async fn post_form(
    router: &MultiServiceRouter,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    fields: &[(&str, &str)],
) -> Answered {
    let body: String = fields
        .iter()
        .map(|(name, value)| {
            format!(
                "{}={}",
                ::url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>(),
                ::url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>()
            )
        })
        .collect::<Vec<String>>()
        .join("&");
    let mut all: Vec<(&str, &str)> = vec![("content-type", FORM_MEDIA_TYPE)];
    all.extend_from_slice(headers);
    send(router, "POST", host, path, &all, &body).await
}

/// Call `operation` on the endpoint `host` addresses, requiring success, and answer its
/// response body.
async fn ok(router: &MultiServiceRouter, host: &str, operation: &str, body: &Value) -> Value {
    let response = router
        .dispatch(
            http::Request::builder()
                .method("POST")
                .uri("/")
                .header("host", host)
                .header("content-type", "application/x-amz-json-1.1")
                .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
                .header("authorization", authorization(REGION))
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "{operation} answered a body that is not JSON ({error}): {:?}",
            String::from_utf8_lossy(response.body())
        )
    });
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// A pool with a hosted domain, the two app clients these endpoints are driven through, and a
/// user signed in through the public one.
struct Fixture {
    user_pool_id: String,
    /// The prefix domain the pool's authorization server is reached under.
    domain: String,
    /// The public app client that signs in with a password and refreshes.
    client_id: String,
    /// The confidential app client the machine-to-machine grant authenticates as.
    m2m_client_id: String,
    m2m_client_secret: String,
    /// The refresh token of the sign-in made through [`Fixture::client_id`].
    refresh_token: String,
    /// The access token of that sign-in, which the user-info endpoint reads claims for.
    access_token: String,
}

/// Create the fixture through the endpoint `host` addresses, naming everything after `name`.
async fn fixture(router: &MultiServiceRouter, host: &str, name: &str) -> Fixture {
    let user_pool_id = member(
        name,
        &ok(router, host, "CreateUserPool", &json!({ "PoolName": name })).await["UserPool"],
        "Id",
    );
    ok(
        router,
        host,
        "CreateResourceServer",
        &json!({
            "UserPoolId": user_pool_id,
            "Identifier": RESOURCE_SERVER,
            "Name": "the orders resource server",
            "Scopes": [{ "ScopeName": "read", "ScopeDescription": "Read orders" }],
        }),
    )
    .await;
    let client_id = member(
        name,
        &ok(
            router,
            host,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientName": format!("{name}-client"),
                "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            }),
        )
        .await["UserPoolClient"],
        "ClientId",
    );
    let m2m = ok(
        router,
        host,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": format!("{name}-m2m-client"),
            "GenerateSecret": true,
            "AllowedOAuthFlows": ["client_credentials"],
            "AllowedOAuthScopes": [GRANTED_SCOPE],
            "AllowedOAuthFlowsUserPoolClient": true,
        }),
    )
    .await["UserPoolClient"]
        .clone();
    let domain = format!("{name}-domain");
    ok(
        router,
        host,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": user_pool_id, "Domain": domain }),
    )
    .await;
    ok(
        router,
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
    let signed_in = ok(
        router,
        host,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await["AuthenticationResult"]
        .clone();
    Fixture {
        user_pool_id,
        domain,
        client_id,
        m2m_client_id: member(name, &m2m, "ClientId"),
        m2m_client_secret: member(name, &m2m, "ClientSecret"),
        refresh_token: member(name, &signed_in, "RefreshToken"),
        access_token: member(name, &signed_in, "AccessToken"),
    }
}

/// The `Authorization` header an app client presents HTTP Basic credentials in (RFC 6749
/// §2.3.1).
fn basic(client_id: &str, client_secret: &str) -> String {
    format!(
        "Basic {}",
        aws_smithy_types::base64::encode(format!("{client_id}:{client_secret}"))
    )
}

/// One row of [`every_answer_of_the_hosted_token_endpoint_is_typed_json_with_its_charset`]:
/// the case, the headers the request carries, its form fields, the status it is answered with
/// and the `error` code of a refusal (`None` for a grant that is served).
type TokenAnswerRow<'r> = (
    &'r str,
    Vec<(&'r str, &'r str)>,
    Vec<(&'r str, &'r str)>,
    u16,
    Option<&'r str>,
);

/// RULE 1: every answer of the hosted token endpoint — each grant it serves and each refusal
/// it gives — is typed `application/json;charset=UTF-8`.
#[tokio::test]
async fn every_answer_of_the_hosted_token_endpoint_is_typed_json_with_its_charset() {
    let router = router();
    let hosted = fixture(&router, LOCAL_HOST, "oauth2-typed").await;
    let token_path = format!("/{}/oauth2/token", hosted.domain);
    let credentials = basic(&hosted.m2m_client_id, &hosted.m2m_client_secret);

    // The rows differ along WHAT the endpoint answered: the two grants an app client of this
    // pool may exchange, and one refusal of each class the endpoint words.
    let rows: [TokenAnswerRow<'_>; 6] = [
        (
            "the client_credentials grant it serves",
            vec![("authorization", credentials.as_str())],
            vec![("grant_type", "client_credentials")],
            200,
            None,
        ),
        (
            "the refresh_token grant it serves",
            Vec::new(),
            vec![
                ("grant_type", "refresh_token"),
                ("client_id", hosted.client_id.as_str()),
                ("refresh_token", hosted.refresh_token.as_str()),
            ],
            200,
            None,
        ),
        (
            "a refresh grant presenting a token this server never issued",
            Vec::new(),
            vec![
                ("grant_type", "refresh_token"),
                ("client_id", hosted.client_id.as_str()),
                ("refresh_token", "not-a-token-this-server-issued"),
            ],
            400,
            Some("invalid_grant"),
        ),
        (
            "a request naming an app client this pool does not hold",
            Vec::new(),
            vec![("grant_type", "refresh_token"), ("client_id", "nosuchclient")],
            400,
            Some("invalid_client"),
        ),
        (
            "a grant this authorization server does not serve",
            Vec::new(),
            vec![
                ("grant_type", "password"),
                ("client_id", hosted.client_id.as_str()),
            ],
            400,
            Some("unsupported_grant_type"),
        ),
        (
            "a request naming no grant at all",
            Vec::new(),
            vec![("client_id", hosted.client_id.as_str())],
            400,
            Some("invalid_request"),
        ),
    ];

    for (case, headers, fields, status, code) in rows {
        let answered = post_form(&router, LOCAL_HOST, &token_path, &headers, &fields).await;
        assert_eq!(
            (answered.status, code.map(|_| answered.error())),
            (status, code.map(ToString::to_string)),
            "case {case:?}: expected ({status}, {code:?}), got ({}, {:?}) with {}",
            answered.status,
            answered.error(),
            answered.json()
        );
        let typed = answered.header("content-type");
        assert_eq!(
            typed.as_deref(),
            Some(JSON_MEDIA_TYPE),
            "case {case:?}: expected the answer typed {JSON_MEDIA_TYPE:?}, got {typed:?} with \
             {}",
            answered.json()
        );
        assert!(
            answered.json().is_object(),
            "case {case:?}: a typed answer must carry the JSON document it states, got {:?}",
            String::from_utf8_lossy(&answered.body)
        );
    }
}

/// RULE 2: every refusal of the hosted user-info endpoint carries the bearer challenge naming
/// the realm it was refused in — the pool's own issuer — and the error class of the body.
#[tokio::test]
async fn every_user_info_refusal_carries_the_bearer_challenge_of_its_realm() {
    let router = router();
    let hosted = fixture(&router, LOCAL_HOST, "oauth2-challenge").await;
    // A SECOND pool of the same emulator, whose tokens authorize nothing on this one's
    // authorization server.
    let other = fixture(&router, LOCAL_HOST, "oauth2-challenge-other").await;
    // The machine-to-machine token of this pool, which was issued for a resource-server scope
    // and so carries none of the scopes claims are read under.
    let granted = post_form(
        &router,
        LOCAL_HOST,
        &format!("/{}/oauth2/token", hosted.domain),
        &[(
            "authorization",
            basic(&hosted.m2m_client_id, &hosted.m2m_client_secret).as_str(),
        )],
        &[("grant_type", "client_credentials")],
    )
    .await;
    assert_eq!(
        granted.status,
        200,
        "the machine-to-machine grant must be served, got {} with {}",
        granted.status,
        granted.json()
    );
    let scoped_out = member(
        "the machine-to-machine grant",
        &granted.json(),
        "access_token",
    );

    // The realm every refusal names: the issuer of the pool whose server refused it, which is
    // the base this emulator publishes that pool's documents under.
    let realm = format!("https://{LOCAL_HOST}/{}", hosted.user_pool_id);
    let bearer = |token: &str| format!("Bearer {token}");
    let foreign = bearer(&other.access_token);
    let malformed = bearer("not-a-jwt");
    let unscoped = bearer(&scoped_out);
    let accepted = bearer(&hosted.access_token);

    // One addressing is the domain-prefixed path of the endpoint this emulator is reached at;
    // the other is the pool's own hosted domain as the `Host`, which is where AWS carries it.
    let domain_path = format!("/{}/oauth2/userInfo", hosted.domain);
    let hosted_host = format!("{}.auth.{REGION}.amazoncognito.com", hosted.domain);
    let addressings: [(&str, &str, &str); 2] = [
        ("the domain-prefixed path", LOCAL_HOST, domain_path.as_str()),
        (
            "the pool's own hosted domain",
            hosted_host.as_str(),
            "/oauth2/userInfo",
        ),
    ];

    // The rows differ along WHICH requirement the presented credential failed.
    let rows: [(&str, Option<&str>, u16, &str, &str); 4] = [
        (
            "a request presenting no credential at all",
            None,
            400,
            "invalid_request",
            "INVALID_REQUEST",
        ),
        (
            "a bearer value that is no token of this server's form",
            Some(malformed.as_str()),
            401,
            "invalid_token",
            "INVALID_TOKEN",
        ),
        (
            "an access token of this pool issued without the openid scope",
            Some(unscoped.as_str()),
            401,
            "invalid_token",
            "INVALID_TOKEN",
        ),
        (
            "an access token of ANOTHER pool of this emulator",
            Some(foreign.as_str()),
            401,
            "invalid_token",
            "INVALID_TOKEN",
        ),
    ];

    for (addressing, host, path) in addressings {
        for (case, credential, status, code, error_token) in rows {
            let case = format!("{case} at {addressing}");
            let headers: Vec<(&str, &str)> = credential
                .map(|value| vec![("authorization", value)])
                .unwrap_or_default();
            let answered = send(&router, "GET", host, path, &headers, "").await;
            assert_eq!(
                (answered.status, answered.error()),
                (status, code.to_string()),
                "case {case:?}: expected ({status}, {code:?}), got ({}, {:?}) with {}",
                answered.status,
                answered.error(),
                answered.json()
            );
            let expected = format!("Bearer realm={realm}, error={error_token}");
            let challenge = answered.header("www-authenticate");
            assert_eq!(
                challenge.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the challenge {expected:?}, got {challenge:?}"
            );
        }

        // The control, so the refusals above are not met by an endpoint that refuses
        // everything: the access token of this pool's own sign-in reads the user's claims, and
        // that answer carries no challenge at all.
        let served = send(
            &router,
            "GET",
            host,
            path,
            &[("authorization", accepted.as_str())],
            "",
        )
        .await;
        assert_eq!(
            (served.status, served.header("www-authenticate")),
            (200, None),
            "case {addressing:?}: an accepted token reads the claims with no challenge, got {} \
             with {}",
            served.status,
            served.json()
        );
        assert_eq!(
            served.json()["username"].as_str(),
            Some(USERNAME),
            "case {addressing:?}: the claims must name the signed-in user, got {}",
            served.json()
        );
    }
}

/// RULE 3: the access token the `client_credentials` grant mints names the URL the pool
/// publishes its documents under as its `iss`, and the key set published there holds the key
/// that verifies it.
///
/// Driven exactly as a machine-to-machine client drives it: read the pool's discovery document
/// under the issuer it was configured with, POST the grant to the `token_endpoint` that
/// document names, then verify the token against the key set at `<iss>/.well-known/jwks.json`.
#[tokio::test]
async fn the_client_credentials_token_names_the_issuer_its_keys_are_published_under() {
    // The rows differ along WHICH endpoint of this emulator the pool was created through,
    // which is the base it publishes its documents under.
    let rows: [(&str, &str); 2] = [
        (
            "a client configured with this emulator's own endpoint",
            LOCAL_HOST,
        ),
        ("a client that resolves AWS's own hostnames", PUBLISHED_HOST),
    ];

    for (case, host) in rows {
        let router = router();
        let hosted = fixture(&router, host, "oauth2-m2m-issuer").await;
        let issuer = format!("https://{host}/{}", hosted.user_pool_id);

        // The discovery document under that issuer, which states the base it was fetched at
        // and names the token endpoint the grant is made at.
        let (status, document) =
            fetch(&router, case, &format!("{issuer}{OPENID_CONFIGURATION}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the discovery document under {issuer} must be served, got {status} \
             with {document}"
        );
        assert_eq!(
            member(case, &document, "issuer"),
            issuer,
            "case {case:?}: the document must state the base it was fetched under, got \
             {document}"
        );
        let token_endpoint = member(case, &document, "token_endpoint");
        let (endpoint_host, token_path) = token_endpoint
            .strip_prefix("https://")
            .and_then(|rest| rest.split_once('/'))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the announced token endpoint is an https URL with a path, \
                     got {token_endpoint:?}"
                )
            });

        let granted = post_form(
            &router,
            endpoint_host,
            &format!("/{token_path}"),
            &[(
                "authorization",
                basic(&hosted.m2m_client_id, &hosted.m2m_client_secret).as_str(),
            )],
            &[("grant_type", "client_credentials")],
        )
        .await;
        assert_eq!(
            granted.status,
            200,
            "case {case:?}: the grant at {token_endpoint} must be served, got {} with {}",
            granted.status,
            granted.json()
        );
        let access_token = member(case, &granted.json(), "access_token");
        let (header, claims) = header_and_claims(case, &access_token);
        let announced = member(case, &claims, "iss");
        assert_eq!(
            announced, issuer,
            "case {case:?}: the minted token must name the pool's issuer {issuer:?}, got \
             {announced:?}"
        );

        // What the claim is FOR: the key set published under it holds the key the token names,
        // and that key verifies the token a resource server was handed.
        let key_id = member(case, &header, "kid");
        let (status, key_set) = fetch(&router, case, &format!("{announced}{JWKS}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the key set under the token's issuer must be served, got {status} \
             with {key_set}"
        );
        let published: Vec<String> = key_set["keys"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: a key set holds a keys array, got {key_set}"))
            .iter()
            .map(|key| member(case, key, "kid"))
            .collect();
        assert!(
            published.contains(&key_id),
            "case {case:?}: the key set at {announced}{JWKS} must publish the key {key_id:?} \
             the token names, got {published:?}"
        );
        service_common::jwt::verify(&access_token, &key_set).unwrap_or_else(|defect| {
            panic!(
                "case {case:?}: the token must verify against the key set its issuer publishes, \
                 got {defect:?}"
            )
        });
    }
}
