// SPDX-License-Identifier: CC0-1.0

//! The CloudFront endpoint a user pool domain ANNOUNCES, over the wire.
//!
//! RULE under test: **an endpoint this service announces for a pool's hosted UI is an address
//! this emulator answers that pool's hosted pages on.**
//!
//! `DomainDescriptionType.CloudFrontDistribution` is "the Amazon CloudFront endpoint that hosts
//! your custom domain", so a client takes it as the hosted-UI edge: it dials it to probe the
//! hosted UI, or points an alias record at it and then sends browsers there. An announced
//! endpoint nothing answers on dead-ends every one of those callers while the API call that
//! handed it over still reports success. Which address that is follows from WHO serves the
//! domain:
//!
//! * an Amazon Cognito PREFIX domain is served by the managed login infrastructure that
//!   already serves the pool's hosted UI, so it announces the address that infrastructure
//!   answers on — the endpoint of this emulator the pool was created at, which is the same
//!   authority the pool's own hosted UI asset locators (`UICustomizationType.CSSUrl`) are
//!   rooted at;
//! * a CUSTOM domain has a distribution provisioned for it alone, which is the FQDN the
//!   create hands its caller to point an alias record at
//!   (`CreateUserPoolDomain.CloudFrontDomain`), so it announces that name, in the form AWS
//!   generates a distribution's domain name in.
//!
//! The rows differ along what the rule generalises over — the kind of domain (an Amazon Cognito
//! prefix domain and a custom domain), the length of the prefix (the shortest a domain name may
//! be, and the longest), the character set it is drawn from (letters, digits and hyphens) and
//! the endpoint of this emulator the pool was created at — and each row drives the whole
//! browser flow on the announced host: the authorization endpoint, the sign-in page, the grant
//! it issues and the token exchange that redeems it.
//!
//! Every assertion names the case it asserts and reports the actual value.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes the modelled calls of this suite to the
/// service. The signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// A local address the emulator is reached at, which is where the modelled calls of this suite
/// are made unless a row names another.
const LOCAL_HOST: &str = "127.0.0.1:9297";

/// A SECOND address this emulator is reached at, for the rows that assert the announced
/// address is the endpoint the pool was created at rather than one fixed address.
const OTHER_LOCAL_HOST: &str = "localhost:9444";

/// The fixed text a CloudFront distribution's domain name ends in.
///
/// Source: the FQDN AWS reports as "the fully-qualified domain name (FQDN) of the Amazon
/// CloudFront distribution that hosts your managed login or classic hosted UI pages"
/// (`CreateUserPoolDomain.CloudFrontDomain`), which every distribution of the commercial
/// partition is published under.
const DISTRIBUTION_SUFFIX: &str = ".cloudfront.net";

/// How many characters the LABEL ahead of [`DISTRIBUTION_SUFFIX`] carries, and the character it
/// opens with.
///
/// Source: the form AWS generates a CloudFront distribution's domain name in — a label of 13
/// lowercase alphanumerics, opened by the `d` every distribution domain name carries.
const DISTRIBUTION_LABEL_LENGTH: usize = 13;
/// See [`DISTRIBUTION_LABEL_LENGTH`].
const DISTRIBUTION_LABEL_OPENS_WITH: char = 'd';

/// An ACM certificate ARN in the Region `CreateUserPoolDomain` names for a custom domain ("you
/// must provide an SSL certificate in the US East (N. Virginia) Amazon Web Services Region").
const US_EAST_1_CERTIFICATE: &str =
    "arn:aws:acm:us-east-1:000000000000:certificate/11111111-2222-3333-4444-555555555555";

/// The password every fixture user holds, and the user that holds it.
const GOOD_PASSWORD: &str = "Passw0rd!2024";
/// See [`GOOD_PASSWORD`].
const USERNAME: &str = "alice";

/// The callback every fixture app client registers.
const CALLBACK_URL: &str = "https://app.example.com/callback";

/// The media type a form-encoded body travels in.
const FORM_MEDIA_TYPE: &str = "application/x-www-form-urlencoded";

/// The style sheet the fixture pool's hosted UI branding stores, whose locator a rendered
/// customization publishes.
const BRANDING_CSS: &str = ".banner-customizable { padding: 25px 0; }";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    router.set_request_authentication(false);
    router
}

