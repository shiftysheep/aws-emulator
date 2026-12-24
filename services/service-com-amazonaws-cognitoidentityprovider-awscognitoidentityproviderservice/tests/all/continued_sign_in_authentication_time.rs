// SPDX-License-Identifier: CC0-1.0

//! What a token minted for a sign-in that ALREADY happened states as its authentication
//! time, over the wire (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE: `auth_time` is "time when the End-User authentication occurred" (OpenID Connect
//! Core 1.0 §2), so a generation of tokens that CONTINUES a sign-in instead of performing
//! one states the instant THAT sign-in authenticated the user, and only the per-token
//! claims (`jti`, `iat`, `exp`) belong to the new generation. A refresh is such a
//! continuation: it "[r]eceive[s] new ID and access tokens when you pass a `REFRESH_TOKEN`
//! parameter with a valid refresh token as the value"
//! (`smithy_query(query="doc",shape="InitiateAuthRequest",member="AuthFlow")`), which
//! authenticates nobody — so a relying party that reads the claim to decide how long ago
//! the user authenticated gets the sign-in's own instant however often the session has been
//! refreshed since. Beside it, a continuation keeps the session's other identity claims:
//! `sub`, `aud`, `cognito:username` and `origin_jti`.
//!
//! The rows span what the rule generalises over, so no row is the rule: the SURFACE the
//! session is continued through (the self-service refresh flow under both its spellings,
//! the administrative one, and `GetTokensFromRefreshToken` on a client that rotates its
//! refresh tokens and on one that does not), the TOKEN KIND the claim is read off (the
//! identity token and the access token beside it), and HOW LONG before the continuation the
//! sign-in authenticated (seconds to days). A sign-in's own tokens, and a second sign-in
//! made beside a live session, state their own instant — the contrast the last test asserts.
//!
//! How long ago each row's sign-in authenticated is recorded against the stored tokens of
//! that sign-in rather than waited for: the suite reads no wall clock and sleeps for
//! nothing.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

use crate::error_wire::ok;
use crate::group_role_claims::claims_of;

/// The password every user of this suite holds, inside a default pool's policy.
const PASSWORD: &str = "Str0ng-Passw0rd!";

/// The claim under test.
const AUTH_TIME: &str = "auth_time";

/// The identity claims of a session, which every token minted for it carries unchanged.
const SESSION_CLAIMS: [&str; 4] = ["sub", "aud", "cognito:username", "origin_jti"];

/// One emulator with just this service mounted, beside the engine holding its state —
/// which is where a sign-in's recorded authentication is back-dated.
fn router_and_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.set_request_authentication(false);
    (router, engine)
}

/// The whole seconds since the epoch `time` falls on, which is how a token states an
/// instant (the `NumericDate` of RFC 7519 §2).
fn epoch_seconds(time: SystemTime) -> i64 {
    i64::try_from(
        time.duration_since(UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_secs(),
    )
    .expect("an instant inside the representable range")
}

/// The numeric claim `name` of `token`, which a token this emulator minted carries.
fn numeric_claim(case: &str, token: &str, name: &str) -> i64 {
    let claims = claims_of(token);
    claims.get(name).and_then(Value::as_i64).unwrap_or_else(|| {
        panic!("case {case:?}: expected a numeric {name} claim, got {claims}")
    })
}

/// The text claim `name` of `token`, which a token this emulator minted carries.
fn text_claim(case: &str, token: &str, name: &str) -> String {
    let claims = claims_of(token);
    claims
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {name} claim, got {claims}"))
        .to_string()
}

/// The named token of an `AuthenticationResult`, which the generation must have minted.
fn minted(case: &str, result: &Value, member: &str) -> String {
    result[member]
        .as_str()
        .filter(|token| !token.is_empty())
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member}, got {result}"))
        .to_string()
}

/// A created pool and one of its app clients.
struct Fixture {
    user_pool_id: String,
    client_id: String,
}

