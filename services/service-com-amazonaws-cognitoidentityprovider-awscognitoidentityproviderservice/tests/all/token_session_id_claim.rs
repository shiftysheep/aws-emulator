// SPDX-License-Identifier: CC0-1.0

//! The TOKEN SESSION a sign-in opens, as the tokens it mints name it, over the wire
//! (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE: on a user pool that tracks its users' sessions server-side, a sign-in opens a
//! token session and every token it mints states that session's id as the `sid` claim —
//! the id in the form the model fixes for every session-id member of this service
//! (`SessionIdType`, length 28 and pattern `^(tkn|sso)[a-z0-9]{25}$`, from
//! `smithy_query(query="shape",shape="SessionIdType")`, with the token prefix), the same
//! id the session listings report that session under, distinct for distinct sign-ins and
//! unchanged by a refresh of the session — while a pool that tracks no session has none
//! for a token to name.
//!
//! The rows span what the rule generalises over, so no row is the rule: the SURFACE the
//! sign-in was made through (the self-service `InitiateAuth` and the administrative
//! `AdminInitiateAuth`), the CHALLENGE it completed on (none, and the password an
//! administrator-created user chooses through `RespondToAuthChallenge` /
//! `AdminRespondToAuthChallenge`), and whether the pool TRACKS its users' sessions.
//!
//! Every pool, app client, user, token and session here is real: they come from
//! `CreateUserPool`, `CreateUserPoolClient`, `SetUserPoolSessionConfiguration`,
//! `AdminCreateUser`, `AdminSetUserPassword` and the sign-in operations themselves, and
//! the ids the claims carry are read back through `AdminListUserSessions` and
//! `ListUserSessions`.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::auth_event_feedback_refusal_masking::ok_anonymous;
use crate::error_wire::{ok, router};
use crate::group_role_claims::claims_of;

/// The password every user of this suite ends up holding, inside a default pool's policy.
///
/// The harness below (the pool, the user and the sign-in surfaces) is `pub(crate)` so the
/// sibling suite asserting what the ids this rule mints NAME — the revocations of
/// `crate::user_session_revocation` — drives this one rather than a second copy of it.
pub(crate) const PASSWORD: &str = "Str0ng-Passw0rd!";

/// The password an administrator-created user signs in with once, which is what leaves it
/// owing the new-password challenge.
const TEMPORARY_PASSWORD: &str = "Temp0rary-Passw0rd!";

/// The claim a token states the id of the session it belongs to under.
const SESSION_CLAIM: &str = "sid";

/// The challenge an administrator-created user's first sign-in answers.
const NEW_PASSWORD_REQUIRED: &str = "NEW_PASSWORD_REQUIRED";

/// `UserSessionTrackingType`'s value for a pool that tracks its users' sessions
/// server-side, and the other one
/// (`smithy_query(query="shape",shape="UserSessionTrackingType")`).
const TRACKING_ENABLED: &str = "ENABLED";
const TRACKING_DISABLED: &str = "DISABLED";

/// See [`TRACKING_ENABLED`]: the two values a pool's session tracking takes, as the
/// sibling suite asks for them too.
pub(crate) const SESSION_TRACKING_ENABLED: &str = TRACKING_ENABLED;
pub(crate) const SESSION_TRACKING_DISABLED: &str = TRACKING_DISABLED;

/// `UserPoolTokenSessionConfigType.MaxPerUser`'s documented default ("The minimum value
/// is 1 and the maximum value is 100. The default is 20"), which this suite's
/// configurations carry: no row here is about the cap.
const MAX_PER_USER: i64 = 20;

/// The prefix a TOKEN session's id carries, and how many characters follow it, from
/// `SessionIdType`'s pattern `^(tkn|sso)[a-z0-9]{25}$` (this service's model).
const TOKEN_SESSION_PREFIX: &str = "tkn";
const TOKEN_SESSION_BODY: usize = 25;

/// Whether `id` has the form that pattern fixes for a token session.
pub(crate) fn is_token_session_id(id: &str) -> bool {
    id.strip_prefix(TOKEN_SESSION_PREFIX).is_some_and(|body| {
        body.len() == TOKEN_SESSION_BODY
            && body
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    })
}

