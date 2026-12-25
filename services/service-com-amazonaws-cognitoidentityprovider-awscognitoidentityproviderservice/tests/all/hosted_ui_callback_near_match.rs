// SPDX-License-Identifier: CC0-1.0

//! A NEAR MATCH of a listed callback, and the app client's own credential, at a pool's hosted
//! authorization server.
//!
//! RULE under test: **an address a request states names a callback (or sign-out URL) the app
//! client registered only when the two are the same string up to one trailing `/`, and the
//! address the request stated is the one the browser is sent to; an app client whose
//! AUTHENTICATION the pool does not accept is refused `invalid_client` in the status and the
//! wording of the endpoint that refused it, and nothing of its is revoked.**
//!
//! The first half is the open-redirect guard of the authorization endpoint: the listed URL and
//! the listed URL with a trailing slash are sent on to the pool's sign-in page carrying
//! `redirect_uri` exactly as the request stated it, while the listed URL with a query string
//! appended, with a path segment in another case, with its parent path, with a deeper path,
//! and on another host are each sent to the pool's error page with `error=redirect_mismatch`
//! and no callback at all. The rows differ along what the stated address changes about the
//! listed one.
//!
//! The second half is client authentication at the OAuth2 endpoints: a wrong `client_secret`
//! is refused `invalid_client` with the status and the fixed `error_description` AWS states at
//! the endpoint that refused it, at the revocation endpoint and at the token endpoint alike,
//! and a refused revocation revokes nothing — the refresh token still mints tokens afterwards.
//! A request is served whatever origin it states, and the answer permits that origin to read
//! it.
//!
//! Every assertion names the case it asserts and reports the actual value.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes the modelled calls of this suite to the
/// service. The signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// A local address the emulator is reached at, which is where a browser on this machine
/// reaches a pool's hosted pages.
const LOCAL_HOST: &str = "127.0.0.1:9297";

/// The callback and the sign-out URL the fixture app client registers.
const CALLBACK_URL: &str = "https://example.com/app/return";
const LOGOUT_URL: &str = "https://example.com/app/signed-out";

/// The user the fixture pool holds, and the password it holds.
const USERNAME: &str = "alice";
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The media type a form-encoded body travels in.
const FORM_MEDIA_TYPE: &str = "application/x-www-form-urlencoded";

/// The hidden field the sign-in page carries its anti-forgery token in, and the form echoes
/// back.
const CSRF_FIELD: &str = "_csrf";

/// The `error_description` a refused app-client authentication carries, as AWS words it at
/// each endpoint: the revocation endpoint names the credential pair, and the token endpoint
/// names the half that was not accepted.
const INVALID_CLIENT_DESCRIPTION: &str = "Invalid client credentials in request";
/// See [`INVALID_CLIENT_DESCRIPTION`].
const INVALID_CLIENT_SECRET_DESCRIPTION: &str = "invalid_client_secret";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    router.set_request_authentication(false);
    router
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", LOCAL_HOST)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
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

/// What one request to a hosted endpoint answered.
struct Answered {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answered {
    /// The one value `name` carries, or `None` when the answer states no such header.
    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(stated, _)| stated.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }

    /// The address a redirect sends the browser to.
    fn location(&self, case: &str) -> String {
        self.header("location")
            .unwrap_or_else(|| panic!("case {case:?}: expected a Location header, got {self:?}"))
    }

    /// The answer's JSON document, or `Null` for an empty body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "an endpoint answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }
}

impl std::fmt::Debug for Answered {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Answered")
            .field("status", &self.status)
            .field("headers", &self.headers)
            .field("body", &String::from_utf8_lossy(&self.body))
            .finish()
    }
}

/// Send one request to a hosted endpoint of this emulator.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Answered {
    let mut request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", LOCAL_HOST);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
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

