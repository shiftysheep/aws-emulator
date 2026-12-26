// SPDX-License-Identifier: CC0-1.0

//! `GetDerivedToken` over the wire: the OAuth 2.0 token-exchange grant of a user pool,
//! driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.GetDerivedToken`).
//!
//! The rule under test. The exchange "exchanges an existing token for a new token that is
//! scoped and audience-bound for a specific downstream service, following the OAuth 2.0
//! Token Exchange grant type", "you must present the requesting app client's ClientId and,
//! if the client has a secret, ClientSecret, in the request", and "the requesting app
//! client must have ALLOW_TOKEN_EXCHANGE_IMPERSONATION or
//! ALLOW_TOKEN_EXCHANGE_DELEGATION in its ExplicitAuthFlows (depending on whether you
//! include an ActorToken), or the request fails" (this operation in the service model). So
//! an exchange is served only where the STORED app client's secret authenticates the
//! request, its STORED `ExplicitAuthFlows` enable the exchange asked for — the
//! delegation flow for a request presenting an `ActorToken`, the impersonation flow for one
//! presenting none — and it is allowed to use the pool's OAuth 2.0 features at all, which
//! the exchange is one of; and the token it answers with is computed from stored state: the
//! subject of the token presented, the scopes that token carries, the pool's own signing
//! key and issuer, and the requesting app client's configured token validity.
//!
//! "Amazon Cognito issues a token with the intersection of these requested scopes, the
//! scopes of your SubjectToken, and the scopes that are allowed for the requesting app
//! client. If you don't specify any scopes, Amazon Cognito issues a token with the same
//! scopes as your SubjectToken" (`Scopes`), so the rows below differ along what the rule
//! generalises over: which token of a sign-in is presented, which token is asked for, how
//! many scopes are asked for and whether the subject token or the app client permits them,
//! whether the issued token is bound to an audience or to a resource server, whether an
//! intermediary is named, and the access-token validity the lifetime is read off.
//!
//! Every pool, app client, user and token is real: they come from `CreateUserPool`,
//! `CreateUserPoolClient`, `AdminCreateUser`, `AdminSetUserPassword` and `InitiateAuth`,
//! and the token each exchange issues is read back through the self-service `GetUser` it
//! authorizes.
//!
//! Each table row names the case it asserts and every assertion reports the actual value.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

/// A request's SigV4 credential scope is what places a call in a Region. The signature is
/// never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// This service's regional endpoint host, which a signed call is addressed to.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// The operation under test.
const EXCHANGE: &str = "GetDerivedToken";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The scope the access token of a sign-in through this API is authorized for, which is
/// the one the user self-service operations require (`GetUser` in this service's model).
const USER_ADMIN_SCOPE: &str = "aws.cognito.signin.user.admin";

/// The `ExplicitAuthFlows` value enabling the exchange that presents no `ActorToken`.
const IMPERSONATION_FLOW: &str = "ALLOW_TOKEN_EXCHANGE_IMPERSONATION";

/// The `ExplicitAuthFlows` value enabling the exchange that presents an `ActorToken`.
const DELEGATION_FLOW: &str = "ALLOW_TOKEN_EXCHANGE_DELEGATION";

/// The `ExplicitAuthFlows` value enabling the password sign-in the suite's subject tokens
/// come from.
const PASSWORD_FLOW: &str = "ALLOW_USER_PASSWORD_AUTH";

/// A `ClientSecretType`-shaped secret (pattern `^[\w+]+$`, length 24..64) a confidential
/// app client of the suite is created with.
const CLIENT_SECRET: &str = "exchangesecret0000000000001";

/// A `ClientSecretType`-shaped secret no app client of the suite holds.
const WRONG_CLIENT_SECRET: &str = "wrongsecret0000000000000000";

/// A `ClientIdType`-shaped id (pattern `^[\w+]+$`, length 1..128) no create minted.
const UNKNOWN_CLIENT_ID: &str = "nosuchappclient0000";

/// The username every fixture signs in, and the intermediary a delegation names.
const USER: &str = "ada";
const INTERMEDIARY: &str = "broker";

/// One emulator with just this service mounted, beside the engine holding its state.
struct Emulator {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.set_request_authentication(false);
    Emulator { engine, router }
}

/// Dispatch `operation` with `body` and return its status and JSON response body.
async fn dispatch(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", ENDPOINT_HOST)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION);
    let response = router
        .dispatch(
            request
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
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
    let (status, payload) = dispatch(router, operation, body).await;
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

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A base64url segment's bytes: the codec the wire serializer uses
/// (`aws_smithy_types::base64`), with the two alphabet substitutions and the padding
/// RFC 7515 §2 strips restored first.
fn decode_base64url(case: &str, segment: &str) -> Vec<u8> {
    let mut standard = segment.replace('-', "+").replace('_', "/");
    while !standard.len().is_multiple_of(4) {
        standard.push('=');
    }
    aws_smithy_types::base64::decode(&standard)
        .unwrap_or_else(|error| panic!("case {case:?}: {segment:?} must be base64url ({error})"))
}

/// The three segments of a compact JWS (RFC 7515 §3.1), each of which must be non-empty.
fn segments<'a>(case: &str, token: &'a str) -> Vec<&'a str> {
    let segments: Vec<&str> = token.split('.').collect();
    assert_eq!(
        segments.len(),
        3,
        "case {case:?}: a compact JWS carries three segments, got {token:?}"
    );
    assert!(
        segments.iter().all(|segment| !segment.is_empty()),
        "case {case:?}: every JWS segment is non-empty, got {token:?}"
    );
    segments
}

