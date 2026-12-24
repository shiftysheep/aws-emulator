// SPDX-License-Identifier: CC0-1.0

//! Which rule refuses a `SetUserPoolMfaConfig` request that breaks more than one.
//!
//! The rule under test: a request that leaves a pool's MFA `OFF` while switching
//! one of the factors an MFA challenge is presented over ON asks for two opposite
//! things, and that conflict in the REQUEST is settled before any rule about
//! whether the pool could deliver the factor it names — so such a request is
//! refused with the fixed combination sentence whatever the pool's email sender
//! is, and the sender rule decides only where the mode the request leaves behind
//! would really have the pool challenge with that factor. A factor the pool's
//! feature plan does not include cannot be configured on it in any mode, so the
//! plan is settled ahead of both.
//!
//! The rows span what the rule generalises over: the mode the request leaves the
//! pool in (`UserPoolMfaType` admits OFF | ON | OPTIONAL, plus the request that
//! carries no mode at all and so leaves MFA off), the account the pool's email is
//! sent through (Amazon Cognito's built-in one, which delivers no MFA code, and
//! the caller's own Amazon SES), the feature plan the pool is on, and which factor
//! block the request carries — the email-message template, the software token in
//! each activation state, the pool's own SMS settings and the passkey block.
//!
//! Each assertion names its case and reports the actual value.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// A request's SigV4 credential scope is what routes it to this service. The
/// signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The sentence a request that turns MFA off while switching a factor on is
/// refused with. Fixed text: it names neither the factor nor the pool.
const MFA_OFF_WITH_A_FACTOR: &str =
    "Invalid MFA configuration given, can't turn off MFA and configure an MFA together.";

/// The sentence email message MFA is refused with on a pool that sends through
/// Amazon Cognito's built-in email account. Fixed text as well: it names the
/// configuration asked for, the pool setting that excludes it and what to change.
const EMAIL_MFA_DEFAULT_SENDER: &str =
    "Cannot set EmailMfaConfiguration when user pool EmailConfiguration contains an \
     EmailSendingAccount of COGNITO_DEFAULT. Update the value of EmailSendingAccount.";

/// The refusal a factor outside the pool's feature plan gets, with the plan the
/// pool is on. The template is this service's own tier refusal and `Email MFA` is
/// the feature `EmailMfaConfigType` names ("your user pool must be in the
/// Essentials tier or higher").
fn tier_refusal(tier: &str) -> String {
    format!("The following feature is not available for the {tier} pricing tier configured: Email MFA")
}

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService::new(engine),
    );
    router.set_request_authentication(false);
    router
}

/// Call `operation` with `body` and return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "cognito-idp.us-east-1.amazonaws.com")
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
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must succeed, expected 200, got {status} with {payload}"
    );
    payload
}

