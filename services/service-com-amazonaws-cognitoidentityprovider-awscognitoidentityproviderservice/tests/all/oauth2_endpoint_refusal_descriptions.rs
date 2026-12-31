// SPDX-License-Identifier: CC0-1.0

//! What the OAuth2 endpoints of a pool's hosted authorization server answer a request they do
//! not serve, and what a `client_credentials` grant is issued for.
//!
//! RULE under test: **each of these endpoints answers a refusal with the status, the `error`
//! code and the fixed `error_description` AWS words for that class, and a
//! `client_credentials` grant is issued for the scopes the request asks for — every one of
//! which the app client has to have been permitted, the whole request being refused otherwise
//! — carried in the token's own `scope` claim and not in the response body.**
//!
//! The rows differ along which requirement the request failed (a grant stating no refresh
//! token, a credential the pool does not accept, a bearer credential that is no token of this
//! server's form, one issued without the scope claims are read under, and none at all) and
//! along which scopes a grant asks for (none, one the client may authorize, both of them, one
//! outside them, and one outside them beside one inside).
//!
//! Every assertion names the case it asserts and reports the actual value.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_sign_in_form_token::{
    hosted_pool, post_form, router, send, signed_in_code, Hosted, CALLBACK_URL, RESOURCE_SCOPES,
    RESOURCE_SERVER, USERNAME,
};

/// The `error_description` the token endpoint states for a `refresh_token` grant that states
/// no refresh token to exchange.
const INVALID_REFRESH_TOKEN: &str = "invalid_refresh_token";

/// The `error_description` the user-info endpoint states for a request that presents no
/// bearer credential at all, for one whose credential is not a token of this authorization
/// server's form, and for an access token issued without the scope claims are read under.
const AUTHORIZATION_HEADER_MISSING: &str =
    "Authorization header required, but missing from request";
/// See [`AUTHORIZATION_HEADER_MISSING`].
const ACCESS_TOKEN_FORM: &str = "Access token format is not valid";
/// See [`AUTHORIZATION_HEADER_MISSING`].
const ACCESS_TOKEN_WITHOUT_OPENID: &str = "Access token does not contain the 'openid' scope";

/// One row of the token-endpoint table: the case, the fields the request states, and the
/// status, the `error` and the `error_description` it is answered with.
type TokenRefusalRow<'r> = (&'r str, Vec<(&'r str, &'r str)>, u16, &'r str, Option<&'r str>);

/// One row of the scope table: the case, the scope the request asks for, and the scopes the
/// token it is issued must carry — `None` where the grant is refused instead.
type ScopeRow = (&'static str, Option<String>, Option<Vec<String>>);

/// One row of the user-info table: the case, the credential the request presents, and the
/// status, the `error` and the `error_description` it is answered with.
type CredentialRow<'r> = (&'r str, Option<&'r str>, u16, &'r str, Option<&'r str>);

/// The refresh token of a hosted sign-in of the fixture app client, and the access token that
/// sign-in was issued.
struct SignedIn {
    access_token: String,
    refresh_token: String,
}

/// Sign in at the pool's hosted pages and exchange the code for the sign-in's tokens.
async fn signed_in(router: &MultiServiceRouter, hosted: &Hosted, state: &str) -> SignedIn {
    let code = signed_in_code(router, hosted, state).await;
    let exchanged = post_form(
        router,
        &hosted.under_domain("/oauth2/token"),
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &hosted.client_id),
            ("client_secret", &hosted.client_secret),
            ("code", &code),
            ("redirect_uri", CALLBACK_URL),
        ],
    )
    .await;
    assert_eq!(
        exchanged.status, 200,
        "the fixture exchange must be served, got {exchanged:?}"
    );
    let tokens = exchanged.json();
    SignedIn {
        access_token: tokens["access_token"]
            .as_str()
            .expect("the exchange answers an access token")
            .to_string(),
        refresh_token: tokens["refresh_token"]
            .as_str()
            .expect("the exchange answers a refresh token")
            .to_string(),
    }
}

/// The scopes the access token `token` states in its own `scope` claim.
fn claimed_scopes(case: &str, token: &str) -> Vec<String> {
    let read = ::service_common::jwt::read(token)
        .unwrap_or_else(|defect| panic!("case {case:?}: expected a signed token, got {defect:?}"));
    read.claimed_scopes()
        .into_iter()
        .map(ToString::to_string)
        .collect()
}