/// The `sid` claim of `token`, or `None` when it states none.
///
/// `pub(crate)` so the sibling suite asserting WHEN a token states one — the pool-wide
/// switch of `crate::session_tracking_switch` — reads the claim through this one rather
/// than through a second copy of it.
pub(crate) fn stated_session(token: &str) -> Option<String> {
    claims_of(token)
        .get(SESSION_CLAIM)
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// The `sid` claim of `token`, which the case requires it to state.
pub(crate) fn session_of(case: &str, kind: &str, token: &str) -> String {
    stated_session(token).unwrap_or_else(|| {
        panic!(
            "case {case:?}: the {kind} must state its token session, got {}",
            claims_of(token)
        )
    })
}

/// Which surface a row's sign-in is made through, and the challenge it completes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SignIn {
    /// `InitiateAuth` with `USER_PASSWORD_AUTH`.
    SelfService,
    /// `AdminInitiateAuth` with `ADMIN_USER_PASSWORD_AUTH`.
    Administrative,
    /// The same self-service flow, completed by answering [`NEW_PASSWORD_REQUIRED`]
    /// through `RespondToAuthChallenge`.
    SelfServiceChallenge,
    /// The administrative flow, completed through `AdminRespondToAuthChallenge`.
    AdministrativeChallenge,
}

impl SignIn {
    /// Whether this sign-in is made through the ADMINISTRATIVE pair of operations.
    const fn administrative(self) -> bool {
        matches!(self, Self::Administrative | Self::AdministrativeChallenge)
    }

    /// Whether the user's first sign-in through it answers a challenge.
    const fn answers_a_challenge(self) -> bool {
        matches!(self, Self::SelfServiceChallenge | Self::AdministrativeChallenge)
    }
}

/// One row: how the sign-in is made, and whether its pool tracks sessions.
struct Row {
    case: &'static str,
    sign_in: SignIn,
    tracked: bool,
}

/// A pool named `name` whose session tracking is `tracking`, with one app client allowing
/// every flow this suite drives. Answers the pool id and the client id.
pub(crate) async fn pool_with_client(
    router: &MultiServiceRouter,
    name: &str,
    tracking: &str,
) -> (String, String) {
    let (user_pool_id, client_id) = pool_as_created(router, name).await;
    // The whole pool-wide session configuration, written for the tracked AND the untracked
    // row, so the untracked row differs from the tracked one in the tracking alone rather
    // than in whether anything configured the pool.
    set_session_tracking(router, &user_pool_id, tracking, MAX_PER_USER).await;
    (user_pool_id, client_id)
}

/// Write the whole pool-wide session configuration of `user_pool_id`: the operation
/// "performs a full replacement of the pool-level session configuration; every request
/// parameter is required"
/// (`smithy_query(query="doc",shape="SetUserPoolSessionConfiguration")`), so both members
/// travel together.
pub(crate) async fn set_session_tracking(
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

/// A pool named `name` with one app client allowing every flow this suite drives, left
/// exactly as `CreateUserPool` made it: NO `SetUserPoolSessionConfiguration` has reached
/// it, which is the state every pool starts in. Answers the pool id and the client id.
pub(crate) async fn pool_as_created(
    router: &MultiServiceRouter,
    name: &str,
) -> (String, String) {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("the create mints a pool id, got {created}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientName": format!("{name}-client"),
            "ExplicitAuthFlows": [
                "ALLOW_USER_PASSWORD_AUTH",
                "ALLOW_ADMIN_USER_PASSWORD_AUTH",
                "ALLOW_REFRESH_TOKEN_AUTH",
            ],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create mints a client id, got {client}"))
        .to_string();
    (user_pool_id, client_id)
}

/// Sign `username` in with [`PASSWORD`] through `sign_in`'s surface, answering that
/// sign-in's `AuthenticationResult`.
pub(crate) async fn password_sign_in(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    client_id: &str,
    username: &str,
    sign_in: SignIn,
) -> Value {
    let signed_in = if sign_in.administrative() {
        ok(
            router,
            "AdminInitiateAuth",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                "AuthParameters": { "USERNAME": username, "PASSWORD": PASSWORD },
            }),
        )
        .await
    } else {
        ok_anonymous(
            router,
            "InitiateAuth",
            &json!({
                "ClientId": client_id,
                "AuthFlow": "USER_PASSWORD_AUTH",
                "AuthParameters": { "USERNAME": username, "PASSWORD": PASSWORD },
            }),
        )
        .await
    };
    signed_in["AuthenticationResult"].clone()
}