/// Create a pool, one app client and the confirmed user `username` holding [`PASSWORD`].
///
/// A client that ROTATES its refresh tokens carries no `ALLOW_REFRESH_TOKEN_AUTH`: the
/// rotation replaces that flow, so a create naming both is refused.
async fn fixture(
    router: &MultiServiceRouter,
    pool_name: &str,
    username: &str,
    rotates: bool,
) -> Fixture {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": pool_name })).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("the create mints a pool id, got {created}"))
        .to_string();

    let mut flows = vec!["ALLOW_USER_PASSWORD_AUTH", "ALLOW_ADMIN_USER_PASSWORD_AUTH"];
    if !rotates {
        flows.push("ALLOW_REFRESH_TOKEN_AUTH");
    }
    let mut client_body = Map::new();
    client_body.insert("UserPoolId".to_string(), json!(user_pool_id));
    client_body.insert("ClientName".to_string(), json!("auth-time-client"));
    client_body.insert("ExplicitAuthFlows".to_string(), json!(flows));
    if rotates {
        client_body.insert(
            "RefreshTokenRotation".to_string(),
            json!({ "Feature": "ENABLED", "RetryGracePeriodSeconds": 0 }),
        );
    }
    let client = ok(router, "CreateUserPoolClient", &Value::Object(client_body)).await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create mints a client id, got {client}"))
        .to_string();

    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": username,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": username,
            "Password": PASSWORD,
            "Permanent": true,
        }),
    )
    .await;

    Fixture {
        user_pool_id,
        client_id,
    }
}

/// Sign `username` in with its password, which performs an authentication and establishes
/// a session, and answer the `AuthenticationResult`.
async fn sign_in(router: &MultiServiceRouter, fixture: &Fixture, username: &str) -> Value {
    let payload = ok(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": &fixture.client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": PASSWORD },
        }),
    )
    .await;
    payload["AuthenticationResult"].clone()
}

/// Record the sign-in `result` belongs to as having authenticated the user `ago` before it
/// was minted, which is what a session signed in that long ago holds, and answer the
/// instant now recorded.
///
/// Written against the stored tokens of that sign-in so the suite proves the claim's SOURCE
/// without waiting for a clock: every token of the session records the authentication it
/// came from.
fn authenticated_ago(
    case: &str,
    engine: &engine::InMemoryEngine,
    result: &Value,
    ago: Duration,
) -> SystemTime {
    let state = state::service_state(engine).expect("this service's state");
    let mut guard = state.lock();
    let mut recorded: Option<SystemTime> = None;
    for member in ["AccessToken", "IdToken", "RefreshToken"] {
        let token = minted(case, result, member);
        let record = guard
            .issued_tokens
            .get_mut(&token)
            .unwrap_or_else(|| panic!("case {case:?}: the sign-in's {member} is recorded"));
        let authenticated_at = record.issued_at - ago;
        record.authenticated_at = authenticated_at;
        recorded = Some(authenticated_at);
    }
    recorded.unwrap_or_else(|| panic!("case {case:?}: the sign-in minted a triple"))
}

