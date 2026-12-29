// SPDX-License-Identifier: CC0-1.0

//! The hosted revocation endpoint of a pool's authorization server, over the wire.
//!
//! RULE under test: **the revocation endpoint acts only for the app client the presented token
//! was issued to** — a request that authenticates as any OTHER app client is refused the
//! app-client credential (`invalid_client`, HTTP 401) and revokes nothing, while the owning app
//! client is served HTTP 200 with an EMPTY body and the whole sign-in the token belongs to
//! stops authorizing anything. A value this authorization server issued no token for is served
//! 200 and revokes nothing ("the authorization server responds with HTTP status code 200 if the
//! token has been revoked successfully or if the client submitted an invalid token", RFC 7009
//! §2.2), so the refusal is about WHOSE token it is and not about whether the value resolves.
//!
//! It is the same reading the modelled `RevokeToken` applies — `ClientId` is "the ID of the app
//! client where the token that you want to revoke was issued" (this service's model), and a
//! request naming another client is refused as unauthorized — stated in the OAuth2 wire this
//! endpoint speaks.
//!
//! The rows differ along what the rule generalises over: WHICH app client presents the
//! revocation (the owner, a sibling app client of the same pool, an app client of another
//! pool), which value it names as the token, and which of the two addresses the endpoint is
//! served at it is posted to. Each row names its case and reports the actual value.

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

/// The published regional endpoint host this suite's modelled calls are addressed to.
const PUBLISHED_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// A local address the emulator is reached at, which serves the same pools.
const LOCAL_HOST: &str = "127.0.0.1:9297";

/// The media type an OAuth2 request's form-encoded body travels in (RFC 7009 §2.1).
const FORM_MEDIA_TYPE: &str = "application/x-www-form-urlencoded";

/// The password the fixture user holds.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The sentence a request authorized by a revoked access token is refused with: "Amazon Cognito
/// returns an `Access Token has been revoked` error when your app attempts to authorize a user
/// pools API request with a revoked access token" (`GlobalSignOut` in this service's model).
const ACCESS_TOKEN_REVOKED: &str = "Access Token has been revoked";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Call `operation` with `body` and return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", PUBLISHED_HOST)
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
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// What one request to the hosted endpoint answered.
struct Answered {
    status: u16,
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
                "a hosted endpoint answered a body that is not JSON ({error}): {:?}",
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
}

/// POST a form to a hosted endpoint of this emulator.
async fn post_form(
    router: &MultiServiceRouter,
    path: &str,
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
    let request = http::Request::builder()
        .method("POST")
        .uri(path)
        .header("host", LOCAL_HOST)
        .header("content-type", FORM_MEDIA_TYPE)
        .body(Bytes::from(body))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    Answered {
        status: response.status().as_u16(),
        body: response.body().to_vec(),
    }
}

/// A pool holding a domain, two app clients of its own, a user signed in through the first of
/// them, and one app client of ANOTHER pool.
struct Fixture {
    domain: String,
    owner_client: String,
    sibling_client: String,
    foreign_client: String,
    refresh_token: String,
    access_token: String,
    username: String,
}

/// Create one app client of `user_pool_id` that signs a user in with a password and refreshes.
async fn app_client(router: &MultiServiceRouter, user_pool_id: &str, name: &str) -> String {
    ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": name,
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string()
}

