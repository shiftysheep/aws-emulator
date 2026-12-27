// SPDX-License-Identifier: CC0-1.0

//! The one-time password a user pool DELIVERS for a second authentication factor,
//! driven over the wire exactly as an SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: **the code an MFA challenge delivers by message is the
//! six-digit code every message of a user pool carries** — the value that replaces
//! the `{####}` placeholder of the template the message is rendered from ("the
//! message must contain the `{####}` placeholder. In the message, Amazon Cognito
//! replaces this placeholder with the code",
//! `smithy_query(query="shape",shape="EmailMfaConfigType")`, and the same sentence
//! on `SmsMfaConfigType.SmsAuthenticationMessage`) — whichever medium carries it,
//! whichever pair of operations drives the sign-in, and however the challenge was
//! reached. That code is also the only value that answers the challenge: it mints
//! the tokens, and another value of the same shape is refused.
//!
//! The rows differ along what the rule generalises over: WHICH factor is presented
//! (the email message and the text message), WHICH pair of operations drives the
//! sign-in (the client-side pair and the administrative pair), and HOW the
//! challenge was reached (preferred outright, or chosen out of a `SELECT_MFA_TYPE`
//! challenge).
//!
//! The boundary the rule stops at is pinned too: the password-less one-time
//! password that stands IN FOR a password as the FIRST factor of a choice-based
//! (`USER_AUTH`) sign-in is a longer code and keeps its own length.
//!
//! A delivered code travels out of band, so no response carries it: every row reads
//! it off the challenge session this service stored, as the sibling
//! `mfa_sign_in_challenge` suite does. Everything else is real — the pools, app
//! clients, users, preferences, challenges and sessions all come from this
//! service's own operations.

use serde_json::{json, Value};

use cognito_idp::state;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::software_token_setup::{
    app_client, dispatch, emulator, error_code, error_message, ok, pool, Emulator, GOOD_PASSWORD,
};

/// How many decimal digits the one-time password of an MFA challenge carries.
const MFA_CODE_DIGITS: usize = 6;

/// How many decimal digits the password-less one-time password of a choice-based
/// sign-in's FIRST factor carries, which is where the rule above stops.
const FIRST_FACTOR_CODE_DIGITS: usize = 8;

/// The user every row signs in as, and the address and number its message factors
/// are delivered to.
const USERNAME: &str = "ada";
const EMAIL_ADDRESS: &str = "ada@example.com";
const PHONE_NUMBER: &str = "+15555550123";

/// The Amazon SES identity a pool delivering email message MFA sends through: that
/// factor is refused on a pool sending through the built-in email account.
const SES_IDENTITY: &str = "arn:aws:ses:us-east-1:000000000000:identity/sender@example.com";

/// The IAM role a pool publishes its text messages as
/// (`SmsConfigurationType.SnsCallerArn`).
const SNS_CALLER_ARN: &str = "arn:aws:iam::000000000000:role/sms-caller";

/// The `ChallengeNameType` values the two message factors are presented through,
/// and the challenge that asks WHICH activated factor to present.
const SMS_MFA: &str = "SMS_MFA";
const EMAIL_OTP: &str = "EMAIL_OTP";
const SELECT_MFA_TYPE: &str = "SELECT_MFA_TYPE";

/// The `ChallengeResponses` entry each presented code travels in
/// (`smithy_query(query="doc",shape="AdminRespondToAuthChallengeRequest",
/// member="ChallengeResponses")`), and the entry a `SELECT_MFA_TYPE` response names
/// the factor it chose in.
const SMS_MFA_CODE: &str = "SMS_MFA_CODE";
const EMAIL_OTP_CODE: &str = "EMAIL_OTP_CODE";
const ANSWER: &str = "ANSWER";

/// The `ChallengeParameters` entry a delivered challenge reports its medium under.
const CODE_DELIVERY_DELIVERY_MEDIUM: &str = "CODE_DELIVERY_DELIVERY_MEDIUM";

/// The refusal a value that is not the delivered code earns.
const CODE_MISMATCH: &str = "CodeMismatchException";
const DELIVERED_MISMATCH_MESSAGE: &str = "Invalid code or auth state for the user.";

/// A pool with one app client and one user holding a verified address and a
/// verified number, so either message factor can be activated for it.
struct Fixture {
    user_pool_id: String,
    client_id: String,
}

/// Which pair of operations drives a sign-in: the client-side pair, authorized by
/// the app client alone, and the administrative pair, authorized by IAM
/// credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Door {
    Client,
    Admin,
}

