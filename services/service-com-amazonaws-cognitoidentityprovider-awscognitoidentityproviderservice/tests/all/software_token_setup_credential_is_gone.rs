// SPDX-License-Identifier: CC0-1.0

//! What a SOFTWARE-TOKEN setup call reports when the credential it carries no longer
//! identifies a user it can act for, over the wire (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.AssociateSoftwareToken` / `.VerifySoftwareToken`).
//!
//! Two rules, one per test:
//!
//! * a call refused because the user's registration was never CONFIRMED names that
//!   condition — `UserNotConfirmedException`, "thrown when a user isn't confirmed
//!   successfully" (this service's model) — and not the generic unauthorized class, on every
//!   operation that resolves an access token and words that sentence;
//! * a challenge `Session` is a credential its holder keeps, like the tokens a sign-in
//!   issued, so it NAMES the pool it was issued in and outlives that pool's deletion: a call
//!   presenting one after the pool is gone resolves it and is refused for the resource that
//!   is gone — `ResourceNotFoundException` with `User pool <id> does not exist.`, the pool
//!   taken from the session — rather than being told the value was never issued. The pool is
//!   the FIRST thing behind such a session that can stop answering, so a session whose pool
//!   still stands and whose USER is gone reports the user instead.
//!
//! The rows span what each rule generalises over: the two operations of the software-token
//! flow, and — for the second rule — which resource behind the session is gone. Each rule
//! keeps a control row that is SERVED, so no row passes because the flow never worked.
//!
//! The harness is the one `error_wire.rs` builds for this service, reached through the test
//! crate root rather than copied.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::error_wire::{call, error_code, ok, router, ERRORTYPE, REFUSED};

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The user every fixture sets a factor up for.
const USERNAME: &str = "ada";

/// A `UserCode` of the modelled form (`SoftwareTokenMFAUserCodeType`: length 6..6 of
/// `^[0-9]+$`). Every row below is refused before any code is checked, so the digits
/// themselves decide nothing.
const USER_CODE: &str = "123456";

/// The `ChallengeNameType` value a user of a pool that requires MFA and holds no factor is
/// answered with.
const MFA_SETUP: &str = "MFA_SETUP";

/// The `message` of an error body.
fn message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A pool that requires a second factor and offers the software token to set one up with,
/// its app client, and the sessions one user's outstanding setup is carried on.
struct Fixture {
    user_pool_id: String,
    /// The `Session` the `MFA_SETUP` challenge of the user's sign-in handed out, which
    /// authorizes an association.
    ///
    /// A SECOND sign-in's session: the one the fixture's own association was authorized
    /// by is consumed by that call — the setup it began is carried on the session the
    /// association handed out — so a row presenting a session to an association presents
    /// one no call has used.
    sign_in_session: String,
    /// The `Session` the association handed out, which authorizes a verification.
    association_session: String,
}

/// Create the fixture named `name`: the pool, its app client, a confirmed user with a
/// permanent password, the sign-in that is waiting on `MFA_SETUP`, and the association that
/// minted the user's private key.
async fn fixture(router: &MultiServiceRouter, name: &str) -> Fixture {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id, got {created}"))
        .to_string();
    ok(
        router,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": &user_pool_id,
            "MfaConfiguration": "ON",
            "SoftwareTokenMfaConfiguration": { "Enabled": true },
        }),
    )
    .await;
    let created = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientName": format!("{name}-client"),
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_ADMIN_USER_PASSWORD_AUTH"],
        }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id, got {created}"))
        .to_string();
    confirmed_user(router, &user_pool_id).await;

    let challenged = ok(
        router,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientId": &client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    assert_eq!(
        challenged["ChallengeName"],
        json!(MFA_SETUP),
        "a pool requiring a factor the user has not registered raises the setup challenge, \
         got {challenged}"
    );
    let sign_in_session = challenged["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("the setup challenge hands out a session, got {challenged}"))
        .to_string();

    let associated = ok(
        router,
        "AssociateSoftwareToken",
        &json!({ "Session": &sign_in_session }),
    )
    .await;
    let association_session = associated["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("an association carries the setup forward, got {associated}"))
        .to_string();
    // A second sign-in of the same user, whose own `MFA_SETUP` session nothing has used:
    // the first one was spent by the association above.
    let challenged = ok(
        router,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientId": &client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let sign_in_session = challenged["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("the setup challenge hands out a session, got {challenged}"))
        .to_string();

    Fixture {
        user_pool_id,
        sign_in_session,
        association_session,
    }
}

/// Create [`USERNAME`] in `user_pool_id` with a permanent password, so it is confirmed and
/// its password sign-in reaches the second factor.
async fn confirmed_user(router: &MultiServiceRouter, user_pool_id: &str) {
    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
}

/// Assert that `operation` with `body` is refused with `code` carrying `expected`, in the
/// body and in the header an SDK resolves the exception type from.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
    code: &str,
    expected: &str,
) {
    let answered = call(router, operation, body).await;
    assert_eq!(
        (
            answered.status,
            error_code(&answered.payload),
            message(&answered.payload)
        ),
        (REFUSED, code, expected),
        "case {case:?}: expected HTTP {REFUSED} {code} {expected:?}, got {} with {}",
        answered.status,
        answered.payload
    );
    let header = format!("{code}:");
    assert_eq!(
        answered.errortype.as_deref(),
        Some(header.as_str()),
        "case {case:?}: expected {ERRORTYPE} {header:?}, got {:?}",
        answered.errortype
    );
}