/// POST a form to a hosted endpoint, with `headers` beside the media type.
async fn post_form(
    router: &MultiServiceRouter,
    path: &str,
    headers: &[(&str, &str)],
    fields: &[(&str, &str)],
) -> Answered {
    let mut all: Vec<(&str, &str)> = vec![("content-type", FORM_MEDIA_TYPE)];
    all.extend_from_slice(headers);
    send(router, "POST", path, &all, &encoded(fields)).await
}

/// `pairs` as `application/x-www-form-urlencoded`, which is both a query and a form body.
fn encoded(pairs: &[(&str, &str)]) -> String {
    let mut serializer = ::url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in pairs {
        serializer.append_pair(name, value);
    }
    serializer.finish()
}

/// The anti-forgery token the sign-in page at `path` carries: the hidden `_csrf` input that
/// page renders, which its form echoes back. The page is rendered exactly as a browser renders
/// it before submitting the form, and the field is read with the one reader of it this target
/// holds (`crate::hosted_sign_in_form_token::hidden_input`).
async fn page_token(router: &MultiServiceRouter, path: &str) -> String {
    let page = send(router, "GET", path, &[], "").await;
    assert_eq!(
        page.status, 200,
        "the sign-in page must be served, got {page:?}"
    );
    crate::hosted_sign_in_form_token::hidden_input(
        "the sign-in page",
        &String::from_utf8_lossy(&page.body),
        CSRF_FIELD,
    )
}

/// The authority, the path and the parameters of `url`, read as a browser would.
fn parts_of(case: &str, url: &str) -> (String, String, Vec<(String, String)>) {
    let rest = url
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("case {case:?}: expected an https URL, got {url:?}"));
    let (authority, rest) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, "/"),
    };
    let (path, encoded) = match rest.find(['?', '#']) {
        Some(at) => (&rest[..at], &rest[at + 1..]),
        None => (rest, ""),
    };
    (
        authority.to_string(),
        path.to_string(),
        ::url::form_urlencoded::parse(encoded.as_bytes())
            .map(|(name, value)| (name.into_owned(), value.into_owned()))
            .collect(),
    )
}

/// The one value `name` carries among `parameters`.
fn parameter(parameters: &[(String, String)], name: &str) -> Option<String> {
    parameters
        .iter()
        .find(|(stated, _)| stated == name)
        .map(|(_, value)| value.clone())
}

/// A pool with a prefix domain, a confidential app client configured for the hosted
/// authorization server, and one user that can sign in at its pages.
struct Hosted {
    domain: String,
    client_id: String,
    client_secret: String,
}

impl Hosted {
    /// The path of `page` under this pool's domain prefix.
    fn under_domain(&self, page: &str) -> String {
        format!("/{}{page}", self.domain)
    }
}

/// Create the fixture pool, app client, domain and user.
async fn hosted_pool(router: &MultiServiceRouter, name: &str, domain: &str) -> Hosted {
    let user_pool_id = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await["UserPool"]
        ["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "near-match-client",
            "GenerateSecret": true,
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            "CallbackURLs": [CALLBACK_URL],
            "LogoutURLs": [LOGOUT_URL],
            "AllowedOAuthFlows": ["code"],
            "AllowedOAuthScopes": ["openid", "email"],
            "AllowedOAuthFlowsUserPoolClient": true,
            "EnableTokenRevocation": true,
        }),
    )
    .await;
    ok(
        router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": user_pool_id, "Domain": domain }),
    )
    .await;
    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "UserAttributes": [
                { "Name": "email", "Value": "alice@example.com" },
                { "Name": "email_verified", "Value": "true" },
            ],
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    Hosted {
        domain: domain.to_string(),
        client_id: client["UserPoolClient"]["ClientId"]
            .as_str()
            .expect("a minted client id")
            .to_string(),
        client_secret: client["UserPoolClient"]["ClientSecret"]
            .as_str()
            .expect("a generated client secret")
            .to_string(),
    }
}

/// One row of the callback table: the case, the address the request states, and whether that
/// address names the listed callback.
type CallbackRow<'r> = (&'r str, &'r str, bool);

