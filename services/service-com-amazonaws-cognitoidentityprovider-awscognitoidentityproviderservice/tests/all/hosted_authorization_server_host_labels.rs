// SPDX-License-Identifier: CC0-1.0

//! The HOST a client that is sent to a pool's hosted authorization server dials, over the
//! cases that host is composed from.
//!
//! RULE: **the address this emulator publishes for a user pool's hosted authorization server
//! carries the pool's DOMAIN in its leading labels — `<prefix>.auth.<region>` for an Amazon
//! Cognito prefix domain and the fully-qualified name itself for a custom domain — written in
//! front of the zone the endpoint this emulator is reached at sits in, on that endpoint's own
//! port; and this emulator answers that pool's managed login and OAuth2 paths on it.**
//!
//! Grounded in the model: "[f]or custom domains, this is the fully-qualified domain name, such
//! as `auth.example.com`. For prefix domains, this is the prefix alone, such as `myprefix`. A
//! prefix value of `myprefix` for a user pool in the `us-east-1` Region results in a domain of
//! `myprefix.auth.us-east-1.amazoncognito.com`" (`CreateUserPoolDomain$Domain`) — so the labels
//! in front of the zone are the domain's own, and they are what tells a client which pool
//! domain it was sent to. The ZONE is this emulator's rather than Amazon Cognito's, because a
//! client dials the address it is handed and a name in the zone AWS serves resolves nowhere
//! near this process: an emulator reached at an ADDRESS announces in the zone RFC 6761 reserves
//! for the loopback interface (`localhost`, and every name falling within it), and one an
//! operator serves under a NAME announces under that name.
//!
//! The rows differ along what the rule generalises over: the KIND of domain (an Amazon Cognito
//! prefix domain and a custom domain), the Region the pool lives in (so the Region label is the
//! pool's own and not one the suite fixed), the shape of the prefix (a single short label and a
//! long hyphenated one), and the ENDPOINT the pool was created through (a loopback address with
//! a port, and a name an operator serves this emulator under with a port of its own). A pool
//! that holds no domain hosts no such server and publishes no address at all.
//!
//! Every held row's published address is then DRIVEN as a browser drives it: the authorization
//! endpoint on that host sends the browser on to the pool's own sign-in page under the same
//! host, and that page serves the form — so no row can pass on a host this emulator does not
//! answer on.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// The callback the app client of every pool here registers.
const CALLBACK: &str = "https://example.com/app/return";

/// The status a redirect carries.
const FOUND: u16 = 302;

/// The hidden field the sign-in page carries its anti-forgery token in, which is what tells a
/// served page from any other 200.
const CSRF_FIELD: &str = "_csrf";

/// One emulator with this service mounted, and the engine another service of the same emulator
/// would read the published address out of.
///
/// `served_base` is the endpoint an operator serves this emulator at
/// (`MultiServiceRouter::set_url_base`), which is what a request addressed at a NAME is read
/// against: the front door reads the first label of a named host as the service a request is
/// for, so such a host states no address of the emulator's own and the base the operator serves
/// is the endpoint a pool created through it publishes.
fn emulator(served_base: Option<&str>) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    if let Some(base) = served_base {
        router.set_url_base(
            EndpointUrl::parse(base).unwrap_or_else(|| panic!("{base:?} is an endpoint base")),
        );
    }
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.set_request_authentication(false);
    (router, engine)
}

/// One modelled call of this service, signed for `region` and ADDRESSED at `endpoint` — the
/// endpoint of this emulator the caller reached, which is where the pool it creates publishes
/// its hosted server.
async fn ok(
    router: &MultiServiceRouter,
    endpoint: &str,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/cognito-idp/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", endpoint)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", authorization)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(status, 200, "{operation} must succeed, got {status}: {body}");
    serde_json::from_str(&body).unwrap_or_else(|error| panic!("{operation} answered {error}"))
}

/// One browser request to `host`, which is the `Host` a client that followed the published
/// address carries.
struct Answered {
    status: u16,
    location: Option<String>,
    body: String,
}

async fn browse(router: &MultiServiceRouter, host: &str, path: &str) -> Answered {
    let request = http::Request::builder()
        .method("GET")
        .uri(path)
        .header("host", host)
        .body(Bytes::new())
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    Answered {
        status: response.status().as_u16(),
        location: response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string),
        body: String::from_utf8_lossy(response.body()).to_string(),
    }
}

/// `pairs` as a query string.
fn encoded(pairs: &[(&str, &str)]) -> String {
    let mut serializer = ::url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in pairs {
        serializer.append_pair(name, value);
    }
    serializer.finish()
}

/// One pool's domain, the endpoint its pool was created through, and the host the published
/// address must therefore carry.
struct Row {
    case: &'static str,
    /// The endpoint of this emulator the pool is created through — an address or a name an
    /// operator serves this emulator under, each with its own port.
    endpoint: &'static str,
    /// The base an operator serves this emulator at, for a row whose endpoint is a NAME: the
    /// front door reads a named host as the service a request is for, so the emulator's own
    /// endpoint is the base it is served at rather than the host such a request states.
    served_base: Option<&'static str>,
    /// The Region the pool lives in, read from the credential scope of its own creation.
    region: &'static str,
    /// The `Domain` the create names: a prefix, or a fully-qualified name with a
    /// `CustomDomainConfig` beside it.
    domain: &'static str,
    /// The certificate a custom domain is configured with; `None` makes it a prefix domain.
    custom_certificate: Option<&'static str>,
    /// The `host[:port]` the published address must name.
    expected_authority: &'static str,
}