/// Create one user pool and return its id.
async fn pool(router: &MultiServiceRouter, name: &str) -> String {
    ok(router, "CreateUserPool", &json!({ "PoolName": name })).await["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string()
}

/// Build the fixture: `slug` keeps each row's pool, domain and clients distinct.
async fn fixture(router: &MultiServiceRouter, slug: &str) -> Fixture {
    let user_pool_id = pool(router, &format!("revocation-owner-{slug}")).await;
    let owner_client = app_client(router, &user_pool_id, "owner-client").await;
    let sibling_client = app_client(router, &user_pool_id, "sibling-client").await;
    let other_pool_id = pool(router, &format!("revocation-other-{slug}")).await;
    let foreign_client = app_client(router, &other_pool_id, "foreign-client").await;
    let domain = format!("revocation-{slug}");
    ok(
        router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": user_pool_id, "Domain": domain }),
    )
    .await;
    let username = "alice".to_string();
    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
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
            "Username": username,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = ok(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": owner_client,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let result = &signed_in["AuthenticationResult"];
    Fixture {
        domain,
        owner_client,
        sibling_client,
        foreign_client,
        refresh_token: result["RefreshToken"]
            .as_str()
            .expect("a sign-in carries a refresh token")
            .to_string(),
        access_token: result["AccessToken"]
            .as_str()
            .expect("a sign-in carries an access token")
            .to_string(),
        username,
    }
}

/// Which app client presents the revocation.
#[derive(Clone, Copy, Debug)]
enum Presenter {
    /// The app client the presented token was issued to.
    Owner,
    /// Another app client of the SAME pool, which holds no token of this sign-in.
    SiblingOfTheSamePool,
    /// An app client of another pool entirely.
    ClientOfAnotherPool,
}

/// Which value the revocation names as the token to revoke.
#[derive(Clone, Copy, Debug)]
enum Presented {
    /// The refresh token of the fixture's sign-in.
    TheSignIn,
    /// A value this authorization server issued no token for.
    AValueNothingIssued,
}

/// Which of the two addresses the endpoint is served at the revocation is posted to.
#[derive(Clone, Copy, Debug)]
enum Address {
    /// The path the pool's discovery document announces, under the root of this emulator.
    Announced,
    /// The same endpoint under the pool's domain prefix.
    UnderTheDomain,
}

/// One row of [`the_revocation_endpoint_acts_only_for_the_app_client_the_token_was_issued_to`]:
/// the case, who presents the revocation, what it names, where it is posted, and the status,
/// OAuth2 error code and effect it earns.
type Row<'r> = (
    &'r str,
    Presenter,
    Presented,
    Address,
    u16,
    Option<&'r str>,
    bool,
);

/// Assert that the sign-in's tokens still authorize what they did: the access token reads the
/// user, and the refresh token still grants fresh tokens at the hosted token endpoint.
async fn assert_the_sign_in_still_works(
    router: &MultiServiceRouter,
    case: &str,
    fixture: &Fixture,
) {
    let read = ok(
        router,
        "GetUser",
        &json!({ "AccessToken": fixture.access_token }),
    )
    .await;
    assert_eq!(
        read["Username"].as_str(),
        Some(fixture.username.as_str()),
        "case {case:?}: a refused revocation leaves the access token reading the user, got {read}"
    );
    let granted = post_form(
        router,
        "/oauth2/token",
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &fixture.owner_client),
            ("refresh_token", &fixture.refresh_token),
        ],
    )
    .await;
    assert_eq!(
        granted.status,
        200,
        "case {case:?}: a refused revocation leaves the refresh token granting, got {} with {}",
        granted.status,
        granted.json()
    );
    assert!(
        granted.json()["access_token"].as_str().is_some(),
        "case {case:?}: the grant must answer an access token, got {}",
        granted.json()
    );
}

/// Assert that the whole sign-in the revocation ended authorizes nothing any more.
async fn assert_the_sign_in_is_revoked(
    router: &MultiServiceRouter,
    case: &str,
    fixture: &Fixture,
) {
    let (status, payload) = call(
        router,
        "GetUser",
        &json!({ "AccessToken": fixture.access_token }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), payload["message"].as_str()),
        (400, "NotAuthorizedException", Some(ACCESS_TOKEN_REVOKED)),
        "case {case:?}: a revoked access token authorizes nothing, got {status} with {payload}"
    );
    let granted = post_form(
        router,
        "/oauth2/token",
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &fixture.owner_client),
            ("refresh_token", &fixture.refresh_token),
        ],
    )
    .await;
    assert_eq!(
        (granted.status, granted.error().as_str()),
        (400, "invalid_grant"),
        "case {case:?}: a revoked refresh token grants nothing, got {} with {}",
        granted.status,
        granted.json()
    );
}