/// Call `operation` at the endpoint `endpoint`, requiring success, and return its response
/// body.
async fn ok_on(
    router: &MultiServiceRouter,
    endpoint: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", endpoint)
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

    /// The answer's body as text.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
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

/// Send one request to a hosted endpoint of this emulator: `method path` on `host`, with
/// `headers` and `body`.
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
async fn post_form(
    router: &MultiServiceRouter,
    host: &str,
    path: &str,
    fields: &[(&str, &str)],
) -> Answered {
    send(
        router,
        "POST",
        host,
        path,
        &[("content-type", FORM_MEDIA_TYPE)],
        &encoded(fields),
    )
    .await
}

/// `pairs` as `application/x-www-form-urlencoded`, which is both a query and a form body.
fn encoded(pairs: &[(&str, &str)]) -> String {
    let mut serializer = ::url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in pairs {
        serializer.append_pair(name, value);
    }
    serializer.finish()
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

/// One row: a kind of domain, named the way that kind is named, created at one endpoint of
/// this emulator.
struct DomainRow {
    case: &'static str,
    /// The `Domain` string the create asks for.
    domain: String,
    /// The `CustomDomainConfig` the create carries, which is what makes the row a CUSTOM
    /// domain; `None` for an Amazon Cognito prefix domain.
    custom_domain_config: Option<Value>,
    /// The endpoint of this emulator the row's modelled calls are made at, which is where the
    /// pool is created and so where its hosted UI is served.
    endpoint: &'static str,
}

impl DomainRow {
    /// An Amazon Cognito prefix domain named `domain`.
    fn prefix(case: &'static str, domain: &str) -> Self {
        Self {
            case,
            domain: domain.to_string(),
            custom_domain_config: None,
            endpoint: LOCAL_HOST,
        }
    }

    /// A custom domain named `domain`, configured with an ACM certificate.
    fn custom(case: &'static str, domain: &str) -> Self {
        Self {
            case,
            domain: domain.to_string(),
            custom_domain_config: Some(json!({ "CertificateArn": US_EAST_1_CERTIFICATE })),
            endpoint: LOCAL_HOST,
        }
    }

    /// The same row, with its calls made at `endpoint` instead.
    fn at(mut self, endpoint: &'static str) -> Self {
        self.endpoint = endpoint;
        self
    }

    /// The `CreateUserPoolDomain` request this row makes on `user_pool_id`.
    fn request(&self, user_pool_id: &str) -> Value {
        let mut body = Map::new();
        body.insert("UserPoolId".to_string(), json!(user_pool_id));
        body.insert("Domain".to_string(), json!(self.domain));
        if let Some(config) = &self.custom_domain_config {
            body.insert("CustomDomainConfig".to_string(), config.clone());
        }
        Value::Object(body)
    }

    fn is_custom(&self) -> bool {
        self.custom_domain_config.is_some()
    }
}

/// The rows, spanning the kinds of domain a pool can hold, the shapes a prefix can take and
/// the endpoint of this emulator the pool was created at: `DomainType` is length 1..63 over
/// lowercase letters, digits and the hyphen
/// (`smithy_query(query="shape",shape="DomainType")`), and a custom domain is named by the
/// fully-qualified name of the caller's own namespace instead.
fn rows() -> Vec<DomainRow> {
    vec![
        DomainRow::prefix("a one-character prefix, the shortest a domain name may be", "a"),
        DomainRow::prefix(
            "a prefix of letters, digits and hyphens",
            "pool-9-login-2",
        ),
        DomainRow::prefix(
            "the longest prefix a domain name may be",
            &format!("p{}", "a".repeat(62)),
        ),
        DomainRow::prefix(
            "a prefix of a pool created at another endpoint of this emulator",
            "other-endpoint-login",
        )
        .at(OTHER_LOCAL_HOST),
        DomainRow::custom("a custom domain, a fully-qualified name", "auth.example.com"),
        DomainRow::custom("a custom domain named by one label", "authexample"),
    ]
}

/// A pool holding one domain, an app client configured for the hosted authorization server and
/// one confirmed user that can sign in at its pages.
struct Hosted {
    client_id: String,
    /// The CloudFront endpoint the read of that domain announces.
    distribution: String,
    /// The `CloudFrontDomain` the create reported, which only a custom domain's caller is
    /// handed.
    created_cloud_front_domain: Option<String>,
    /// The `CSSUrl` a read of the pool's own hosted UI branding publishes, which is where that
    /// pool's hosted UI serves its style sheet.
    css_url: String,
}

/// Create the pool, the app client, the user, the domain and the hosted UI branding of `row`,
/// and read back the CloudFront endpoint the stored domain announces.
async fn hosted_pool(router: &MultiServiceRouter, row: &DomainRow) -> Hosted {
    let endpoint = row.endpoint;
    let user_pool_id = ok_on(
        router,
        endpoint,
        "CreateUserPool",
        &json!({ "PoolName": format!("announced-distribution-{}", row.domain) }),
    )
    .await["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let client_id = ok_on(
        router,
        endpoint,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "announced-distribution-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            "CallbackURLs": [CALLBACK_URL],
            "AllowedOAuthFlows": ["code"],
            "AllowedOAuthScopes": ["openid", "email"],
            "AllowedOAuthFlowsUserPoolClient": true,
        }),
    )
    .await["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
    let created = ok_on(
        router,
        endpoint,
        "CreateUserPoolDomain",
        &row.request(&user_pool_id),
    )
    .await;
    ok_on(
        router,
        endpoint,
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
    ok_on(
        router,
        endpoint,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    ok_on(
        router,
        endpoint,
        "SetUICustomization",
        &json!({ "UserPoolId": user_pool_id, "CSS": BRANDING_CSS }),
    )
    .await;
    let branding = ok_on(
        router,
        endpoint,
        "GetUICustomization",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    let css_url = branding["UICustomization"]["CSSUrl"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the pool's branding must publish a style sheet locator, got \
                 {branding}",
                row.case
            )
        })
        .to_string();
    let read = ok_on(
        router,
        endpoint,
        "DescribeUserPoolDomain",
        &json!({ "Domain": row.domain }),
    )
    .await;
    let distribution = read["DomainDescription"]["CloudFrontDistribution"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the stored domain must announce a CloudFront endpoint, got {read}",
                row.case
            )
        })
        .to_string();
    Hosted {
        client_id,
        distribution,
        created_cloud_front_domain: created
            .get("CloudFrontDomain")
            .and_then(Value::as_str)
            .map(str::to_string),
        css_url,
    }
}