/// Create `username` and make its FIRST sign-in through `sign_in`, answering that
/// sign-in's `AuthenticationResult`.
///
/// A challenge row's user is created with a temporary password and completes the sign-in
/// by choosing [`PASSWORD`], so every user of this suite holds that password afterwards
/// and a later sign-in of any row is the plain password flow.
pub(crate) async fn first_sign_in(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    client_id: &str,
    username: &str,
    case: &str,
    sign_in: SignIn,
) -> Value {
    if !sign_in.answers_a_challenge() {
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
                "Password": PASSWORD,
                "Permanent": true,
            }),
        )
        .await;
        return password_sign_in(router, user_pool_id, client_id, username, sign_in).await;
    }

    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "TemporaryPassword": TEMPORARY_PASSWORD,
        }),
    )
    .await;
    let started = if sign_in.administrative() {
        ok(
            router,
            "AdminInitiateAuth",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                "AuthParameters": { "USERNAME": username, "PASSWORD": TEMPORARY_PASSWORD },
            }),
        )
        .await
    } else {
        ok_anonymous(
            router,
            "InitiateAuth",
            &json!({
                "ClientId": client_id,
                "AuthFlow": "USER_PASSWORD_AUTH",
                "AuthParameters": { "USERNAME": username, "PASSWORD": TEMPORARY_PASSWORD },
            }),
        )
        .await
    };
    assert_eq!(
        started["ChallengeName"].as_str(),
        Some(NEW_PASSWORD_REQUIRED),
        "case {case:?}: expected the new-password challenge, got {started}"
    );
    let session = started["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the challenge is sessioned, got {started}"))
        .to_string();
    let answered = if sign_in.administrative() {
        ok(
            router,
            "AdminRespondToAuthChallenge",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "ChallengeName": NEW_PASSWORD_REQUIRED,
                "Session": session,
                "ChallengeResponses": { "USERNAME": username, "NEW_PASSWORD": PASSWORD },
            }),
        )
        .await
    } else {
        ok_anonymous(
            router,
            "RespondToAuthChallenge",
            &json!({
                "ClientId": client_id,
                "ChallengeName": NEW_PASSWORD_REQUIRED,
                "Session": session,
                "ChallengeResponses": { "USERNAME": username, "NEW_PASSWORD": PASSWORD },
            }),
        )
        .await
    };
    answered["AuthenticationResult"].clone()
}

/// The member `name` of `result`, which the sign-in must have minted.
pub(crate) fn minted<'result>(case: &str, result: &'result Value, name: &str) -> &'result str {
    result[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the sign-in mints {name}, got {result}"))
}