/// WHOSE the presented token is decides whether the revocation endpoint acts on it: only the
/// app client it was issued to revokes the sign-in, every other app client is refused
/// `invalid_client` with HTTP 401 and revokes nothing, and a value nothing was issued for is
/// served and revokes nothing.
#[tokio::test]
async fn the_revocation_endpoint_acts_only_for_the_app_client_the_token_was_issued_to() {
    let rows: [Row<'_>; 6] = [
        (
            "the app client the token was issued to, at the announced path",
            Presenter::Owner,
            Presented::TheSignIn,
            Address::Announced,
            200,
            None,
            true,
        ),
        (
            "the app client the token was issued to, under the pool's domain",
            Presenter::Owner,
            Presented::TheSignIn,
            Address::UnderTheDomain,
            200,
            None,
            true,
        ),
        (
            "another app client of the same pool, at the announced path",
            Presenter::SiblingOfTheSamePool,
            Presented::TheSignIn,
            Address::Announced,
            401,
            Some("invalid_client"),
            false,
        ),
        (
            "another app client of the same pool, under the pool's domain",
            Presenter::SiblingOfTheSamePool,
            Presented::TheSignIn,
            Address::UnderTheDomain,
            401,
            Some("invalid_client"),
            false,
        ),
        (
            "an app client of another pool, at the announced path",
            Presenter::ClientOfAnotherPool,
            Presented::TheSignIn,
            Address::Announced,
            401,
            Some("invalid_client"),
            false,
        ),
        (
            "the owning app client naming a value nothing was issued for",
            Presenter::Owner,
            Presented::AValueNothingIssued,
            Address::Announced,
            200,
            None,
            false,
        ),
    ];

    for (index, (case, presenter, presented, address, status, code, revokes)) in
        rows.into_iter().enumerate()
    {
        let router = router();
        let fixture = fixture(&router, &format!("case{index}")).await;
        let client_id = match presenter {
            Presenter::Owner => fixture.owner_client.clone(),
            Presenter::SiblingOfTheSamePool => fixture.sibling_client.clone(),
            Presenter::ClientOfAnotherPool => fixture.foreign_client.clone(),
        };
        let token = match presented {
            Presented::TheSignIn => fixture.refresh_token.clone(),
            Presented::AValueNothingIssued => "not-a-token-this-server-issued".to_string(),
        };
        let path = match address {
            Address::Announced => "/oauth2/revoke".to_string(),
            Address::UnderTheDomain => format!("/{}/oauth2/revoke", fixture.domain),
        };

        let answered = post_form(
            &router,
            &path,
            &[("token", &token), ("client_id", &client_id)],
        )
        .await;
        assert_eq!(
            answered.status, status,
            "case {case:?}: expected HTTP {status}, got {} with {}",
            answered.status,
            answered.json()
        );
        match code {
            Some(code) => assert_eq!(
                answered.error().as_str(),
                code,
                "case {case:?}: expected the {code:?} refusal, got {}",
                answered.json()
            ),
            // A served revocation carries no body at all.
            None => assert!(
                answered.body.is_empty(),
                "case {case:?}: a served revocation carries no body, got {:?}",
                String::from_utf8_lossy(&answered.body)
            ),
        }

        if revokes {
            assert_the_sign_in_is_revoked(&router, case, &fixture).await;
        } else {
            assert_the_sign_in_still_works(&router, case, &fixture).await;
        }
    }
}

/// A revocation another app client was refused leaves the sign-in for its OWN app client to
/// end: the refusal is about who asked, so the owner's revocation that follows it is served
/// and ends the whole sign-in.
#[tokio::test]
async fn a_refused_revocation_leaves_the_sign_in_for_its_own_app_client_to_end() {
    let router = router();
    let fixture = fixture(&router, "after-a-refusal").await;
    let case = "a sibling app client's revocation, then the owner's";

    let refused = post_form(
        &router,
        "/oauth2/revoke",
        &[
            ("token", &fixture.refresh_token),
            ("client_id", &fixture.sibling_client),
        ],
    )
    .await;
    assert_eq!(
        (refused.status, refused.error().as_str()),
        (401, "invalid_client"),
        "case {case:?}: expected the foreign app client to be refused, got {} with {}",
        refused.status,
        refused.json()
    );
    assert_the_sign_in_still_works(&router, case, &fixture).await;

    let served = post_form(
        &router,
        "/oauth2/revoke",
        &[
            ("token", &fixture.refresh_token),
            ("client_id", &fixture.owner_client),
        ],
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "case {case:?}: the owning app client's revocation must be served, got {} with {}",
        served.status,
        served.json()
    );
    assert!(
        served.body.is_empty(),
        "case {case:?}: a served revocation carries no body, got {:?}",
        String::from_utf8_lossy(&served.body)
    );
    assert_the_sign_in_is_revoked(&router, case, &fixture).await;
}
