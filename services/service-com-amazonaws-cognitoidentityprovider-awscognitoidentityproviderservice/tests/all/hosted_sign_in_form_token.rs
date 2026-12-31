// SPDX-License-Identifier: CC0-1.0

//! The anti-forgery token a pool's hosted sign-in page carries, and what a submission that
//! does not echo it completes.
//!
//! RULE under test: **the sign-in page a pool's hosted authorization server renders carries a
//! hidden `_csrf` field, and a credential submitted to that page completes a sign-in only
//! when it echoes a token of a page THIS server rendered for THIS pool, which the submission
//! spends** — so a submission echoing no token, a value this server never minted, a token
//! another pool's page carried, or a token a previous submission already spent is answered
//! with the sign-in page again: no grant is issued and no browser session is established.
//!
//! The rows differ along what the submission echoes: the token the page carried, no field at
//! all, an empty value, a value never minted, a token of another pool's page, and a token
//! already spent.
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
pub(crate) const LOCAL_HOST: &str = "127.0.0.1:9297";

/// The callback the fixture app clients register.
pub(crate) const CALLBACK_URL: &str = "https://example.com/app/return";

/// The user the fixture pool holds, and the password it holds.
pub(crate) const USERNAME: &str = "alice";
pub(crate) const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The resource server the fixture pool defines, and the two scopes it defines on it: the
/// scopes an app client of the pool may be permitted to authorize.
pub(crate) const RESOURCE_SERVER: &str = "https://api.example.test";
pub(crate) const RESOURCE_SCOPES: [&str; 2] = ["read", "write"];

/// The hidden field the sign-in page carries its anti-forgery token in.
pub(crate) const CSRF_FIELD: &str = "_csrf";

/// The media type a form-encoded body travels in.
const FORM_MEDIA_TYPE: &str = "application/x-www-form-urlencoded";

/// One emulator with just this service mounted.
pub(crate) fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    router.set_request_authentication(false);
    router
}