/// The decoded JOSE header of `token`.
fn jose_header(case: &str, token: &str) -> Value {
    let segment = segments(case, token)[0].to_string();
    serde_json::from_slice(&decode_base64url(case, &segment))
        .unwrap_or_else(|error| panic!("case {case:?}: the header must be JSON ({error})"))
}

/// The decoded claims of `token`.
fn claims(case: &str, token: &str) -> Value {
    let segment = segments(case, token)[1].to_string();
    serde_json::from_slice(&decode_base64url(case, &segment))
        .unwrap_or_else(|error| panic!("case {case:?}: the claims must be JSON ({error})"))
}

/// The key ids the stored pool publishes, read from this service's state the way the
/// endpoint that serves the key set does.
fn published_key_ids(engine: &engine::InMemoryEngine, user_pool_id: &str) -> Vec<String> {
    let service_state = state::service_state(engine).expect("this service's state");
    let guard = service_state.lock();
    let jwks = guard
        .pool(user_pool_id)
        .unwrap_or_else(|| panic!("the stored pool {user_pool_id}"))
        .jwks();
    jwks["keys"]
        .as_array()
        .expect("the key set lists its keys")
        .iter()
        .filter_map(|key| key["kid"].as_str().map(ToString::to_string))
        .collect()
}

/// The stored record of `token`, as this service wrote it when it issued the token.
fn token_record(engine: &engine::InMemoryEngine, token: &str) -> Option<state::TokenRecord> {
    let service_state = state::service_state(engine).expect("this service's state");
    let guard = service_state.lock();
    guard.token(token).cloned()
}

/// Create a pool named `pool_name` and return its minted id.
async fn pool(router: &MultiServiceRouter, pool_name: &str) -> String {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": pool_name })).await;
    created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string()
}

/// Create `username` with a permanent password, so the user is confirmed and can sign in.
async fn confirmed_user(router: &MultiServiceRouter, user_pool_id: &str, username: &str) {
    ok(
        router,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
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
}

/// How one app client of a fixture is configured.
#[derive(Clone, Copy, Debug)]
struct ClientConfiguration {
    /// The `ExplicitAuthFlows` it holds.
    flows: &'static [&'static str],
    /// Whether it is created with [`CLIENT_SECRET`].
    confidential: bool,
    /// Whether it is allowed to use the pool's OAuth 2.0 features
    /// (`AllowedOAuthFlowsUserPoolClient`).
    serves_oauth: bool,
    /// Its `AllowedOAuthScopes`.
    allowed_scopes: &'static [&'static str],
    /// Its `AccessTokenValidity` and the `TokenValidityUnits.AccessToken` unit it is
    /// counted in, when it configures one.
    access_token_validity: Option<(i64, &'static str)>,
}

/// Create an app client of `user_pool_id` configured as `configuration` says, and return
/// its minted id.
async fn app_client(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    client_name: &str,
    configuration: ClientConfiguration,
) -> String {
    let mut body = Map::new();
    body.insert("UserPoolId".to_string(), json!(user_pool_id));
    body.insert("ClientName".to_string(), json!(client_name));
    body.insert(
        "ExplicitAuthFlows".to_string(),
        json!(configuration.flows),
    );
    if configuration.confidential {
        body.insert("ClientSecret".to_string(), json!(CLIENT_SECRET));
    }
    if !configuration.allowed_scopes.is_empty() {
        body.insert(
            "AllowedOAuthScopes".to_string(),
            json!(configuration.allowed_scopes),
        );
    }
    if configuration.serves_oauth {
        // "AllowedOAuthFlows and AllowedOAuthScopes are required if user pool client is
        // allowed to use OAuth flows", and the authorization-code grant redirects, so it
        // registers the URL it redirects to.
        body.insert("AllowedOAuthFlowsUserPoolClient".to_string(), json!(true));
        body.insert("AllowedOAuthFlows".to_string(), json!(["code"]));
        body.insert(
            "CallbackURLs".to_string(),
            json!(["https://app.example.test/callback"]),
        );
    }
    if let Some((validity, unit)) = configuration.access_token_validity {
        body.insert("AccessTokenValidity".to_string(), json!(validity));
        body.insert(
            "TokenValidityUnits".to_string(),
            json!({ "AccessToken": unit }),
        );
    }
    let created = ok(router, "CreateUserPoolClient", &Value::Object(body)).await;
    created["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string()
}

/// Sign `username` in on `client_id` and return the `AuthenticationResult` the sign-in
/// issued. A CONFIDENTIAL app client takes the `SECRET_HASH` its secret produces, the one
/// definition of that tag this crate's suites share.
async fn sign_in(
    router: &MultiServiceRouter,
    client_id: &str,
    username: &str,
    confidential: bool,
) -> Value {
    let mut parameters = Map::new();
    parameters.insert("USERNAME".to_string(), json!(username));
    parameters.insert("PASSWORD".to_string(), json!(GOOD_PASSWORD));
    if confidential {
        parameters.insert(
            "SECRET_HASH".to_string(),
            json!(super::confidential_client_sign_in::secret_hash(
                CLIENT_SECRET,
                username,
                client_id
            )),
        );
    }
    let signed_in = ok(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": Value::Object(parameters),
        }),
    )
    .await;
    signed_in["AuthenticationResult"].clone()
}

