// SPDX-License-Identifier: CC0-1.0

//! Replacing an already-enrolled TOTP authenticator: a second
//! `AssociateSoftwareToken` for the same user mints a NEW private key, and the
//! `VerifySoftwareToken` of a code from that key puts it in force in place of the
//! one it replaces.
//!
//! The rule under test: **the authenticator a `SOFTWARE_TOKEN_MFA` challenge is
//! answered against is the key of the LAST verification, and a verification of an
//! already-activated factor leaves that factor in service** — "begins setup of
//! time-based one-time password (TOTP) multi-factor authentication (MFA) for a
//! user, with a unique private key that Amazon Cognito generates"
//! (`AssociateSoftwareToken`) and `VerifySoftwareToken` "marks the user's software
//! token MFA status as verified" (this service's model) — so a code from the
//! replaced key is refused at that challenge while a code from the new key, of any
//! time step the sign-in has not spent, completes the sign-in.
//!
//! The one-time passwords are computed here from the keys the associations
//! answered with ([`super::software_token_setup::one_time_password`]), over the
//! time steps the test names, so no row waits for a step boundary to pass: the
//! service accepts a code of one step either side of the current one, which is
//! what lets a later step's code stand for "a step this sign-in has not spent".

use std::time::SystemTime;

use serde_json::{json, Value};

use super::software_token_setup::{
    app_client, current_step, dispatch, emulator, error_code, error_message, ok, ok_self_service,
    one_time_password, pool, Emulator, GOOD_PASSWORD,
};

/// The user every fixture of this suite enrols an authenticator for.
const USERNAME: &str = "ada";

/// The challenge a user whose preferred factor is the software token owes.
const SOFTWARE_TOKEN_MFA: &str = "SOFTWARE_TOKEN_MFA";

/// The sentence a code that is none the user's authenticator emits earns at the
/// `SOFTWARE_TOKEN_MFA` challenge.
const INVALID_CODE: &str = "Invalid code received for user";

/// A pool whose MFA is optional with TOTP activated, one app client and one user
/// signed in with a permanent password.
struct Enrolled {
    user_pool_id: String,
    client_id: String,
    access_token: String,
}

/// Build [`Enrolled`] in a pool named `name`.
async fn enrolled_fixture(emulator: &Emulator, name: &str) -> Enrolled {
    let user_pool_id = pool(emulator, name, json!({})).await;
    ok(
        emulator,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": &user_pool_id,
            "MfaConfiguration": "OPTIONAL",
            "SoftwareTokenMfaConfiguration": { "Enabled": true },
        }),
    )
    .await;
    let client_id = app_client(emulator, &user_pool_id, "totp-client", json!({})).await;
    ok(
        emulator,
        "AdminCreateUser",
        &json!({ "UserPoolId": &user_pool_id, "Username": USERNAME }),
    )
    .await;
    ok(
        emulator,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = ok_self_service(
        emulator,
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
        .unwrap_or_else(|| panic!("the first sign-in issues an access token, got {signed_in}"))
        .to_string();
    Enrolled {
        user_pool_id,
        client_id,
        access_token,
    }
}

/// Begin a setup for the signed-in user and return the key it minted.
async fn associate(emulator: &Emulator, access_token: &str, case: &str) -> String {
    let answered = ok_self_service(
        emulator,
        "AssociateSoftwareToken",
        &json!({ "AccessToken": access_token }),
    )
    .await;
    answered["SecretCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an association reports a key, got {answered}"))
        .to_string()
}

/// Present `user_code` as the proof the user's authenticator holds the key the
/// last association minted, and return the status and body of the answer.
async fn verify(emulator: &Emulator, access_token: &str, user_code: &str) -> (u16, Value) {
    dispatch(
        emulator,
        "VerifySoftwareToken",
        &json!({ "AccessToken": access_token, "UserCode": user_code }),
        false,
    )
    .await
}