/// Which surface a row continues the session through.
#[derive(Debug, Clone, Copy)]
enum Through {
    /// `InitiateAuth` with the named `AuthFlow`, which is the refresh flow under one of its
    /// two spellings.
    SelfService(&'static str),
    /// `AdminInitiateAuth` with `REFRESH_TOKEN_AUTH`, the administrative refresh.
    Administrative,
    /// `GetTokensFromRefreshToken`, the operation a rotating app client renews through;
    /// `rotates` is whether this row's client rotates its refresh tokens.
    RefreshTokenExchange { rotates: bool },
}

impl Through {
    /// Whether this row's app client rotates its refresh tokens.
    fn rotates(self) -> bool {
        matches!(self, Self::RefreshTokenExchange { rotates: true })
    }
}

/// Continue the session the refresh token `refresh_token` belongs to through `through`, and
/// answer the `AuthenticationResult` it mints.
async fn continue_session(
    router: &MultiServiceRouter,
    fixture: &Fixture,
    through: Through,
    refresh_token: &str,
) -> Value {
    let payload = match through {
        Through::SelfService(flow) => {
            ok(
                router,
                "InitiateAuth",
                &json!({
                    "ClientId": &fixture.client_id,
                    "AuthFlow": flow,
                    "AuthParameters": { "REFRESH_TOKEN": refresh_token },
                }),
            )
            .await
        }
        Through::Administrative => {
            ok(
                router,
                "AdminInitiateAuth",
                &json!({
                    "UserPoolId": &fixture.user_pool_id,
                    "ClientId": &fixture.client_id,
                    "AuthFlow": "REFRESH_TOKEN_AUTH",
                    "AuthParameters": { "REFRESH_TOKEN": refresh_token },
                }),
            )
            .await
        }
        Through::RefreshTokenExchange { .. } => {
            ok(
                router,
                "GetTokensFromRefreshToken",
                &json!({
                    "ClientId": &fixture.client_id,
                    "RefreshToken": refresh_token,
                }),
            )
            .await
        }
    };
    payload["AuthenticationResult"].clone()
}

/// Assert that the tokens `continued` minted state `authenticated_at` as the instant the
/// user authenticated, keep the session claims of `sign_in`, and carry per-token claims of
/// their own.
fn states_the_sign_ins_authentication_time(
    case: &str,
    sign_in: &Value,
    continued: &Value,
    authenticated_at: SystemTime,
) {
    let expected = epoch_seconds(authenticated_at);
    let signed_in_id = minted(case, sign_in, "IdToken");
    // Both tokens of the continuation state the authentication, and both state the one the
    // sign-in performed.
    for member in ["IdToken", "AccessToken"] {
        let token = minted(case, continued, member);
        let stated = numeric_claim(case, &token, AUTH_TIME);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the {member}'s {AUTH_TIME} to be the sign-in's \
             {expected}, got {stated}"
        );
        // The per-token claims are the new generation's own: it was minted after the
        // authentication it states, and it expires later still.
        let issued_at = numeric_claim(case, &token, "iat");
        assert!(
            issued_at > stated,
            "case {case:?}: expected the {member} to be issued after the authentication at \
             {stated}, got iat {issued_at}"
        );
        let expires_at = numeric_claim(case, &token, "exp");
        assert!(
            expires_at > issued_at,
            "case {case:?}: expected the {member} to expire after it was issued at \
             {issued_at}, got exp {expires_at}"
        );
    }

    let continued_id = minted(case, continued, "IdToken");
    for claim in SESSION_CLAIMS {
        let kept = text_claim(case, &continued_id, claim);
        let established = text_claim(case, &signed_in_id, claim);
        assert_eq!(
            kept, established,
            "case {case:?}: expected the continued identity token to keep the session's \
             {claim} {established:?}, got {kept:?}"
        );
    }
    let minted_jti = text_claim(case, &continued_id, "jti");
    let signed_in_jti = text_claim(case, &signed_in_id, "jti");
    assert_ne!(
        minted_jti, signed_in_jti,
        "case {case:?}: expected the continued identity token to carry a new jti, got \
         {minted_jti:?}"
    );
}

/// One row: the surface the session is continued through, and how long before the
/// continuation the sign-in authenticated.
struct Row {
    case: &'static str,
    through: Through,
    /// How long before the continuation that authentication occurred.
    ago: Duration,
}

/// RULE: every surface that continues a sign-in mints tokens stating the instant that
/// sign-in authenticated the user, whatever the span since.
#[tokio::test]
async fn a_continued_sign_in_states_the_authentication_time_of_the_sign_in_it_continues() {
    let rows: &[Row] = &[
        Row {
            case: "a self-service refresh under REFRESH_TOKEN_AUTH",
            through: Through::SelfService("REFRESH_TOKEN_AUTH"),
            ago: Duration::from_secs(3_600),
        },
        Row {
            case: "a self-service refresh under the REFRESH_TOKEN alias",
            through: Through::SelfService("REFRESH_TOKEN"),
            ago: Duration::from_secs(45),
        },
        Row {
            case: "an administrative refresh",
            through: Through::Administrative,
            ago: Duration::from_secs(9 * 3_600),
        },
        Row {
            case: "a refresh-token exchange on a client that does not rotate",
            through: Through::RefreshTokenExchange { rotates: false },
            ago: Duration::from_secs(2 * 86_400),
        },
        Row {
            case: "a refresh-token exchange that rotates the refresh token out",
            through: Through::RefreshTokenExchange { rotates: true },
            ago: Duration::from_secs(5 * 3_600),
        },
    ];

    let (router, engine) = router_and_engine();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let username = format!("signed-in-{index}");
        let fixture = fixture(
            &router,
            &format!("auth-time-pool-{index}"),
            &username,
            row.through.rotates(),
        )
        .await;

        let signed_in = sign_in(&router, &fixture, &username).await;
        // A sign-in's own tokens state the authentication it just performed.
        let signed_in_id = minted(case, &signed_in, "IdToken");
        assert_eq!(
            numeric_claim(case, &signed_in_id, AUTH_TIME),
            numeric_claim(case, &signed_in_id, "iat"),
            "case {case:?}: expected the sign-in's own token to state the authentication it \
             performed, got {}",
            claims_of(&signed_in_id)
        );

        let authenticated_at = authenticated_ago(case, &engine, &signed_in, row.ago);
        let refresh_token = minted(case, &signed_in, "RefreshToken");
        let continued = continue_session(&router, &fixture, row.through, &refresh_token).await;
        states_the_sign_ins_authentication_time(case, &signed_in, &continued, authenticated_at);
    }
}

