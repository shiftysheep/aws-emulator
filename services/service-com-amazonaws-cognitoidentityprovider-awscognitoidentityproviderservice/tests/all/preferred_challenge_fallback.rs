// SPDX-License-Identifier: CC0-1.0

//! What `InitiateAuth` with `AuthFlow=USER_AUTH` does with a
//! `PREFERRED_CHALLENGE` the pool and the user cannot present, driven over the
//! wire exactly as an SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.InitiateAuth`).
//!
//! The rule under test: `PREFERRED_CHALLENGE` states which first authentication
//! factor the caller would rather use — "if you don't provide a value for
//! `PREFERRED_CHALLENGE`, Amazon Cognito responds with the `AvailableChallenges`
//! parameter that specifies the available sign-in methods"
//! (`smithy_query(query="doc",shape="InitiateAuthRequest",member="AuthParameters")`)
//! — so a preference naming a challenge of this service that this pool and this
//! user cannot present is DROPPED rather than refused: the sign-in answers
//! `ChallengeName=SELECT_CHALLENGE` with `AvailableChallenges` restricted to the
//! pool's `SignInPolicyType.AllowedFirstAuthFactors` intersected with the factors
//! the user is set up for, and that list never carries the dropped one. Only a
//! value outside the service's own catalog of first-factor challenges is a defect
//! of the parameter itself, and the unavailable-challenge refusal belongs one step
//! later, to the response that SELECTS a factor outside the offered set.
//!
//! The rows differ along what the rule generalises over: which factor the
//! preference names, why this pool and user cannot present it (the pool's policy
//! omits it, or the user is not set up for it), which factors are left, and — the
//! controls — a preference the pool does admit and a value the catalog does not
//! hold at all.

use serde_json::{json, Map, Value};

use super::software_token_setup::{
    app_client, dispatch, emulator, error_code, error_message, ok, ok_self_service, pool, Emulator,
    GOOD_PASSWORD,
};

/// The user every fixture of this suite signs in as.
const USERNAME: &str = "ada";

/// The address the email one-time password is addressed to, verified so the
/// factor's challenge can really be served.
const EMAIL_ADDRESS: &str = "ada@example.com";

/// A public value of the secure-remote-password group, as a client library of
/// that handshake presents it: the hexadecimal `SRP_A` the `PASSWORD_SRP` factor
/// is asked for.
const SRP_A: &str = "9b1dc5f1d3b2b0a7e4cd3f6f7a1b2c3d4e5f60718293a4b5c6d7e8f901234567";

/// The IAM role a pool publishes its text messages as
/// (`SmsConfigurationType.SnsCallerArn`), which a pool allowing the text-message
/// one-time password as a first factor has to name.
const SNS_CALLER_ARN: &str = "arn:aws:iam::000000000000:role/sms-caller";

/// The sentence a selection outside the offered set earns, on the response that
/// SELECTS it.
const SELECTED_UNAVAILABLE: &str = "The selected challenge is not available.";

/// The sentence a `PREFERRED_CHALLENGE` naming no first-factor challenge of this
/// service at all earns: the service's own catalog, listed, which no pool narrows.
const PREFERRED_UNSUPPORTED: &str =
    "The preferred challenge must be one of the supported challenges. \
     [PASSWORD, PASSWORD_SRP, SMS_OTP, EMAIL_OTP, WEB_AUTHN]";

/// A pool admitting `factors` as its first authentication factors, with one app
/// client that enables the choice-based flow and one user holding a permanent
/// password and a verified email address — and no passkey, so the passkey factor
/// is one the USER is not set up for.
struct Fixture {
    user_pool_id: String,
    client_id: String,
}

/// Build [`Fixture`] in a pool named `name`.
async fn fixture(emulator: &Emulator, name: &str, factors: &[&str]) -> Fixture {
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
    Fixture {
        user_pool_id,
        client_id,
    }
}

/// Start a choice-based sign-in through `client_id`, naming `preferred` as the
/// preference when it is not empty.
async fn start(emulator: &Emulator, client_id: &str, preferred: &str) -> (u16, Value) {
    let mut parameters = Map::new();
    parameters.insert("USERNAME".to_string(), json!(USERNAME));
    if !preferred.is_empty() {
        parameters.insert("PREFERRED_CHALLENGE".to_string(), json!(preferred));
    }
    // The secure-remote-password secret travels with the request that names that
    // factor; every other row ignores it.
    parameters.insert("SRP_A".to_string(), json!(SRP_A));
    dispatch(
        emulator,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": Value::Object(parameters),
        }),
        false,
    )
    .await
}