/// Which stated callbacks the authorization endpoint sends on to the sign-in page, and which
/// it sends to the error page: the listed URL and the listed URL with a trailing slash are the
/// same address, and every other near match of it is none.
#[tokio::test]
async fn only_the_listed_callback_up_to_a_trailing_slash_reaches_the_sign_in_page() {
    let router = router();
    let hosted = hosted_pool(&router, "near-match-pool", "near-match-authz").await;

    let rows: [CallbackRow<'_>; 7] = [
        ("the listed callback itself", CALLBACK_URL, true),
        (
            "the listed callback with a trailing slash",
            "https://example.com/app/return/",
            true,
        ),
        (
            "the listed callback with a query string appended",
            "https://example.com/app/return?next=home",
            false,
        ),
        (
            "the listed callback with a path segment in another case",
            "https://example.com/app/Return",
            false,
        ),
        (
            "the parent path of the listed callback",
            "https://example.com/app/",
            false,
        ),
        (
            "a path beneath the listed callback",
            "https://example.com/app/return/more",
            false,
        ),
        (
            "the listed path on another host",
            "https://attacker.example.com/app/return",
            false,
        ),
    ];

    for (index, (case, stated, listed)) in rows.into_iter().enumerate() {
        let state = format!("near-match-state-{index}");
        let query = encoded(&[
            ("client_id", hosted.client_id.as_str()),
            ("response_type", "code"),
            ("redirect_uri", stated),
            ("scope", "openid email"),
            ("state", &state),
        ]);
        let answered = send(
            &router,
            "GET",
            &format!("{}?{query}", hosted.under_domain("/oauth2/authorize")),
            &[],
            "",
        )
        .await;
        assert_eq!(
            answered.status, 302,
            "case {case:?}: the authorization endpoint must redirect the browser, got \
             {answered:?}"
        );
        let location = answered.location(case);
        let (_, path, carried) = parts_of(case, &location);
        if listed {
            assert_eq!(
                path, "/near-match-authz/login",
                "case {case:?}: expected the pool's sign-in page, got {location:?}"
            );
            assert_eq!(
                parameter(&carried, "redirect_uri").as_deref(),
                Some(stated),
                "case {case:?}: expected the stated callback to be carried as sent, got \
                 {location:?}"
            );
            assert_eq!(
                parameter(&carried, "state").as_deref(),
                Some(state.as_str()),
                "case {case:?}: expected the request's state to be carried, got {location:?}"
            );
        } else {
            assert_eq!(
                path, "/near-match-authz/error",
                "case {case:?}: expected the pool's error page, got {location:?}"
            );
            assert_eq!(
                parameter(&carried, "error").as_deref(),
                Some("redirect_mismatch"),
                "case {case:?}: expected error=redirect_mismatch, got {location:?}"
            );
            assert_eq!(
                parameter(&carried, "redirect_uri"),
                None,
                "case {case:?}: a refused address must not be carried anywhere, got \
                 {location:?}"
            );
        }
    }
}

/// One row of the callback-refusal table: the case, the extra parameters the request states,
/// and the error code the callback is sent.
type RefusalRow<'r> = (&'r str, &'r [(&'r str, &'r str)], &'r str);

