// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the refusal of a challenge response and of a sign-in
//! that names a challenge, driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rules under test, each one a class of refusal rather than one request:
//!
//! 1. **A value naming a challenge is judged against the service's own catalog
//!    first.** "Available challenges are `PASSWORD`, `PASSWORD_SRP`, `EMAIL_OTP`,
//!    `SMS_OTP`, and `WEB_AUTHN`"
//!    (`smithy_query(query="doc",shape="RespondToAuthChallengeRequest",member="ChallengeResponses")`),
//!    so a `SELECT_CHALLENGE` answer or a `PREFERRED_CHALLENGE` naming something
//!    outside the catalog it is judged against is an invalid parameter whose
//!    sentence LISTS that catalog — the SERVICE's, which no pool's configuration
//!    narrows — while a value that IS in it and is not offered for this pool and
//!    user is refused as the unavailable challenge it is when a response SELECTS
//!    it, and is merely dropped, for the choice between the available factors,
//!    when a sign-in names it as its PREFERENCE.
//! 2. **A challenge belongs to the flow that serves it.** The choice-based
//!    challenges are the ones `ALLOW_USER_AUTH` enables
//!    (`CreateUserPoolClient.ExplicitAuthFlows`), so a response naming one of
//!    them through an app client that does not enable that flow names a
//!    challenge that client has none of, and says so naming the challenge and
//!    the flow — decided on the app client the REQUEST names, before the session
//!    it presents is resolved.
//! 3. **A factor the challenge did not offer cannot be triggered.** A
//!    `SELECT_MFA_TYPE` answer is made from the factors the challenge listed in
//!    its `MFAS_CAN_CHOOSE`, so one naming another method starts no challenge,
//!    changes none of the user's MFA settings and is refused as the
//!    unauthorized selection it is.
//! 4. **A factor that is GONE is reported by the error modelled for it.** A
//!    `SOFTWARE_TOKEN_MFA` response from a user whose authenticator was deleted
//!    while the challenge stood earns `SoftwareTokenMFANotFoundException`
//!    (`smithy_query(query="operation",operation="RespondToAuthChallenge")`
//!    binds it, httpError 400) rather than the MFA-method-not-found of a factor
//!    delivered as a message.
//!
//! Each table spans what its rule generalises over — the value named, whether it
//! is in the catalog at all, which app client answers, which factor is chosen —
//! and every assertion names its case and reports what the call answered.

use std::time::{Duration, SystemTime};

use serde_json::{json, Map, Value};

use super::software_token_setup::{
    app_client, current_step, dispatch, emulator, error_code, error_message, ok, ok_self_service,
    one_time_password, pool, Emulator, GOOD_PASSWORD,
};

/// The user every fixture of this suite signs in as.
const USERNAME: &str = "ada";

/// An address the email factor is delivered to.
const EMAIL_ADDRESS: &str = "ada@example.com";

/// The IAM role a pool publishes its text messages as
/// (`SmsConfigurationType.SnsCallerArn`), which a pool allowing the text-message
/// one-time password as a first factor has to name.
const SNS_CALLER_ARN: &str = "arn:aws:iam::000000000000:role/sms-caller";

/// The sentence a `PREFERRED_CHALLENGE` naming no challenge of the service's own
/// catalog earns: that catalog, listed, which no pool narrows.
const PREFERRED_UNSUPPORTED: &str =
    "The preferred challenge must be one of the supported challenges. \
     [PASSWORD, PASSWORD_SRP, SMS_OTP, EMAIL_OTP, WEB_AUTHN]";

/// The challenges the SERVICE supports as a `SELECT_CHALLENGE` answer, in the
/// order the refusal lists them: the first-factor challenges and the software
/// token, which "can only be used as an MFA factor"
/// (`smithy_query(query="doc",shape="AuthFactorType")` for the factor, listed by
/// `ChallengeNameType` as a challenge) and is selectable without being a first
/// factor. Fixed for every pool: no `AllowedFirstAuthFactors` narrows it.
const SELECTABLE_ANSWERS: [&str; 6] = [
    "PASSWORD",
    "PASSWORD_SRP",
    "SMS_OTP",
    "EMAIL_OTP",
    "WEB_AUTHN",
    "SOFTWARE_TOKEN_MFA",
];