/// Call `operation`, requiring success, and return its response body.
pub(crate) async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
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
pub(crate) struct Answered {
    pub(crate) status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answered {
    /// The one value `name` carries, or `None` when the answer states no such header.
    pub(crate) fn header(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(stated, _)| stated.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }

    /// The answer's body as text.
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The answer's JSON document, or `Null` for an empty body.
    pub(crate) fn json(&self) -> Value {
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

/// Send one request to a hosted endpoint of this emulator, at the address this machine
/// reaches it on ([`LOCAL_HOST`]).
pub(crate) async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Answered {
    send_addressed(router, LOCAL_HOST, method, path, headers, body).await
}

/// Send one request to a hosted endpoint of this emulator ADDRESSED at `host` — the `Host` a
/// browser carries, which is what tells a pool's hosted authorization server which domain the
/// request is for.
pub(crate) async fn send_addressed(
    router: &MultiServiceRouter,
    host: &str,
    method: &str,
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

/// POST a form to a hosted endpoint.
pub(crate) async fn post_form(
    router: &MultiServiceRouter,
    path: &str,
    fields: &[(&str, &str)],
) -> Answered {
    send(
        router,
        "POST",
        path,
        &[("content-type", FORM_MEDIA_TYPE)],
        &encoded(fields),
    )
    .await
}

/// `pairs` as `application/x-www-form-urlencoded`, which is both a query and a form body.
pub(crate) fn encoded(pairs: &[(&str, &str)]) -> String {
    let mut serializer = ::url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in pairs {
        serializer.append_pair(name, value);
    }
    serializer.finish()
}

/// The authority, the path and the parameters of `url`, read as a browser would.
pub(crate) fn parts_of(case: &str, url: &str) -> (String, String, Vec<(String, String)>) {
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
pub(crate) fn parameter(parameters: &[(String, String)], name: &str) -> Option<String> {
    parameters
        .iter()
        .find(|(stated, _)| stated == name)
        .map(|(_, value)| value.clone())
}

/// The value of the hidden input `name` in `document`, which is what the page's form echoes.
pub(crate) fn hidden_input(case: &str, document: &str, name: &str) -> String {
    let marker = format!("name=\"{name}\" value=\"");
    let start = document
        .find(&marker)
        .unwrap_or_else(|| panic!("case {case:?}: the page carried no {name:?} input: {document}"));
    let rest = &document[start + marker.len()..];
    let end = rest
        .find('"')
        .unwrap_or_else(|| panic!("case {case:?}: the {name:?} input carried no value"));
    rest[..end].to_string()
}

/// A pool with a prefix domain, a confidential app client for the authorization-code flow, a
/// machine-to-machine client for the `client_credentials` grant, a resource server defining
/// the scopes that client may authorize, and one user that can sign in at its pages.
pub(crate) struct Hosted {
    pub(crate) user_pool_id: String,
    pub(crate) domain: String,
    pub(crate) client_id: String,
    pub(crate) client_secret: String,
    pub(crate) machine_client_id: String,
    pub(crate) machine_client_secret: String,
}

impl Hosted {
    /// The path of `page` under this pool's domain prefix.
    pub(crate) fn under_domain(&self, page: &str) -> String {
        format!("/{}{page}", self.domain)
    }

    /// The scope `name` of the fixture resource server, as a request states it.
    pub(crate) fn scope(&self, name: &str) -> String {
        format!("{RESOURCE_SERVER}/{name}")
    }
}

/// Create the fixture pool, its resource server, its two app clients, its domain and its user.
pub(crate) async fn hosted_pool(
    router: &MultiServiceRouter,
    name: &str,
    domain: &str,
) -> Hosted {
    let user_pool_id = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await["UserPool"]
        ["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();    ok(
        router,
        "CreateResourceServer",
        &json!({
            "UserPoolId": user_pool_id,
            "Identifier": RESOURCE_SERVER,
            "Name": "fixture-resource-server",
            "Scopes": RESOURCE_SCOPES
                .iter()
                .map(|scope| json!({ "ScopeName": scope, "ScopeDescription": "a scope" }))
                .collect::<Vec<Value>>(),
        }),
    )
    .await;
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "form-token-client",
            "GenerateSecret": true,
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            "CallbackURLs": [CALLBACK_URL],
            "AllowedOAuthFlows": ["code"],
            "AllowedOAuthScopes": ["openid", "email"],
            "AllowedOAuthFlowsUserPoolClient": true,
            "EnableTokenRevocation": true,
        }),
    )
    .await;
    let machine = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "form-token-machine-client",
            "GenerateSecret": true,
            "AllowedOAuthFlows": ["client_credentials"],
            "AllowedOAuthScopes": RESOURCE_SCOPES
                .iter()
                .map(|scope| json!(format!("{RESOURCE_SERVER}/{scope}")))
                .collect::<Vec<Value>>(),
            "AllowedOAuthFlowsUserPoolClient": true,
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
        user_pool_id,
        domain: domain.to_string(),
        client_id: client["UserPoolClient"]["ClientId"]
            .as_str()
            .expect("a minted client id")
            .to_string(),
        client_secret: client["UserPoolClient"]["ClientSecret"]
            .as_str()
            .expect("a generated client secret")
            .to_string(),
        machine_client_id: machine["UserPoolClient"]["ClientId"]
            .as_str()
            .expect("a minted client id")
            .to_string(),
        machine_client_secret: machine["UserPoolClient"]["ClientSecret"]
            .as_str()
            .expect("a generated client secret")
            .to_string(),
    }
}

/// The query an authorization request of the fixture code client states.
pub(crate) fn authorization_query(state: &str) -> String {
    encoded(&[
        ("response_type", "code"),
        ("redirect_uri", CALLBACK_URL),
        ("scope", "openid email"),
        ("state", state),
    ])
}

/// The address of the fixture pool's sign-in page carrying one authorization request.
pub(crate) fn login_url(hosted: &Hosted, state: &str) -> String {
    format!(
        "{}?client_id={}&{}",
        hosted.under_domain("/login"),
        hosted.client_id,
        authorization_query(state)
    )
}

/// The anti-forgery token the sign-in page at `login_url` carries, rendering the page to get
/// it exactly as a browser does.
pub(crate) async fn page_form_token(
    router: &MultiServiceRouter,
    case: &str,
    login_url: &str,
) -> String {
    let page = send(router, "GET", login_url, &[], "").await;
    assert_eq!(
        page.status, 200,
        "case {case:?}: the sign-in page must be served, got {page:?}"
    );
    hidden_input(case, &page.text(), CSRF_FIELD)
}

/// Sign in at the fixture pool's sign-in page, echoing the token the page carried, and answer
/// the single-use code the callback was handed.
pub(crate) async fn signed_in_code(
    router: &MultiServiceRouter,
    hosted: &Hosted,
    state: &str,
) -> String {
    let case = "the fixture sign-in";
    let url = login_url(hosted, state);
    let form_token = page_form_token(router, case, &url).await;
    let submitted = post_form(
        router,
        &url,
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
    let location = submitted
        .header("location")
        .unwrap_or_else(|| panic!("case {case:?}: expected a Location header, got {submitted:?}"));
    let (_, _, carried) = parts_of(case, &location);
    parameter(&carried, "code")
        .unwrap_or_else(|| panic!("case {case:?}: expected a code, got {location:?}"))
}

/// What a submission echoes in the `_csrf` field, and whether the sign-in completes.
struct FormTokenRow {
    case: &'static str,
    /// How the row's echoed value is built from the token the page carried and a token of
    /// another pool's page.
    echoed: fn(&str, &str) -> Option<String>,
    /// Whether the submission is expected to complete the sign-in.
    completes: bool,
}

/// A credential submitted to the sign-in page completes a sign-in only when it echoes a token
/// of a page this authorization server rendered for this pool.
#[tokio::test]
async fn a_submission_completes_a_sign_in_only_when_it_echoes_the_pages_own_token() {
    let router = router();
    let hosted = hosted_pool(&router, "form-token-pool", "form-token-domain").await;
    let other = hosted_pool(&router, "other-form-token-pool", "other-form-token-domain").await;

    let rows: [FormTokenRow; 6] = [
        FormTokenRow {
            case: "the token the page carried",
            echoed: |carried, _| Some(carried.to_string()),
            completes: true,
        },
        FormTokenRow {
            case: "no token field at all",
            echoed: |_, _| None,
            completes: false,
        },
        FormTokenRow {
            case: "an empty token",
            echoed: |_, _| Some(String::new()),
            completes: false,
        },
        FormTokenRow {
            case: "a value this server never minted",
            echoed: |_, _| Some("not-a-token-this-server-minted".to_string()),
            completes: false,
        },
        FormTokenRow {
            case: "a token another pool's page carried",
            echoed: |_, elsewhere| Some(elsewhere.to_string()),
            completes: false,
        },
        FormTokenRow {
            case: "the page's token with one character changed",
            echoed: |carried, _| Some(format!("{carried}x")),
            completes: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let state = format!("form-token-state-{index}");
        let url = login_url(&hosted, &state);
        let carried = page_form_token(&router, case, &url).await;
        let elsewhere = page_form_token(
            &router,
            case,
            &format!(
                "{}?client_id={}&{}",
                other.under_domain("/login"),
                other.client_id,
                authorization_query(&state)
            ),
        )
        .await;
        let echoed = (row.echoed)(&carried, &elsewhere);
        let mut fields: Vec<(&str, &str)> = vec![
            ("username", USERNAME),
            ("password", GOOD_PASSWORD),
            ("signInSubmitButton", "Sign in"),
        ];
        if let Some(echoed) = echoed.as_deref() {
            fields.push((CSRF_FIELD, echoed));
        }
        let submitted = post_form(&router, &url, &fields).await;
        if !row.completes {
            // The page again, carrying a token of its own for the next submission, and no
            // grant: nothing was issued and no session was established.
            assert_eq!(
                (submitted.status, submitted.header("location")),
                (200, None),
                "case {case:?}: a submission echoing {echoed:?} must be answered with the \
                 sign-in page, got {submitted:?}"
            );
            let page = submitted.text();
            let next = hidden_input(case, &page, CSRF_FIELD);
            assert!(
                !next.is_empty() && next != carried,
                "case {case:?}: the page must carry a token of its own, got {next:?}"
            );
            assert_eq!(
                submitted.header("set-cookie"),
                None,
                "case {case:?}: no browser session may be established, got {submitted:?}"
            );
            continue;
        }
        assert_eq!(
            submitted.status, 302,
            "case {case:?}: the submission must complete the sign-in, got {submitted:?}"
        );
        let location = submitted.header("location").unwrap_or_else(|| {
            panic!("case {case:?}: expected a Location header, got {submitted:?}")
        });
        let (_, _, returned) = parts_of(case, &location);
        assert!(
            parameter(&returned, "code").is_some_and(|code| !code.is_empty()),
            "case {case:?}: expected a code at the callback, got {location:?}"
        );
    }
}

/// A token a submission has spent authorizes no second submission: the page is rendered once
/// and submitted once.
#[tokio::test]
async fn a_token_a_submission_has_spent_authorizes_no_second_submission() {
    let router = router();
    let hosted = hosted_pool(&router, "spent-token-pool", "spent-token-domain").await;
    let case = "a token already spent by a completed submission";
    let url = login_url(&hosted, "spent-token-state");
    let form_token = page_form_token(&router, case, &url).await;
    let fields = [
        ("username", USERNAME),
        ("password", GOOD_PASSWORD),
        ("signInSubmitButton", "Sign in"),
        (CSRF_FIELD, form_token.as_str()),
    ];

    let first = post_form(&router, &url, &fields).await;
    assert_eq!(
        first.status, 302,
        "case {case:?}: the first submission must complete the sign-in, got {first:?}"
    );
    let replayed = post_form(&router, &url, &fields).await;
    assert_eq!(
        (replayed.status, replayed.header("location")),
        (200, None),
        "case {case:?}: the second submission must be answered with the sign-in page, got \
         {replayed:?}"
    );
}