/// The token member `member` of a sign-in's result.
fn token_of(signed_in: &Value, member: &str) -> String {
    signed_in[member]
        .as_str()
        .unwrap_or_else(|| panic!("the sign-in's {member}"))
        .to_string()
}

/// One row of the exchange table: how the app client is configured, what the exchange
/// presents and asks for, and what the issued token must be.
#[derive(Clone, Copy, Debug)]
struct ExchangeCase {
    /// What this row asserts.
    case: &'static str,
    /// The app client the exchange is requested by.
    client: ClientConfiguration,
    /// Whether the request presents the identity token of the sign-in rather than its
    /// access token.
    presents_the_id_token: bool,
    /// The `RequestedTokenType` the request asks for, and `None` for a request that asks
    /// for no type at all.
    requested_token_type: Option<&'static str>,
    /// The `Scopes` the request asks for, and `None` for a request sending no `Scopes`.
    requested_scopes: Option<&'static [&'static str]>,
    /// The `Audiences` the request asks for.
    audiences: &'static [&'static str],
    /// The `Resources` the request asks for.
    resources: &'static [&'static str],
    /// Whether the request presents an `ActorToken` — the access token of a second
    /// sign-in, which makes the exchange a delegation.
    delegated: bool,
    /// The `IssuedTokenType` the answer must carry, which is also the `token_use` claim's
    /// subject.
    expected_token_type: &'static str,
    /// The scopes the issued token must be granted, in order.
    expected_scopes: &'static [&'static str],
    /// The `ExpiresIn` the answer must carry, in seconds.
    expected_expires_in: i64,
    /// The `aud` claim the issued token must carry.
    expected_audience: Option<&'static str>,
}

/// The default app client of the table: one that may sign a user in, impersonate, and use
/// the pool's OAuth 2.0 features.
const IMPERSONATING_CLIENT: ClientConfiguration = ClientConfiguration {
    flows: &[PASSWORD_FLOW, IMPERSONATION_FLOW],
    confidential: false,
    serves_oauth: true,
    allowed_scopes: &[USER_ADMIN_SCOPE],
    access_token_validity: None,
};

/// The app client of the delegation rows: one that may sign a user in and delegate.
const DELEGATING_CLIENT: ClientConfiguration = ClientConfiguration {
    flows: &[PASSWORD_FLOW, DELEGATION_FLOW],
    confidential: false,
    serves_oauth: true,
    allowed_scopes: &[USER_ADMIN_SCOPE],
    access_token_validity: None,
};

/// A downstream service an issued token is bound to (`AudienceType`'s pattern admits it).
const AUDIENCE: &str = "https://downstream.example.test";

/// A resource server identifier an issued token is bound to.
const RESOURCE: &str = "https://api.example.test";