/// The `AvailableChallenges` of a response, as plain strings.
fn available(payload: &Value) -> Vec<String> {
    payload["AvailableChallenges"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.as_str().map(str::to_string))
        .collect()
}

/// One row of the preference table.
struct Row {
    case: &'static str,
    /// The `AllowedFirstAuthFactors` the pool is created with.
    factors: &'static [&'static str],
    /// The `PREFERRED_CHALLENGE` the sign-in names.
    preferred: &'static str,
    /// What the sign-in answers.
    answers: Answer,
}

/// What a row expects of the sign-in it starts.
enum Answer {
    /// The preference is dropped: the choice between the factors this pool and
    /// user can present, which these are, in this order.
    Choice(&'static [&'static str]),
    /// The preference is honoured: the challenge that presents it.
    Served(&'static str),
    /// The value is outside the service's catalog, so the parameter itself is
    /// refused with this sentence.
    Refused(&'static str),
}

/// The rows span each reason a named factor is not one this sign-in can present,
/// each of the catalog's challenges that can be named, and both controls. The user
/// holds a password and a verified email address and no passkey throughout, so the
/// pool's policy and the user's own configuration each narrow the offered set from
/// a different side.
const ROWS: &[Row] = &[
    Row {
        case: "a passkey, which the pool's policy omits",
        factors: &["PASSWORD"],
        preferred: "WEB_AUTHN",
        answers: Answer::Choice(&["PASSWORD_SRP", "PASSWORD"]),
    },
    Row {
        case: "a passkey the pool admits and the user holds none of",
        factors: &["PASSWORD", "WEB_AUTHN"],
        preferred: "WEB_AUTHN",
        answers: Answer::Choice(&["PASSWORD_SRP", "PASSWORD"]),
    },
    Row {
        case: "the email one-time password, which the pool's policy omits",
        factors: &["PASSWORD"],
        preferred: "EMAIL_OTP",
        answers: Answer::Choice(&["PASSWORD_SRP", "PASSWORD"]),
    },
    Row {
        case: "the SMS one-time password the pool admits, which this user holds no verified \
               number for",
        factors: &["PASSWORD", "SMS_OTP"],
        preferred: "SMS_OTP",
        answers: Answer::Choice(&["PASSWORD_SRP", "PASSWORD"]),
    },
    Row {
        case: "no preference at all, which is answered the same way",
        factors: &["PASSWORD", "EMAIL_OTP"],
        preferred: "",
        answers: Answer::Choice(&["PASSWORD_SRP", "PASSWORD", "EMAIL_OTP"]),
    },
    Row {
        case: "the email one-time password this pool does admit",
        factors: &["PASSWORD", "EMAIL_OTP"],
        preferred: "EMAIL_OTP",
        answers: Answer::Served("EMAIL_OTP"),
    },
    Row {
        case: "the secure-remote-password exchange this pool does admit",
        factors: &["PASSWORD", "EMAIL_OTP"],
        preferred: "PASSWORD_SRP",
        answers: Answer::Served("PASSWORD_VERIFIER"),
    },
    Row {
        case: "a factor that is only ever a second one, outside the catalog",
        factors: &["PASSWORD"],
        preferred: "SOFTWARE_TOKEN_MFA",
        answers: Answer::Refused(PREFERRED_UNSUPPORTED),
    },
    Row {
        case: "a value that names no challenge of this service",
        factors: &["PASSWORD"],
        preferred: "SECURITY_QUESTION",
        answers: Answer::Refused(PREFERRED_UNSUPPORTED),
    },
];

#[tokio::test]
async fn a_preference_the_pool_and_user_cannot_present_is_dropped_for_the_choice() {
    let emulator = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let fixture = fixture(&emulator, &format!("preference-pool-{index}"), row.factors).await;
        let (status, payload) = start(&emulator, &fixture.client_id, row.preferred).await;
        match row.answers {
            Answer::Choice(offered) => {
                assert_eq!(
                    (status, payload["ChallengeName"].as_str()),
                    (200, Some("SELECT_CHALLENGE")),
                    "case {case:?}: the sign-in must answer the choice, got {status} with \
                     {payload}"
                );
                assert_eq!(
                    available(&payload),
                    offered,
                    "case {case:?}: expected the choice {offered:?}, got {payload}"
                );
                assert!(
                    payload["Session"]
                        .as_str()
                        .is_some_and(|session| !session.is_empty()),
                    "case {case:?}: the choice carries a session to answer it on, got {payload}"
                );
                assert!(
                    payload.get("AuthenticationResult").is_none(),
                    "case {case:?}: an outstanding choice issues no tokens, got {payload}"
                );
            }
            Answer::Served(challenge) => {
                assert_eq!(
                    (status, payload["ChallengeName"].as_str()),
                    (200, Some(challenge)),
                    "case {case:?}: the admitted preference must be served its own challenge, \
                     got {status} with {payload}"
                );
                assert!(
                    payload.get("AvailableChallenges").is_none(),
                    "case {case:?}: a served preference offers no choice, got {payload}"
                );
            }
            Answer::Refused(sentence) => {
                assert_eq!(
                    (status, error_code(&payload), error_message(&payload)),
                    (400, "InvalidParameterException", sentence),
                    "case {case:?}: expected {sentence:?}, got {status} with {payload}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_unavailable_refusal_is_owed_by_the_selection_and_not_by_the_sign_in() {
    let emulator = emulator();
    // A pool that admits both factors, narrowed by an administrator afterwards:
    // what the sign-in offers is read from the pool as it stands, not from what it
    // was created with.
    let fixture = fixture(
        &emulator,
        "narrowed-pool",
        &["PASSWORD", "EMAIL_OTP"],
    )
    .await;
    let (status, payload) = start(&emulator, &fixture.client_id, "EMAIL_OTP").await;
    assert_eq!(
        (status, payload["ChallengeName"].as_str()),
        (200, Some("EMAIL_OTP")),
        "while the pool admits it, the preference is served its own challenge, got {status} \
         with {payload}"
    );

    ok(
        &emulator,
        "UpdateUserPool",
        &json!({
            "UserPoolId": &fixture.user_pool_id,
            "UserPoolTier": "ESSENTIALS",
            "Policies": { "SignInPolicy": { "AllowedFirstAuthFactors": ["PASSWORD"] } },
        }),
    )
    .await;
    let described = ok(
        &emulator,
        "DescribeUserPool",
        &json!({ "UserPoolId": &fixture.user_pool_id }),
    )
    .await;
    assert_eq!(
        described["UserPool"]["Policies"]["SignInPolicy"]["AllowedFirstAuthFactors"],
        json!(["PASSWORD"]),
        "the narrowed policy must be stored, got {described}"
    );

    // The same preference is now one the pool cannot present: it is dropped, and
    // the choice the sign-in answers with does not offer it.
    let started = ok_self_service(
        &emulator,
        "InitiateAuth",
        &json!({
            "ClientId": &fixture.client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PREFERRED_CHALLENGE": "EMAIL_OTP" },
        }),
    )
    .await;
    assert_eq!(
        (
            started["ChallengeName"].as_str(),
            available(&started).as_slice()
        ),
        (
            Some("SELECT_CHALLENGE"),
            ["PASSWORD_SRP".to_string(), "PASSWORD".to_string()].as_slice()
        ),
        "the narrowed pool offers the factors it still admits, got {started}"
    );
    let session = started["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("the choice carries a session, got {started}"))
        .to_string();

    // SELECTING the dropped factor on that choice is where the refusal is owed.
    let (status, payload) = dispatch(
        &emulator,
        "RespondToAuthChallenge",
        &json!({
            "ClientId": &fixture.client_id,
            "ChallengeName": "SELECT_CHALLENGE",
            "Session": session,
            "ChallengeResponses": { "USERNAME": USERNAME, "ANSWER": "EMAIL_OTP" },
        }),
        false,
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (400, "InvalidParameterException", SELECTED_UNAVAILABLE),
        "the selection of a dropped factor is refused, got {status} with {payload}"
    );

    // And the factor the pool still admits signs the user in from the same
    // fallback: a narrowed pool degrades to another first factor rather than
    // breaking sign-in.
    let started = ok_self_service(
        &emulator,
        "InitiateAuth",
        &json!({
            "ClientId": &fixture.client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PREFERRED_CHALLENGE": "EMAIL_OTP" },
        }),
    )
    .await;
    let session = started["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("the choice carries a session, got {started}"))
        .to_string();
    let answered = ok_self_service(
        &emulator,
        "RespondToAuthChallenge",
        &json!({
            "ClientId": &fixture.client_id,
            "ChallengeName": "SELECT_CHALLENGE",
            "Session": session,
            "ChallengeResponses": {
                "USERNAME": USERNAME,
                "ANSWER": "PASSWORD",
                "PASSWORD": GOOD_PASSWORD,
            },
        }),
    )
    .await;
    let access_token = answered["AuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !access_token.is_empty(),
        "the still-admitted factor completes the sign-in, got {answered}"
    );
    // The round trip: the token the fallback issued names the user that signed in.
    let read = ok_self_service(
        &emulator,
        "GetUser",
        &json!({ "AccessToken": access_token }),
    )
    .await;
    assert_eq!(
        read["Username"].as_str(),
        Some(USERNAME),
        "the issued token must name the signing-in user, got {read}"
    );
}