impl Door {
    /// The operation that STARTS the sign-in.
    fn initiate(self) -> &'static str {
        match self {
            Self::Client => "InitiateAuth",
            Self::Admin => "AdminInitiateAuth",
        }
    }

    /// The operation that ANSWERS an outstanding challenge.
    fn respond(self) -> &'static str {
        match self {
            Self::Client => "RespondToAuthChallenge",
            Self::Admin => "AdminRespondToAuthChallenge",
        }
    }

    /// Whether this pair is addressed with a credential scope, as the SDK sends
    /// every administrative operation.
    fn signed(self) -> bool {
        self == Self::Admin
    }

    /// The `AuthFlowType` value this pair's password sign-in asks for.
    fn auth_flow(self) -> &'static str {
        match self {
            Self::Client => "USER_PASSWORD_AUTH",
            Self::Admin => "ADMIN_USER_PASSWORD_AUTH",
        }
    }
}

/// A pool requiring MFA over both message factors, with `settings` activated as the
/// user's own MFA preference.
async fn fixture(emulator: &Emulator, name: &str, settings: &Value) -> Fixture {
    let user_pool_id = pool(
        emulator,
        name,
        json!({
            "EmailConfiguration": {
                "EmailSendingAccount": "DEVELOPER",
                "SourceArn": SES_IDENTITY,
            },
        }),
    )
    .await;
    ok(
        emulator,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": user_pool_id,
            "MfaConfiguration": "ON",
            "EmailMfaConfiguration": {
                "Message": "Your sign-in code is {####}",
                "Subject": "Your sign-in code",
            },
            "SmsMfaConfiguration": {
                "SmsAuthenticationMessage": "Your sign-in code is {####}",
                "SmsConfiguration": { "SnsCallerArn": SNS_CALLER_ARN },
            },
        }),
    )
    .await;
    let client_id = app_client(emulator, &user_pool_id, "mfa-client", json!({})).await;
    ok(
        emulator,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "MessageAction": "SUPPRESS",
            "UserAttributes": [
                { "Name": "email", "Value": EMAIL_ADDRESS },
                { "Name": "email_verified", "Value": "true" },
                { "Name": "phone_number", "Value": PHONE_NUMBER },
                { "Name": "phone_number_verified", "Value": "true" },
            ],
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
    let mut preference = settings.clone();
    preference["UserPoolId"] = json!(user_pool_id);
    preference["Username"] = json!(USERNAME);
    ok(emulator, "AdminSetUserMFAPreference", &preference).await;
    Fixture {
        user_pool_id,
        client_id,
    }
}

/// Start a password sign-in of [`USERNAME`] through `door`, requiring it to be
/// served.
async fn start_sign_in(emulator: &Emulator, case: &str, door: Door, fixture: &Fixture) -> Value {
    let mut body = json!({
        "ClientId": fixture.client_id,
        "AuthFlow": door.auth_flow(),
        "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
    });
    if door == Door::Admin {
        body["UserPoolId"] = json!(fixture.user_pool_id);
    }
    let (status, payload) = dispatch(emulator, door.initiate(), &body, door.signed()).await;
    assert_eq!(
        status,
        200,
        "case {case:?}: {} must be served, got {status} with {payload}",
        door.initiate()
    );
    payload
}

/// Answer the challenge `challenge_name` of `session` with `responses`, through
/// `door`.
async fn answer(
    emulator: &Emulator,
    door: Door,
    fixture: &Fixture,
    challenge_name: &str,
    session: &str,
    responses: Value,
) -> (u16, Value) {
    let mut challenge_responses = responses;
    challenge_responses["USERNAME"] = json!(USERNAME);
    let mut body = json!({
        "ClientId": fixture.client_id,
        "ChallengeName": challenge_name,
        "Session": session,
        "ChallengeResponses": challenge_responses,
    });
    if door == Door::Admin {
        body["UserPoolId"] = json!(fixture.user_pool_id);
    }
    dispatch(emulator, door.respond(), &body, door.signed()).await
}

/// Assert that `payload` is an outstanding challenge for `challenge_name` and
/// return the session it is resumed by.
fn challenge_session(case: &str, challenge_name: &str, payload: &Value) -> String {
    assert_eq!(
        payload["ChallengeName"].as_str(),
        Some(challenge_name),
        "case {case:?}: expected ChallengeName={challenge_name}, got {payload}"
    );
    assert!(
        payload["AuthenticationResult"].is_null(),
        "case {case:?}: an outstanding challenge withholds the tokens, got {payload}"
    );
    payload["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a challenge carries a Session, got {payload}"))
        .to_string()
}

