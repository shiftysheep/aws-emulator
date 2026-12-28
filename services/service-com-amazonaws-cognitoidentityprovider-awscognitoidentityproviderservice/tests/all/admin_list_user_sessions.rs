// SPDX-License-Identifier: CC0-1.0

//! `AdminListUserSessions` over the wire, driven exactly as an SDK drives it
//! (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.AdminListUserSessions`),
//! and the pool-wide cap on how many token sessions one user may hold.
//!
//! The rules under test:
//!
//! * an administrator reads the ACTIVE sessions of the user a request NAMES — one element
//!   per live sign-in of that user, across every app client of the pool and no other
//!   user's — served only while the pool tracks sessions server-side, with
//!   `IsCurrentSession` `false` on every element because the request carries no access
//!   token, and nothing written by the read;
//! * a pool that tracks sessions bounds how many a user holds: "When a user reaches this
//!   limit, the next successful authentication automatically evicts that user's least
//!   recently used token session before it creates the new session"
//!   (`UserPoolTokenSessionConfigType.MaxPerUser`), and evicting a session revokes the
//!   tokens that are it, so a refresh of an evicted session is refused.
//!
//! The pools, app clients, users, tokens and sessions are all real: they come from
//! `CreateUserPool`, `CreateUserPoolClient`, `AdminCreateUser`, `AdminSetUserPassword`,
//! `SetUserPoolSessionConfiguration` and `InitiateAuth`. Each table row names the case it
//! asserts and every assertion reports the actual value.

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
/// is 1 and the maximum value is 100. The default is 20"), which a configuration that is
/// not varying the cap carries.
const DEFAULT_MAX_PER_USER: i64 = 20;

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