/// The sentence a `SELECT_CHALLENGE` answer naming no challenge of the catalog
/// earns: the service's own set of selectable answers, listed, with nothing of the
/// request and nothing of the pool in it.
fn selected_unsupported() -> String {
    format!(
        "The selected challenge must be one of the supported challenges. [{}]",
        SELECTABLE_ANSWERS.join(", ")
    )
}

/// The sentence a value that IS one of the catalog's challenges but is not
/// offered for this pool and user earns, when a `SELECT_CHALLENGE` answer SELECTS
/// it. A `PREFERRED_CHALLENGE` naming it earns no refusal at all: the preference
/// is dropped and the choice is offered instead.
const SELECTED_UNAVAILABLE: &str = "The selected challenge is not available.";

/// The sentence a response naming a choice-based challenge through an app client
/// that does not enable the choice-based flow earns.
const SELECT_CHALLENGE_NEEDS_USER_AUTH: &str =
    "The SELECT_CHALLENGE challenge can only be used with the USER_AUTH AuthFlow.";

/// The sentence a `SELECT_MFA_TYPE` answer naming a method the challenge did not
/// offer earns (Amazon Cognito spells it with three n's).
const CHOSEN_MFA_NOT_TRIGGERABLE: &str = "The chosen MFA method cannnot be triggered.";

/// The sentence a `SOFTWARE_TOKEN_MFA` answer earns once the user's authenticator
/// is gone.
const SOFTWARE_TOKEN_ABSENT: &str = "Software Token MFA does not exist for the user.";

/// A public value of the exchange's group, as a client library of the
/// secure-remote-password handshake presents it: the hexadecimal `SRP_A` a
/// `PASSWORD_SRP` selection carries.
const SRP_A: &str = "9b1dc5f1d3b2b0a7e4cd3f6f7a1b2c3d4e5f60718293a4b5c6d7e8f901234567";

/// How long a one-time-password presentation keeps being read afresh and
/// presented again, and how long it waits between tries: one time step lasts 30 s,
/// so a step boundary crossed between reading the clock and the service checking
/// the password leaves that password outside the accepted window. Generous, and
/// the loop waits for the CONDITION rather than for a fixed time.
const PRESENT_CODE_DEADLINE: Duration = Duration::from_secs(150);
const PRESENT_CODE_POLL: Duration = Duration::from_millis(200);

/// A pool admitting the first authentication factors it is created with, with one
/// app client that enables the choice-based flow and one user holding a permanent
/// password.
struct Choice {
    user_pool_id: String,
    client_id: String,
}

/// Build [`Choice`] in a pool named `name` admitting `factors` as its first
/// authentication factors.
async fn choice_fixture(emulator: &Emulator, name: &str, factors: &[&str]) -> Choice {
    let mut configuration = json!({
        "UserPoolTier": "ESSENTIALS",
        "Policies": { "SignInPolicy": { "AllowedFirstAuthFactors": factors } },
    });
    // A pool may allow the text-message one-time password as a first factor only
    // where it names the Amazon SNS caller that would send the code, so a pool
    // listing that factor is created with one.
    if factors.contains(&"SMS_OTP") {
        configuration["SmsConfiguration"] = json!({ "SnsCallerArn": SNS_CALLER_ARN });
    }
    let user_pool_id = pool(emulator, name, configuration).await;
    let client_id = app_client(
        emulator,
        &user_pool_id,
        "choice-client",
        json!({ "ExplicitAuthFlows": ["ALLOW_USER_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"] }),
    )
    .await;
    ok(
        emulator,
        "AdminCreateUser",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
        }),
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
    Choice {
        user_pool_id,
        client_id,
    }
}

/// Start a choice-based sign-in through `client_id` and return the `Session` the
/// `SELECT_CHALLENGE` it answers with carries.
async fn select_challenge_session(emulator: &Emulator, client_id: &str, case: &str) -> String {
    let started = ok_self_service(
        emulator,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": { "USERNAME": USERNAME },
        }),
    )
    .await;
    assert_eq!(
        started["ChallengeName"].as_str(),
        Some("SELECT_CHALLENGE"),
        "case {case:?}: the sign-in must offer the choice, got {started}"
    );
    started["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the choice carries a session, got {started}"))
        .to_string()
}