/// Assert that `distribution` is a CloudFront distribution's domain name as AWS generates one.
fn assert_distribution_form(case: &str, distribution: &str) {
    let label = distribution
        .strip_suffix(DISTRIBUTION_SUFFIX)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a name ending in {DISTRIBUTION_SUFFIX:?}, got \
                 {distribution:?}"
            )
        });
    assert_eq!(
        label.chars().count(),
        DISTRIBUTION_LABEL_LENGTH,
        "case {case:?}: expected a label of {DISTRIBUTION_LABEL_LENGTH} characters, got \
         {label:?}"
    );
    assert!(
        label.starts_with(DISTRIBUTION_LABEL_OPENS_WITH),
        "case {case:?}: expected a label opening with {DISTRIBUTION_LABEL_OPENS_WITH:?}, got \
         {label:?}"
    );
    assert!(
        label
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
        "case {case:?}: expected a lowercase alphanumeric label, got {label:?}"
    );
}

/// What each kind of domain announces: a PREFIX domain the address this emulator serves its
/// pool's hosted UI on — the endpoint the pool was created at, which the pool's own style
/// sheet locator is rooted at too — and a CUSTOM domain the distribution provisioned for it
/// alone, in AWS's distribution-domain form and no other domain's.
#[tokio::test]
async fn the_announced_cloud_front_endpoint_is_the_address_the_hosted_ui_is_served_on() {
    let router = router();
    let mut announced_distributions: BTreeSet<String> = BTreeSet::new();
    for row in rows() {
        let case = row.case;
        let hosted = hosted_pool(&router, &row).await;
        if row.is_custom() {
            // A custom domain is fronted by a distribution of its own, which is the name its
            // caller points an alias record at, so it is a name no other domain announces.
            assert_distribution_form(case, &hosted.distribution);
            assert!(
                announced_distributions.insert(hosted.distribution.clone()),
                "case {case:?}: each distribution is its own resource, so no two domains may \
                 announce {:?}",
                hosted.distribution
            );
        } else {
            // A prefix domain is served by the managed login infrastructure this emulator
            // already runs, so it announces the address that infrastructure answers on: the
            // endpoint of this emulator the pool was created at.
            assert_eq!(
                hosted.distribution, row.endpoint,
                "case {case:?}: a prefix domain must announce the address this emulator serves \
                 its pool's hosted UI on, got {:?}",
                hosted.distribution
            );
            // That address is where the pool's hosted UI publishes its assets, so a client
            // that read the announced endpoint and a client that read the style sheet locator
            // are pointed at one host. A CUSTOM domain is excluded: the distribution it
            // announces is the one provisioned for that domain, which its caller points an
            // alias record at, rather than where the pool's own assets are served.
            assert_eq!(
                authority_of(case, &hosted.css_url),
                hosted.distribution,
                "case {case:?}: the pool's style sheet must be published at the authority its \
                 domain announces ({:?}), got {:?}",
                hosted.distribution,
                hosted.css_url
            );
            // And that address really serves them: the style sheet the branding stored comes
            // back from the announced authority, at the very path the published locator names.
            let (css_authority, css_path, _) = parts_of(case, &hosted.css_url);
            let served = send(&router, "GET", &css_authority, &css_path, &[], "").await;
            assert_eq!(
                (served.status, served.text()),
                (200, BRANDING_CSS.to_string()),
                "case {case:?}: the announced authority must serve the pool's style sheet at \
                 {:?}, got {served:?}",
                hosted.css_url
            );
        }
        // "Amazon Cognito returns this value if you set a custom domain with
        // CustomDomainConfig. If you set an Amazon Cognito prefix domain, this parameter
        // returns null" (`CreateUserPoolDomain.CloudFrontDomain`), and the FQDN it hands that
        // caller is the endpoint the stored domain announces.
        match (row.is_custom(), hosted.created_cloud_front_domain.as_deref()) {
            (true, Some(created)) => assert_eq!(
                created, hosted.distribution,
                "case {case:?}: the created FQDN must be the announced endpoint, got {created:?}"
            ),
            (true, None) => panic!(
                "case {case:?}: a custom domain's create must report its CloudFront FQDN"
            ),
            (false, created) => assert_eq!(
                created, None,
                "case {case:?}: a prefix domain's create reports no CloudFrontDomain, got \
                 {created:?}"
            ),
        }
    }
}

