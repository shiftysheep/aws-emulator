// SPDX-License-Identifier: CC0-1.0

//! A SECOND `AssociateSoftwareToken` for a user that is already enrolled in TOTP
//! MFA, driven exactly as an SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.AssociateSoftwareToken` /
//! `.AdminInitiateAuth` / `.AdminRespondToAuthChallenge` /
//! `.RespondToAuthChallenge`).
//!
//! RULE under test: **a private key an association has only handed out is
//! PENDING — it is `VerifySoftwareToken` that "marks the user's software token MFA
//! status as verified" (this service's model) — so until a verification succeeds
//! for it, the ENROLLED key stays the only one whose one-time password answers a
//! `SOFTWARE_TOKEN_MFA` challenge, and the user's registered factor, its
//! `UserMFASettingList` and its `PreferredMfaSetting` are untouched.** Each
//! association answers with a fresh key of its own ("a unique private key that
//! Amazon Cognito generates and returns in the API response",
//! `AssociateSoftwareToken` in this service's model), so the call always
//! terminates with a `SecretCode`; a code derived from such a pending key is
//! refused as the code that does not match this user's factor — HTTP 400,
//! `CodeMismatchException` and the fixed sentence `Invalid code received for
//! user` — while a code from the enrolled key completes the challenge with an
//! `AuthenticationResult` whose access token resolves to that same user.
//!
//! The rows span what the rule generalises over: HOW MANY unverified
//! associations stand (one, two, three), WHICH of the pending keys the refused
//! code comes from (the newest, and one a later association superseded), and
//! WHICH challenge-response operation answers (the administrative one and the
//! user's own). The closing test is the control for "until a verification
//! succeeds": once `VerifySoftwareToken` registers the pending key, it is that
//! key the challenge is answered with and the key it replaced that is refused.
//! The sibling suite `sign_in_and_app_client_rules` states the same rule for the
//! single self-service case; the rows here are the ones it does not carry.
//!
//! The pools, app clients, users, access tokens, keys and challenge sessions are
//! all real: they come from `CreateUserPool`, `SetUserPoolMfaConfig`,
//! `CreateUserPoolClient`, `AdminCreateUser`, `AdminSetUserPassword`,
//! `AdminInitiateAuth`, `AssociateSoftwareToken`, `VerifySoftwareToken` and
//! `AdminSetUserMFAPreference`. The one-time passwords the suite presents are
//! computed from RFC 6238's definition over the key the association answered with
//! (`crate::software_token_setup::one_time_password`), so a wrong algorithm in
//! the service cannot be the reason a row passes.

use std::time::SystemTime;

use serde_json::{json, Map, Value};

use crate::software_token_setup::{
    app_client, current_step, dispatch, emulator, error_code, error_message, ok, ok_self_service,
    one_time_password, pool, Emulator, GOOD_PASSWORD,
};

/// The `UserMFASettingList` value TOTP MFA is reported under: "the possible values
/// in this list are `SMS_MFA`, `EMAIL_OTP`, and `SOFTWARE_TOKEN_MFA`" (this
/// service's model).
const SOFTWARE_TOKEN_MFA: &str = "SOFTWARE_TOKEN_MFA";

/// The `ChallengeResponses` entry a `SOFTWARE_TOKEN_MFA` response carries its
/// one-time password in (this service's model).
const SOFTWARE_TOKEN_MFA_CODE: &str = "SOFTWARE_TOKEN_MFA_CODE";

/// The class a one-time password this user's factor did not emit is refused with,
/// and the whole sentence it carries: fixed text naming no value from the request.
const CODE_MISMATCH: &str = "CodeMismatchException";
const CODE_MISMATCH_MESSAGE: &str = "Invalid code received for user";

/// The username every fixture user is created under.
const USERNAME: &str = "ada";

/// How many time steps either side of the current one a presented code is still
/// accepted at: RFC 6238's resynchronisation allowance ("we RECOMMEND that at most
/// one time step is allowed as the network delay"), which is the window a code from
/// the PENDING key must fall outside of for the refusal to be about the key rather
/// than about a value both keys happen to emit.
const DRIFT_STEPS: i64 = 1;

/// A pool with one app client holding one enrolled user, and that user's access
/// token and enrolled private key.
struct Enrolled {
    user_pool_id: String,
    client_id: String,
    access_token: String,
    secret_code: String,
}

/// Which challenge-response operation a row answers the sign-in's
/// `SOFTWARE_TOKEN_MFA` challenge with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Answerer {
    /// `AdminRespondToAuthChallenge`, which names the pool and is signed.
    Administrative,
    /// `RespondToAuthChallenge`, the user's own.
    SelfService,
}