/// Answer the `SELECT_CHALLENGE` session `session` through `client_id` with
/// `responses` merged into the entries every challenge requires.
async fn answer_selection(
    emulator: &Emulator,
    client_id: &str,
    session: &str,
    responses: Value,
) -> (u16, Value) {
    let mut challenge_responses = Map::new();
    challenge_responses.insert("USERNAME".to_string(), json!(USERNAME));
    if let Some(members) = responses.as_object() {
        for (name, value) in members {
            challenge_responses.insert(name.clone(), value.clone());
        }
    }
    dispatch(
        emulator,
        "RespondToAuthChallenge",
        &json!({
            "ClientId": client_id,
            "ChallengeName": "SELECT_CHALLENGE",
            "Session": session,
            "ChallengeResponses": Value::Object(challenge_responses),
        }),
        false,
    )
    .await
}

/// One row of the selection table: the value a `SELECT_CHALLENGE` answer names,
/// the other entries it carries, and what the answer is served or refused with.
struct SelectionRow {
    case: &'static str,
    answer: &'static str,
    /// The challenge's own entries beside the `ANSWER`.
    entries: fn() -> Value,
    /// Which refusal the row earns, or `None` for a selection that is ANSWERED.
    refusal: Option<Refusal>,
}

/// Which of the two refusals an unanswered selection earns.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// The value names no challenge of the service's catalog at all, so the
    /// sentence lists what this POOL supports as a first factor.
    Unsupported,
    /// The value names one of the catalog's challenges that this pool and user do
    /// not offer.
    Unavailable,
}

/// The rows span what the rule generalises over: a value that names no challenge
/// of this service at all, one that names a challenge of another stage of the
/// sign-in, a factor that is selectable but is only ever a second one, the
/// catalog's own challenges that a password-only pool does not admit, and — the
/// control — the two such a pool does admit, including the secure-remote-password
/// one the issue that reported this class never cited.
const SELECTION_ROWS: &[SelectionRow] = &[
    SelectionRow {
        case: "a value that names no challenge of this service",
        answer: "SECURITY_QUESTION",
        entries: || json!({}),
        refusal: Some(Refusal::Unsupported),
    },
    SelectionRow {
        case: "a challenge of another stage of the sign-in",
        answer: "PASSWORD_VERIFIER",
        entries: || json!({}),
        refusal: Some(Refusal::Unsupported),
    },
    SelectionRow {
        case: "the text-message second factor, which no selection names",
        answer: "SMS_MFA",
        entries: || json!({}),
        refusal: Some(Refusal::Unsupported),
    },
    SelectionRow {
        case: "a factor that is selectable and is only ever a second one",
        answer: "SOFTWARE_TOKEN_MFA",
        entries: || json!({}),
        refusal: Some(Refusal::Unavailable),
    },
    SelectionRow {
        case: "the email one-time password, which this pool does not admit",
        answer: "EMAIL_OTP",
        entries: || json!({}),
        refusal: Some(Refusal::Unavailable),
    },
    SelectionRow {
        case: "a passkey, which this pool does not admit",
        answer: "WEB_AUTHN",
        entries: || json!({}),
        refusal: Some(Refusal::Unavailable),
    },
    SelectionRow {
        case: "the password factor the pool admits",
        answer: "PASSWORD",
        entries: || json!({ "PASSWORD": GOOD_PASSWORD }),
        refusal: None,
    },
    SelectionRow {
        case: "the secure-remote-password factor the pool admits",
        answer: "PASSWORD_SRP",
        entries: || json!({ "SRP_A": SRP_A }),
        refusal: None,
    },
];

