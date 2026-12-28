// SPDX-License-Identifier: CC0-1.0

//! Switching a pool's server-side session tracking on an ALREADY-CREATED pool, over the
//! wire (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE: the pool-wide session configuration a user pool holds AT THE INSTANT a sign-in
//! mints its tokens is what decides whether those tokens name a token session, so a
//! configuration written by `SetUserPoolSessionConfiguration` — which "performs a full
//! replacement of the pool-level session configuration"
//! (`smithy_query(query="doc",shape="SetUserPoolSessionConfiguration")`) — takes effect
//! for every subsequent authentication of a pool whose app client, users and earlier
//! sign-ins already exist, in either direction and however many times it is switched. A
//! sign-in minted while the pool tracks sessions states that session's id as the `sid`
//! claim of both the access and the identity token, in the form the model fixes for every
//! session id of this service (`SessionIdType`, length 28 and pattern
//! `^(tkn|sso)[a-z0-9]{25}$` from `smithy_query(query="shape",shape="SessionIdType")`,
//! with the token prefix), and that id is the one the session listing reports the calling
//! token's own session under; a sign-in minted while the pool tracks none states no such
//! claim.
//!
//! The rows span what the rule generalises over: the CONFIGURATION in force when the
//! sign-in runs (a pool nothing has configured, tracking turned on, turned off again,
//! turned on once more, and turned off once more), the `TokenSession.MaxPerUser` written
//! beside it (its documented default and each published bound of
//! `MaxSessionsPerUserType`, `@range` 1..100 from
//! `smithy_query(query="shape",shape="UserPoolTokenSessionConfigType")`), and the SURFACE
//! the sign-in is made through (the self-service `InitiateAuth` and the administrative
//! `AdminInitiateAuth`) — so no single row is the rule.
//!
//! Every pool, app client, user, token and session here is real: they come from
//! `CreateUserPool`, `CreateUserPoolClient`, `AdminCreateUser`, `AdminSetUserPassword`,
//! `SetUserPoolSessionConfiguration` and the sign-in operations themselves, and the ids
//! the claims carry are read back through `ListUserSessions`. The harness is the sibling
//! `crate::token_session_id_claim`'s, so both suites drive one fixture.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::auth_event_feedback_refusal_masking::ok_anonymous;
use crate::error_wire::{ok, router};
use crate::group_role_claims::claims_of;
use crate::token_session_id_claim::{
    first_sign_in, is_token_session_id, minted, password_sign_in, pool_as_created, session_of,
    set_session_tracking, stated_session, SignIn, SESSION_TRACKING_DISABLED,
    SESSION_TRACKING_ENABLED,
};

/// The claim a token states the id of the session it belongs to under.
const SESSION_CLAIM: &str = "sid";

/// `UserPoolTokenSessionConfigType.MaxPerUser`'s documented default ("The minimum value
/// is 1 and the maximum value is 100. The default is 20"), and the two published bounds of
/// `MaxSessionsPerUserType` beside it.
const DEFAULT_MAX_PER_USER: i64 = 20;
const MAX_MAX_PER_USER: i64 = 100;
const MIN_MAX_PER_USER: i64 = 1;

/// The `SessionTypeType` value a session of a sign-in's TOKENS is reported under
/// (`smithy_query(query="shape",shape="SessionTypeType")`).
const TOKEN_SESSION_TYPE: &str = "TOKEN";