/// A pool whose MFA is optional with TOTP offered, holding one user whose
/// authenticator is registered and preferred.
async fn enrolled(emulator: &Emulator, name: &str) -> Enrolled {
    let user_pool_id = pool(emulator, name, json!({})).await;
    ok(
        emulator,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": user_pool_id,
            "MfaConfiguration": "OPTIONAL",
            "SoftwareTokenMfaConfiguration": { "Enabled": true },
        }),
    )
    .await;
    let client_id = app_client(emulator, &user_pool_id, "totp-client", json!({})).await;
    ok(
        emulator,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        emulator,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = ok(
        emulator,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let access_token = signed_in["AuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a completed sign-in issues an access token: {signed_in}"))
        .to_string();

    let secret_code = associate(emulator, "the enrolment", &access_token).await;
    let verified = ok_self_service(
        emulator,
        "VerifySoftwareToken",
        &json!({
            "AccessToken": access_token,
            "UserCode": one_time_password(&secret_code, current_step(SystemTime::now())),
        }),
    )
    .await;
    assert_eq!(
        verified["Status"].as_str(),
        Some("SUCCESS"),
        "a code the minted key emits must register the authenticator, got {verified}"
    );
    ok(
        emulator,
        "AdminSetUserMFAPreference",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "SoftwareTokenMfaSettings": { "Enabled": true, "PreferredMfa": true },
        }),
    )
    .await;

    Enrolled {
        user_pool_id,
        client_id,
        access_token,
        secret_code,
    }
}

/// Begin a setup for the user `access_token` names, requiring success, and return
/// the key it answered with.
async fn associate(emulator: &Emulator, case: &str, access_token: &str) -> String {
    let payload = ok_self_service(
        emulator,
        "AssociateSoftwareToken",
        &json!({ "AccessToken": access_token }),
    )
    .await;
    payload["SecretCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a SecretCode, got {payload}"))
        .to_string()
}

/// Start an administrative password sign-in and return the challenge it is
/// answered with and that challenge's session.
async fn sign_in_challenge(emulator: &Emulator, fixture: &Enrolled, case: &str) -> (String, String) {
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
    let challenge = started["ChallengeName"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the sign-in owes a challenge, got {started}"))
        .to_string();
    let session = started["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the challenge carries a session, got {started}"))
        .to_string();
    (challenge, session)
}

/// Answer the outstanding `SOFTWARE_TOKEN_MFA` challenge `session` with `code`,
/// through the operation `answerer` names, and return the status and body.
async fn answer_challenge(
    emulator: &Emulator,
    fixture: &Enrolled,
    answerer: Answerer,
    session: &str,
    code: &str,
) -> (u16, Value) {
    let mut body = Map::new();
    if answerer == Answerer::Administrative {
        body.insert("UserPoolId".to_string(), json!(&fixture.user_pool_id));
    }
    body.insert("ClientId".to_string(), json!(&fixture.client_id));
    body.insert("ChallengeName".to_string(), json!(SOFTWARE_TOKEN_MFA));
    body.insert("Session".to_string(), json!(session));
    let mut responses = Map::new();
    responses.insert("USERNAME".to_string(), json!(USERNAME));
    responses.insert(SOFTWARE_TOKEN_MFA_CODE.to_string(), json!(code));
    body.insert("ChallengeResponses".to_string(), Value::Object(responses));
    let (operation, signed) = match answerer {
        Answerer::Administrative => ("AdminRespondToAuthChallenge", true),
        Answerer::SelfService => ("RespondToAuthChallenge", false),
    };
    dispatch(emulator, operation, &Value::Object(body), signed).await
}

/// A one-time password the key `presented` emits around the step `at` that the key
/// `enrolled` emits in NO step the challenge would accept.
///
/// The step `at` itself is tried FIRST, because reading the clock and the service
/// checking the password are two instants: a step boundary between them leaves the
/// current step's password one step off, which the service's resynchronisation
/// allowance still accepts, so the row keeps earning its refusal for coming from
/// the unverified key rather than for falling outside the window. A neighbouring
/// step is reached for only when both keys happen to emit the same six digits in
/// `at` — two independent 20-byte keys collide in a given step about once in a
/// million — since the refusal under test is about WHICH key the code came from.
fn code_only_this_key_emits(presented: &str, enrolled: &str, at: u64) -> String {
    let accepted: Vec<String> = (-DRIFT_STEPS..=DRIFT_STEPS)
        .map(|drift| one_time_password(enrolled, at.wrapping_add_signed(drift)))
        .collect();
    [0, DRIFT_STEPS, -DRIFT_STEPS]
        .into_iter()
        .map(|drift| one_time_password(presented, at.wrapping_add_signed(drift)))
        .find(|candidate| !accepted.contains(candidate))
        .unwrap_or_else(|| {
            panic!("two distinct keys cannot emit the same password in every step of the window")
        })
}