/// The token endpoint's refusals state the description of their class, and a correctly
/// authenticated refresh grant is served.
#[tokio::test]
async fn the_token_endpoint_states_the_description_of_the_class_it_refuses() {
    let router = router();
    let hosted = hosted_pool(&router, "token-refusal-pool", "token-refusal-domain").await;
    let session = signed_in(&router, &hosted, "token-refusal-state").await;
    let token_path = hosted.under_domain("/oauth2/token");

    // (case, the fields the request states, the status, the error and the description it is
    // answered with)
    let rows: [TokenRefusalRow<'_>; 4] = [
        (
            "a refresh grant stating no refresh token",
            vec![
                ("grant_type", "refresh_token"),
                ("client_id", &hosted.client_id),
                ("client_secret", &hosted.client_secret),
            ],
            400,
            "invalid_request",
            Some(INVALID_REFRESH_TOKEN),
        ),
        (
            "a refresh grant stating an empty refresh token",
            vec![
                ("grant_type", "refresh_token"),
                ("client_id", &hosted.client_id),
                ("client_secret", &hosted.client_secret),
                ("refresh_token", ""),
            ],
            400,
            "invalid_request",
            Some(INVALID_REFRESH_TOKEN),
        ),
        (
            "a refresh grant presenting a secret the client does not hold",
            vec![
                ("grant_type", "refresh_token"),
                ("client_id", &hosted.client_id),
                ("client_secret", "not-the-secret-this-client-holds"),
                ("refresh_token", &session.refresh_token),
            ],
            400,
            "invalid_client",
            Some("invalid_client_secret"),
        ),
        (
            "a refresh grant of a token this server never issued",
            vec![
                ("grant_type", "refresh_token"),
                ("client_id", &hosted.client_id),
                ("client_secret", &hosted.client_secret),
                ("refresh_token", "not-a-refresh-token-of-this-server"),
            ],
            400,
            "invalid_grant",
            None,
        ),
    ];

    for (case, fields, status, error, description) in rows {
        let answered = post_form(&router, &token_path, &fields).await;
        let body = answered.json();
        assert_eq!(
            (
                answered.status,
                body["error"].as_str(),
                body["error_description"].as_str()
            ),
            (status, Some(error), description),
            "case {case:?}: expected {status} {error:?} described {description:?}, got \
             {answered:?}"
        );
    }

    // The control: the same grant, correctly authenticated, is SERVED — a new access token for
    // the sign-in the refresh token names, and no new refresh token.
    let refreshed = post_form(
        &router,
        &token_path,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &hosted.client_id),
            ("client_secret", &hosted.client_secret),
            ("refresh_token", &session.refresh_token),
        ],
    )
    .await;
    assert_eq!(
        refreshed.status, 200,
        "a correctly authenticated refresh grant must be served, got {refreshed:?}"
    );
    let body = refreshed.json();
    let mut members: Vec<&str> = body
        .as_object()
        .expect("the answer is a JSON object")
        .keys()
        .map(String::as_str)
        .collect();
    members.sort_unstable();
    assert_eq!(
        members,
        ["access_token", "expires_in", "id_token", "token_type"],
        "a refresh grant answers new access and id tokens and no refresh token, got {body}"
    );
    assert_ne!(
        body["access_token"].as_str(),
        Some(session.access_token.as_str()),
        "a refresh grant must mint a NEW access token, got {body}"
    );
}

/// A `client_credentials` grant answers the access token, its type and its lifetime and
/// nothing else, and is issued for the scopes the request asks for that the client may
/// authorize.
#[tokio::test]
async fn a_client_credentials_grant_is_issued_for_the_scopes_the_client_may_authorize() {
    let router = router();
    let hosted = hosted_pool(&router, "client-grant-pool", "client-grant-domain").await;
    let token_path = hosted.under_domain("/oauth2/token");
    let defined: Vec<String> = RESOURCE_SCOPES
        .iter()
        .map(|scope| hosted.scope(scope))
        .collect();
    let undefined = format!("{RESOURCE_SERVER}/not-a-scope-any-resource-server-defines");

    // (case, the scope the request asks for, the scopes the token must carry)
    let rows: [ScopeRow; 5] = [
        (
            "a request asking for no scope at all",
            None,
            Some(defined.clone()),
        ),
        (
            "a request asking for one scope the client may authorize",
            Some(defined[1].clone()),
            Some(vec![defined[1].clone()]),
        ),
        (
            "a request asking for both scopes the client may authorize",
            Some(format!("{} {}", defined[0], defined[1])),
            Some(defined.clone()),
        ),
        (
            "a request asking for a permitted scope beside one outside them",
            Some(format!("{} {undefined}", defined[0])),
            None,
        ),
        (
            "a request asking only for a scope outside them",
            Some(undefined.clone()),
            None,
        ),
    ];

    for (case, asked, granted) in rows {
        let mut fields: Vec<(&str, &str)> = vec![
            ("grant_type", "client_credentials"),
            ("client_id", &hosted.machine_client_id),
            ("client_secret", &hosted.machine_client_secret),
        ];
        if let Some(asked) = asked.as_deref() {
            fields.push(("scope", asked));
        }
        let answered = post_form(&router, &token_path, &fields).await;
        let body = answered.json();
        let Some(granted) = granted else {
            assert_eq!(
                (answered.status, body["error"].as_str()),
                (400, Some("invalid_grant")),
                "case {case:?}: a grant naming a scope the client may not authorize must be \
                 refused, got {answered:?}"
            );
            continue;
        };
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the grant must be served, got {answered:?}"
        );
        let mut members: Vec<&str> = body
            .as_object()
            .expect("the answer is a JSON object")
            .keys()
            .map(String::as_str)
            .collect();
        members.sort_unstable();
        assert_eq!(
            members,
            ["access_token", "expires_in", "token_type"],
            "case {case:?}: the answer carries the token, its type and its lifetime and \
             nothing else, got {body}"
        );
        let access_token = body["access_token"].as_str().expect("an access token");
        assert_eq!(
            claimed_scopes(case, access_token),
            granted,
            "case {case:?}: expected the token to carry {granted:?}, got {body}"
        );
    }
}