/// The rows, spanning what the rule generalises over (see the header). The expected authority
/// of each is spelled out rather than composed, so the test states the form instead of
/// repeating the code under test.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a prefix domain on a loopback endpoint",
            endpoint: "127.0.0.1:9297",
            served_base: None,
            region: "us-west-2",
            domain: "labels-west",
            custom_certificate: None,
            expected_authority: "labels-west.auth.us-west-2.localhost:9297",
        },
        Row {
            case: "a prefix domain of a pool in another Region",
            endpoint: "127.0.0.1:9297",
            served_base: None,
            region: "eu-central-1",
            domain: "labels-central",
            custom_certificate: None,
            expected_authority: "labels-central.auth.eu-central-1.localhost:9297",
        },
        Row {
            case: "a long hyphenated prefix",
            endpoint: "127.0.0.1:9297",
            served_base: None,
            region: "us-west-2",
            domain: "labels-a-rather-long-hyphenated-prefix-0123456789",
            custom_certificate: None,
            expected_authority: "labels-a-rather-long-hyphenated-prefix-0123456789.auth.\
                                 us-west-2.localhost:9297",
        },
        Row {
            case: "a prefix domain on an endpoint served under a name",
            endpoint: "emulator.example:8443",
            served_base: Some("https://emulator.example:8443"),
            region: "us-west-2",
            domain: "labels-named",
            custom_certificate: None,
            expected_authority: "labels-named.auth.us-west-2.emulator.example:8443",
        },
        Row {
            case: "a custom domain, whose own name is the leading labels",
            endpoint: "127.0.0.1:9297",
            served_base: None,
            region: "us-west-2",
            domain: "auth.labels.example.com",
            custom_certificate: Some(
                "arn:aws:acm:us-east-1:000000000000:certificate/\
                 11111111-2222-3333-4444-555555555555",
            ),
            expected_authority: "auth.labels.example.com.localhost:9297",
        },
    ]
}

/// RULE: every row publishes the pool's own hosted-UI labels over the zone of the endpoint it
/// was created through, and this emulator answers the pool's hosted pages there.
#[tokio::test]
async fn the_published_hosted_server_host_carries_the_pools_domain_labels() {
    for row in rows() {
        let (router, engine) = emulator(row.served_base);
        let pool = ok(
            &router,
            row.endpoint,
            row.region,
            "CreateUserPool",
            &json!({ "PoolName": format!("host-labels-{}", row.domain) }),
        )
        .await;
        let user_pool_id = pool["UserPool"]["Id"]
            .as_str()
            .expect("a minted pool id")
            .to_string();
        let client_id = ok(
            &router,
            row.endpoint,
            row.region,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientName": "host-labels-client",
                "CallbackURLs": [CALLBACK],
                "AllowedOAuthFlows": ["code"],
                "AllowedOAuthScopes": ["openid", "email"],
                "AllowedOAuthFlowsUserPoolClient": true,
            }),
        )
        .await["UserPoolClient"]["ClientId"]
            .as_str()
            .expect("a minted app client id")
            .to_string();

        // A pool that holds no domain hosts no authorization server at all, so nothing is
        // published for the name its domain is about to be created under.
        let unhosted = cognito_idp::state::hosted_domain_authorization_server(&*engine, row.domain);
        assert_eq!(
            unhosted, None,
            "case {:?}: expected no published address before the domain exists, got {unhosted:?}",
            row.case
        );

        let mut create = json!({
            "UserPoolId": user_pool_id,
            "Domain": row.domain,
            "ManagedLoginVersion": 1,
        });
        if let Some(certificate) = row.custom_certificate {
            create["CustomDomainConfig"] = json!({ "CertificateArn": certificate });
        }
        ok(
            &router,
            row.endpoint,
            row.region,
            "CreateUserPoolDomain",
            &create,
        )
        .await;

        let published = cognito_idp::state::hosted_domain_authorization_server(&*engine, row.domain);
        let expected = Some(format!("https://{}", row.expected_authority));
        assert_eq!(
            published, expected,
            "case {:?}: expected {expected:?}, got {published:?}",
            row.case
        );

        // And that host ANSWERS: the authorization endpoint on it sends the browser on to this
        // pool's own sign-in page under the same host, which serves the form.
        let authorize = format!(
            "/oauth2/authorize?{}",
            encoded(&[
                ("client_id", client_id.as_str()),
                ("redirect_uri", CALLBACK),
                ("response_type", "code"),
                ("scope", "openid email"),
            ])
        );
        let answered = browse(&router, row.expected_authority, &authorize).await;
        assert_eq!(
            answered.status,
            FOUND,
            "case {:?}: expected HTTP {FOUND} at https://{}{authorize}, got {} with body {:?}",
            row.case,
            row.expected_authority,
            answered.status,
            answered.body
        );
        let location = answered.location.unwrap_or_else(|| {
            panic!(
                "case {:?}: the authorization endpoint sent the browser nowhere",
                row.case
            )
        });
        let origin = format!("https://{}", row.expected_authority);
        let sign_in = location.strip_prefix(&origin).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected a sign-in page under {origin}, got {location:?}",
                row.case
            )
        });
        assert!(
            sign_in.starts_with("/login?"),
            "case {:?}: expected the pool's own sign-in page, got {location:?}",
            row.case
        );
        let page = browse(&router, row.expected_authority, sign_in).await;
        assert_eq!(
            page.status, 200,
            "case {:?}: expected the sign-in page at {location}, got {} with body {:?}",
            row.case, page.status, page.body
        );
        assert!(
            page.body.contains(CSRF_FIELD),
            "case {:?}: expected the pool's sign-in form at {location}, got {:?}",
            row.case,
            page.body
        );
    }
}