/// RULE, over a session continued TWICE: every later generation still states the one
/// authentication, including one made from a refresh token a rotation minted — the rotated
/// credential belongs to the same sign-in, so it carries that sign-in's authentication time
/// on to the tokens it refreshes.
#[tokio::test]
async fn a_rotated_refresh_token_carries_the_sign_ins_authentication_time_on() {
    let case = "a session refreshed twice across a rotation";
    let (router, engine) = router_and_engine();
    let fixture = fixture(&router, "rotating-auth-time-pool", "alice", true).await;

    let signed_in = sign_in(&router, &fixture, "alice").await;
    let authenticated_at = authenticated_ago(
        case,
        &engine,
        &signed_in,
        // A session signed in well before either refresh.
        Duration::from_secs(4 * 3_600),
    );

    let first_refresh = minted(case, &signed_in, "RefreshToken");
    let rotated = continue_session(
        &router,
        &fixture,
        Through::RefreshTokenExchange { rotates: true },
        &first_refresh,
    )
    .await;
    states_the_sign_ins_authentication_time(case, &signed_in, &rotated, authenticated_at);

    // The rotation minted a NEW refresh credential of the same sign-in, and refreshing with
    // it states that sign-in's authentication time too.
    let rotated_refresh = minted(case, &rotated, "RefreshToken");
    assert_ne!(
        rotated_refresh, first_refresh,
        "case {case:?}: expected the rotation to mint a new refresh token"
    );
    let refreshed_again = continue_session(
        &router,
        &fixture,
        Through::RefreshTokenExchange { rotates: true },
        &rotated_refresh,
    )
    .await;
    states_the_sign_ins_authentication_time(
        case,
        &signed_in,
        &refreshed_again,
        authenticated_at,
    );
}

/// RULE, the other way round: a NEW authentication states its own instant. A second sign-in
/// made while a long-standing session is live does not inherit that session's authentication
/// time, and opens a session of its own.
#[tokio::test]
async fn a_new_sign_in_states_its_own_authentication_time() {
    let case = "a second sign-in beside a long-standing session";
    let (router, engine) = router_and_engine();
    let fixture = fixture(&router, "fresh-authentication-pool", "alice", false).await;

    let older = sign_in(&router, &fixture, "alice").await;
    let older_authenticated_at =
        authenticated_ago(case, &engine, &older, Duration::from_secs(7 * 86_400));

    let fresh = sign_in(&router, &fixture, "alice").await;
    let fresh_id = minted(case, &fresh, "IdToken");
    let stated = numeric_claim(case, &fresh_id, AUTH_TIME);
    assert_eq!(
        stated,
        numeric_claim(case, &fresh_id, "iat"),
        "case {case:?}: expected the new sign-in to state the authentication it performed, \
         got {}",
        claims_of(&fresh_id)
    );
    let inherited = epoch_seconds(older_authenticated_at);
    assert_ne!(
        stated, inherited,
        "case {case:?}: expected the new sign-in not to inherit the older session's \
         authentication time {inherited}, got {stated}"
    );
    let older_id = minted(case, &older, "IdToken");
    assert_ne!(
        text_claim(case, &fresh_id, "origin_jti"),
        text_claim(case, &older_id, "origin_jti"),
        "case {case:?}: expected the new sign-in to open a session of its own, got {}",
        claims_of(&fresh_id)
    );
}