/// The configuration `GetUserPoolMfaConfig` reports for `user_pool_id`.
async fn read_back(router: &MultiServiceRouter, case: &str, user_pool_id: &str) -> Value {
    ok(
        router,
        case,
        "GetUserPoolMfaConfig",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await
}

/// The email-message MFA block, whose `Message` carries the `{####}` placeholder
/// `EmailMfaConfigType.Message` requires.
fn email_block() -> Value {
    json!({ "Message": "Your sign-in code is {####}", "Subject": "Your sign-in code" })
}

/// Which account a pool's email is sent through.
#[derive(Clone, Copy, Debug)]
enum Sender {
    /// Amazon Cognito's built-in sending account, which delivers no MFA code.
    BuiltIn,
    /// The caller's own Amazon SES identity, which does.
    OwnAmazonSes,
}

impl Sender {
    /// This sender as the `EmailConfiguration` a create carries.
    fn email_configuration(self) -> Value {
        match self {
            // `EmailConfigurationType.EmailSendingAccount` admits COGNITO_DEFAULT
            // and DEVELOPER (this service's model).
            Self::BuiltIn => json!({ "EmailSendingAccount": "COGNITO_DEFAULT" }),
            Self::OwnAmazonSes => json!({
                "EmailSendingAccount": "DEVELOPER",
                "SourceArn": "arn:aws:ses:us-east-1:000000000000:identity/sender@example.com",
            }),
        }
    }
}

/// What a row expects of `SetUserPoolMfaConfig`.
enum Expected {
    /// The call is served and the pool holds the mode it named.
    Served,
    /// The call is refused with this error code and this exact sentence.
    Refused(&'static str, String),
}

/// One row: the pool the request is made of, the request's members beside the
/// pool id, and what the call must answer.
struct Row {
    case: &'static str,
    /// The feature plan the create names, or `None` for the plan a create that
    /// names none is put on.
    tier: Option<&'static str>,
    sender: Sender,
    members: Value,
    expected: Expected,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "MFA off with the email template on a pool sending through the built-in account",
            tier: Some("ESSENTIALS"),
            sender: Sender::BuiltIn,
            members: json!({ "MfaConfiguration": "OFF", "EmailMfaConfiguration": email_block() }),
            expected: Expected::Refused(
                "InvalidParameterException",
                MFA_OFF_WITH_A_FACTOR.to_string(),
            ),
        },
        Row {
            case: "MFA off with the email template on a pool sending through its own Amazon SES",
            tier: Some("ESSENTIALS"),
            sender: Sender::OwnAmazonSes,
            members: json!({ "MfaConfiguration": "OFF", "EmailMfaConfiguration": email_block() }),
            expected: Expected::Refused(
                "InvalidParameterException",
                MFA_OFF_WITH_A_FACTOR.to_string(),
            ),
        },
        Row {
            case: "the email template with no mode at all, which leaves MFA off, on a built-in \
                   sender",
            tier: Some("ESSENTIALS"),
            sender: Sender::BuiltIn,
            members: json!({ "EmailMfaConfiguration": email_block() }),
            expected: Expected::Refused(
                "InvalidParameterException",
                MFA_OFF_WITH_A_FACTOR.to_string(),
            ),
        },
        Row {
            case: "MFA optional with the email template on a pool sending through the built-in \
                   account",
            tier: Some("ESSENTIALS"),
            sender: Sender::BuiltIn,
            members: json!({
                "MfaConfiguration": "OPTIONAL",
                "EmailMfaConfiguration": email_block(),
            }),
            expected: Expected::Refused(
                "InvalidParameterException",
                EMAIL_MFA_DEFAULT_SENDER.to_string(),
            ),
        },
        Row {
            case: "MFA required with the email template on a pool sending through the built-in \
                   account",
            tier: Some("ESSENTIALS"),
            sender: Sender::BuiltIn,
            members: json!({ "MfaConfiguration": "ON", "EmailMfaConfiguration": email_block() }),
            expected: Expected::Refused(
                "InvalidParameterException",
                EMAIL_MFA_DEFAULT_SENDER.to_string(),
            ),
        },
        Row {
            case: "MFA optional with the email template on a pool sending through its own Amazon \
                   SES",
            tier: Some("ESSENTIALS"),
            sender: Sender::OwnAmazonSes,
            members: json!({
                "MfaConfiguration": "OPTIONAL",
                "EmailMfaConfiguration": email_block(),
            }),
            expected: Expected::Served,
        },
        Row {
            case: "MFA off with the email template on a pool whose plan excludes email MFA",
            tier: Some("LITE"),
            sender: Sender::BuiltIn,
            members: json!({ "MfaConfiguration": "OFF", "EmailMfaConfiguration": email_block() }),
            expected: Expected::Refused(
                "FeatureUnavailableInTierException",
                tier_refusal("LITE"),
            ),
        },
        Row {
            case: "MFA off with the email template on a LITE pool sending through its own Amazon \
                   SES",
            tier: Some("LITE"),
            sender: Sender::OwnAmazonSes,
            members: json!({ "MfaConfiguration": "OFF", "EmailMfaConfiguration": email_block() }),
            expected: Expected::Refused(
                "FeatureUnavailableInTierException",
                tier_refusal("LITE"),
            ),
        },
        Row {
            case: "MFA off with an activated software token on a pool sending through the \
                   built-in account",
            tier: Some("ESSENTIALS"),
            sender: Sender::BuiltIn,
            members: json!({
                "MfaConfiguration": "OFF",
                "SoftwareTokenMfaConfiguration": { "Enabled": true },
            }),
            expected: Expected::Refused(
                "InvalidParameterException",
                MFA_OFF_WITH_A_FACTOR.to_string(),
            ),
        },
        Row {
            case: "MFA off with a de-activated software token, the documented deactivation",
            tier: Some("ESSENTIALS"),
            sender: Sender::BuiltIn,
            members: json!({
                "MfaConfiguration": "OFF",
                "SoftwareTokenMfaConfiguration": { "Enabled": false },
            }),
            expected: Expected::Served,
        },
        Row {
            case: "MFA off beside the pool's own SMS settings, which are not a factor switched on",
            tier: Some("ESSENTIALS"),
            sender: Sender::BuiltIn,
            members: json!({
                "MfaConfiguration": "OFF",
                "SmsMfaConfiguration": {
                    "SmsConfiguration": {
                        "SnsCallerArn": "arn:aws:iam::000000000000:role/sns-caller",
                    },
                },
            }),
            expected: Expected::Served,
        },
        Row {
            case: "MFA off beside the passkey block, which is not a factor MFA challenges with",
            tier: Some("ESSENTIALS"),
            sender: Sender::BuiltIn,
            members: json!({
                "MfaConfiguration": "OFF",
                "WebAuthnConfiguration": { "RelyingPartyId": "auth.example.com" },
            }),
            expected: Expected::Served,
        },
        Row {
            case: "MFA off with no factor at all on a pool sending through the built-in account",
            tier: None,
            sender: Sender::BuiltIn,
            members: json!({ "MfaConfiguration": "OFF" }),
            expected: Expected::Served,
        },
    ]
}

