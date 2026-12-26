// SPDX-License-Identifier: CC0-1.0

//! The first authentication factors a pool may advertise, over the wire, driven
//! through the router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`) and read back through
//! the operation that reports the stored pool.
//!
//! The rule under test: a factor a sign-in may START with is one the pool can
//! actually deliver a code for. `SignInPolicyType.AllowedFirstAuthFactors` is
//! "the sign-in methods that a user pool supports as the first factor"
//! (`smithy_query(query="shape",shape="SignInPolicyType")`) and the text-message
//! one-time password of `AuthFactorType` travels through the Amazon SNS caller
//! the pool's `SmsConfiguration` names, so a pool write that would leave the
//! pool allowing `SMS_OTP` with no such caller configured is refused
//! `400 InvalidParameterException` and nothing is stored — no pool for a create,
//! and the policy the pool already held for an update. Every other factor is
//! outside this rule, and the same request with a caller configured is served.
//!
//! The table's rows differ along what the rule generalises over: whether the
//! policy names the text-message factor, where in the list it names it, which
//! other factors accompany it, and whether the SMS configuration names a caller
//! at all (an Amazon SNS caller role, a configuration carrying only an external
//! id, or none). Every assertion names the case and reports the value it saw.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_wire::{call, error_code, ok, router, REFUSED};

/// The sentence a pool write allowing the text-message one-time password with no
/// SMS configuration is refused with.
const SMS_OTP_WITHOUT_SMS_CONFIGURATION: &str =
    "SMS_OTP can not be configured as AuthFactor as user pool is missing valid SMS configuration.";

/// The IAM role a pool publishes its text messages as ("the ARN of the IAM role
/// in your Amazon Web Services account that Amazon Cognito will use to send SMS
/// messages", `SmsConfigurationType.SnsCallerArn`).
const SNS_CALLER_ARN: &str = "arn:aws:iam::000000000000:role/sms-caller";

/// `QueryLimitType`'s range maximum, the most pools one `ListUserPools` page
/// serves (`smithy_query(query="operation",operation="ListUserPools")`).
const MAX_RESULTS: usize = 60;

/// How a row configures the pool's SMS delivery path.
enum SmsConfiguration {
    /// No `SmsConfiguration` member at all.
    None,
    /// A configuration naming the Amazon SNS caller role.
    Caller,
    /// A configuration that carries an external id and names no caller, which is
    /// no delivery path either.
    WithoutACaller,
}

impl SmsConfiguration {
    /// This row's `SmsConfiguration` member, where it carries one.
    fn member(&self) -> Option<Value> {
        match self {
            Self::None => None,
            Self::Caller => Some(json!({ "SnsCallerArn": SNS_CALLER_ARN, "ExternalId": "tenant" })),
            Self::WithoutACaller => Some(json!({ "ExternalId": "tenant" })),
        }
    }
}

/// One row: the first factors a write allows, the SMS delivery path it leaves
/// the pool with, and whether the write is served.
struct FirstFactorCase {
    case: &'static str,
    allowed_first_auth_factors: &'static [&'static str],
    sms_configuration: SmsConfiguration,
    served: bool,
}