#[tokio::test]
async fn a_selection_is_judged_against_the_catalog_before_the_pools_own_factors() {
    let emulator = emulator();
    // Three pools, so the sentence is shown to carry the SERVICE's own catalog
    // rather than anything read off the pool: one admits the password factor
    // alone, one admits three, and one lists the text-message factor beside the
    // caller its codes would be sent through — and every one of them is refused
    // with the same sentence.
    let pools: [(&str, &[&str]); 3] = [
        ("selection-wording-pool", &["PASSWORD"]),
        (
            "selection-wording-wider-pool",
            &["PASSWORD", "EMAIL_OTP", "WEB_AUTHN"],
        ),
        (
            "selection-wording-text-message-pool",
            &["PASSWORD", "SMS_OTP"],
        ),
    ];

    for (pool_name, factors) in pools {
        let fixture = choice_fixture(&emulator, pool_name, factors).await;
        let unsupported = selected_unsupported();
        for row in SELECTION_ROWS {
            let case = format!("{} on {pool_name}", row.case);
            let case = case.as_str();
            // The wider pool offers the email factor to a user that holds no
            // verified address for it, so the row that names it is unoffered
            // there as well, for the user's reason rather than the pool's.
            // A session answers once, so every row is judged on a fresh choice.
            let session = select_challenge_session(&emulator, &fixture.client_id, case).await;
            let mut responses = Map::new();
            responses.insert("ANSWER".to_string(), json!(row.answer));
            if let Some(members) = (row.entries)().as_object() {
                for (name, value) in members {
                    responses.insert(name.clone(), value.clone());
                }
            }
            let (status, payload) = answer_selection(
                &emulator,
                &fixture.client_id,
                &session,
                Value::Object(responses),
            )
            .await;

            let Some(refusal) = row.refusal else {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a selection the pool admits is answered, got {status} with \
                     {payload}"
                );
                continue;
            };
            let expected = match refusal {
                Refusal::Unsupported => unsupported.as_str(),
                Refusal::Unavailable => SELECTED_UNAVAILABLE,
            };
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "InvalidParameterException", expected),
                "case {case:?}: expected {expected:?}, got {status} with {payload}"
            );
            assert!(
                !error_message(&payload).contains(row.answer)
                    || SELECTABLE_ANSWERS.contains(&row.answer),
                "case {case:?}: the sentence quotes no value from the request, got {:?}",
                error_message(&payload)
            );
            assert!(
                payload.get("AuthenticationResult").is_none(),
                "case {case:?}: a refused selection issues no tokens, got {payload}"
            );
        }
    }
}

/// One row of the preference table: the `PREFERRED_CHALLENGE` a `USER_AUTH`
/// sign-in names, and the refusal it earns.
struct PreferenceRow {
    case: &'static str,
    preferred: &'static str,
    refusal: &'static str,
}

/// The rows span the values the parameter may name that are OUTSIDE the service's
/// own catalog of first-factor challenges, which is the one defect of the
/// parameter itself: a value that names a challenge of the catalog this pool does
/// not admit is a preference the service cannot honour rather than a bad
/// parameter, so it is answered with the choice between the available factors
/// (`a_preference_the_pool_cannot_honour_falls_back_to_the_choice`).
const PREFERENCE_ROWS: &[PreferenceRow] = &[
    PreferenceRow {
        case: "a value that names no challenge of this service",
        preferred: "SECURITY_QUESTION",
        refusal: PREFERRED_UNSUPPORTED,
    },
    PreferenceRow {
        case: "a factor that is only ever a second one",
        preferred: "SOFTWARE_TOKEN_MFA",
        refusal: PREFERRED_UNSUPPORTED,
    },
    PreferenceRow {
        case: "the text-message second factor",
        preferred: "SMS_MFA",
        refusal: PREFERRED_UNSUPPORTED,
    },
];

#[tokio::test]
async fn a_preferred_challenge_is_judged_against_the_catalog_the_same_way() {
    let emulator = emulator();
    let fixture = choice_fixture(&emulator, "preference-wording-pool", &["PASSWORD"]).await;

    for row in PREFERENCE_ROWS {
        let case = row.case;
        let (status, payload) = dispatch(
            &emulator,
            "InitiateAuth",
            &json!({
                "ClientId": &fixture.client_id,
                "AuthFlow": "USER_AUTH",
                "AuthParameters": { "USERNAME": USERNAME, "PREFERRED_CHALLENGE": row.preferred },
            }),
            false,
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, "InvalidParameterException", row.refusal),
            "case {case:?}: expected {:?}, got {status} with {payload}",
            row.refusal
        );
    }

    // The control: a preference the pool DOES admit is served the challenge that
    // presents it, so the refusals above are computed from the value named and
    // from stored state rather than answered to every preference.
    let served = ok_self_service(
        &emulator,
        "InitiateAuth",
        &json!({
            "ClientId": &fixture.client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": {
                "USERNAME": USERNAME,
                "PREFERRED_CHALLENGE": "PASSWORD_SRP",
                "SRP_A": SRP_A,
            },
        }),
    )
    .await;
    assert_eq!(
        served["ChallengeName"].as_str(),
        Some("PASSWORD_VERIFIER"),
        "the admitted preference must be served its own challenge, got {served}"
    );
}