/// A refusal of a request whose callback IS listed goes BACK to that callback, stating the
/// code in `error` and in `error_description` alike beside the request's own `state`: the rows
/// differ along which part of the request the app client does not permit.
#[tokio::test]
async fn a_refusal_returned_to_the_callback_describes_its_error_beside_the_state() {
    let router = router();
    let hosted = hosted_pool(&router, "callback-error-pool", "callback-error").await;

    let rows: [RefusalRow<'_>; 3] = [
        (
            "a scope the app client may not authorize",
            &[("response_type", "code"), ("scope", "orders/read")],
            "invalid_scope",
        ),
        (
            "a response type this authorization server does not serve",
            &[("response_type", "code id_token")],
            "unsupported_response_type",
        ),
        (
            "the implicit grant, which this app client does not permit",
            &[("response_type", "token")],
            "unauthorized_client",
        ),
    ];

    for (case, extra, expected) in rows {
        let mut query: Vec<(&str, &str)> = vec![
            ("client_id", hosted.client_id.as_str()),
            ("redirect_uri", CALLBACK_URL),
            ("state", "callback-error-state"),
        ];
        query.extend_from_slice(extra);
        let answered = send(
            &router,
            "GET",
            &format!(
                "{}?{}",
                hosted.under_domain("/oauth2/authorize"),
                encoded(&query)
            ),
            &[],
            "",
        )
        .await;
        assert_eq!(
            answered.status, 302,
            "case {case:?}: the authorization endpoint must redirect the browser, got \
             {answered:?}"
        );
        let location = answered.location(case);
        let (authority, path, carried) = parts_of(case, &location);
        assert_eq!(
            (authority.as_str(), path.as_str()),
            ("example.com", "/app/return"),
            "case {case:?}: expected the refusal at the listed callback, got {location:?}"
        );
        assert_eq!(
            (
                parameter(&carried, "error").as_deref(),
                parameter(&carried, "error_description").as_deref(),
                parameter(&carried, "state").as_deref(),
            ),
            (
                Some(expected),
                Some(expected),
                Some("callback-error-state")
            ),
            "case {case:?}: expected the error, its description and the state, got {location:?}"
        );
    }
}

/// A grant asked for at the listed callback with a trailing slash is issued AT THAT address
/// and exchanged by it: the address the request stated is the one the whole flow uses.
#[tokio::test]
async fn a_grant_asked_for_at_the_slashed_callback_is_issued_and_exchanged_there() {
    let router = router();
    let hosted = hosted_pool(&router, "slashed-callback-pool", "slashed-callback").await;
    let slashed = format!("{CALLBACK_URL}/");
    let case = "the listed callback with a trailing slash";

    let query = encoded(&[
        ("client_id", hosted.client_id.as_str()),
        ("response_type", "code"),
        ("redirect_uri", &slashed),
        ("scope", "openid email"),
        ("state", "slashed-state"),
    ]);
    let login_url = format!("{}?{query}", hosted.under_domain("/login"));
    let form_token = page_token(&router, &login_url).await;
    let submitted = post_form(
        &router,
        &login_url,
        &[],
        &[
            ("username", USERNAME),
            ("password", GOOD_PASSWORD),
            ("signInSubmitButton", "Sign in"),
            (CSRF_FIELD, &form_token),
        ],
    )
    .await;
    assert_eq!(
        submitted.status, 302,
        "case {case:?}: a completed sign-in must redirect to the callback, got {submitted:?}"
    );
    let location = submitted.location(case);
    let (authority, path, carried) = parts_of(case, &location);
    assert_eq!(
        (authority.as_str(), path.as_str()),
        ("example.com", "/app/return/"),
        "case {case:?}: expected the grant at the address the request stated, got {location:?}"
    );
    let code = parameter(&carried, "code")
        .unwrap_or_else(|| panic!("case {case:?}: expected a code, got {location:?}"));

    let exchanged = post_form(
        &router,
        &hosted.under_domain("/oauth2/token"),
        &[],
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &hosted.client_id),
            ("client_secret", &hosted.client_secret),
            ("code", &code),
            ("redirect_uri", &slashed),
        ],
    )
    .await;
    assert_eq!(
        exchanged.status, 200,
        "case {case:?}: the code must be exchanged for tokens, got {exchanged:?}"
    );
    let tokens = exchanged.json();
    for member in ["access_token", "id_token", "refresh_token"] {
        assert!(
            tokens[member].as_str().is_some_and(|token| !token.is_empty()),
            "case {case:?}: expected the exchange to answer a {member}, got {tokens}"
        );
    }
}

