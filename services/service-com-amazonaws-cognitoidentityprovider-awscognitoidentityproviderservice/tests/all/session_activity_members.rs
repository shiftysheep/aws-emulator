// SPDX-License-Identifier: CC0-1.0

//! What a session listing reports about WHERE and FROM WHAT a session is active, and how a
//! pagination token neither listing issued is refused.
//!
//! The rules under test:
//!
//! * every active session a listing serves carries the three activity-derived members of
//!   `SessionDescriptionType` — `DeviceType`, "derived from the parsed user agent (operating
//!   system and browser or app)"; `LastIPAddress`, "the IP address associated with the most
//!   recent activity on the session"; and `LastLocation`, "the geographic location of the
//!   most recent activity on the session, derived from the IP address" — read off the
//!   request that performed that activity, with the documented `unknown` where the request
//!   carried nothing to derive one from, and never absent. "Amazon Cognito overwrites this
//!   value on each sign-in, refresh, and rotation", so a refresh made from another device
//!   and another address moves what the session is reported as last active from while the
//!   session itself (its id and the instant it was created) stays the one it was;
//! * the session listings refuse a `NextToken` that was not returned by a prior response of
//!   theirs with 400 `InvalidParameterException` and the sentence those APIs word that
//!   refusal with.
//!
//! The pools, app clients, users, tokens and sessions are all real: they come from
//! `CreateUserPool`, `CreateUserPoolClient`, `AdminCreateUser`, `AdminSetUserPassword`,
//! `SetUserPoolSessionConfiguration`, `InitiateAuth`, `ListGroups` and the two session
//! listings themselves. Each table row names the case it asserts and every assertion
//! reports the actual value.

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

/// `UserPoolTokenSessionConfigType.MaxPerUser`'s documented default, which every
/// configuration this suite writes carries: the suite varies what a request was made from,
/// not this bound.
const MAX_PER_USER: i64 = 20;

/// The fallback the model documents for a signal this service could not derive: the device
/// description "can be `unknown`" and the location's country "can be `unknown` if geo-IP
/// resolution fails" (`SessionDescriptionType` in this service's model).
const UNKNOWN: &str = "unknown";

/// The address a request that stated no forwarded hop came from: this emulator serves its
/// API over the loopback interface.
const LOOPBACK: &str = "127.0.0.1";

/// The sentence the session listings refuse an unissued `NextToken` with.
const NEXT_TOKEN_INVALID: &str =
    "NextToken was invalid. Only include a token that was returned in a prior response.";

/// One emulator with just this service mounted.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.set_request_authentication(false);
    router
}

/// Dispatch `operation` with `body`, carrying `headers` beside the routing ones, and return
/// its status and JSON response body. A `signed` call carries a credential scope, as the SDK
/// sends every administrative operation; an unsigned one is addressed to the emulator's own
/// address, which is how a signed-in user's client calls the self-service operations.
async fn dispatch_with(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
    signed: bool,
    headers: &[(&str, &str)],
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
    for (name, value) in headers {
        request = request.header(*name, *value);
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

/// Dispatch `operation` carrying no headers of its own.
async fn dispatch(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
    signed: bool,
) -> (u16, Value) {
    dispatch_with(router, operation, body, signed, &[]).await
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

/// A pool that tracks its users' sessions, its app client, and the users it holds.
struct Fixture {
    user_pool_id: String,
    client_id: String,
}

/// Build the pool named after `name`, with one app client, server-side session tracking on,
/// and one confirmed user per entry of `usernames`.
async fn fixture(router: &MultiServiceRouter, name: &str, usernames: &[&str]) -> Fixture {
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
    let created = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": format!("{name}-client"),
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
    ok(
        router,
        "SetUserPoolSessionConfiguration",
        &json!({
            "UserPoolId": user_pool_id,
            "UserSessionTracking": "ENABLED",
            "TokenSession": { "MaxPerUser": MAX_PER_USER },
        }),
    )
    .await;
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
        client_id,
    }
}

/// The headers a request made with `user_agent`, forwarded for `forwarded_for`, carries.
fn made_from<'h>(
    user_agent: Option<&'h str>,
    forwarded_for: Option<&'h str>,
) -> Vec<(&'h str, &'h str)> {
    let mut headers = Vec::new();
    if let Some(user_agent) = user_agent {
        headers.push(("user-agent", user_agent));
    }
    if let Some(forwarded_for) = forwarded_for {
        headers.push(("x-forwarded-for", forwarded_for));
    }
    headers
}

/// Sign `username` in through an unsigned `InitiateAuth` made from `headers`, and return
/// that sign-in's `AuthenticationResult`.
async fn sign_in(
    router: &MultiServiceRouter,
    client_id: &str,
    username: &str,
    headers: &[(&str, &str)],
) -> Value {
    let (status, payload) = dispatch_with(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
        }),
        false,
        headers,
    )
    .await;
    assert_eq!(
        status, 200,
        "signing {username} in must succeed, got {status} with {payload}"
    );
    payload["AuthenticationResult"].clone()
}

