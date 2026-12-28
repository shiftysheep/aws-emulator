// SPDX-License-Identifier: CC0-1.0

//! `ListUserSessions` over the wire, driven exactly as an SDK drives it
//! (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.ListUserSessions`).
//!
//! The rule under test: a user pool reports a signed-in user's ACTIVE sessions only
//! while server-side session tracking is turned on for that pool, and the sessions it
//! reports are the sign-in lineages of the tokens the pool still holds for that user —
//! one element per sign-in, across every app client, with the element the calling access
//! token belongs to the only one that reports `IsCurrentSession` — while a sign-in whose
//! tokens have been revoked is no session at all. A pool that does not track sessions
//! refuses the listing (400 `OperationNotEnabledException`) rather than answering an empty
//! list, a `NextToken` this listing never minted names no page (400
//! `InvalidParameterException`), a value that names no signed-in user is refused (400
//! `NotAuthorizedException`), and the read changes nothing a later caller sees.
//!
//! The pools, app clients, users, access tokens and sessions are all real: they come from
//! `CreateUserPool`, `CreateUserPoolClient`, `AdminCreateUser`, `AdminSetUserPassword`,
//! `SetUserPoolSessionConfiguration`, `InitiateAuth` and `RevokeToken`. Each table row
//! names the case it asserts and every assertion reports the actual value.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes an administrative call to this
/// service. The signature is never checked here: the suite turns request authentication
/// off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// This service's regional endpoint host, which a signed call is addressed to.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// The emulator's own endpoint: an address, so an unsigned request addressed to it names
/// no service in its `Host` header and `X-Amz-Target` is the only routing signal left.
const EMULATOR_HOST: &str = "127.0.0.1:9297";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// `UserPoolTokenSessionConfigType.MaxPerUser`'s documented default ("The minimum value
/// is 1 and the maximum value is 100. The default is 20"), which every configuration this
/// suite writes carries: the suite varies the TRACKING flag, not this bound.
const MAX_PER_USER: i64 = 20;

/// One emulator with just this service mounted.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.set_request_authentication(false);
    router
}

/// Dispatch `operation` with `body` and return its status and JSON response body. A
/// `signed` call carries a credential scope, as the SDK sends every administrative
/// operation; an unsigned one is addressed to the emulator's own address, which is how a
/// signed-in user's client calls the self-service operations the model marks
/// `@optionalAuth`.
async fn dispatch(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
    signed: bool,
) -> (u16, Value) {
    let host = if signed { ENDPOINT_HOST } else { EMULATOR_HOST };
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        );
    if signed {
        request = request.header("authorization", AUTHORIZATION);
    }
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

/// Call the signed `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = dispatch(router, operation, body, true).await;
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

/// A pool and the app clients of it this suite signs users in through.
struct Fixture {
    user_pool_id: String,
    client_ids: Vec<String>,
}