/// A refresh token of the fixture app client, minted through its hosted sign-in.
async fn refresh_token_of(router: &MultiServiceRouter, hosted: &Hosted) -> String {
    let case = "the fixture sign-in";
    let query = encoded(&[
        ("client_id", hosted.client_id.as_str()),
        ("response_type", "code"),
        ("redirect_uri", CALLBACK_URL),
        ("scope", "openid email"),
        ("state", "fixture-state"),
    ]);
    let login_url = format!("{}?{query}", hosted.under_domain("/login"));
    let form_token = page_token(router, &login_url).await;
    let submitted = post_form(
        router,
        &login_url,
        &[],
        &[
            ("username", USERNAME),
            ("password", GOOD_PASSWORD),
            ("signInSubmitButton", "Sign in"),
            (CSRF_FIELD, &form_token),
        ],
    )
    .await;
    let location = submitted.location(case);
    let (_, _, carried) = parts_of(case, &location);
    let code = parameter(&carried, "code")
        .unwrap_or_else(|| panic!("case {case:?}: expected a code, got {location:?}"));
    let exchanged = post_form(
        router,
        &hosted.under_domain("/oauth2/token"),
        &[],
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &hosted.client_id),
            ("client_secret", &hosted.client_secret),
            ("code", &code),
            ("redirect_uri", CALLBACK_URL),
        ],
    )
    .await;
    assert_eq!(
        exchanged.status, 200,
        "case {case:?}: the fixture exchange must be served, got {exchanged:?}"
    );
    exchanged.json()["refresh_token"]
        .as_str()
        .expect("the exchange answers a refresh token")
        .to_string()
}

/// A secret the app client does not hold: the wrong half of the credential every row below
/// presents.
const WRONG_SECRET: &str = "not-the-client-secret-this-client-holds";

/// One row of the client-authentication table: the case, the endpoint's path, the status and
/// the `error_description` it refuses a wrong secret with, the headers the request carries and
/// the form fields it states.
type CredentialRow<'r> = (
    &'r str,
    &'r str,
    u16,
    &'r str,
    Vec<(&'r str, &'r str)>,
    Vec<(&'r str, &'r str)>,
);

/// A wrong app-client secret is refused `invalid_client` at the revocation endpoint and at
/// the token endpoint alike, each in the status and description AWS answers there, and the
/// refused revocation revokes nothing.
#[tokio::test]
async fn a_wrong_client_secret_is_refused_and_revokes_nothing() {
    let router = router();
    let hosted = hosted_pool(&router, "wrong-secret-pool", "wrong-secret").await;
    let refresh_token = refresh_token_of(&router, &hosted).await;

    // The rows differ along which endpoint the credential is presented to and how the request
    // presents it: in the form body, and as HTTP Basic credentials.
    let basic = format!(
        "Basic {}",
        ::aws_smithy_types::base64::encode(format!("{}:{WRONG_SECRET}", hosted.client_id))
    );
    let revoke_path = hosted.under_domain("/oauth2/revoke");
    let token_path = hosted.under_domain("/oauth2/token");
    // The rows differ along which endpoint the credential is presented to, how the request
    // presents it (in the form body, and as HTTP Basic credentials), and the status and
    // description that endpoint refuses it with.
    let rows: [CredentialRow<'_>; 3] = [
        (
            "a revocation presenting a wrong secret in the form",
            &revoke_path,
            401,
            INVALID_CLIENT_DESCRIPTION,
            Vec::new(),
            vec![
                ("token", refresh_token.as_str()),
                ("client_id", &hosted.client_id),
                ("client_secret", WRONG_SECRET),
            ],
        ),
        (
            "a refresh grant presenting a wrong secret in the form",
            &token_path,
            400,
            INVALID_CLIENT_SECRET_DESCRIPTION,
            Vec::new(),
            vec![
                ("grant_type", "refresh_token"),
                ("client_id", &hosted.client_id),
                ("client_secret", WRONG_SECRET),
                ("refresh_token", refresh_token.as_str()),
            ],
        ),
        (
            "a refresh grant presenting a wrong secret as basic credentials",
            &token_path,
            400,
            INVALID_CLIENT_SECRET_DESCRIPTION,
            vec![("authorization", basic.as_str())],
            vec![
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token.as_str()),
            ],
        ),
    ];

    for (case, path, expected, description, headers, fields) in rows {
        let answered = post_form(&router, path, &headers, &fields).await;
        let body = answered.json();
        assert_eq!(
            (
                answered.status,
                body["error"].as_str(),
                body["error_description"].as_str()
            ),
            (expected, Some("invalid_client"), Some(description)),
            "case {case:?}: expected the client authentication to be refused, got {answered:?}"
        );
        assert_eq!(
            answered.header("content-type").as_deref(),
            Some("application/json;charset=UTF-8"),
            "case {case:?}: expected a JSON refusal, got {answered:?}"
        );
    }

    // Nothing was revoked by any of them: the refresh token still mints tokens for the app
    // client that holds the secret.
    let refreshed = post_form(
        &router,
        &token_path,
        &[],
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &hosted.client_id),
            ("client_secret", &hosted.client_secret),
            ("refresh_token", refresh_token.as_str()),
        ],
    )
    .await;
    assert_eq!(
        refreshed.status, 200,
        "a refused revocation must revoke nothing, got {refreshed:?}"
    );
    assert!(
        refreshed.json()["access_token"]
            .as_str()
            .is_some_and(|token| !token.is_empty()),
        "a refused revocation must leave the refresh token minting tokens, got {refreshed:?}"
    );
}