/// The strings of a JSON list member, and none for a member the answer leaves out.
/// A member that is present but is not a list of strings fails here rather than
/// being coerced, so a malformed answer cannot read as an expected one.
fn strings(member: &Value) -> Vec<String> {
    member
        .as_array()
        .map(|list| {
            list.iter()
                .map(|value| {
                    value
                        .as_str()
                        .unwrap_or_else(|| panic!("expected a list of strings, got {member}"))
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What `AdminGetUser` reports about the fixture user's MFA configuration.
async fn reported_mfa(emulator: &Emulator, fixture: &Enrolled) -> (Vec<String>, Option<String>) {
    let payload = ok(
        emulator,
        "AdminGetUser",
        &json!({ "UserPoolId": &fixture.user_pool_id, "Username": USERNAME }),
    )
    .await;
    (
        strings(&payload["UserMFASettingList"]),
        payload
            .get("PreferredMfaSetting")
            .and_then(Value::as_str)
            .map(ToString::to_string),
    )
}

/// Assert that the fixture user is still enrolled in, and still prefers, TOTP MFA.
async fn assert_still_enrolled(emulator: &Emulator, fixture: &Enrolled, case: &str) {
    let (settings, preferred) = reported_mfa(emulator, fixture).await;
    assert_eq!(
        (settings.as_slice(), preferred.as_deref()),
        (
            [SOFTWARE_TOKEN_MFA.to_string()].as_slice(),
            Some(SOFTWARE_TOKEN_MFA)
        ),
        "case {case:?}: the enrolled factor must be untouched, got {settings:?} / {preferred:?}"
    );
}

/// Answer a FRESH challenge with the key `secret_code` and assert the sign-in
/// completes for the fixture user.
async fn assert_key_completes_the_sign_in(
    emulator: &Emulator,
    fixture: &Enrolled,
    answerer: Answerer,
    secret_code: &str,
    case: &str,
) {
    let (challenge, session) = sign_in_challenge(emulator, fixture, case).await;
    assert_eq!(
        challenge, SOFTWARE_TOKEN_MFA,
        "case {case:?}: the preferred factor is the one challenged over, got {challenge:?}"
    );
    // The step AFTER the current one: inside the resynchronisation window the
    // service accepts, and past the step the enrolment's own verification
    // consumed, so it is a password that still authenticates.
    let code = one_time_password(secret_code, current_step(SystemTime::now()) + 1);
    let (status, payload) = answer_challenge(emulator, fixture, answerer, &session, &code).await;
    let access_token = payload["AuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the answered challenge owes tokens, got {status} with {payload}")
        })
        .to_string();
    let who = ok_self_service(
        emulator,
        "GetUser",
        &json!({ "AccessToken": access_token }),
    )
    .await;
    assert_eq!(
        who["Username"].as_str(),
        Some(USERNAME),
        "case {case:?}: the issued access token must resolve to the signed-in user, got {who}"
    );
}

/// Which of the standing pending keys a row presents a code from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Presented {
    /// The key the LAST association handed out.
    Newest,
    /// The key the FIRST of the further associations handed out, which a later
    /// association superseded.
    FirstPending,
}

/// One row: how many unverified associations stand, which of their keys the
/// refused code comes from, and which operation answers the challenge.
struct Row {
    case: &'static str,
    further_associations: usize,
    presented: Presented,
    answerer: Answerer,
}

/// The rows differ along the number of unverified associations, which pending key
/// the code comes from, and which challenge-response operation answers.
const ROWS: &[Row] = &[
    Row {
        case: "one unverified association, its code answered administratively",
        further_associations: 1,
        presented: Presented::Newest,
        answerer: Answerer::Administrative,
    },
    Row {
        case: "two unverified associations, the newest key's code",
        further_associations: 2,
        presented: Presented::Newest,
        answerer: Answerer::Administrative,
    },
    Row {
        case: "two unverified associations, the key a later association superseded",
        further_associations: 2,
        presented: Presented::FirstPending,
        answerer: Answerer::Administrative,
    },
    Row {
        case: "three unverified associations, the newest key's code answered by the user itself",
        further_associations: 3,
        presented: Presented::Newest,
        answerer: Answerer::SelfService,
    },
];

#[tokio::test]
async fn an_unverified_association_leaves_the_enrolled_authenticator_in_force() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = emulator();
        let fixture = enrolled(&emulator, &format!("pending-association-pool-{index}")).await;

        // Every further association ANSWERS, with a key of its own: the flow the
        // issue reports never terminating is a plain sequence of calls.
        let mut pending = Vec::new();
        for attempt in 0..row.further_associations {
            let secret_code = associate(
                &emulator,
                &format!("{case}: association {attempt}"),
                &fixture.access_token,
            )
            .await;
            assert!(
                secret_code != fixture.secret_code && !pending.contains(&secret_code),
                "case {case:?}: association {attempt} must mint a key of its own, got \
                 {secret_code:?} beside {pending:?} and the enrolled key"
            );
            pending.push(secret_code);
        }
        let presented = match row.presented {
            Presented::Newest => pending.last(),
            Presented::FirstPending => pending.first(),
        }
        .expect("every row stands at least one further association");

        // Nothing verified any of them, so the user's factor is still the one the
        // enrolment registered.
        assert_still_enrolled(&emulator, &fixture, case).await;

        let (challenge, session) = sign_in_challenge(&emulator, &fixture, case).await;
        assert_eq!(
            challenge, SOFTWARE_TOKEN_MFA,
            "case {case:?}: the preferred factor is the one challenged over, got {challenge:?}"
        );
        let (status, payload) = answer_challenge(
            &emulator,
            &fixture,
            row.answerer,
            &session,
            &code_only_this_key_emits(
                presented,
                &fixture.secret_code,
                current_step(SystemTime::now()),
            ),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, CODE_MISMATCH, CODE_MISMATCH_MESSAGE),
            "case {case:?}: a code from a key nothing verified is refused, got {status} with \
             {payload}"
        );
        assert!(
            payload.get("AuthenticationResult").is_none(),
            "case {case:?}: the refusal issues no tokens, got {payload}"
        );

        // The refused answer displaced nothing either.
        assert_still_enrolled(&emulator, &fixture, case).await;

        // And the ENROLLED key still completes a sign-in.
        assert_key_completes_the_sign_in(
            &emulator,
            &fixture,
            row.answerer,
            &fixture.secret_code,
            case,
        )
        .await;
    }
}