/// The authority `url` is rooted at, read as a browser reads it.
fn authority_of(case: &str, url: &str) -> String {
    parts_of(case, url).0
}

/// The announced endpoint is an address this emulator answers the pool's hosted pages on: a
/// browser sent to it completes the authorization-code flow against the emulator, and the
/// grant it was handed is redeemed at the OAuth2 endpoints on that same host.
#[tokio::test]
async fn the_announced_cloud_front_endpoint_serves_the_pools_hosted_ui() {
    let router = router();
    for row in rows() {
        let case = row.case;
        let hosted = hosted_pool(&router, &row).await;
        let host = hosted.distribution.as_str();
        let query = encoded(&[
            ("client_id", hosted.client_id.as_str()),
            ("response_type", "code"),
            ("redirect_uri", CALLBACK_URL),
            ("state", "announced-endpoint-state"),
        ]);

        // The authorization endpoint of the pool, addressed on the endpoint this service
        // announced for it.
        let authorized = send(
            &router,
            "GET",
            host,
            &format!("/oauth2/authorize?{query}"),
            &[],
            "",
        )
        .await;
        assert_eq!(
            authorized.status, 302,
            "case {case:?}: the announced endpoint must serve the pool's authorization \
             endpoint, got {authorized:?}"
        );
        let location = authorized.location(case);
        let (authority, path, _) = parts_of(case, &location);
        assert_eq!(
            (authority.as_str(), path.as_str()),
            (host, "/login"),
            "case {case:?}: the sign-in page must be announced on the address the browser \
             reached, got {location:?}"
        );

        // The sign-in page that address names.
        let page = send(&router, "GET", host, &format!("/login?{query}"), &[], "").await;
        assert_eq!(
            page.status, 200,
            "case {case:?}: the announced endpoint must serve the pool's sign-in page, got \
             {page:?}"
        );
        assert!(
            page.text().contains("<form"),
            "case {case:?}: the pool's own sign-in page must carry the form, got {:?}",
            page.text()
        );

        // The credential it is submitted with, echoing the anti-forgery token that page
        // carried, read with the one reader of that field this target holds.
        let form_token = crate::hosted_sign_in_form_token::hidden_input(case, &page.text(), "_csrf");
        let submitted = post_form(
            &router,
            host,
            &format!("/login?{query}"),
            &[
                ("username", USERNAME),
                ("password", GOOD_PASSWORD),
                ("signInSubmitButton", "Sign in"),
                ("_csrf", &form_token),
            ],
        )
        .await;
        assert_eq!(
            submitted.status, 302,
            "case {case:?}: a completed sign-in must redirect to the callback, got {submitted:?}"
        );
        let redirected = submitted.location(case);
        let (callback_authority, callback_path, carried) = parts_of(case, &redirected);
        let (expected_authority, expected_path, _) = parts_of(case, CALLBACK_URL);
        assert_eq!(
            (callback_authority, callback_path),
            (expected_authority, expected_path),
            "case {case:?}: expected the redirect to the registered callback, got \
             {redirected:?}"
        );
        let code = parameter(&carried, "code")
            .unwrap_or_else(|| panic!("case {case:?}: expected a code, got {redirected:?}"));

        // The exchange at the OAuth2 endpoints of the same announced host, which is what the
        // code the browser was handed is for.
        let exchanged = post_form(
            &router,
            host,
            "/oauth2/token",
            &[
                ("grant_type", "authorization_code"),
                ("client_id", &hosted.client_id),
                ("code", &code),
                ("redirect_uri", CALLBACK_URL),
            ],
        )
        .await;
        assert_eq!(
            exchanged.status, 200,
            "case {case:?}: the announced endpoint must serve the pool's token endpoint, got \
             {exchanged:?}"
        );
        let tokens = exchanged.json();
        let access_token = tokens["access_token"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: expected the exchange to answer an access token, got {tokens}")
        });
        let claims = send(
            &router,
            "GET",
            host,
            "/oauth2/userInfo",
            &[("authorization", &format!("Bearer {access_token}"))],
            "",
        )
        .await;
        assert_eq!(
            claims.json()["username"].as_str(),
            Some(USERNAME),
            "case {case:?}: expected the claims of {USERNAME:?} from the announced host, got \
             {claims:?}"
        );
    }
}