/// RULE: an access token whose name is held by a registration nothing confirmed is refused
/// with the class this API models for an unconfirmed user, on both software-token calls.
#[tokio::test]
async fn a_software_token_call_for_an_unconfirmed_registration_names_that_condition() {
    let router = router();
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "totp-unconfirmed" }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id, got {created}"))
        .to_string();
    ok(
        &router,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": &user_pool_id,
            "MfaConfiguration": "OPTIONAL",
            "SoftwareTokenMfaConfiguration": { "Enabled": true },
        }),
    )
    .await;
    let created = ok(
        &router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientName": "totp-unconfirmed-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_ADMIN_USER_PASSWORD_AUTH"],
        }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id, got {created}"))
        .to_string();
    confirmed_user(&router, &user_pool_id).await;
    let signed_in = ok(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": &client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let access_token = signed_in["AuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a completed sign-in issues an access token, got {signed_in}"))
        .to_string();

    // The control: while the registration behind that token is CONFIRMED, the token
    // authorizes the setup — so every refusal below is the registration state and not a
    // token that never authorized anything.
    let associated = ok(
        &router,
        "AssociateSoftwareToken",
        &json!({ "AccessToken": &access_token }),
    )
    .await;
    assert!(
        associated["SecretCode"].is_string(),
        "an authorized association reports the private key it minted, got {associated}"
    );

    // The name is taken again by a registration nobody confirmed, which is the state the
    // refusals then report.
    ok(
        &router,
        "AdminDeleteUser",
        &json!({ "UserPoolId": &user_pool_id, "Username": USERNAME }),
    )
    .await;
    ok(
        &router,
        "SignUp",
        &json!({
            "ClientId": &client_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
        }),
    )
    .await;

    // (case, operation, the members it carries beside the access token)
    let rows: [(&str, &str, Value); 2] = [
        (
            "the association that begins a setup",
            "AssociateSoftwareToken",
            json!({}),
        ),
        (
            "the verification that registers one",
            "VerifySoftwareToken",
            json!({ "UserCode": USER_CODE }),
        ),
    ];
    for (case, operation, extra) in rows {
        let mut body = json!({ "AccessToken": &access_token });
        for (member, value) in extra.as_object().into_iter().flatten() {
            body[member] = value.clone();
        }
        assert_refused(
            &router,
            case,
            operation,
            &body,
            "UserNotConfirmedException",
            "User is not confirmed.",
        )
        .await;
    }
}

/// RULE: a setup session outlives the pool it was issued in, and a call presenting one is
/// refused for the first resource behind it that no longer answers — the pool by its id, and
/// otherwise the user.
#[tokio::test]
async fn a_setup_session_reports_the_resource_behind_it_that_is_gone() {
    // (case, operation, whether the whole pool is deleted, the class and sentence owed)
    let rows: [(&str, &str, bool, &str, &str); 4] = [
        (
            "a verification whose pool is gone",
            "VerifySoftwareToken",
            true,
            "ResourceNotFoundException",
            "User pool {pool} does not exist.",
        ),
        (
            "an association whose pool is gone",
            "AssociateSoftwareToken",
            true,
            "ResourceNotFoundException",
            "User pool {pool} does not exist.",
        ),
        (
            "a verification whose pool stands and whose user is gone",
            "VerifySoftwareToken",
            false,
            "UserNotFoundException",
            "User does not exist.",
        ),
        (
            "an association whose pool stands and whose user is gone",
            "AssociateSoftwareToken",
            false,
            "ResourceNotFoundException",
            "User does not exist.",
        ),
    ];

    for (index, (case, operation, pool_deleted, code, sentence)) in rows.into_iter().enumerate() {
        let router = router();
        let fixture = fixture(&router, &format!("totp-session-gone-{index}")).await;
        if pool_deleted {
            ok(
                &router,
                "DeleteUserPool",
                &json!({ "UserPoolId": &fixture.user_pool_id }),
            )
            .await;
        } else {
            ok(
                &router,
                "AdminDeleteUser",
                &json!({ "UserPoolId": &fixture.user_pool_id, "Username": USERNAME }),
            )
            .await;
        }
        // Each call presents the session the CALL BEFORE it in the flow handed out: the
        // association answers for the sign-in's session, the verification for the
        // association's.
        let body = match operation {
            "VerifySoftwareToken" => json!({
                "Session": &fixture.association_session,
                "UserCode": USER_CODE,
            }),
            _ => json!({ "Session": &fixture.sign_in_session }),
        };
        let expected = sentence.replace("{pool}", &fixture.user_pool_id);
        assert_refused(&router, case, operation, &body, code, &expected).await;
    }
}