/// The table. The factor names are `AuthFactorType`'s own values
/// (`smithy_query(query="shape",shape="AuthFactorType")`: `PASSWORD`,
/// `EMAIL_OTP`, `SMS_OTP`, `WEB_AUTHN`, `SOFTWARE_TOKEN`), of which only the
/// text-message one needs a sender; `SOFTWARE_TOKEN` "is not currently supported
/// as a first auth factor" (`AllowedFirstAuthFactors`), so no row names it.
fn first_factor_cases() -> Vec<FirstFactorCase> {
    vec![
        FirstFactorCase {
            case: "the password alone, with no SMS configuration",
            allowed_first_auth_factors: &["PASSWORD"],
            sms_configuration: SmsConfiguration::None,
            served: true,
        },
        FirstFactorCase {
            case: "the text-message factor beside the password, with no SMS configuration",
            allowed_first_auth_factors: &["PASSWORD", "SMS_OTP"],
            sms_configuration: SmsConfiguration::None,
            served: false,
        },
        FirstFactorCase {
            case: "the text-message factor named first, with no SMS configuration",
            allowed_first_auth_factors: &["SMS_OTP", "PASSWORD"],
            sms_configuration: SmsConfiguration::None,
            served: false,
        },
        FirstFactorCase {
            case: "the text-message factor among every other one, with no SMS configuration",
            allowed_first_auth_factors: &["PASSWORD", "EMAIL_OTP", "SMS_OTP", "WEB_AUTHN"],
            sms_configuration: SmsConfiguration::None,
            served: false,
        },
        FirstFactorCase {
            case: "the text-message factor with a configuration that names no caller",
            allowed_first_auth_factors: &["PASSWORD", "SMS_OTP"],
            sms_configuration: SmsConfiguration::WithoutACaller,
            served: false,
        },
        FirstFactorCase {
            case: "the text-message factor with an Amazon SNS caller configured",
            allowed_first_auth_factors: &["PASSWORD", "SMS_OTP"],
            sms_configuration: SmsConfiguration::Caller,
            served: true,
        },
        FirstFactorCase {
            case: "every factor but the text-message one, with no SMS configuration",
            allowed_first_auth_factors: &["PASSWORD", "EMAIL_OTP", "WEB_AUTHN"],
            sms_configuration: SmsConfiguration::None,
            served: true,
        },
        FirstFactorCase {
            case: "the passkey factor beside the password, with no SMS configuration",
            allowed_first_auth_factors: &["PASSWORD", "WEB_AUTHN"],
            sms_configuration: SmsConfiguration::None,
            served: true,
        },
    ]
}

impl FirstFactorCase {
    /// This row's write, as a request body without the pool it addresses.
    fn body(&self) -> Value {
        let mut members = Map::new();
        members.insert(
            "Policies".to_string(),
            json!({
                "SignInPolicy": { "AllowedFirstAuthFactors": self.allowed_first_auth_factors },
            }),
        );
        if let Some(sms_configuration) = self.sms_configuration.member() {
            members.insert("SmsConfiguration".to_string(), sms_configuration);
        }
        Value::Object(members)
    }

    /// The first factors this row asks for, as a pool reports them.
    fn factors(&self) -> Value {
        json!(self.allowed_first_auth_factors)
    }
}