/// Write the pool's whole session configuration: `tracking` and a cap of `max_per_user`
/// active token sessions per user.
async fn set_session_configuration(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    tracking: &str,
    max_per_user: i64,
) {
    ok(
        router,
        "SetUserPoolSessionConfiguration",
        &json!({
            "UserPoolId": user_pool_id,
            "UserSessionTracking": tracking,
            "TokenSession": { "MaxPerUser": max_per_user },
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

/// Refresh the sign-in that issued `refresh_token`, returning the call's status and body.
async fn refresh(
    router: &MultiServiceRouter,
    client_id: &str,
    refresh_token: &str,
) -> (u16, Value) {
    dispatch(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "REFRESH_TOKEN_AUTH",
            "AuthParameters": { "REFRESH_TOKEN": refresh_token },
        }),
        false,
    )
    .await
}

/// The sessions `AdminListUserSessions` reports for `username`, requiring success.
async fn admin_sessions(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    username: &str,
    case: &str,
) -> Vec<Value> {
    let (status, payload) = dispatch(
        router,
        "AdminListUserSessions",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
        true,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AdminListUserSessions must succeed, got {status} with {payload}"
    );
    payload["Sessions"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the listing must carry Sessions, got {payload}"))
        .clone()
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

/// The id of the session the access token `access_token` belongs to, read through the
/// self-service listing's `IsCurrentSession`.
async fn own_session_id(router: &MultiServiceRouter, access_token: &str, case: &str) -> String {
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
    let current: Vec<&Value> = payload["Sessions"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the listing must carry Sessions, got {payload}"))
        .iter()
        .filter(|session| session["IsCurrentSession"].as_bool() == Some(true))
        .collect();
    assert_eq!(
        current.len(),
        1,
        "case {case:?}: expected the caller's own session to be the current one, got {current:?}"
    );
    current[0]["SessionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the current session must carry an id"))
        .to_string()
}

/// RULE: a tracked pool reports one session per ACTIVE sign-in of the user the request
/// NAMES — across every app client of the pool and no other user's — with
/// `IsCurrentSession` `false` on every element, and the read changes nothing.
#[tokio::test]
async fn the_admin_listing_reports_every_active_sign_in_of_the_named_user() {
    let router = emulator();
    let fixture = fixture(&router, "admin-sessions", 2, &["ada", "grace"]).await;
    set_session_configuration(
        &router,
        &fixture.user_pool_id,
        "ENABLED",
        DEFAULT_MAX_PER_USER,
    )
    .await;

    // (case, the app client the sign-in was made through)
    let rows: &[(&str, usize)] = &[
        ("the first sign-in, on one app client", 0),
        ("a second sign-in on that same app client", 0),
        ("a sign-in on another app client of the pool", 1),
    ];
    let mut signed_in: Vec<(&str, String, String)> = Vec::new();
    for (case, client_index) in rows {
        let client_id = fixture.client_ids[*client_index].clone();
        let token = sign_in(&router, &client_id, "ada").await["AccessToken"]
            .as_str()
            .expect("an access token")
            .to_string();
        signed_in.push((case, client_id, token));
    }
    // Another user of the same pool, whose sessions belong to its own listing.
    sign_in(&router, &fixture.client_ids[0], "grace").await;

    let sessions = admin_sessions(&router, &fixture.user_pool_id, "ada", "every sign-in").await;
    assert_eq!(
        sessions.len(),
        rows.len(),
        "case {:?}: expected one element per sign-in of the named user, got {:?}",
        "every sign-in",
        session_ids(&sessions)
    );
    let ids: BTreeSet<String> = session_ids(&sessions).into_iter().collect();
    assert_eq!(
        ids.len(),
        sessions.len(),
        "expected one id per session, got {ids:?}"
    );
    for session in &sessions {
        let id = session["SessionId"].as_str().unwrap_or("<no SessionId>");
        assert!(
            is_token_session_id(id),
            "expected a token session id of the modelled form, got {id:?}"
        );
        assert_eq!(
            session["SessionType"].as_str(),
            Some("TOKEN"),
            "expected a token session, got {session}"
        );
        assert!(
            session["CreateDate"].is_number() && session["LastActiveDate"].is_number(),
            "expected both instants of the session, got {session}"
        );
        // "This value is always false for the AdminListUserSessions operation, which
        // doesn't take an access token" (`SessionDescriptionType.IsCurrentSession`).
        assert_eq!(
            session["IsCurrentSession"].as_bool(),
            Some(false),
            "expected no element to report itself as the current session, got {session}"
        );
    }

    // Each element names the app client its own sign-in was made through, and the
    // administrator's listing reports exactly the sessions the user's own listing does:
    // both read one store.
    let clients: BTreeSet<String> = sessions
        .iter()
        .filter_map(|session| session["ClientId"].as_str().map(str::to_string))
        .collect();
    let used: BTreeSet<String> = signed_in
        .iter()
        .map(|(_case, client_id, _token)| client_id.clone())
        .collect();
    assert_eq!(
        clients, used,
        "expected the app clients the sign-ins were made through, got {clients:?}"
    );
    for (case, _client_id, token) in &signed_in {
        let own = own_session_id(&router, token, case).await;
        assert!(
            ids.contains(&own),
            "case {case:?}: expected the administrator's listing to hold that sign-in's own session {own:?}, got {ids:?}"
        );
    }

    // A second read answers the same sessions: nothing was written by the first.
    let again = admin_sessions(&router, &fixture.user_pool_id, "ada", "a second read").await;
    assert_eq!(
        session_ids(&again),
        session_ids(&sessions),
        "expected the same sessions on a second read, got {:?}",
        session_ids(&again)
    );

    // The other user's listing is its own, sharing no session with the first user's.
    let others = admin_sessions(&router, &fixture.user_pool_id, "grace", "another user").await;
    let other_ids: BTreeSet<String> = session_ids(&others).into_iter().collect();
    assert_eq!(
        others.len(),
        1,
        "expected the other user's own single sign-in, got {other_ids:?}"
    );
    assert!(
        other_ids.is_disjoint(&ids),
        "expected the two users' sessions to be disjoint, got {other_ids:?} and {ids:?}"
    );
}

/// RULE: a pool serves a session listing only while server-side session tracking is turned
/// on for it; with tracking off the listing is refused with 400
/// `OperationNotEnabledException` rather than answered with an empty list.
///
/// The rows span what the rule generalises over: a pool no configuration has reached
/// (which tracks nothing by default), one configured to track, one configured not to, and
/// one whose tracking was turned on again — the same pool and user throughout, so only the
/// configuration differs.
#[tokio::test]
async fn the_admin_listing_is_served_only_while_the_pool_tracks_sessions() {
    let router = emulator();
    let fixture = fixture(&router, "admin-tracking", 1, &["ada"]).await;
    sign_in(&router, &fixture.client_ids[0], "ada").await;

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
            set_session_configuration(
                &router,
                &fixture.user_pool_id,
                tracking,
                DEFAULT_MAX_PER_USER,
            )
            .await;
        }
        let (status, payload) = dispatch(
            &router,
            "AdminListUserSessions",
            &json!({ "UserPoolId": fixture.user_pool_id, "Username": "ada" }),
            true,
        )
        .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the listing to be served, got {status} with {payload}"
            );
            assert_eq!(
                payload["Sessions"].as_array().map(Vec::len),
                Some(1),
                "case {case:?}: expected the user's one sign-in, got {payload}"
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

/// RULE: the administrative listing refuses what it cannot resolve — a pool this service
/// does not hold, a username no user of the pool answers to, and a `NextToken` the listing
/// never minted — each naming the error class its own kind earns, over the one HTTP status
/// this endpoint answers every refusal of a caller with (`error_wire`).
#[tokio::test]
async fn the_admin_listing_refuses_what_it_cannot_resolve() {
    let router = emulator();
    let fixture = fixture(&router, "admin-refusals", 1, &["ada"]).await;
    set_session_configuration(
        &router,
        &fixture.user_pool_id,
        "ENABLED",
        DEFAULT_MAX_PER_USER,
    )
    .await;
    sign_in(&router, &fixture.client_ids[0], "ada").await;

    let absent_pool = "us-east-1_absentpool";
    // (case, the request, the status, error code and sentence it earns)
    let rows: &[(&str, Value, u16, &str, String)] = &[
        (
            "a pool this service does not hold",
            json!({ "UserPoolId": absent_pool, "Username": "ada" }),
            400,
            "ResourceNotFoundException",
            format!("User pool {absent_pool} does not exist."),
        ),
        (
            "a username no user of the pool answers to",
            json!({ "UserPoolId": fixture.user_pool_id, "Username": "nobody" }),
            400,
            "UserNotFoundException",
            "User does not exist.".to_string(),
        ),
        (
            "a pagination token this listing never minted",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": "ada",
                "NextToken": "bm90LWEtcGFnZS10b2tlbg",
            }),
            400,
            "InvalidParameterException",
            "NextToken was invalid. Only include a token that was returned in a prior response."
                .to_string(),
        ),
    ];
    for (case, body, status, code, message) in rows {
        let (answered, payload) = dispatch(&router, "AdminListUserSessions", body, true).await;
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
            message.as_str(),
            "case {case:?}: expected that refusal's sentence, got {payload}"
        );
    }
}

/// RULE: "When a user reaches this limit, the next successful authentication automatically
/// evicts that user's least recently used token session before it creates the new session"
/// (`UserPoolTokenSessionConfigType.MaxPerUser`) — so a user holding the cap keeps exactly
/// the cap after one more sign-in, the sign-in evicted is the one the user has held
/// longest without activity, and the evicted session's refresh token no longer refreshes
/// anything.
///
/// The rows span the cap values the member's documented range admits at its low end
/// ("The minimum value is 1 and the maximum value is 100"), each on a user of its own
/// since the cap bounds one user's sessions.
#[tokio::test]
async fn a_sign_in_past_the_cap_evicts_the_least_recently_used_session() {
    let router = emulator();
    let fixture = fixture(&router, "admin-cap", 1, &["one", "two", "three"]).await;
    let client_id = fixture.client_ids[0].clone();

    // (case, the user, the cap configured for the pool)
    let rows: &[(&str, &str, i64)] = &[
        ("a cap of one session", "one", 1),
        ("a cap of two sessions", "two", 2),
        ("a cap of three sessions", "three", 3),
    ];
    for (case, username, cap) in rows {
        set_session_configuration(&router, &fixture.user_pool_id, "ENABLED", *cap).await;
        // One sign-in past the cap, each identified by the session its own tokens belong
        // to while it is still live.
        let mut established: Vec<(String, String)> = Vec::new();
        for _ in 0..=*cap {
            let result = sign_in(&router, &client_id, username).await;
            let access_token = result["AccessToken"].as_str().expect("an access token");
            let refresh_token = result["RefreshToken"]
                .as_str()
                .expect("a refresh token")
                .to_string();
            let session = own_session_id(&router, access_token, case).await;
            established.push((session, refresh_token));
        }

        let held: BTreeSet<String> =
            session_ids(&admin_sessions(&router, &fixture.user_pool_id, username, case).await)
                .into_iter()
                .collect();
        let kept: BTreeSet<String> = established
            .iter()
            .skip(1)
            .map(|(session, _refresh_token)| session.clone())
            .collect();
        assert_eq!(
            held, kept,
            "case {case:?}: expected the {cap} most recent sign-ins and no more, got {held:?}"
        );

        // The evicted session is gone because the tokens that ARE it were revoked, so its
        // refresh token refreshes nothing.
        let (status, payload) = refresh(&router, &client_id, &established[0].1).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the evicted session's refresh to be refused, got {status} with {payload}"
        );
        assert_eq!(
            error_code(&payload),
            "NotAuthorizedException",
            "case {case:?}: expected the revoked-token refusal, got {payload}"
        );
        assert_eq!(
            error_message(&payload),
            "Refresh Token has been revoked",
            "case {case:?}: expected that refusal's sentence, got {payload}"
        );
    }
}