#[tokio::test]
async fn an_exchange_derives_a_token_from_the_one_it_presented() {
    let rows: &[ExchangeCase] = &[
        ExchangeCase {
            case: "an impersonation exchange that asks for no scopes",
            client: IMPERSONATING_CLIENT,
            presents_the_id_token: false,
            requested_token_type: None,
            requested_scopes: None,
            audiences: &[],
            resources: &[],
            delegated: false,
            expected_token_type: "ACCESS_TOKEN",
            expected_scopes: &[USER_ADMIN_SCOPE],
            expected_expires_in: 3600,
            expected_audience: None,
        },
        ExchangeCase {
            case: "an impersonation exchange bound to an audience",
            client: IMPERSONATING_CLIENT,
            presents_the_id_token: false,
            requested_token_type: Some("ACCESS_TOKEN"),
            requested_scopes: None,
            audiences: &[AUDIENCE],
            resources: &[],
            delegated: false,
            expected_token_type: "ACCESS_TOKEN",
            expected_scopes: &[USER_ADMIN_SCOPE],
            expected_expires_in: 3600,
            expected_audience: Some(AUDIENCE),
        },
        ExchangeCase {
            case: "an impersonation exchange bound to a resource server",
            client: IMPERSONATING_CLIENT,
            presents_the_id_token: false,
            requested_token_type: None,
            requested_scopes: None,
            audiences: &[],
            resources: &[RESOURCE],
            delegated: false,
            expected_token_type: "ACCESS_TOKEN",
            expected_scopes: &[USER_ADMIN_SCOPE],
            expected_expires_in: 3600,
            expected_audience: Some(RESOURCE),
        },
        ExchangeCase {
            case: "a delegation exchange naming an intermediary",
            client: DELEGATING_CLIENT,
            presents_the_id_token: false,
            requested_token_type: None,
            requested_scopes: None,
            audiences: &[],
            resources: &[],
            delegated: true,
            expected_token_type: "ACCESS_TOKEN",
            expected_scopes: &[USER_ADMIN_SCOPE],
            expected_expires_in: 3600,
            expected_audience: None,
        },
        ExchangeCase {
            case: "an exchange that asks for an identity token",
            client: IMPERSONATING_CLIENT,
            presents_the_id_token: false,
            requested_token_type: Some("ID_TOKEN"),
            requested_scopes: None,
            audiences: &[],
            resources: &[],
            delegated: false,
            expected_token_type: "ID_TOKEN",
            expected_scopes: &[USER_ADMIN_SCOPE],
            expected_expires_in: 3600,
            // An identity token states the app client it was issued for as its audience.
            expected_audience: None,
        },
        ExchangeCase {
            case: "an exchange that asks for a scope the subject token carries",
            client: IMPERSONATING_CLIENT,
            presents_the_id_token: false,
            requested_token_type: None,
            requested_scopes: Some(&[USER_ADMIN_SCOPE]),
            audiences: &[],
            resources: &[],
            delegated: false,
            expected_token_type: "ACCESS_TOKEN",
            expected_scopes: &[USER_ADMIN_SCOPE],
            expected_expires_in: 3600,
            expected_audience: None,
        },
        ExchangeCase {
            case: "an exchange that asks for a scope the subject token does not carry",
            client: ClientConfiguration {
                // The app client permits both, so what the subject token carries is the
                // only thing that can narrow the grant.
                allowed_scopes: &["openid", USER_ADMIN_SCOPE],
                ..IMPERSONATING_CLIENT
            },
            presents_the_id_token: false,
            requested_token_type: None,
            requested_scopes: Some(&["openid", USER_ADMIN_SCOPE]),
            audiences: &[],
            resources: &[],
            delegated: false,
            expected_token_type: "ACCESS_TOKEN",
            expected_scopes: &[USER_ADMIN_SCOPE],
            expected_expires_in: 3600,
            expected_audience: None,
        },
        ExchangeCase {
            case: "an exchange whose app client permits only another scope",
            client: ClientConfiguration {
                allowed_scopes: &["openid"],
                ..IMPERSONATING_CLIENT
            },
            presents_the_id_token: false,
            requested_token_type: None,
            requested_scopes: Some(&[USER_ADMIN_SCOPE]),
            audiences: &[],
            resources: &[],
            delegated: false,
            expected_token_type: "ACCESS_TOKEN",
            expected_scopes: &[],
            expected_expires_in: 3600,
            expected_audience: None,
        },
        ExchangeCase {
            case: "an app client with a shorter access-token validity",
            client: ClientConfiguration {
                confidential: true,
                access_token_validity: Some((15, "minutes")),
                ..IMPERSONATING_CLIENT
            },
            presents_the_id_token: false,
            requested_token_type: None,
            requested_scopes: None,
            audiences: &[],
            resources: &[],
            delegated: false,
            expected_token_type: "ACCESS_TOKEN",
            expected_scopes: &[USER_ADMIN_SCOPE],
            expected_expires_in: 15 * 60,
            expected_audience: None,
        },
        ExchangeCase {
            case: "an exchange presenting the identity token of the sign-in",
            client: IMPERSONATING_CLIENT,
            presents_the_id_token: true,
            requested_token_type: None,
            requested_scopes: None,
            audiences: &[],
            resources: &[],
            delegated: false,
            expected_token_type: "ACCESS_TOKEN",
            // An identity token carries no `scope` claim, so an exchange that asks for no
            // scopes inherits none from it.
            expected_scopes: &[],
            expected_expires_in: 3600,
            expected_audience: None,
        },
    ];

    for row in rows {
        let case = row.case;
        let Emulator { engine, router } = emulator();
        let user_pool_id = pool(&router, "exchange-pool").await;
        confirmed_user(&router, &user_pool_id, USER).await;
        let client_id = app_client(&router, &user_pool_id, "exchange-client", row.client).await;

        let signed_in = sign_in(&router, &client_id, USER, row.client.confidential).await;
        let subject_token = token_of(
            &signed_in,
            if row.presents_the_id_token {
                "IdToken"
            } else {
                "AccessToken"
            },
        );
        let subject_record = token_record(&engine, &subject_token)
            .unwrap_or_else(|| panic!("case {case:?}: the sign-in's own token is recorded"));

        let mut body = Map::new();
        body.insert("ClientId".to_string(), json!(client_id));
        if row.client.confidential {
            body.insert("ClientSecret".to_string(), json!(CLIENT_SECRET));
        }
        body.insert("SubjectToken".to_string(), json!(subject_token));
        body.insert(
            "SubjectTokenType".to_string(),
            json!(if row.presents_the_id_token {
                "ID_TOKEN"
            } else {
                "ACCESS_TOKEN"
            }),
        );
        if let Some(requested) = row.requested_token_type {
            body.insert("RequestedTokenType".to_string(), json!(requested));
        }
        if let Some(scopes) = row.requested_scopes {
            body.insert("Scopes".to_string(), json!(scopes));
        }
        if !row.audiences.is_empty() {
            body.insert("Audiences".to_string(), json!(row.audiences));
        }
        if !row.resources.is_empty() {
            body.insert("Resources".to_string(), json!(row.resources));
        }
        let mut actor_sub = None;
        if row.delegated {
            confirmed_user(&router, &user_pool_id, INTERMEDIARY).await;
            let intermediary = sign_in(&router, &client_id, INTERMEDIARY, row.client.confidential).await;
            let actor_token = token_of(&intermediary, "AccessToken");
            actor_sub = token_record(&engine, &actor_token).map(|record| record.sub);
            body.insert("ActorToken".to_string(), json!(actor_token));
            body.insert("ActorTokenType".to_string(), json!("ACCESS_TOKEN"));
        }

        let answered = ok(&router, EXCHANGE, &Value::Object(body)).await;
        let issued = answered["IssuedToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: an issued token, got {answered}"))
            .to_string();

        assert_eq!(
            (
                answered["IssuedTokenType"].as_str(),
                answered["TokenType"].as_str(),
                answered["ExpiresIn"].as_i64(),
            ),
            (
                Some(row.expected_token_type),
                Some("Bearer"),
                Some(row.expected_expires_in),
            ),
            "case {case:?}: expected ({:?}, \"Bearer\", {}), got {answered}",
            row.expected_token_type,
            row.expected_expires_in
        );
        let reported_scopes: Option<Vec<&str>> = answered["Scopes"]
            .as_array()
            .map(|scopes| scopes.iter().filter_map(Value::as_str).collect());
        let expected_scopes: Option<Vec<&str>> = (!row.expected_scopes.is_empty())
            .then(|| row.expected_scopes.to_vec());
        assert_eq!(
            reported_scopes, expected_scopes,
            "case {case:?}: expected the granted scopes {expected_scopes:?}, \
             got {reported_scopes:?} in {answered}"
        );
        assert_ne!(
            issued, subject_token,
            "case {case:?}: the exchange issues a token of its own, not the one presented"
        );

        // The issued token is signed with a key the POOL publishes, so a downstream
        // service verifies it against that pool's key set.
        let header = jose_header(case, &issued);
        let published = published_key_ids(&engine, &user_pool_id);
        let kid = header["kid"].as_str().unwrap_or_default().to_string();
        assert!(
            published.contains(&kid),
            "case {case:?}: the issued token names a key the pool publishes, \
             got {kid:?} against {published:?}"
        );

        // Every claim is computed from stored state: the subject of the token presented,
        // the requesting app client, the pool's issuer and the lifetime it was issued for.
        let issued_claims = claims(case, &issued);
        assert_eq!(
            issued_claims["sub"].as_str(),
            Some(subject_record.sub.as_str()),
            "case {case:?}: the issued token stands for the subject of the token \
             presented, got {issued_claims}"
        );
        let expected_use = if row.expected_token_type == "ID_TOKEN" {
            "id"
        } else {
            "access"
        };
        assert_eq!(
            issued_claims["token_use"].as_str(),
            Some(expected_use),
            "case {case:?}: expected token_use {expected_use:?}, got {issued_claims}"
        );
        assert_eq!(
            issued_claims["iss"].as_str().map(|issuer| issuer
                .ends_with(&format!("/{user_pool_id}"))),
            Some(true),
            "case {case:?}: the issuer is the minting pool's own, got {issued_claims}"
        );
        let lifetime = issued_claims["exp"]
            .as_i64()
            .zip(issued_claims["iat"].as_i64())
            .map(|(exp, iat)| exp - iat);
        assert_eq!(
            lifetime,
            Some(row.expected_expires_in),
            "case {case:?}: expected a lifetime of {} seconds, got {issued_claims}",
            row.expected_expires_in
        );
        let scope_claim = issued_claims["scope"].as_str();
        let expected_scope_claim = (!row.expected_scopes.is_empty()
            && row.expected_token_type == "ACCESS_TOKEN")
            .then(|| row.expected_scopes.join(" "));
        assert_eq!(
            scope_claim,
            expected_scope_claim.as_deref(),
            "case {case:?}: expected the scope claim {expected_scope_claim:?}, \
             got {issued_claims}"
        );
        let expected_audience = row
            .expected_audience
            .map(ToString::to_string)
            .or_else(|| (row.expected_token_type == "ID_TOKEN").then(|| client_id.clone()));
        assert_eq!(
            issued_claims["aud"].as_str(),
            expected_audience.as_deref(),
            "case {case:?}: expected the audience {expected_audience:?}, got {issued_claims}"
        );
        // "The issued token carries an act claim that identifies the intermediary"
        // (`ActorToken`), and a token no intermediary acted through carries none.
        assert_eq!(
            issued_claims["act"]["sub"].as_str(),
            actor_sub.as_deref(),
            "case {case:?}: expected the actor {actor_sub:?}, got {issued_claims}"
        );

        // The token is RECORDED, so every later reader resolves it as this service's own.
        let record = token_record(&engine, &issued)
            .unwrap_or_else(|| panic!("case {case:?}: the issued token is recorded"));
        let recorded_scopes: Vec<&str> = record.scopes.iter().map(String::as_str).collect();
        assert_eq!(
            (
                record.user_pool_id.as_str(),
                record.client_id.as_str(),
                record.username.as_str(),
                record.sub.as_str(),
                record.revoked,
            ),
            (
                user_pool_id.as_str(),
                client_id.as_str(),
                USER,
                subject_record.sub.as_str(),
                false,
            ),
            "case {case:?}: the record names this exchange's pool, client and user, \
             got {record:?}"
        );
        if row.expected_token_type == "ACCESS_TOKEN" {
            assert_eq!(
                recorded_scopes,
                row.expected_scopes.to_vec(),
                "case {case:?}: the record holds the scopes the token carries, got {record:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_derived_access_token_authorizes_the_user_it_was_derived_for() {
    let case = "an impersonation exchange of a signed-in user's access token";
    let Emulator { engine, router } = emulator();
    let user_pool_id = pool(&router, "round-trip-pool").await;
    confirmed_user(&router, &user_pool_id, USER).await;
    let client_id = app_client(
        &router,
        &user_pool_id,
        "round-trip-client",
        IMPERSONATING_CLIENT,
    )
    .await;
    let signed_in = sign_in(&router, &client_id, USER, false).await;
    let subject_token = token_of(&signed_in, "AccessToken");

    let answered = ok(
        &router,
        EXCHANGE,
        &json!({
            "ClientId": client_id,
            "SubjectToken": subject_token,
            "SubjectTokenType": "ACCESS_TOKEN",
        }),
    )
    .await;
    let issued = answered["IssuedToken"]
        .as_str()
        .expect("an issued token")
        .to_string();

    // The derived token inherits the subject token's scopes, so it authorizes the same
    // self-service surface that token did — and reading with it twice answers the same
    // user, because a read writes nothing.
    for attempt in 1..=2 {
        let read = ok(&router, "GetUser", &json!({ "AccessToken": issued })).await;
        assert_eq!(
            read["Username"].as_str(),
            Some(USER),
            "case {case:?}: read {attempt} of the derived token's own user, got {read}"
        );
    }

    // The derived token is a token of the same user, so a revocation of that user's
    // tokens reaches it: `AdminUserGlobalSignOut` "signs out a user from all devices".
    ok(
        &router,
        "AdminUserGlobalSignOut",
        &json!({ "UserPoolId": user_pool_id, "Username": USER }),
    )
    .await;
    let (status, refusal) = dispatch(&router, "GetUser", &json!({ "AccessToken": issued })).await;
    assert_eq!(
        (status, error_code(&refusal)),
        (400, "NotAuthorizedException"),
        "case {case:?}: a signed-out user's derived token authorizes nothing, \
         got ({status}, {refusal})"
    );
    assert!(
        token_record(&engine, &issued).is_some_and(|record| record.revoked),
        "case {case:?}: the stored record of the derived token is revoked"
    );
}

#[tokio::test]
async fn an_exchange_the_stored_state_does_not_authorize_is_refused() {
    let Emulator { engine, router } = emulator();
    let _ = &engine;
    let user_pool_id = pool(&router, "refusal-pool").await;
    confirmed_user(&router, &user_pool_id, USER).await;

    // One app client per configuration the rows need, each of the same pool.
    let impersonating = app_client(
        &router,
        &user_pool_id,
        "impersonation-only",
        IMPERSONATING_CLIENT,
    )
    .await;
    let delegating = app_client(&router, &user_pool_id, "delegation-only", DELEGATING_CLIENT).await;
    let without_exchange = app_client(
        &router,
        &user_pool_id,
        "no-exchange",
        ClientConfiguration {
            flows: &[PASSWORD_FLOW],
            ..IMPERSONATING_CLIENT
        },
    )
    .await;
    let default_flows = app_client(
        &router,
        &user_pool_id,
        "default-flows",
        ClientConfiguration {
            flows: &[],
            ..IMPERSONATING_CLIENT
        },
    )
    .await;
    let without_oauth = app_client(
        &router,
        &user_pool_id,
        "no-oauth",
        ClientConfiguration {
            serves_oauth: false,
            allowed_scopes: &[],
            ..IMPERSONATING_CLIENT
        },
    )
    .await;
    let confidential = app_client(
        &router,
        &user_pool_id,
        "confidential",
        ClientConfiguration {
            confidential: true,
            ..IMPERSONATING_CLIENT
        },
    )
    .await;

    let signed_in = sign_in(&router, &impersonating, USER, false).await;
    let access_token = token_of(&signed_in, "AccessToken");
    let id_token = token_of(&signed_in, "IdToken");
    let refresh_token = token_of(&signed_in, "RefreshToken");

    // A value of the modelled shape (`^[A-Za-z0-9-_+/=.]+$`) this service never issued.
    let unissued = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJub3QtYS10b2tlbiJ9.c2lnbmF0dXJl";

    let flow_refusal = |flow: &str| format!("User pool client does not support {flow} authentication flow");
    let oauth_refusal = "Client is not enabled for the requested flow";
    let bad_client = "Invalid client or secret";
    let bad_token = "Invalid Access Token";

    // (case, body, status, wire error code, message)
    let rows: Vec<(&str, Value, u16, &str, String)> = vec![
        (
            "an app client no pool of this emulator holds",
            json!({
                "ClientId": UNKNOWN_CLIENT_ID,
                "SubjectToken": access_token,
                "SubjectTokenType": "ACCESS_TOKEN",
            }),
            400,
            "ResourceNotFoundException",
            format!("User pool client {UNKNOWN_CLIENT_ID} does not exist."),
        ),
        (
            "an app client enabled for no token exchange at all",
            json!({
                "ClientId": without_exchange,
                "SubjectToken": access_token,
                "SubjectTokenType": "ACCESS_TOKEN",
            }),
            400,
            "NotAuthorizedException",
            flow_refusal(IMPERSONATION_FLOW),
        ),
        (
            "an app client left with the default authentication flows",
            json!({
                "ClientId": default_flows,
                "SubjectToken": access_token,
                "SubjectTokenType": "ACCESS_TOKEN",
            }),
            400,
            "NotAuthorizedException",
            flow_refusal(IMPERSONATION_FLOW),
        ),
        (
            "a delegation exchange on an impersonation-only app client",
            json!({
                "ClientId": impersonating,
                "SubjectToken": access_token,
                "SubjectTokenType": "ACCESS_TOKEN",
                "ActorToken": access_token,
                "ActorTokenType": "ACCESS_TOKEN",
            }),
            400,
            "NotAuthorizedException",
            flow_refusal(DELEGATION_FLOW),
        ),
        (
            "an impersonation exchange on a delegation-only app client",
            json!({
                "ClientId": delegating,
                "SubjectToken": access_token,
                "SubjectTokenType": "ACCESS_TOKEN",
            }),
            400,
            "NotAuthorizedException",
            flow_refusal(IMPERSONATION_FLOW),
        ),
        (
            "an app client not allowed to use the pool's OAuth 2.0 features",
            json!({
                "ClientId": without_oauth,
                "SubjectToken": access_token,
                "SubjectTokenType": "ACCESS_TOKEN",
            }),
            400,
            "NotAuthorizedException",
            oauth_refusal.to_string(),
        ),
        (
            "a confidential app client presented no secret",
            json!({
                "ClientId": confidential,
                "SubjectToken": access_token,
                "SubjectTokenType": "ACCESS_TOKEN",
            }),
            400,
            "NotAuthorizedException",
            bad_client.to_string(),
        ),
        (
            "a confidential app client presented another secret",
            json!({
                "ClientId": confidential,
                "ClientSecret": WRONG_CLIENT_SECRET,
                "SubjectToken": access_token,
                "SubjectTokenType": "ACCESS_TOKEN",
            }),
            400,
            "NotAuthorizedException",
            bad_client.to_string(),
        ),
        (
            "a delegation that states no type for the actor token it presents",
            json!({
                "ClientId": delegating,
                "SubjectToken": access_token,
                "SubjectTokenType": "ACCESS_TOKEN",
                "ActorToken": access_token,
            }),
            400,
            "InvalidParameterException",
            "Missing required parameter ActorTokenType".to_string(),
        ),
        (
            "an exchange asking for both an audience and a resource server",
            json!({
                "ClientId": impersonating,
                "SubjectToken": access_token,
                "SubjectTokenType": "ACCESS_TOKEN",
                "Audiences": [AUDIENCE],
                "Resources": [RESOURCE],
            }),
            400,
            "InvalidParameterException",
            "You can't request both Audiences and Resources in the same request".to_string(),
        ),
        (
            "a subject token this emulator never issued",
            json!({
                "ClientId": impersonating,
                "SubjectToken": unissued,
                "SubjectTokenType": "ACCESS_TOKEN",
            }),
            400,
            "NotAuthorizedException",
            bad_token.to_string(),
        ),
        (
            "an identity token presented as an access token",
            json!({
                "ClientId": impersonating,
                "SubjectToken": id_token,
                "SubjectTokenType": "ACCESS_TOKEN",
            }),
            400,
            "NotAuthorizedException",
            bad_token.to_string(),
        ),
        (
            "a refresh token presented as an access token",
            json!({
                "ClientId": impersonating,
                "SubjectToken": refresh_token,
                "SubjectTokenType": "ACCESS_TOKEN",
            }),
            400,
            "NotAuthorizedException",
            bad_token.to_string(),
        ),
        (
            "a SAML assertion, which this pool issues none of",
            json!({
                "ClientId": impersonating,
                "SubjectToken": unissued,
                "SubjectTokenType": "SAML2",
                "SubjectTokenProviderName": "Partner",
            }),
            400,
            "NotAuthorizedException",
            bad_token.to_string(),
        ),
        (
            "a delegation whose actor token this emulator never issued",
            json!({
                "ClientId": delegating,
                "SubjectToken": access_token,
                "SubjectTokenType": "ACCESS_TOKEN",
                "ActorToken": unissued,
                "ActorTokenType": "ACCESS_TOKEN",
            }),
            400,
            "NotAuthorizedException",
            bad_token.to_string(),
        ),
    ];

    for (case, body, status, code, message) in rows {
        let (answered_status, payload) = dispatch(&router, EXCHANGE, &body).await;
        assert_eq!(
            (answered_status, error_code(&payload), error_message(&payload)),
            (status, code, message.as_str()),
            "case {case:?}: expected ({status}, {code:?}, {message:?}), got {payload}"
        );
    }
}

/// The token type URI of an OAuth 2.0 access token (RFC 8693 §3, "Token Type
/// Identifiers").
const ACCESS_TOKEN_TYPE_URI: &str = "urn:ietf:params:oauth:token-type:access_token";

/// The token type URI of an OpenID Connect ID Token (RFC 8693 §3).
const ID_TOKEN_TYPE_URI: &str = "urn:ietf:params:oauth:token-type:id_token";

/// One row of the actor table: which token the intermediary presents and which token the
/// exchange is asked for.
#[derive(Clone, Copy, Debug)]
struct ActorCase {
    /// What this row asserts.
    case: &'static str,
    /// The app client the exchange is requested by.
    client: ClientConfiguration,
    /// The `ActorTokenType` the delegation presents the intermediary's token as, beside
    /// the token type URI the `act` claim must then state; `None` for an exchange that
    /// presents no `ActorToken` at all.
    actor: Option<(&'static str, &'static str)>,
    /// The `RequestedTokenType` the exchange asks for, and `None` for a request that asks
    /// for no type at all.
    requested_token_type: Option<&'static str>,
}

/// The `AuthenticationResult` member carrying a token of type `actor_token_type`.
fn token_member_of(actor_token_type: &str) -> &'static str {
    match actor_token_type {
        "ID_TOKEN" => "IdToken",
        _ => "AccessToken",
    }
}

#[tokio::test]
async fn the_act_claim_names_the_actor_token_the_delegation_presented() {
    // "The act claim value is a JSON object and members in the JSON object are claims that
    // identify the actor", and those claims "pertain only to the identity of the current
    // actor" (RFC 8693 §4.1): the acting party is identified by the token presented for
    // it, so the claim states that token's subject, the issuer that vouched for it and the
    // token type URI of the type it was presented as. The rows differ along what the rule
    // generalises over: which token of the intermediary's sign-in is presented, which
    // token the exchange is asked to issue, whether the requesting app client is
    // confidential, and whether an intermediary is named at all.
    let rows: &[ActorCase] = &[
        ActorCase {
            case: "a delegation presenting the intermediary's access token",
            client: DELEGATING_CLIENT,
            actor: Some(("ACCESS_TOKEN", ACCESS_TOKEN_TYPE_URI)),
            requested_token_type: None,
        },
        ActorCase {
            case: "a delegation presenting the intermediary's identity token",
            client: DELEGATING_CLIENT,
            actor: Some(("ID_TOKEN", ID_TOKEN_TYPE_URI)),
            requested_token_type: None,
        },
        ActorCase {
            case: "a delegation that asks for an identity token",
            client: DELEGATING_CLIENT,
            actor: Some(("ACCESS_TOKEN", ACCESS_TOKEN_TYPE_URI)),
            requested_token_type: Some("ID_TOKEN"),
        },
        ActorCase {
            case: "a delegation requested by a confidential app client",
            client: ClientConfiguration {
                confidential: true,
                ..DELEGATING_CLIENT
            },
            actor: Some(("ID_TOKEN", ID_TOKEN_TYPE_URI)),
            requested_token_type: Some("ACCESS_TOKEN"),
        },
        ActorCase {
            case: "an impersonation exchange presenting no actor token",
            client: IMPERSONATING_CLIENT,
            actor: None,
            requested_token_type: None,
        },
    ];

    for row in rows {
        let ActorCase {
            case,
            client,
            actor,
            requested_token_type,
        } = *row;
        let Emulator { engine, router } = emulator();
        let _ = &engine;
        let user_pool_id = pool(&router, "actor-claim-pool").await;
        confirmed_user(&router, &user_pool_id, USER).await;
        let client_id = app_client(&router, &user_pool_id, "actor-claim-client", client).await;
        let subject = sign_in(&router, &client_id, USER, client.confidential).await;

        let mut body = Map::new();
        body.insert("ClientId".to_string(), json!(client_id));
        if client.confidential {
            body.insert("ClientSecret".to_string(), json!(CLIENT_SECRET));
        }
        body.insert(
            "SubjectToken".to_string(),
            json!(token_of(&subject, "AccessToken")),
        );
        body.insert("SubjectTokenType".to_string(), json!("ACCESS_TOKEN"));
        if let Some(requested) = requested_token_type {
            body.insert("RequestedTokenType".to_string(), json!(requested));
        }

        // The `act` claim the issued token must carry, read off the ACTOR TOKEN the
        // delegation presents — the intermediary's own sign-in, a second user of the same
        // pool — rather than off anything this exchange made up.
        let mut expected_act = None;
        if let Some((actor_token_type, expected_token_type_uri)) = actor {
            confirmed_user(&router, &user_pool_id, INTERMEDIARY).await;
            let intermediary = sign_in(&router, &client_id, INTERMEDIARY, client.confidential).await;
            let actor_token = token_of(&intermediary, token_member_of(actor_token_type));
            let actor_claims = claims(case, &actor_token);
            expected_act = Some(json!({
                "sub": actor_claims["sub"],
                "iss": actor_claims["iss"],
                "token_type": expected_token_type_uri,
            }));
            body.insert("ActorToken".to_string(), json!(actor_token));
            body.insert("ActorTokenType".to_string(), json!(actor_token_type));
        }

        let answered = ok(&router, EXCHANGE, &Value::Object(body)).await;
        let issued = answered["IssuedToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: an issued token, got {answered}"))
            .to_string();
        let issued_claims = claims(case, &issued);

        assert_eq!(
            issued_claims.get("act"),
            expected_act.as_ref(),
            "case {case:?}: expected the act claim {expected_act:?}, got {issued_claims}"
        );
        // The claim identifies the ACTOR, so it names the intermediary rather than the
        // subject the issued token stands for.
        if let Some(expected) = expected_act.as_ref() {
            assert_ne!(
                expected.get("sub"),
                issued_claims.get("sub"),
                "case {case:?}: the act claim names the intermediary rather than the \
                 subject, got {issued_claims}"
            );
        }
    }
}