/// Build the pool named after `name` with `clients` app clients, and one confirmed user
/// per entry of `usernames`.
async fn fixture(
    router: &MultiServiceRouter,
    name: &str,
    clients: usize,
    usernames: &[&str],
) -> Fixture {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({ "PoolName": format!("{name}-pool") }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let mut client_ids = Vec::new();
    for index in 0..clients {
        let created = ok(
            router,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientName": format!("{name}-client-{index}"),
                "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            }),
        )
        .await;
        client_ids.push(
            created["UserPoolClient"]["ClientId"]
                .as_str()
                .expect("a minted client id")
                .to_string(),
        );
    }
    for username in usernames {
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
    Fixture {
        user_pool_id,
        client_ids,
    }
}

/// Turn the pool's server-side session tracking to `tracking`.
async fn set_tracking(router: &MultiServiceRouter, user_pool_id: &str, tracking: &str) {
    ok(
        router,
        "SetUserPoolSessionConfiguration",
        &json!({
            "UserPoolId": user_pool_id,
            "UserSessionTracking": tracking,
            "TokenSession": { "MaxPerUser": MAX_PER_USER },
        }),
    )
    .await;
}

/// Sign `username` in through an unsigned `InitiateAuth` and return that sign-in's
/// `AuthenticationResult`.
async fn sign_in(router: &MultiServiceRouter, client_id: &str, username: &str) -> Value {
    let (status, payload) = dispatch(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
        }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "signing {username} in must succeed, got {status} with {payload}"
    );
    payload["AuthenticationResult"].clone()
}

/// List the sessions of the user `access_token` names, requiring success, and return the
/// `Sessions` element list.
async fn list_sessions(router: &MultiServiceRouter, access_token: &str, case: &str) -> Vec<Value> {
    let (status, payload) = dispatch(
        router,
        "ListUserSessions",
        &json!({ "AccessToken": access_token }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListUserSessions must succeed, got {status} with {payload}"
    );
    payload["Sessions"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the listing must carry Sessions, got {payload}"))
        .clone()
}

/// Whether `id` has the form `SessionIdType` fixes for a TOKEN session:
/// `^(tkn|sso)[a-z0-9]{25}$` with the token prefix
/// (`smithy_query(query="shape",shape="SessionIdType")`).
fn is_token_session_id(id: &str) -> bool {
    id.strip_prefix("tkn").is_some_and(|body| {
        body.len() == 25
            && body
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    })
}

/// The `SessionId` of each element, in the order the listing served them.
fn session_ids(sessions: &[Value]) -> Vec<String> {
    sessions
        .iter()
        .map(|session| {
            session["SessionId"]
                .as_str()
                .unwrap_or("<no SessionId>")
                .to_string()
        })
        .collect()
}

/// RULE: a pool serves a session listing only while server-side session tracking is turned
/// on for it; with tracking off the listing is refused with 400
/// `OperationNotEnabledException` rather than answered with an empty list.
///
/// The rows span what the rule generalises over: a pool no configuration has reached
/// (which tracks nothing by default), one configured to track, one configured not to, and
/// one whose tracking was turned off again — the same pool, user and live access token
/// throughout, so only the configuration differs.
#[tokio::test]
async fn a_session_listing_is_served_only_while_the_pool_tracks_sessions() {
    let router = emulator();
    let fixture = fixture(&router, "tracking", 1, &["ada"]).await;
    let token = sign_in(&router, &fixture.client_ids[0], "ada").await["AccessToken"]
        .as_str()
        .expect("an access token")
        .to_string();

    // (case, the tracking to configure first — none leaves the pool as created, whether
    // the listing is served)
    let rows: &[(&str, Option<&str>, bool)] = &[
        ("a pool no configuration has reached", None, false),
        ("tracking turned on", Some("ENABLED"), true),
        ("tracking turned off again", Some("DISABLED"), false),
        ("tracking turned on once more", Some("ENABLED"), true),
    ];
    for (case, tracking, served) in rows {
        if let Some(tracking) = tracking {
            set_tracking(&router, &fixture.user_pool_id, tracking).await;
        }
        let (status, payload) = dispatch(
            &router,
            "ListUserSessions",
            &json!({ "AccessToken": token }),
            false,
        )
        .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the listing to be served, got {status} with {payload}"
            );
            let sessions = payload["Sessions"].as_array().map(Vec::len);
            assert_eq!(
                sessions,
                Some(1),
                "case {case:?}: expected the caller's one sign-in, got {payload}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the listing to be refused, got {status} with {payload}"
            );
            assert_eq!(
                error_code(&payload),
                "OperationNotEnabledException",
                "case {case:?}: expected the session-tracking refusal, got {payload}"
            );
            assert_eq!(
                error_message(&payload),
                "Session Tracking is not enabled for this pool",
                "case {case:?}: expected that refusal's sentence, got {payload}"
            );
        }
    }
}

/// RULE: a tracked pool reports one session per ACTIVE sign-in of the user the access
/// token names — across every app client of the pool, and no other user's — with the
/// session the calling token belongs to the only element reporting `IsCurrentSession`.
#[tokio::test]
async fn the_listing_reports_every_active_sign_in_of_the_caller() {
    let router = emulator();
    let fixture = fixture(&router, "sessions", 2, &["ada", "grace"]).await;
    set_tracking(&router, &fixture.user_pool_id, "ENABLED").await;

    // (case, the app client the sign-in was made through, the sign-in's access token)
    let mut sign_ins: Vec<(&str, String, String)> = Vec::new();
    for (case, client_index) in [
        ("the first sign-in, on one app client", 0),
        ("a second sign-in on that same app client", 0),
        ("a sign-in on another app client of the pool", 1),
    ] {
        let client_id = fixture.client_ids[client_index].clone();
        let token = sign_in(&router, &client_id, "ada").await["AccessToken"]
            .as_str()
            .expect("an access token")
            .to_string();
        sign_ins.push((case, client_id, token));
    }
    // Another user of the same pool, whose sessions belong to its own listing.
    let other_token = sign_in(&router, &fixture.client_ids[0], "grace").await["AccessToken"]
        .as_str()
        .expect("an access token")
        .to_string();

    for (case, client_id, token) in &sign_ins {
        let sessions = list_sessions(&router, token, case).await;
        assert_eq!(
            sessions.len(),
            sign_ins.len(),
            "case {case:?}: expected one element per sign-in of the caller, got {:?}",
            session_ids(&sessions)
        );

        let ids: BTreeSet<String> = session_ids(&sessions).into_iter().collect();
        assert_eq!(
            ids.len(),
            sessions.len(),
            "case {case:?}: expected one id per session, got {ids:?}"
        );
        for id in &ids {
            assert!(
                is_token_session_id(id),
                "case {case:?}: expected a token session id of the modelled form, got {id:?}"
            );
        }
        for session in &sessions {
            assert_eq!(
                session["SessionType"].as_str(),
                Some("TOKEN"),
                "case {case:?}: expected a token session, got {session}"
            );
            assert!(
                session["CreateDate"].is_number() && session["LastActiveDate"].is_number(),
                "case {case:?}: expected both instants of the session, got {session}"
            );
        }

        // Exactly the calling sign-in's own session reports itself as the current one,
        // and that element names the app client THAT sign-in was made through.
        let current: Vec<&Value> = sessions
            .iter()
            .filter(|session| session["IsCurrentSession"].as_bool() == Some(true))
            .collect();
        assert_eq!(
            current.len(),
            1,
            "case {case:?}: expected exactly one current session, got {current:?}"
        );
        assert_eq!(
            current[0]["ClientId"].as_str(),
            Some(client_id.as_str()),
            "case {case:?}: expected the current session's own app client, got {}",
            current[0]
        );

        // Reading the listing again answers the same sessions: a read changes nothing a
        // later caller sees.
        let again = list_sessions(&router, token, case).await;
        assert_eq!(
            session_ids(&again),
            session_ids(&sessions),
            "case {case:?}: expected the same sessions on a second read, got {:?}",
            session_ids(&again)
        );
    }

    // The other user's listing is its own: one session, sharing no id with the caller's.
    let others = list_sessions(&router, &other_token, "another user of the same pool").await;
    let other_ids: BTreeSet<String> = session_ids(&others).into_iter().collect();
    let own_ids: BTreeSet<String> =
        session_ids(&list_sessions(&router, &sign_ins[0].2, "the caller").await)
            .into_iter()
            .collect();
    assert_eq!(
        others.len(),
        1,
        "expected the other user's own single sign-in, got {other_ids:?}"
    );
    assert!(
        other_ids.is_disjoint(&own_ids),
        "expected the two users' sessions to be disjoint, got {other_ids:?} and {own_ids:?}"
    );
}

/// RULE: only ACTIVE sessions are listed — a sign-in whose tokens have been revoked is no
/// longer one of them, while the user's other sign-ins stay where they are.
#[tokio::test]
async fn a_revoked_sign_in_is_no_longer_an_active_session() {
    let router = emulator();
    let fixture = fixture(&router, "revoked", 1, &["ada"]).await;
    set_tracking(&router, &fixture.user_pool_id, "ENABLED").await;
    let client_id = fixture.client_ids[0].clone();

    let kept = sign_in(&router, &client_id, "ada").await;
    let revoked = sign_in(&router, &client_id, "ada").await;
    let kept_token = kept["AccessToken"].as_str().expect("an access token");
    let before = session_ids(&list_sessions(&router, kept_token, "both sign-ins live").await);
    assert_eq!(
        before.len(),
        2,
        "expected both sign-ins to be listed, got {before:?}"
    );

    let (status, payload) = dispatch(
        &router,
        "RevokeToken",
        &json!({
            "Token": revoked["RefreshToken"].as_str().expect("a refresh token"),
            "ClientId": client_id,
        }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "revoking one sign-in must succeed, got {status} with {payload}"
    );

    let after = session_ids(&list_sessions(&router, kept_token, "one sign-in revoked").await);
    assert_eq!(
        after.len(),
        1,
        "expected only the sign-in that was not revoked, got {after:?}"
    );
    assert!(
        before.contains(&after[0]),
        "expected the surviving session to keep its id, got {after:?} out of {before:?}"
    );
}

/// RULE: the listing refuses what it cannot serve — a `NextToken` it never minted names no
/// page of it, and a value naming no signed-in user authorizes no listing at all.
#[tokio::test]
async fn a_listing_refuses_a_token_it_cannot_resolve() {
    let router = emulator();
    let fixture = fixture(&router, "refusals", 1, &["ada"]).await;
    set_tracking(&router, &fixture.user_pool_id, "ENABLED").await;
    let token = sign_in(&router, &fixture.client_ids[0], "ada").await["AccessToken"]
        .as_str()
        .expect("an access token")
        .to_string();

    // (case, the request, the status, error code and sentence it earns)
    let rows: &[(&str, Value, u16, &str, &str)] = &[
        (
            "a pagination token this listing never minted",
            json!({ "AccessToken": token, "NextToken": "bm90LWEtcGFnZS10b2tlbg" }),
            400,
            "InvalidParameterException",
            "NextToken was invalid. Only include a token that was returned in a prior response.",
        ),
        (
            "a value no sign-in of this service issued",
            json!({ "AccessToken": "not.an.access.token" }),
            400,
            "NotAuthorizedException",
            "Invalid Access Token",
        ),
    ];
    for (case, body, status, code, message) in rows {
        let (answered, payload) = dispatch(&router, "ListUserSessions", body, false).await;
        assert_eq!(
            answered, *status,
            "case {case:?}: expected HTTP {status}, got {answered} with {payload}"
        );
        assert_eq!(
            error_code(&payload),
            *code,
            "case {case:?}: expected {code}, got {payload}"
        );
        assert_eq!(
            error_message(&payload),
            *message,
            "case {case:?}: expected that refusal's sentence, got {payload}"
        );
    }
}