/// What a pool is resolved by on a distribution of its own is the endpoint this service
/// ANNOUNCED, not the shape of the host: a name of the same form that no stored domain
/// announces reaches no pool, so a request to it is not answered with some pool's page.
///
/// The domain here is a CUSTOM one, because a distribution is provisioned for such a domain
/// alone — an Amazon Cognito prefix domain is announced on this emulator's own endpoint, which
/// every pool of it shares and which therefore resolves a pool from what the request names
/// rather than from the address alone.
#[tokio::test]
async fn a_distribution_no_stored_domain_announces_reaches_no_pool() {
    let router = router();
    let row = DomainRow::custom(
        "the pool whose distribution is announced",
        "auth.announced.example.com",
    );
    let hosted = hosted_pool(&router, &row).await;
    let query = encoded(&[
        ("client_id", hosted.client_id.as_str()),
        ("response_type", "code"),
        ("redirect_uri", CALLBACK_URL),
    ]);

    // A name of the distribution form that no domain of this emulator announces. Its label is
    // built here rather than taken from the service, so what the row tests is the lookup.
    let unannounced = format!(
        "{DISTRIBUTION_LABEL_OPENS_WITH}{}{DISTRIBUTION_SUFFIX}",
        "0".repeat(DISTRIBUTION_LABEL_LENGTH - 1)
    );
    assert_ne!(
        unannounced, hosted.distribution,
        "the unannounced name must not be the one the stored domain announces"
    );
    let unresolved = send(
        &router,
        "GET",
        &unannounced,
        &format!("/login?{}", encoded(&[("response_type", "code")])),
        &[],
        "",
    )
    .await;
    assert_eq!(
        unresolved.header("location"),
        None,
        "a host no stored domain announces must not be redirected by this endpoint, got \
         {unresolved:?}"
    );
    assert!(
        !unresolved.text().contains("<form"),
        "a host no stored domain announces must not be answered with a pool's page, got {:?}",
        unresolved.text()
    );

    // The same request on the ANNOUNCED host resolves that pool from the host alone — it names
    // no app client — so the row above is refused for the host it addressed rather than
    // because the page is unserved.
    let resolved = send(
        &router,
        "GET",
        &hosted.distribution,
        &format!("/login?{}", encoded(&[("response_type", "code")])),
        &[],
        "",
    )
    .await;
    assert_eq!(
        resolved.status, 302,
        "the announced host must resolve its pool from the host alone, got {resolved:?}"
    );
    let (authority, path, _) = parts_of("the announced host", &resolved.location("the announced host"));
    assert_eq!(
        (authority.as_str(), path.as_str()),
        (hosted.distribution.as_str(), "/error"),
        "a sign-in page of that pool naming no app client is sent to the pool's own error \
         page, got {resolved:?}"
    );

    // And the pool's own pages are served there, which is what the announced endpoint is for.
    let page = send(
        &router,
        "GET",
        &hosted.distribution,
        &format!("/login?{query}"),
        &[],
        "",
    )
    .await;
    assert!(
        page.status == 200 && page.text().contains("<form"),
        "the announced host must serve the pool's sign-in page, got {page:?}"
    );
}