/// The code the pool delivered for the challenge `session` resumes, read off the
/// stored session: a delivered code travels out of band, so no response carries it.
fn delivered_code(emulator: &Emulator, session: &str) -> Option<String> {
    let service_state = state::service_state(&*emulator.engine).expect("this service's state");
    let guard = service_state.lock();
    guard
        .auth_sessions
        .get(session)
        .and_then(|stored| stored.code.as_ref())
        .map(|code| code.code.clone())
}

/// A decimal code of `digits` digits that is NOT `code`: the same shape, so what a
/// refusal reports is the value compared and not its form.
fn other_code(code: &str, digits: usize) -> String {
    let first = "0".repeat(digits);
    if code == first {
        "1".repeat(digits)
    } else {
        first
    }
}

/// One row: the factor the user activates, the challenge it is presented through,
/// the medium its code travels over, and the `ANSWER` the sign-in gives a
/// `SELECT_MFA_TYPE` challenge to reach it — `None` where the user PREFERS the
/// factor, so the sign-in presents it outright.
struct FactorCase {
    case: &'static str,
    settings: fn() -> Value,
    challenge: &'static str,
    code_entry: &'static str,
    medium: &'static str,
    chosen_by: Option<&'static str>,
}

/// The table: the rule over both message factors, reached both ways.
const FACTOR_CASES: &[FactorCase] = &[
    FactorCase {
        case: "a preferred email-message factor",
        settings: || json!({ "EmailMfaSettings": { "Enabled": true, "PreferredMfa": true } }),
        challenge: EMAIL_OTP,
        code_entry: EMAIL_OTP_CODE,
        medium: "EMAIL",
        chosen_by: None,
    },
    FactorCase {
        case: "a preferred text-message factor",
        settings: || json!({ "SMSMfaSettings": { "Enabled": true, "PreferredMfa": true } }),
        challenge: SMS_MFA,
        code_entry: SMS_MFA_CODE,
        medium: "SMS",
        chosen_by: None,
    },
    FactorCase {
        case: "the email-message factor chosen out of two activated factors",
        settings: || {
            json!({
                "EmailMfaSettings": { "Enabled": true, "PreferredMfa": false },
                "SMSMfaSettings": { "Enabled": true, "PreferredMfa": false },
            })
        },
        challenge: EMAIL_OTP,
        code_entry: EMAIL_OTP_CODE,
        medium: "EMAIL",
        // The name a `SELECT_MFA_TYPE` response documents the email factor under
        // (`ChallengeResponses`: `[SMS_MFA|EMAIL_MFA|SOFTWARE_TOKEN_MFA]`).
        chosen_by: Some("EMAIL_MFA"),
    },
    FactorCase {
        case: "the text-message factor chosen out of two activated factors",
        settings: || {
            json!({
                "EmailMfaSettings": { "Enabled": true, "PreferredMfa": false },
                "SMSMfaSettings": { "Enabled": true, "PreferredMfa": false },
            })
        },
        challenge: SMS_MFA,
        code_entry: SMS_MFA_CODE,
        medium: "SMS",
        chosen_by: Some(SMS_MFA),
    },
];