#[tokio::test]
async fn a_choice_challenge_is_answerable_only_through_a_client_that_enables_the_flow() {
    let emulator = emulator();
    let fixture = choice_fixture(&emulator, "choice-flow-gate-pool", &["PASSWORD"]).await;
    // An app client of the SAME pool that enables every other flow but this one,
    // and one of ANOTHER pool: the gate is on the app client the request names.
    let other_flows = app_client(
        &emulator,
        &fixture.user_pool_id,
        "no-user-auth-client",
        json!({
            "ExplicitAuthFlows": [
                "ALLOW_USER_PASSWORD_AUTH",
                "ALLOW_USER_SRP_AUTH",
                "ALLOW_REFRESH_TOKEN_AUTH",
            ],
        }),
    )
    .await;
    let other_pool =
        choice_fixture(&emulator, "choice-flow-gate-other-pool", &["PASSWORD"]).await;
    let other_pool_client = app_client(
        &emulator,
        &other_pool.user_pool_id,
        "other-pool-no-user-auth",
        json!({ "ExplicitAuthFlows": ["ALLOW_REFRESH_TOKEN_AUTH"] }),
    )
    .await;

    // (case, the app client the answer comes through, whether it enables the flow)
    let rows: [(&str, &str, bool); 3] = [
        (
            "another app client of the pool, without the choice-based flow",
            other_flows.as_str(),
            false,
        ),
        (
            "an app client of another pool, without the choice-based flow",
            other_pool_client.as_str(),
            false,
        ),
        (
            "the app client the choice was served through",
            fixture.client_id.as_str(),
            true,
        ),
    ];

    for (case, answering_client, enables) in rows {
        let session = select_challenge_session(&emulator, &fixture.client_id, case).await;
        let (status, payload) = answer_selection(
            &emulator,
            answering_client,
            &session,
            json!({ "ANSWER": "PASSWORD", "PASSWORD": GOOD_PASSWORD }),
        )
        .await;
        if enables {
            assert_eq!(
                status, 200,
                "case {case:?}: the client that enables the flow answers the choice, got \
                 {status} with {payload}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                400,
                "InvalidParameterException",
                SELECT_CHALLENGE_NEEDS_USER_AUTH
            ),
            "case {case:?}: expected the challenge/flow refusal, got {status} with {payload}"
        );
        assert!(
            payload.get("AuthenticationResult").is_none(),
            "case {case:?}: the refusal issues no tokens, got {payload}"
        );
    }
}

/// A pool whose MFA is optional with the software token and the email factor
/// offered, holding one user that has REGISTERED an authenticator.
struct Enrolled {
    user_pool_id: String,
    client_id: String,
    /// The key the association minted, which the authenticator this suite stands
    /// in for is provisioned with.
    secret_code: String,
}

/// Build [`Enrolled`] in a pool named `name`.
async fn enrolled(emulator: &Emulator, name: &str) -> Enrolled {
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
    let client_id = app_client(emulator, &user_pool_id, "mfa-wording-client", json!({})).await;
    ok(
        emulator,
        "AdminCreateUser",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
            "UserAttributes": [
                { "Name": "email", "Value": EMAIL_ADDRESS },
                { "Name": "email_verified", "Value": "true" },
            ],
        }),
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
    // The first sign-in completes, since no factor is activated yet: its access
    // token is what registers the authenticator.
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
        .unwrap_or_else(|| panic!("the first sign-in issues an access token: {signed_in}"))
        .to_string();
    let associated = ok_self_service(
        emulator,
        "AssociateSoftwareToken",
        &json!({ "AccessToken": &access_token }),
    )
    .await;
    let secret_code = associated["SecretCode"]
        .as_str()
        .expect("the association reports a key")
        .to_string();
    // The registration presents the password of the step BEFORE this one, which
    // the resynchronisation window accepts, so the code a SIGN-IN then presents
    // is still unspent. The step is read afresh on every try.
    let deadline = SystemTime::now() + PRESENT_CODE_DEADLINE;
    loop {
        let step = current_step(SystemTime::now());
        let (status, payload) = dispatch(
            emulator,
            "VerifySoftwareToken",
            &json!({
                "AccessToken": &access_token,
                "UserCode": one_time_password(&secret_code, step.saturating_sub(1)),
            }),
            false,
        )
        .await;
        if status == 200 {
            break;
        }
        assert!(
            SystemTime::now() < deadline,
            "the registration must take the authenticator's own password, got {status} with \
             {payload}"
        );
        ::tokio::time::sleep(PRESENT_CODE_POLL).await;
    }
    Enrolled {
        user_pool_id,
        client_id,
        secret_code,
    }
}