/// One row of the browser table: the case, the headers the request carries, the status the
/// token endpoint answers it with, and the origin the answer permits to read it.
type BrowserRow<'r> = (&'r str, Vec<(&'r str, &'r str)>, u16, Option<&'r str>);

/// WHICH requests the OAuth2 endpoints serve: every one, whatever the browser-set headers it
/// carries say about where it came from — a pool's authorization server admits a request on
/// the credential the request itself presents — while the answer permits exactly the origin
/// the request stated to read it.
#[tokio::test]
async fn the_token_endpoint_serves_a_request_whatever_origin_it_states_and_permits_that_origin() {
    let router = router();
    let hosted = hosted_pool(&router, "origin-pool", "origin-grant").await;
    let refresh_token = refresh_token_of(&router, &hosted).await;
    let token_path = hosted.under_domain("/oauth2/token");

    let rows: [BrowserRow<'_>; 6] = [
        ("no browser headers at all", Vec::new(), 200, None),
        (
            "an origin of another site stated with no classification beside it",
            vec![("origin", "https://app.example.com")],
            200,
            Some("https://app.example.com"),
        ),
        (
            "a browser's own same-origin classification",
            vec![
                ("origin", "https://127.0.0.1:9297"),
                ("sec-fetch-site", "same-origin"),
            ],
            200,
            Some("https://127.0.0.1:9297"),
        ),
        (
            "a browser that states no origin at all",
            vec![("sec-fetch-site", "none")],
            200,
            None,
        ),
        (
            "a browser's own cross-site classification",
            vec![
                ("origin", "https://app.example.com"),
                ("sec-fetch-site", "cross-site"),
            ],
            200,
            Some("https://app.example.com"),
        ),
        ("the null origin", vec![("origin", "null")], 200, None),
    ];

    for (case, headers, expected, permitted) in rows {
        let answered = post_form(
            &router,
            &token_path,
            &headers,
            &[
                ("grant_type", "refresh_token"),
                ("client_id", &hosted.client_id),
                ("client_secret", &hosted.client_secret),
                ("refresh_token", refresh_token.as_str()),
            ],
        )
        .await;
        assert_eq!(
            answered.status, expected,
            "case {case:?}: expected the token endpoint to answer {expected}, got {answered:?}"
        );
        assert_eq!(
            answered.header("access-control-allow-origin").as_deref(),
            permitted,
            "case {case:?}: expected the answer to permit {permitted:?} to read it, got \
             {answered:?}"
        );
        assert!(
            answered.json()["access_token"]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
            "case {case:?}: expected the grant to be served, got {answered:?}"
        );
    }
}