#[tokio::test]
async fn the_mode_and_factor_conflict_is_settled_before_the_email_sender() {
    let router = router();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let mut create = json!({
            "PoolName": format!("mfa-precedence-{index}"),
            "EmailConfiguration": row.sender.email_configuration(),
        });
        if let Some(tier) = row.tier {
            create["UserPoolTier"] = json!(tier);
        }
        let created = ok(&router, case, "CreateUserPool", &create).await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id: {created}"))
            .to_string();

        // What the pool holds before the call, so a refusal is visible as the
        // configuration it left behind.
        let before = read_back(&router, case, &user_pool_id).await;

        let mut request = row.members.clone();
        request["UserPoolId"] = json!(&user_pool_id);
        let (status, payload) = call(&router, "SetUserPoolMfaConfig", &request).await;

        match row.expected {
            Expected::Refused(code, message) => {
                assert_eq!(
                    (
                        status,
                        payload["__type"].as_str().unwrap_or("<no __type>"),
                        payload["message"].as_str().unwrap_or("<no message>"),
                    ),
                    (400, code, message.as_str()),
                    "case {case:?}: expected the refusal {code} {message:?}, got {status} with \
                     {payload}"
                );
                let after = read_back(&router, case, &user_pool_id).await;
                assert_eq!(
                    after, before,
                    "case {case:?}: a refused write stores nothing, got {after}"
                );
            }
            Expected::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the call must be served, got {status} with {payload}"
                );
                let mode = row.members["MfaConfiguration"].clone();
                assert_eq!(
                    payload["MfaConfiguration"], mode,
                    "case {case:?}: expected the stored mode {mode}, got {payload}"
                );
                let after = read_back(&router, case, &user_pool_id).await;
                assert_eq!(
                    after, payload,
                    "case {case:?}: expected the read to project {payload}, got {after}"
                );
            }
        }
    }
}