/// Start an administrative sign-in and return the challenge it answers with and
/// the session that challenge is answered on.
async fn challenge(emulator: &Emulator, fixture: &Enrolled, case: &str) -> (String, String) {
    let started = ok(
        emulator,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": &fixture.user_pool_id,
            "ClientId": &fixture.client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let name = started["ChallengeName"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the sign-in owes a factor, got {started}"))
        .to_string();
    let session = started["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the challenge carries a session, got {started}"))
        .to_string();
    (name, session)
}

/// Answer the `SOFTWARE_TOKEN_MFA` challenge `session` with `user_code`.
async fn answer_challenge(
    emulator: &Emulator,
    fixture: &Enrolled,
    session: &str,
    user_code: &str,
) -> (u16, Value) {
    dispatch(
        emulator,
        "AdminRespondToAuthChallenge",
        &json!({
            "UserPoolId": &fixture.user_pool_id,
            "ClientId": &fixture.client_id,
            "ChallengeName": SOFTWARE_TOKEN_MFA,
            "Session": session,
            "ChallengeResponses": {
                "USERNAME": USERNAME,
                "SOFTWARE_TOKEN_MFA_CODE": user_code,
            },
        }),
        true,
    )
    .await
}

/// Activate the software token as the user's preferred factor.
async fn prefer_software_token(emulator: &Emulator, access_token: &str) {
    ok_self_service(
        emulator,
        "SetUserMFAPreference",
        &json!({
            "AccessToken": access_token,
            "SoftwareTokenMfaSettings": { "Enabled": true, "PreferredMfa": true },
        }),
    )
    .await;
}

#[tokio::test]
async fn a_second_association_replaces_the_authenticator_the_first_one_enrolled() {
    let emulator = emulator();
    let fixture = enrolled_fixture(&emulator, "totp-replacement-pool").await;
    let step = current_step(SystemTime::now());

    // The first enrolment: a key, a code from it, and the factor activated for
    // the user — the state a replacement starts from.
    let first = associate(&emulator, &fixture.access_token, "the first setup").await;
    let (status, answered) = verify(
        &emulator,
        &fixture.access_token,
        &one_time_password(&first, step),
    )
    .await;
    assert_eq!(
        (status, answered["Status"].as_str()),
        (200, Some("SUCCESS")),
        "case {:?}: expected a verified authenticator, got {status} with {answered}",
        "the first verification"
    );
    prefer_software_token(&emulator, &fixture.access_token).await;

    // The REPLACEMENT: a fresh key, which is a different one, verified with a
    // code of its own.
    let second = associate(&emulator, &fixture.access_token, "the second setup").await;
    assert_ne!(
        second, first,
        "case {:?}: a second association must mint a key of its own, got the first one again",
        "the replacement key"
    );
    let (status, answered) = verify(
        &emulator,
        &fixture.access_token,
        &one_time_password(&second, step),
    )
    .await;
    assert_eq!(
        (status, answered["Status"].as_str()),
        (200, Some("SUCCESS")),
        "case {:?}: expected the replacement to be verified, got {status} with {answered}",
        "the second verification"
    );

    // The factor is still in service, and it is the REPLACEMENT the challenge is
    // answered against: a code from the key that was replaced authenticates
    // nobody, and one from the new key completes the sign-in.
    let (name, session) = challenge(&emulator, &fixture, "the sign-in after the replacement").await;
    assert_eq!(
        name, SOFTWARE_TOKEN_MFA,
        "case {:?}: expected the software-token challenge, got {name:?}",
        "the sign-in after the replacement"
    );
    let (status, refused) = answer_challenge(
        &emulator,
        &fixture,
        &session,
        &one_time_password(&first, step + 1),
    )
    .await;
    assert_eq!(
        (
            status,
            error_code(&refused).rsplit('#').next().unwrap_or_default(),
            error_message(&refused)
        ),
        (400, "CodeMismatchException", INVALID_CODE),
        "case {:?}: expected the replaced key's code to be refused, got {status} with {refused}",
        "the replaced key's code"
    );
    let (status, signed_in) = answer_challenge(
        &emulator,
        &fixture,
        &session,
        &one_time_password(&second, step + 1),
    )
    .await;
    assert!(
        status == 200
            && signed_in["AuthenticationResult"]["AccessToken"]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
        "case {:?}: expected tokens for the replacement key's code, got {status} with {signed_in}",
        "the replacement key's code"
    );
}