/// The first factors the pool `user_pool_id` allows, as `DescribeUserPool`
/// reports them.
async fn described_factors(router: &MultiServiceRouter, user_pool_id: &str) -> Value {
    ok(
        router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await["UserPool"]["Policies"]["SignInPolicy"]["AllowedFirstAuthFactors"]
        .clone()
}

/// Assert `answered` is this endpoint's refusal of an undeliverable first factor.
fn assert_refused(case: &str, status: u16, payload: &Value) {
    assert_eq!(
        (
            status,
            error_code(payload),
            payload["message"].as_str().unwrap_or("<none>")
        ),
        (
            REFUSED,
            "InvalidParameterException",
            SMS_OTP_WITHOUT_SMS_CONFIGURATION
        ),
        "case {case:?}: expected the write to be refused, got {status} with {payload}"
    );
}

#[tokio::test]
async fn a_create_allows_the_text_message_factor_only_with_a_sender_for_it() {
    let router = router();

    for (index, case) in first_factor_cases().iter().enumerate() {
        let label = case.case;
        let pool_name = format!("first-factor-create-{index}");
        let mut body = case.body();
        body["PoolName"] = json!(pool_name);
        let answered = call(&router, "CreateUserPool", &body).await;

        if case.served {
            assert_eq!(
                answered.status, 200,
                "case {label:?}: CreateUserPool must serve this policy, got {} with {}",
                answered.status, answered.payload
            );
            let user_pool_id = answered.payload["UserPool"]["Id"]
                .as_str()
                .expect("a minted pool id")
                .to_string();
            let stored = described_factors(&router, &user_pool_id).await;
            assert_eq!(
                stored,
                case.factors(),
                "case {label:?}: expected the stored first factors to be {}, got {stored}",
                case.factors()
            );
        } else {
            assert_refused(label, answered.status, &answered.payload);
            // A refused create leaves no pool behind.
            let listed = ok(&router, "ListUserPools", &json!({ "MaxResults": MAX_RESULTS })).await;
            let named = listed["UserPools"]
                .as_array()
                .expect("a listing of pools")
                .iter()
                .any(|entry| entry["Name"] == json!(pool_name));
            assert!(
                !named,
                "case {label:?}: a refused create stores no pool, got {listed}"
            );
        }
    }
}

#[tokio::test]
async fn an_update_allows_the_text_message_factor_only_with_a_sender_for_it() {
    let router = router();

    // The policy every row's pool starts from: the password alone, so a refused
    // update is visible as the policy still being this one.
    let starting_factors = json!(["PASSWORD"]);

    for (index, case) in first_factor_cases().iter().enumerate() {
        let label = case.case;
        let created = ok(
            &router,
            "CreateUserPool",
            &json!({
                "PoolName": format!("first-factor-update-{index}"),
                "Policies": { "SignInPolicy": { "AllowedFirstAuthFactors": starting_factors } },
            }),
        )
        .await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .expect("a minted pool id")
            .to_string();

        let mut body = case.body();
        body["UserPoolId"] = json!(user_pool_id);
        let answered = call(&router, "UpdateUserPool", &body).await;

        if case.served {
            assert_eq!(
                answered.status, 200,
                "case {label:?}: UpdateUserPool must serve this policy, got {} with {}",
                answered.status, answered.payload
            );
            let stored = described_factors(&router, &user_pool_id).await;
            assert_eq!(
                stored,
                case.factors(),
                "case {label:?}: expected the stored first factors to be {}, got {stored}",
                case.factors()
            );
        } else {
            assert_refused(label, answered.status, &answered.payload);
            // A refused update leaves the pool's policy exactly as it was.
            let stored = described_factors(&router, &user_pool_id).await;
            assert_eq!(
                stored, starting_factors,
                "case {label:?}: a refused update leaves the policy as it was, got {stored}"
            );
        }
    }
}

#[tokio::test]
async fn an_update_judges_the_factors_against_the_sms_configuration_the_pool_keeps() {
    let router = router();

    // A pool that already delivers text messages: `SmsConfiguration` is a member
    // an update that does not name it KEEPS, so an update that adds the
    // text-message factor alone is served against the caller the pool holds.
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "first-factor-kept-sender",
            "SmsConfiguration": { "SnsCallerArn": SNS_CALLER_ARN, "ExternalId": "tenant" },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();

    let answered = call(
        &router,
        "UpdateUserPool",
        &json!({
            "UserPoolId": &user_pool_id,
            "Policies": { "SignInPolicy": { "AllowedFirstAuthFactors": ["PASSWORD", "SMS_OTP"] } },
        }),
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case \"a kept SMS configuration\": the update must be served, got {} with {}",
        answered.status, answered.payload
    );
    let stored = described_factors(&router, &user_pool_id).await;
    assert_eq!(
        stored,
        json!(["PASSWORD", "SMS_OTP"]),
        "case \"a kept SMS configuration\": expected both factors stored, got {stored}"
    );

    // And the mirror: a pool whose policy already allows the text-message factor
    // is judged on the policy it KEEPS, so an update that replaces the delivery
    // path with one naming no caller is refused.
    let answered = call(
        &router,
        "UpdateUserPool",
        &json!({
            "UserPoolId": &user_pool_id,
            "SmsConfiguration": { "ExternalId": "tenant" },
        }),
    )
    .await;
    assert_refused(
        "a kept policy against a replaced delivery path",
        answered.status,
        &answered.payload,
    );
    let stored = described_factors(&router, &user_pool_id).await;
    assert_eq!(
        stored,
        json!(["PASSWORD", "SMS_OTP"]),
        "case \"a kept policy against a replaced delivery path\": a refused update leaves the \
         policy as it was, got {stored}"
    );
}