/// The one session the administrative listing reports for `username`.
async fn only_admin_session(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    username: &str,
) -> Value {
    let listed = ok(
        router,
        "AdminListUserSessions",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    let sessions = listed["Sessions"]
        .as_array()
        .unwrap_or_else(|| panic!("the listing carries its Sessions list: {listed}"));
    assert_eq!(
        sessions.len(),
        1,
        "expected the user's one session, got {listed}"
    );
    sessions[0].clone()
}

/// Assert that `session` reports `device` in its `DeviceType`, `address` as its
/// `LastIPAddress`, and a `LastLocation` carrying both of its members.
fn assert_activity(case: &str, session: &Value, device: &str, address: &str) {
    let device_type = session["DeviceType"].as_str().unwrap_or_default();
    assert!(
        device_type.contains(device),
        "case {case:?}: expected a DeviceType naming {device:?}, got {session}"
    );
    assert_eq!(
        session["LastIPAddress"].as_str(),
        Some(address),
        "case {case:?}: expected LastIPAddress {address:?}, got {session}"
    );
    assert_eq!(
        (
            session["LastLocation"]["City"].as_str(),
            session["LastLocation"]["Country"].as_str(),
        ),
        (Some(UNKNOWN), Some(UNKNOWN)),
        "case {case:?}: expected a LastLocation carrying both members, got {session}"
    );
}

/// RULE: every active session a listing serves reports the device, the address and the
/// place of its most recent activity, read off the request that performed it, with the
/// documented `unknown` where the request carried nothing to derive one from.
///
/// The rows span what the rule generalises over: the form of the agent (an AWS SDK naming
/// its platform, the CLI behind the products it states, a browser's agent, which states no
/// platform of that format, and no agent at all) and the address the request came from (a
/// stated IPv4 client, a stated chain of hops, an IPv6 client, and a request that stated no
/// hop, which came from loopback).
#[tokio::test]
async fn a_session_reports_the_device_and_address_of_its_latest_activity() {
    let router = emulator();
    let fixture = fixture(
        &router,
        "session-activity",
        &["sdk", "cli", "browser", "silent"],
    )
    .await;

    // One row: the user, what its sign-in was made with and from, and what the session it
    // opens has to report.
    struct Row {
        case: &'static str,
        username: &'static str,
        user_agent: Option<&'static str>,
        forwarded_for: Option<&'static str>,
        device: &'static str,
        address: &'static str,
    }
    let rows: &[Row] = &[
        Row {
            case: "an AWS SDK naming its platform, behind a stated client address",
            username: "sdk",
            user_agent: Some("aws-sdk-rust/1.2.0 os/linux#6.1 lang/rust#1.86"),
            forwarded_for: Some("198.51.100.7"),
            device: "aws-sdk-rust 1.2.0",
            address: "198.51.100.7",
        },
        Row {
            case: "the CLI, behind a chain of hops",
            username: "cli",
            user_agent: Some(
                "aws-cli/2.15.0 md/Botocore#1.34.0 os/macos#14.4 lang/python#3.11.8",
            ),
            forwarded_for: Some("203.0.113.9, 198.51.100.7"),
            device: "macos 14.4",
            address: "203.0.113.9",
        },
        Row {
            case: "a browser's agent from an IPv6 client",
            username: "browser",
            user_agent: Some(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36",
            ),
            forwarded_for: Some("2001:db8::1"),
            device: UNKNOWN,
            address: "2001:db8::1",
        },
        Row {
            case: "a request that named no device and stated no hop",
            username: "silent",
            user_agent: None,
            forwarded_for: None,
            device: UNKNOWN,
            address: LOOPBACK,
        },
    ];

    for row in rows {
        let case = row.case;
        let headers = made_from(row.user_agent, row.forwarded_for);
        let authenticated = sign_in(&router, &fixture.client_id, row.username, &headers).await;
        let access_token = authenticated["AccessToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the sign-in answers an access token"))
            .to_string();

        let session = only_admin_session(&router, &fixture.user_pool_id, row.username).await;
        assert_activity(case, &session, row.device, row.address);

        // The self-service listing reads the same stored sessions, so it reports the same
        // three members for the same session.
        let (status, listed) = dispatch(
            &router,
            "ListUserSessions",
            &json!({ "AccessToken": access_token }),
            false,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the self-service listing must succeed, got {status} with {listed}"
        );
        let own = listed["Sessions"][0].clone();
        assert_activity(
            &format!("{case} (self-service)"),
            &own,
            row.device,
            row.address,
        );
        assert_eq!(
            own["SessionId"], session["SessionId"],
            "case {case:?}: both listings report one session under one id, got {own} and \
             {session}"
        );
    }
}