#[tokio::test]
async fn a_tracked_sign_in_states_the_id_of_the_session_it_opened() {
    let rows: &[Row] = &[
        Row {
            case: "a self-service password sign-in on a tracking pool",
            sign_in: SignIn::SelfService,
            tracked: true,
        },
        Row {
            case: "an administrative password sign-in on a tracking pool",
            sign_in: SignIn::Administrative,
            tracked: true,
        },
        Row {
            case: "a self-service sign-in completed by choosing a password",
            sign_in: SignIn::SelfServiceChallenge,
            tracked: true,
        },
        Row {
            case: "an administrative sign-in completed by choosing a password",
            sign_in: SignIn::AdministrativeChallenge,
            tracked: true,
        },
        Row {
            case: "a sign-in on a pool that tracks no session",
            sign_in: SignIn::SelfService,
            tracked: false,
        },
    ];

    let router = router();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let tracking = if row.tracked {
            TRACKING_ENABLED
        } else {
            TRACKING_DISABLED
        };
        let (user_pool_id, client_id) =
            pool_with_client(&router, &format!("token-session-claim-{index}"), tracking).await;
        let username = format!("session-holder-{index}");

        let first = first_sign_in(
            &router,
            &user_pool_id,
            &client_id,
            &username,
            case,
            row.sign_in,
        )
        .await;
        let first_access = minted(case, &first, "AccessToken").to_string();
        let first_id = minted(case, &first, "IdToken").to_string();

        if !row.tracked {
            // No session is tracked, so neither token names one: the claim is absent
            // rather than carrying a value nothing opened.
            for (kind, token) in [("access token", &first_access), ("id token", &first_id)] {
                let stated = stated_session(token);
                assert!(
                    stated.is_none(),
                    "case {case:?}: expected the {kind} to state no {SESSION_CLAIM:?} claim, got \
                     {stated:?}"
                );
            }
            continue;
        }

        let first_session = session_of(case, "access token", &first_access);
        assert!(
            is_token_session_id(&first_session),
            "case {case:?}: expected a token session id ({TOKEN_SESSION_PREFIX} and \
             {TOKEN_SESSION_BODY} lowercase alphanumerics), got {first_session:?}"
        );
        let stated_on_id = session_of(case, "id token", &first_id);
        assert_eq!(
            stated_on_id, first_session,
            "case {case:?}: expected both tokens of one sign-in to name the session \
             {first_session:?}, got {stated_on_id:?} on the id token"
        );

        // A REFRESH joins the session the sign-in opened rather than opening one, so the
        // tokens it mints name that same session.
        let refresh_token = minted(case, &first, "RefreshToken").to_string();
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
        let refreshed_result = refreshed["AuthenticationResult"].clone();
        let refreshed_access = minted(case, &refreshed_result, "AccessToken").to_string();
        let refreshed_session = session_of(case, "refreshed access token", &refreshed_access);
        assert_eq!(
            refreshed_session, first_session,
            "case {case:?}: expected a refresh to keep the session {first_session:?}, got \
             {refreshed_session:?}"
        );

        // A SECOND sign-in of the same user opens a session of its own, so its tokens name
        // a different one.
        let second = password_sign_in(
            &router,
            &user_pool_id,
            &client_id,
            &username,
            row.sign_in,
        )
        .await;
        let second_access = minted(case, &second, "AccessToken").to_string();
        let second_session = session_of(case, "second access token", &second_access);
        assert!(
            is_token_session_id(&second_session),
            "case {case:?}: expected a token session id for the second sign-in, got \
             {second_session:?}"
        );
        assert_ne!(
            second_session, first_session,
            "case {case:?}: expected two sign-ins to open two sessions, got \
             {second_session:?} twice"
        );

        // The ids the claims carry are the ids the session surface reports: an
        // administrator reading the user's sessions sees exactly these two.
        let listed = ok(
            &router,
            "AdminListUserSessions",
            &json!({ "UserPoolId": &user_pool_id, "Username": &username }),
        )
        .await;
        let sessions = listed["Sessions"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the listing carries Sessions, got {listed}"))
            .clone();
        let reported: BTreeSet<String> = sessions
            .iter()
            .filter_map(|session| session["SessionId"].as_str().map(ToString::to_string))
            .collect();
        let expected: BTreeSet<String> =
            [first_session.clone(), second_session.clone()].into_iter().collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the listing to report the sessions the claims named, got \
             {reported:?}"
        );

        // And the session the CALLING access token belongs to is the one its own claim
        // names, whichever generation of that session's tokens it is.
        let own = ok_anonymous(
            &router,
            "ListUserSessions",
            &json!({ "AccessToken": &refreshed_access }),
        )
        .await;
        let current: Vec<String> = own["Sessions"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the listing carries Sessions, got {own}"))
            .iter()
            .filter(|session| session["IsCurrentSession"].as_bool() == Some(true))
            .filter_map(|session| session["SessionId"].as_str().map(ToString::to_string))
            .collect();
        assert_eq!(
            current,
            vec![first_session.clone()],
            "case {case:?}: expected the calling token's own session to be {first_session:?}, got \
             {current:?}"
        );
    }
}
