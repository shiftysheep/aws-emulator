// SPDX-License-Identifier: CC0-1.0

//! Who an outstanding challenge is FOR, as the response carrying it states it.
//!
//! RULE under test: a sign-in response that carries a further challenge names the user
//! that challenge is outstanding for in its `ChallengeParameters` — the username as the pool
//! STORES it, under `USER_ID_FOR_SRP` on every challenge and under `USERNAME` beside it on
//! every challenge whose parameters carry that entry. A challenge response "requires
//! `USERNAME`" whatever
//! challenge it answers
//! (`smithy_query(query="doc",shape="AdminRespondToAuthChallengeRequest",member="ChallengeResponses")`),
//! and the caller that has to make that call is the one being served the challenge, so a
//! client driving the sequence reads the name out of the challenge it was just served
//! rather than carrying it from a request the challenge did not echo. The `MFA_SETUP`
//! challenge is the one whose recorded parameters carry the name under `USER_ID_FOR_SRP`
//! alone, so the resolved `USERNAME` is not echoed into it.
//!
//! The rows span what the rule generalises over rather than one challenge: the password
//! change a temporary password owes, a factor whose code is DELIVERED, the setup a pool
//! that requires a factor asks an unenrolled user for, a challenge served by
//! `AdminRespondToAuthChallenge` rather than by the sign-in that started it, and a
//! sign-in that named the user in a case the pool does not store it in. Each row drives
//! a pool of its own, built through this service's own operations, and every value
//! asserted comes back from that state — the stored username included.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// The endpoint host this suite's requests address.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// A request's SigV4 credential scope is what routes it to this service. Nothing is
/// signed here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-target, Signature=0000";

/// The `ChallengeParameters` entry every outstanding challenge names its user in, which
/// is the entry the response to that challenge carries back.
const CHALLENGE_USERNAME: &str = "USERNAME";

/// The `ChallengeParameters` entry every outstanding challenge names its user in — "in SRP
/// challenges, Amazon Cognito returns the username attribute in `USER_ID_FOR_SRP`" — and the
/// only one the `MFA_SETUP` challenge names it in.
const USER_ID_FOR_SRP: &str = "USER_ID_FOR_SRP";

/// The user every row signs in as, as the pool STORES it, and the number a delivered
/// factor is sent to.
const STORED_USERNAME: &str = "ada";
const PHONE_NUMBER: &str = "+15555550123";

/// The passwords a row signs in with: the temporary one an administrator created the
/// user with, and the permanent one a user that owes no change holds.
const TEMPORARY_PASSWORD: &str = "Temp-Password-1!";
const GOOD_PASSWORD: &str = "Chosen-Password-1!";

/// The `ChallengeNameType` members the rows below are answered with
/// (`smithy_query(query="shape",shape="ChallengeNameType")`).
const NEW_PASSWORD_REQUIRED: &str = "NEW_PASSWORD_REQUIRED";
const SMS_MFA: &str = "SMS_MFA";
const MFA_SETUP: &str = "MFA_SETUP";

/// This service alone: every row is served by its own operations.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router
}

/// Call `operation` with `body` and return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", ENDPOINT_HOST)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// One row: what the pool and the user are configured with, what the sign-in names the
/// user as, and the challenge the sign-in then owes.
struct Row {
    case: &'static str,
    /// What the pool requires of a sign-in's second factor
    /// (`SetUserPoolMfaConfig.MfaConfiguration`).
    mfa_configuration: &'static str,
    /// Whether the user is created with a temporary password, which a sign-in owes a
    /// change of.
    temporary_password: bool,
    /// Whether the user activates the text-message factor, which a sign-in then asks for.
    sms_factor: bool,
    /// The `USERNAME` the sign-in NAMES, which a pool that stores usernames without case
    /// resolves to the stored one.
    submitted_username: &'static str,
    /// Whether the pool reads a username WITHOUT case
    /// (`UsernameConfiguration.CaseSensitive`), which is what lets a sign-in name the
    /// user in a spelling the pool does not store.
    case_insensitive: bool,
    /// The challenge the sign-in is answered with.
    challenge: &'static str,
    /// The challenge `AdminRespondToAuthChallenge` serves when the row answers the first
    /// one, or `None` for a row whose answer completes the sign-in.
    continued: Option<&'static str>,
}

/// The rows: one per thing the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "the password change a temporary password owes",
        mfa_configuration: "OFF",
        temporary_password: true,
        sms_factor: false,
        submitted_username: STORED_USERNAME,
        case_insensitive: false,
        challenge: NEW_PASSWORD_REQUIRED,
        continued: None,
    },
    Row {
        case: "a factor whose code is delivered",
        mfa_configuration: "OPTIONAL",
        temporary_password: false,
        sms_factor: true,
        submitted_username: STORED_USERNAME,
        case_insensitive: false,
        challenge: SMS_MFA,
        continued: None,
    },
    Row {
        case: "the setup a pool that requires a factor asks an unenrolled user for",
        mfa_configuration: "ON",
        temporary_password: false,
        sms_factor: false,
        submitted_username: STORED_USERNAME,
        case_insensitive: false,
        challenge: MFA_SETUP,
        continued: None,
    },
    Row {
        case: "a challenge AdminRespondToAuthChallenge serves after the first one",
        mfa_configuration: "OPTIONAL",
        temporary_password: true,
        sms_factor: true,
        submitted_username: STORED_USERNAME,
        case_insensitive: false,
        challenge: NEW_PASSWORD_REQUIRED,
        continued: Some(SMS_MFA),
    },
    Row {
        case: "a sign-in naming the user in another case",
        mfa_configuration: "OFF",
        temporary_password: true,
        sms_factor: false,
        submitted_username: "ADA",
        case_insensitive: true,
        challenge: NEW_PASSWORD_REQUIRED,
        continued: None,
    },
];