#[tokio::test]
async fn verifying_the_pending_key_is_what_replaces_the_enrolled_one() {
    let case = "a pending key a verification registered";
    let emulator = emulator();
    let fixture = enrolled(&emulator, "verified-replacement-pool").await;
    let replacement = associate(&emulator, case, &fixture.access_token).await;
    assert_ne!(
        replacement, fixture.secret_code,
        "case {case:?}: the replacement association mints a key of its own"
    );

    // The verification is what "marks the user's software token MFA status as
    // verified", so from here the replacement is the key in force.
    let verified = ok_self_service(
        &emulator,
        "VerifySoftwareToken",
        &json!({
            "AccessToken": &fixture.access_token,
            "UserCode": one_time_password(&replacement, current_step(SystemTime::now())),
        }),
    )
    .await;
    assert_eq!(
        verified["Status"].as_str(),
        Some("SUCCESS"),
        "case {case:?}: a code the pending key emits registers it, got {verified}"
    );

    // Registering a replacement changes nothing about WHICH factor the user holds.
    assert_still_enrolled(&emulator, &fixture, case).await;

    // The key the replacement displaced now answers nothing.
    let (challenge, session) = sign_in_challenge(&emulator, &fixture, case).await;
    assert_eq!(
        challenge, SOFTWARE_TOKEN_MFA,
        "case {case:?}: the preferred factor is the one challenged over, got {challenge:?}"
    );
    let (status, payload) = answer_challenge(
        &emulator,
        &fixture,
        Answerer::Administrative,
        &session,
        &code_only_this_key_emits(
            &fixture.secret_code,
            &replacement,
            current_step(SystemTime::now()),
        ),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (400, CODE_MISMATCH, CODE_MISMATCH_MESSAGE),
        "case {case:?}: the replaced key's code is refused, got {status} with {payload}"
    );

    // And the key the verification registered is the one that completes the
    // sign-in.
    assert_key_completes_the_sign_in(
        &emulator,
        &fixture,
        Answerer::Administrative,
        &replacement,
        case,
    )
    .await;
}