/// Activate `settings` as the user's MFA preference.
async fn prefer(emulator: &Emulator, fixture: &Enrolled, settings: Value) {
    let mut body = Map::new();
    body.insert("UserPoolId".to_string(), json!(fixture.user_pool_id));
    body.insert("Username".to_string(), json!(USERNAME));
    if let Some(members) = settings.as_object() {
        for (name, value) in members {
            body.insert(name.clone(), value.clone());
        }
    }
    ok(emulator, "AdminSetUserMFAPreference", &Value::Object(body)).await;
}

/// The `UserMFASettingList` the pool holds for the user.
async fn activated_factors(emulator: &Emulator, fixture: &Enrolled) -> Vec<String> {
    let read = ok(
        emulator,
        "AdminGetUser",
        &json!({ "UserPoolId": &fixture.user_pool_id, "Username": USERNAME }),
    )
    .await;
    read["UserMFASettingList"]
        .as_array()
        .map(|settings| {
            settings
                .iter()
                .map(|setting| setting.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Start a password sign-in and return the challenge it is answered with and its
/// session.
async fn sign_in_challenge(emulator: &Emulator, fixture: &Enrolled, case: &str) -> (String, String) {
    let started = ok_self_service(
        emulator,
        "InitiateAuth",
        &json!({
            "ClientId": &fixture.client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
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

#[tokio::test]
async fn an_mfa_method_the_challenge_did_not_offer_is_refused_as_untriggerable() {
    let emulator = emulator();
    let fixture = enrolled(&emulator, "mfa-selection-wording-pool").await;
    // Two factors activated and NEITHER preferred, so the sign-in asks which to
    // present and the choice lists exactly those two.
    prefer(
        &emulator,
        &fixture,
        json!({
            "SoftwareTokenMfaSettings": { "Enabled": true, "PreferredMfa": false },
            "EmailMfaSettings": { "Enabled": true, "PreferredMfa": false },
        }),
    )
    .await;
    let before = activated_factors(&emulator, &fixture).await;

    // The rows differ along the method named: one the pool offers but this user
    // has not activated, one that names no MFA method at all, and — the control —
    // one the challenge listed.
    let rows: [(&str, &str, Option<&str>); 3] = [
        (
            "the text-message factor, which this user has not activated",
            "SMS_MFA",
            Some(CHOSEN_MFA_NOT_TRIGGERABLE),
        ),
        (
            // This sentence is the emulator's own: no recording of a value that
            // names no MFA method at all is available, so the row holds the
            // distinction rather than the wording.
            "a value that names no MFA method at all",
            "SECURITY_QUESTION",
            Some(
                "Invalid ANSWER for SELECT_MFA_TYPE. Valid values are SMS_MFA, EMAIL_OTP, \
                 SOFTWARE_TOKEN_MFA",
            ),
        ),
        (
            "the software token the challenge listed",
            "SOFTWARE_TOKEN_MFA",
            None,
        ),
    ];

    for (case, answer, refusal) in rows {
        let (challenge, session) = sign_in_challenge(&emulator, &fixture, case).await;
        assert_eq!(
            challenge, "SELECT_MFA_TYPE",
            "case {case:?}: two activated factors ask the caller to choose, got {challenge:?}"
        );
        let (status, payload) = dispatch(
            &emulator,
            "RespondToAuthChallenge",
            &json!({
                "ClientId": &fixture.client_id,
                "ChallengeName": "SELECT_MFA_TYPE",
                "Session": session,
                "ChallengeResponses": { "USERNAME": USERNAME, "ANSWER": answer },
            }),
            false,
        )
        .await;
        match refusal {
            None => assert_eq!(
                (status, payload["ChallengeName"].as_str()),
                (200, Some("SOFTWARE_TOKEN_MFA")),
                "case {case:?}: a listed method is served its own challenge, got {status} with \
                 {payload}"
            ),
            Some(sentence) if sentence == CHOSEN_MFA_NOT_TRIGGERABLE => assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "NotAuthorizedException", sentence),
                "case {case:?}: expected {sentence:?}, got {status} with {payload}"
            ),
            Some(sentence) => assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "InvalidParameterException", sentence),
                "case {case:?}: expected {sentence:?}, got {status} with {payload}"
            ),
        }
        // Whatever the selection named, it changed none of the user's own MFA
        // settings: a refused choice triggers nothing and activates nothing.
        let after = activated_factors(&emulator, &fixture).await;
        assert_eq!(
            after, before,
            "case {case:?}: the user's activated factors must be unchanged, got {after:?}"
        );
    }
}

#[tokio::test]
async fn a_software_token_answer_after_the_token_is_deleted_names_that_factor() {
    let case = "a software-token answer after the authenticator was deleted";
    let emulator = emulator();
    let fixture = enrolled(&emulator, "software-token-gone-pool").await;
    prefer(
        &emulator,
        &fixture,
        json!({ "SoftwareTokenMfaSettings": { "Enabled": true, "PreferredMfa": true } }),
    )
    .await;

    let (challenge, session) = sign_in_challenge(&emulator, &fixture, case).await;
    assert_eq!(
        challenge, "SOFTWARE_TOKEN_MFA",
        "case {case:?}: the activated factor is the one challenged over, got {challenge:?}"
    );

    // The authenticator is deleted while the challenge stands, so the factor the
    // outstanding challenge asks for is gone when the answer arrives.
    ok(
        &emulator,
        "AdminDeleteSoftwareToken",
        &json!({ "UserPoolId": &fixture.user_pool_id, "Username": USERNAME }),
    )
    .await;

    let (status, payload) = dispatch(
        &emulator,
        "RespondToAuthChallenge",
        &json!({
            "ClientId": &fixture.client_id,
            "ChallengeName": "SOFTWARE_TOKEN_MFA",
            "Session": session,
            "ChallengeResponses": {
                "USERNAME": USERNAME,
                "SOFTWARE_TOKEN_MFA_CODE": one_time_password(
                    &fixture.secret_code,
                    current_step(SystemTime::now()),
                ),
            },
        }),
        false,
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (400, "SoftwareTokenMFANotFoundException", SOFTWARE_TOKEN_ABSENT),
        "case {case:?}: the factor's own not-found error is owed, got {status} with {payload}"
    );
    assert!(
        payload.get("AuthenticationResult").is_none(),
        "case {case:?}: the refusal issues no tokens, got {payload}"
    );
}

/// The sentence a stage whose migrate-user trigger could not be invoked refuses
/// with, for the app client `client_id` the request was made through.
fn migration_refusal(client_id: &str) -> String {
    format!("Exception migrating user in app client {client_id}")
}

#[tokio::test]
async fn a_migrate_user_trigger_that_cannot_be_invoked_leaves_the_username_unknown() {
    let emulator = emulator();
    // A pool that names a migrate-user function, with NO Lambda mounted beside
    // this service, so the invocation the trigger owes never reaches a function:
    // the username it was to resolve stays one this pool holds nobody under.
    let user_pool_id = pool(
        &emulator,
        "migration-refusal-pool",
        json!({
            "LambdaConfig": {
                "UserMigration":
                    "arn:aws:lambda:us-east-1:000000000000:function:migrate-user",
            },
        }),
    )
    .await;
    // Two app clients, so the one variable part of the sentence is shown to come
    // from the REQUEST rather than from the pool's configuration.
    let first = app_client(&emulator, &user_pool_id, "migration-client-one", json!({})).await;
    let second = app_client(&emulator, &user_pool_id, "migration-client-two", json!({})).await;

    for (case, client_id) in [
        ("the first app client", first.as_str()),
        ("the second app client", second.as_str()),
    ] {
        let (status, payload) = dispatch(
            &emulator,
            "ForgotPassword",
            &json!({ "ClientId": client_id, "Username": "legacy-user" }),
            false,
        )
        .await;
        let expected = migration_refusal(client_id);
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, "UserNotFoundException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {payload}"
        );
        // The username the migration did not resolve is still one the pool holds
        // nobody under: the refusal created nothing.
        let (status, read) = dispatch(
            &emulator,
            "AdminGetUser",
            &json!({ "UserPoolId": &user_pool_id, "Username": "legacy-user" }),
            true,
        )
        .await;
        assert_eq!(
            (status, error_code(&read)),
            (400, "UserNotFoundException"),
            "case {case:?}: the pool must hold no such user, got {status} with {read}"
        );
    }
}