/// One row: the configuration to put the already-created pool into before the row's
/// sign-ins, and whether a sign-in minted under it names a session.
struct Row {
    case: &'static str,
    /// The `UserSessionTracking` and `TokenSession.MaxPerUser` to write, or `None` to
    /// leave the pool exactly as `CreateUserPool` made it.
    configure: Option<(&'static str, i64)>,
    tracked: bool,
}

/// The `UserSessionTracking` `GetUserPoolSessionConfiguration` reports for `user_pool_id`.
async fn reported_tracking(router: &MultiServiceRouter, user_pool_id: &str) -> String {
    let payload = ok(
        router,
        "GetUserPoolSessionConfiguration",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    payload["UserSessionTracking"]
        .as_str()
        .unwrap_or_else(|| panic!("the pool reports its session tracking, got {payload}"))
        .to_string()
}

/// The one element of `access_token`'s own session listing that reports itself as the
/// session the calling token belongs to, which exactly one element must.
async fn current_session(router: &MultiServiceRouter, access_token: &str, case: &str) -> Value {
    let listed = ok_anonymous(
        router,
        "ListUserSessions",
        &json!({ "AccessToken": access_token }),
    )
    .await;
    let current: Vec<Value> = listed["Sessions"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the listing carries Sessions, got {listed}"))
        .iter()
        .filter(|session| session["IsCurrentSession"].as_bool() == Some(true))
        .cloned()
        .collect();
    assert_eq!(
        current.len(),
        1,
        "case {case:?}: expected exactly one current session, got {current:?}"
    );
    current[0].clone()
}

/// Assert that the sign-in `result`, made through `client_id` on a pool that TRACKS its
/// users' sessions, names the session it opened everywhere that session is observable, and
/// answer that session's id.
async fn tracked_session(
    router: &MultiServiceRouter,
    case: &str,
    client_id: &str,
    result: &Value,
) -> String {
    let access_token = minted(case, result, "AccessToken").to_string();
    let id_token = minted(case, result, "IdToken").to_string();

    let session = session_of(case, "access token", &access_token);
    assert!(
        is_token_session_id(&session),
        "case {case:?}: expected a token session id of the modelled form, got {session:?}"
    );
    let on_id_token = session_of(case, "id token", &id_token);
    assert_eq!(
        on_id_token, session,
        "case {case:?}: expected both tokens of one sign-in to name {session:?}, got \
         {on_id_token:?} on the id token"
    );

    // The claim is the id the session surface reports that very session under, so a client
    // that read it can find its own row in the listing.
    let current = current_session(router, &access_token, case).await;
    assert_eq!(
        current["SessionId"].as_str(),
        Some(session.as_str()),
        "case {case:?}: expected the listing to report the session the claim named, got \
         {current}"
    );
    assert_eq!(
        current["SessionType"].as_str(),
        Some(TOKEN_SESSION_TYPE),
        "case {case:?}: expected a token session, got {current}"
    );
    assert_eq!(
        current["ClientId"].as_str(),
        Some(client_id),
        "case {case:?}: expected the app client the sign-in was made through, got {current}"
    );
    session
}

/// Assert that the sign-in `result`, made while the pool tracks NO session, names none:
/// the claim is absent rather than carrying a value nothing opened.
fn untracked_session(case: &str, result: &Value) {
    for kind in ["AccessToken", "IdToken"] {
        let token = minted(case, result, kind);
        let stated = stated_session(token);
        assert!(
            stated.is_none(),
            "case {case:?}: expected the {kind} to state no {SESSION_CLAIM:?} claim, got \
             {stated:?} among {}",
            claims_of(token)
        );
    }
}

/// RULE: the configuration the pool holds when a sign-in mints its tokens decides whether
/// those tokens name a session, so switching tracking on an already-created pool takes
/// effect for every sign-in after the switch — and switching it off again takes effect the
/// same way.
#[tokio::test]
async fn the_configuration_in_force_at_sign_in_decides_the_session_claim() {
    let rows: &[Row] = &[
        Row {
            case: "the pool exactly as it was created, nothing configured",
            configure: None,
            tracked: false,
        },
        Row {
            case: "tracking turned on for the pool those sign-ins already happened on",
            configure: Some((SESSION_TRACKING_ENABLED, DEFAULT_MAX_PER_USER)),
            tracked: true,
        },
        Row {
            case: "tracking turned off again",
            configure: Some((SESSION_TRACKING_DISABLED, DEFAULT_MAX_PER_USER)),
            tracked: false,
        },
        Row {
            case: "tracking turned on once more, under the largest cap the range admits",
            configure: Some((SESSION_TRACKING_ENABLED, MAX_MAX_PER_USER)),
            tracked: true,
        },
        Row {
            case: "tracking turned off once more, under the smallest cap the range admits",
            configure: Some((SESSION_TRACKING_DISABLED, MIN_MAX_PER_USER)),
            tracked: false,
        },
    ];

    // ONE pool, created and populated before any configuration reaches it: every row
    // differs from the one before it in the configuration alone.
    let router = router();
    let (user_pool_id, client_id) = pool_as_created(&router, "session-tracking-switch").await;
    // The surface each user signs in through, and the user it signs in as. Both users are
    // created by a first sign-in made while the pool is still as it was created, so every
    // row below signs an existing user in.
    let surfaces: &[(&str, SignIn)] = &[
        ("the self-service sign-in", SignIn::SelfService),
        ("the administrative sign-in", SignIn::Administrative),
    ];
    for (index, (surface, sign_in)) in surfaces.iter().enumerate() {
        first_sign_in(
            &router,
            &user_pool_id,
            &client_id,
            &format!("switch-holder-{index}"),
            surface,
            *sign_in,
        )
        .await;
    }

    let mut opened: Vec<String> = Vec::new();
    for row in rows {
        if let Some((tracking, max_per_user)) = row.configure {
            set_session_tracking(&router, &user_pool_id, tracking, max_per_user).await;
            let reported = reported_tracking(&router, &user_pool_id).await;
            assert_eq!(
                reported, tracking,
                "case {:?}: expected the pool to hold the configuration just written, got \
                 {reported:?}",
                row.case
            );
        }

        for (index, (surface, sign_in)) in surfaces.iter().enumerate() {
            let case = format!("{} through {surface}", row.case);
            let result = password_sign_in(
                &router,
                &user_pool_id,
                &client_id,
                &format!("switch-holder-{index}"),
                *sign_in,
            )
            .await;
            if !row.tracked {
                untracked_session(&case, &result);
                continue;
            }
            let session = tracked_session(&router, &case, &client_id, &result).await;
            assert!(
                !opened.contains(&session),
                "case {case:?}: expected a session no earlier sign-in opened, got {session:?} \
                 among {opened:?}"
            );
            opened.push(session);
        }
    }

    assert_eq!(
        opened.len(),
        rows.iter().filter(|row| row.tracked).count() * surfaces.len(),
        "expected one session per sign-in made while the pool tracked them, got {opened:?}"
    );
}

/// RULE: the same configuration is read when a REFRESH mints tokens, and a refresh joins
/// the sign-in it continues rather than opening a session — so after tracking is turned on,
/// a refresh of a sign-in made before the switch names that sign-in's own session, which is
/// the session the listing reports it under.
#[tokio::test]
async fn a_refresh_after_the_switch_names_the_session_its_sign_in_belongs_to() {
    let case = "a sign-in made before tracking was turned on";
    let router = router();
    let (user_pool_id, client_id) = pool_as_created(&router, "session-tracking-refresh").await;
    let username = "refresh-holder";

    // Signed in while the pool tracked nothing: these tokens name no session.
    let before = first_sign_in(
        &router,
        &user_pool_id,
        &client_id,
        username,
        case,
        SignIn::SelfService,
    )
    .await;
    untracked_session(case, &before);
    let refresh_token = minted(case, &before, "RefreshToken").to_string();

    set_session_tracking(
        &router,
        &user_pool_id,
        SESSION_TRACKING_ENABLED,
        DEFAULT_MAX_PER_USER,
    )
    .await;

    // The refresh mints under the configuration in force NOW, and joins the lineage its
    // refresh token names, so it states that sign-in's own session.
    let refreshed = ok_anonymous(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": &client_id,
            "AuthFlow": "REFRESH_TOKEN_AUTH",
            "AuthParameters": { "REFRESH_TOKEN": refresh_token },
        }),
    )
    .await;
    let refreshed = refreshed["AuthenticationResult"].clone();
    let continued = tracked_session(&router, case, &client_id, &refreshed).await;

    // A sign-in made after the switch opens a session of its own, so it names another.
    let fresh_case = "a sign-in made after tracking was turned on";
    let fresh = password_sign_in(
        &router,
        &user_pool_id,
        &client_id,
        username,
        SignIn::SelfService,
    )
    .await;
    let opened = tracked_session(&router, fresh_case, &client_id, &fresh).await;
    assert_ne!(
        opened, continued,
        "case {fresh_case:?}: expected a session of its own, got {continued:?} twice"
    );
}