/// The user-info endpoint states WHICH requirement the credential it was presented failed.
#[tokio::test]
async fn the_user_info_endpoint_states_which_requirement_a_credential_failed() {
    let router = router();
    let hosted = hosted_pool(&router, "user-info-pool", "user-info-domain").await;
    let session = signed_in(&router, &hosted, "user-info-state").await;
    let user_info_path = hosted.under_domain("/oauth2/userInfo");
    // A token of the pool's machine-to-machine client: an access token this pool issued that
    // was never issued the scope the user-info endpoint reads claims under.
    let machine = post_form(
        &router,
        &hosted.under_domain("/oauth2/token"),
        &[
            ("grant_type", "client_credentials"),
            ("client_id", &hosted.machine_client_id),
            ("client_secret", &hosted.machine_client_secret),
        ],
    )
    .await;
    assert_eq!(
        machine.status, 200,
        "the machine-to-machine grant must be served, got {machine:?}"
    );
    let machine_token = machine.json()["access_token"]
        .as_str()
        .expect("an access token")
        .to_string();
    // A signed token of ANOTHER pool, which authorizes nothing on this domain.
    let elsewhere = hosted_pool(&router, "other-user-info-pool", "other-user-info-domain").await;
    let elsewhere_session = signed_in(&router, &elsewhere, "other-user-info-state").await;

    // (case, the credential the request presents, the status, the error and the description)
    let rows: [CredentialRow<'_>; 7] = [
        (
            "no Authorization header at all",
            None,
            400,
            "invalid_request",
            Some(AUTHORIZATION_HEADER_MISSING),
        ),
        (
            "a credential that is no token of this server's form",
            Some("not-a-jwt"),
            401,
            "invalid_token",
            Some(ACCESS_TOKEN_FORM),
        ),
        (
            "a credential carrying only two segments",
            Some("eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJhIn0"),
            401,
            "invalid_token",
            Some(ACCESS_TOKEN_FORM),
        ),
        (
            "a credential whose segments are not base64url",
            Some("not.a.jws"),
            401,
            "invalid_token",
            Some(ACCESS_TOKEN_FORM),
        ),
        (
            "an access token issued without the scope claims are read under",
            Some(machine_token.as_str()),
            401,
            "invalid_token",
            Some(ACCESS_TOKEN_WITHOUT_OPENID),
        ),
        (
            "an access token of another pool of this emulator",
            Some(elsewhere_session.access_token.as_str()),
            401,
            "invalid_token",
            None,
        ),
        (
            "a refresh token presented as the bearer credential",
            Some(session.refresh_token.as_str()),
            401,
            "invalid_token",
            Some(ACCESS_TOKEN_FORM),
        ),
    ];

    for (case, presented, status, error, description) in rows {
        let headers: Vec<(&str, String)> = presented
            .map(|presented| vec![("authorization", format!("Bearer {presented}"))])
            .unwrap_or_default();
        let headers: Vec<(&str, &str)> = headers
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let answered = send(&router, "GET", &user_info_path, &headers, "").await;
        let body = answered.json();
        assert_eq!(
            (
                answered.status,
                body["error"].as_str(),
                body["error_description"].as_str()
            ),
            (status, Some(error), description),
            "case {case:?}: expected {status} {error:?} described {description:?}, got \
             {answered:?}"
        );
    }

    // The control: the access token of the hosted sign-in reads the user's claims.
    let claims = send(
        &router,
        "GET",
        &user_info_path,
        &[(
            "authorization",
            &format!("Bearer {}", session.access_token),
        )],
        "",
    )
    .await;
    assert_eq!(
        (claims.status, claims.json()["username"].as_str()),
        (200, Some(USERNAME)),
        "the sign-in's own access token must read the user's claims, got {claims:?}"
    );
    // Nothing of the pool was written by reading it: the same token reads the same claims.
    let again = send(
        &router,
        "GET",
        &user_info_path,
        &[(
            "authorization",
            &format!("Bearer {}", session.access_token),
        )],
        "",
    )
    .await;
    assert_eq!(
        (again.status, again.json()),
        (200, claims.json()),
        "a read must change nothing a later reader sees, got {again:?}"
    );
}