/// RULE: an MFA challenge delivers the six-digit code a user pool's messages carry,
/// and that code is what answers it.
#[tokio::test]
async fn an_mfa_challenge_delivers_a_six_digit_code_that_signs_the_user_in() {
    for (index, row) in FACTOR_CASES.iter().enumerate() {
        for door in [Door::Client, Door::Admin] {
            let emulator = emulator();
            let case = format!("{} through {}", row.case, door.initiate());
            let fixture = fixture(
                &emulator,
                &format!("mfa-code-pool-{index}"),
                &(row.settings)(),
            )
            .await;

            // Reach the challenge: the preferred factor is presented by the
            // sign-in itself, and a user preferring neither is asked which to
            // present first.
            let started = start_sign_in(&emulator, &case, door, &fixture).await;
            let presented = match row.chosen_by {
                None => started,
                Some(chosen) => {
                    let selection = challenge_session(&case, SELECT_MFA_TYPE, &started);
                    let (status, payload) = answer(
                        &emulator,
                        door,
                        &fixture,
                        SELECT_MFA_TYPE,
                        &selection,
                        json!({ ANSWER: chosen }),
                    )
                    .await;
                    assert_eq!(
                        status, 200,
                        "case {case:?}: choosing {chosen} must present that factor, got {status} \
                         with {payload}"
                    );
                    payload
                }
            };
            let session = challenge_session(&case, row.challenge, &presented);
            assert_eq!(
                presented["ChallengeParameters"][CODE_DELIVERY_DELIVERY_MEDIUM].as_str(),
                Some(row.medium),
                "case {case:?}: expected the medium the code travelled over, got {presented}"
            );

            // The code the pool minted for this challenge is six decimal digits.
            let code = delivered_code(&emulator, &session)
                .unwrap_or_else(|| panic!("case {case:?}: a {} challenge delivers a code", row.challenge));
            assert!(
                code.chars().count() == MFA_CODE_DIGITS
                    && code.chars().all(|digit| digit.is_ascii_digit()),
                "case {case:?}: expected {MFA_CODE_DIGITS} decimal digits, got {code:?} of {} \
                 characters",
                code.chars().count()
            );
            assert!(
                !presented.to_string().contains(&code),
                "case {case:?}: no response member carries the delivered code, got {presented}"
            );

            // Another value of the same shape is not it, and the challenge stands.
            let (status, refused) = answer(
                &emulator,
                door,
                &fixture,
                row.challenge,
                &session,
                json!({ row.code_entry: other_code(&code, MFA_CODE_DIGITS) }),
            )
            .await;
            assert_eq!(
                (status, error_code(&refused), error_message(&refused)),
                (400, CODE_MISMATCH, DELIVERED_MISMATCH_MESSAGE),
                "case {case:?}: expected a value that is not the delivered code to be refused, \
                 got {status} with {refused}"
            );

            // The delivered code is what mints the tokens.
            let (status, signed_in) = answer(
                &emulator,
                door,
                &fixture,
                row.challenge,
                &session,
                json!({ row.code_entry: code }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the delivered code must complete the sign-in, got {status} with \
                 {signed_in}"
            );
            for member in ["AccessToken", "IdToken", "RefreshToken"] {
                assert!(
                    signed_in["AuthenticationResult"][member]
                        .as_str()
                        .is_some_and(|token| !token.is_empty()),
                    "case {case:?}: a completed sign-in issues {member}, got {signed_in}"
                );
            }
        }
    }
}

/// RULE (the boundary of the one above): the one-time password that stands IN FOR a
/// password — the `EMAIL_OTP` FIRST factor of a choice-based (`USER_AUTH`) sign-in,
/// which no password accompanies — is the longer code, and keeps its own length.
#[tokio::test]
async fn the_password_less_first_factor_keeps_its_longer_code() {
    let case = "EMAIL_OTP as a first authentication factor";
    let emulator = emulator();
    let user_pool_id = pool(
        &emulator,
        "first-factor-pool",
        json!({
            "Policies": {
                "SignInPolicy": { "AllowedFirstAuthFactors": ["PASSWORD", EMAIL_OTP] }
            },
        }),
    )
    .await;
    let client_id = app_client(
        &emulator,
        &user_pool_id,
        "choice-client",
        json!({
            "ExplicitAuthFlows": [
                "ALLOW_USER_AUTH",
                "ALLOW_USER_PASSWORD_AUTH",
                "ALLOW_REFRESH_TOKEN_AUTH",
            ],
        }),
    )
    .await;
    ok(
        &emulator,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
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
        &emulator,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;

    let (status, started) = dispatch(
        &emulator,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PREFERRED_CHALLENGE": EMAIL_OTP },
        }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the preferred first factor must be served, got {status} with {started}"
    );
    let session = challenge_session(case, EMAIL_OTP, &started);
    let code = delivered_code(&emulator, &session)
        .unwrap_or_else(|| panic!("case {case:?}: the challenge delivers a code"));
    assert!(
        code.chars().count() == FIRST_FACTOR_CODE_DIGITS
            && code.chars().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: expected {FIRST_FACTOR_CODE_DIGITS} decimal digits, got {code:?} of {} \
         characters",
        code.chars().count()
    );

    let (status, signed_in) = dispatch(
        &emulator,
        "RespondToAuthChallenge",
        &json!({
            "ClientId": client_id,
            "ChallengeName": EMAIL_OTP,
            "Session": session,
            "ChallengeResponses": { "USERNAME": USERNAME, EMAIL_OTP_CODE: code },
        }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the delivered code must complete the sign-in, got {status} with {signed_in}"
    );
    assert!(
        signed_in["AuthenticationResult"]["AccessToken"]
            .as_str()
            .is_some_and(|token| !token.is_empty()),
        "case {case:?}: a completed sign-in issues an access token, got {signed_in}"
    );
}