/// The `ChallengeParameters` entry `entry` of `payload`, as the response carried it.
fn parameter<'p>(case: &str, payload: &'p Value, entry: &str) -> &'p str {
    payload["ChallengeParameters"][entry]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the challenge must carry {entry} in its parameters, got {payload}")
        })
}

/// RULE: a response that carries a further challenge names the user it is outstanding
/// for under `ChallengeParameters.USERNAME`, spelled as the pool stores it.
#[tokio::test]
async fn every_outstanding_challenge_names_the_user_it_is_for() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = router();
        let created = ok(
            &router,
            case,
            "CreateUserPool",
            &json!({
                "PoolName": format!("challenge-username-pool-{index}"),
                "UsernameConfiguration": { "CaseSensitive": !row.case_insensitive },
            }),
        )
        .await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {created}"))
            .to_string();
        // A pool that requires or offers a second factor says so; one with MFA OFF
        // configures none — "can't turn off MFA and configure an MFA together" is what
        // this service answers a request that does both.
        if row.mfa_configuration != "OFF" {
            ok(
                &router,
                case,
                "SetUserPoolMfaConfig",
                &json!({
                    "UserPoolId": user_pool_id,
                    "MfaConfiguration": row.mfa_configuration,
                    "SoftwareTokenMfaConfiguration": { "Enabled": true },
                }),
            )
            .await;
        }
        let client = ok(
            &router,
            case,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientName": "challenge-username-client",
                "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            }),
        )
        .await;
        let client_id = client["UserPoolClient"]["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted client id, got {client}"))
            .to_string();

        let mut create = json!({
            "UserPoolId": user_pool_id,
            "Username": STORED_USERNAME,
            "MessageAction": "SUPPRESS",
            "UserAttributes": [
                { "Name": "phone_number", "Value": PHONE_NUMBER },
                { "Name": "phone_number_verified", "Value": "true" },
            ],
        });
        if row.temporary_password {
            create["TemporaryPassword"] = json!(TEMPORARY_PASSWORD);
        }
        ok(&router, case, "AdminCreateUser", &create).await;
        if !row.temporary_password {
            ok(
                &router,
                case,
                "AdminSetUserPassword",
                &json!({
                    "UserPoolId": user_pool_id,
                    "Username": STORED_USERNAME,
                    "Password": GOOD_PASSWORD,
                    "Permanent": true,
                }),
            )
            .await;
        }
        if row.sms_factor {
            ok(
                &router,
                case,
                "AdminSetUserMFAPreference",
                &json!({
                    "UserPoolId": user_pool_id,
                    "Username": STORED_USERNAME,
                    "SMSMfaSettings": { "Enabled": true, "PreferredMfa": true },
                }),
            )
            .await;
        }

        let password = if row.temporary_password {
            TEMPORARY_PASSWORD
        } else {
            GOOD_PASSWORD
        };
        let challenged = ok(
            &router,
            case,
            "AdminInitiateAuth",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                "AuthParameters": {
                    "USERNAME": row.submitted_username,
                    "PASSWORD": password,
                },
            }),
        )
        .await;
        assert_eq!(
            challenged["ChallengeName"].as_str(),
            Some(row.challenge),
            "case {case:?}: expected the sign-in to owe {}, got {challenged}",
            row.challenge
        );
        let named = parameter(case, &challenged, USER_ID_FOR_SRP);
        assert_eq!(
            named, STORED_USERNAME,
            "case {case:?}: expected the challenge to name the stored user \
             {STORED_USERNAME:?}, got {named:?}"
        );
        // The `MFA_SETUP` challenge names its user under that entry ALONE; every other
        // challenge carries the name under `USERNAME` beside it.
        if row.challenge == MFA_SETUP {
            assert!(
                challenged["ChallengeParameters"][CHALLENGE_USERNAME].is_null(),
                "case {case:?}: the setup challenge carries no {CHALLENGE_USERNAME} entry, got \
                 {challenged}"
            );
        } else {
            let echoed = parameter(case, &challenged, CHALLENGE_USERNAME);
            assert_eq!(
                echoed, STORED_USERNAME,
                "case {case:?}: expected the challenge to name the stored user \
                 {STORED_USERNAME:?}, got {echoed:?}"
            );
        }

        // A challenge the RESPONSE operation serves names its user exactly as the
        // sign-in that started the sequence named it: the client reads the name of the
        // next call out of the challenge it was just served.
        let Some(continued) = row.continued else {
            continue;
        };
        let session = challenged["Session"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the challenge carries a session, got {challenged}"));
        let answered = ok(
            &router,
            case,
            "AdminRespondToAuthChallenge",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "ChallengeName": row.challenge,
                "Session": session,
                "ChallengeResponses": {
                    "USERNAME": row.submitted_username,
                    "NEW_PASSWORD": GOOD_PASSWORD,
                },
            }),
        )
        .await;
        assert_eq!(
            answered["ChallengeName"].as_str(),
            Some(continued),
            "case {case:?}: expected the response to owe {continued}, got {answered}"
        );
        let named = parameter(case, &answered, CHALLENGE_USERNAME);
        assert_eq!(
            named, STORED_USERNAME,
            "case {case:?}: expected the continued challenge to name the stored user \
             {STORED_USERNAME:?}, got {named:?}"
        );
    }
}