/// RULE: "Amazon Cognito overwrites this value on each sign-in, refresh, and rotation"
/// (`SessionDescriptionType.DeviceType`), so a refresh made from another device and another
/// address moves what the session is reported as last active from — while the session it
/// refreshes stays the same session, under the same id and with the same creation instant.
#[tokio::test]
async fn a_refresh_moves_the_device_and_address_the_session_reports() {
    let router = emulator();
    let fixture = fixture(&router, "session-activity-refresh", &["ada"]).await;

    let signed_in = sign_in(
        &router,
        &fixture.client_id,
        "ada",
        &made_from(
            Some("aws-cli/2.15.0 md/Botocore#1.34.0 os/macos#14.4 lang/python#3.11.8"),
            Some("198.51.100.7"),
        ),
    )
    .await;
    let refresh_token = signed_in["RefreshToken"]
        .as_str()
        .expect("the sign-in answers a refresh token")
        .to_string();

    let opened = only_admin_session(&router, &fixture.user_pool_id, "ada").await;
    assert_activity(
        "the sign-in that opened the session",
        &opened,
        "aws-cli 2.15.0",
        "198.51.100.7",
    );

    // The same session, refreshed from another device at another address.
    let (status, refreshed) = dispatch_with(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": fixture.client_id,
            "AuthFlow": "REFRESH_TOKEN_AUTH",
            "AuthParameters": { "REFRESH_TOKEN": refresh_token },
        }),
        false,
        &made_from(
            Some("aws-sdk-rust/1.2.0 os/linux#6.1 lang/rust#1.86"),
            Some("203.0.113.9"),
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "the refresh must succeed, got {status} with {refreshed}"
    );

    let after = only_admin_session(&router, &fixture.user_pool_id, "ada").await;
    assert_activity(
        "the refresh of that session",
        &after,
        "aws-sdk-rust 1.2.0",
        "203.0.113.9",
    );
    assert_eq!(
        (after["SessionId"].clone(), after["CreateDate"].clone()),
        (opened["SessionId"].clone(), opened["CreateDate"].clone()),
        "case \"the refresh of that session\": expected the same session under the same id \
         and creation instant, got {after} after {opened}"
    );
}

/// RULE: the session listings refuse a `NextToken` that no prior response of theirs
/// returned with 400 `InvalidParameterException` and the sentence those APIs word that
/// refusal with — fixed text that names neither the token nor the user whose sessions were
/// listed.
///
/// The rows span what the rule generalises over: both listings of this API (the
/// administrative one and the self-service one) and why the token names no page of either
/// (a value nothing minted, a token this service minted for ANOTHER listing, and one that
/// is not even base64).
#[tokio::test]
async fn an_unissued_next_token_is_refused_in_the_session_listings_words() {
    let router = emulator();
    let fixture = fixture(&router, "session-activity-tokens", &["ada"]).await;
    let access_token = sign_in(&router, &fixture.client_id, "ada", &[]).await["AccessToken"]
        .as_str()
        .expect("the sign-in answers an access token")
        .to_string();

    // A token this service DID mint, for another listing of the same pool: well formed, and
    // still no page of a session listing.
    for group in ["first", "second"] {
        ok(
            &router,
            "CreateGroup",
            &json!({ "UserPoolId": fixture.user_pool_id, "GroupName": group }),
        )
        .await;
    }
    let first_page = ok(
        &router,
        "ListGroups",
        &json!({ "UserPoolId": fixture.user_pool_id, "Limit": 1 }),
    )
    .await;
    let minted = first_page["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a non-final page carries a NextToken: {first_page}"))
        .to_string();

    // (case, the operation, the request, whether the call is signed)
    let rows: &[(&str, &str, Value, bool)] = &[
        (
            "the administrative listing, a value nothing minted",
            "AdminListUserSessions",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": "ada",
                "NextToken": "bm90LWEtcGFnZS10b2tlbg",
            }),
            true,
        ),
        (
            "the administrative listing, a token minted for the group listing",
            "AdminListUserSessions",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": "ada",
                "NextToken": minted.clone(),
            }),
            true,
        ),
        (
            "the administrative listing, a token that is not base64",
            "AdminListUserSessions",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": "ada",
                "NextToken": "not-base64-$$",
            }),
            true,
        ),
        (
            "the self-service listing, a value nothing minted",
            "ListUserSessions",
            json!({ "AccessToken": access_token, "NextToken": "bm90LWEtcGFnZS10b2tlbg" }),
            false,
        ),
        (
            "the self-service listing, a token minted for the group listing",
            "ListUserSessions",
            json!({ "AccessToken": access_token, "NextToken": minted.clone() }),
            false,
        ),
    ];

    for (case, operation, body, signed) in rows {
        let (status, payload) = dispatch(&router, operation, body, *signed).await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, "InvalidParameterException", NEXT_TOKEN_INVALID),
            "case {case:?}: expected the session listings' own sentence, got {status} with \
             {payload}"
        );
        let message = error_message(&payload);
        assert!(
            !message.contains(fixture.user_pool_id.as_str()) && !message.contains("ada"),
            "case {case:?}: the refusal names neither the pool nor the user, got {message:?}"
        );
    }
}