/// RULE: the session evicted at the cap is the LEAST RECENTLY USED one, which a refresh
/// moves — so a session refreshed after a newer one was established outlives it — and a
/// pool that tracks no sessions evicts none at all, whatever its cap says.
#[tokio::test]
async fn activity_decides_which_session_the_cap_evicts() {
    let router = emulator();
    let fixture = fixture(&router, "admin-lru", 1, &["ada", "grace"]).await;
    let client_id = fixture.client_ids[0].clone();

    // A pool that tracks nothing holds its session configuration dormant: a user may
    // sign in past the cap and keep every session, which the listing shows once tracking
    // is turned on.
    set_session_configuration(&router, &fixture.user_pool_id, "DISABLED", 1).await;
    for _ in 0..2 {
        sign_in(&router, &client_id, "grace").await;
    }
    set_session_configuration(&router, &fixture.user_pool_id, "ENABLED", 2).await;
    let dormant = admin_sessions(
        &router,
        &fixture.user_pool_id,
        "grace",
        "a pool that tracked no sessions",
    )
    .await;
    assert_eq!(
        dormant.len(),
        2,
        "expected an untracked pool to have evicted nothing, got {:?}",
        session_ids(&dormant)
    );

    // Two sign-ins, then a refresh of the FIRST, which makes the second the one held
    // longest without activity; the next sign-in is the one that evicts it.
    let first = sign_in(&router, &client_id, "ada").await;
    let first_session = own_session_id(
        &router,
        first["AccessToken"].as_str().expect("an access token"),
        "the refreshed sign-in",
    )
    .await;
    let second = sign_in(&router, &client_id, "ada").await;
    let second_session = own_session_id(
        &router,
        second["AccessToken"].as_str().expect("an access token"),
        "the sign-in left idle",
    )
    .await;
    let (status, payload) = refresh(
        &router,
        &client_id,
        first["RefreshToken"].as_str().expect("a refresh token"),
    )
    .await;
    assert_eq!(
        status, 200,
        "refreshing the first sign-in must succeed, got {status} with {payload}"
    );
    let third = sign_in(&router, &client_id, "ada").await;
    let third_session = own_session_id(
        &router,
        third["AccessToken"].as_str().expect("an access token"),
        "the sign-in that evicts",
    )
    .await;

    let held: BTreeSet<String> = session_ids(
        &admin_sessions(
            &router,
            &fixture.user_pool_id,
            "ada",
            "a refreshed session outliving an idle one",
        )
        .await,
    )
    .into_iter()
    .collect();
    let expected: BTreeSet<String> = [first_session.clone(), third_session.clone()]
        .into_iter()
        .collect();
    assert_eq!(
        held, expected,
        "expected the refreshed and the newest session to be kept and {second_session:?} evicted, got {held:?}"
    );
}
