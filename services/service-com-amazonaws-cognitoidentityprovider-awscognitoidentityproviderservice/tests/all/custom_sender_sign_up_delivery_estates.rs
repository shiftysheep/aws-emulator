// SPDX-License-Identifier: CC0-1.0

//! The sign-up code a pool's custom email sender is handed, across the pool estates a
//! registration can be made in.
//!
//! The rule pinned here: a `CustomEmailSender` "routes all email notifications from a user pool
//! to a Lambda function" (`LambdaConfigType$CustomEmailSender`, this service's model), so on a
//! pool that configures one EVERY registration owing an emailed confirmation hands its code to
//! that function — whatever else the pool is configured as. The things that differ between the
//! rows are what the rule generalises over and nothing the rule mentions: the pool's feature
//! plan (`UserPoolTier`), how the pool names its users (an alias attribute against a sign-in
//! attribute), and whether the address the registration presents is already another user's
//! verified alias.
//!
//! Each row asserts both halves: the delivery the function received, and what the code it
//! carried then does at the confirmation — accepted, or refused `AliasExistsException` where the
//! address is another user's verified alias ("if your user pool configures the email as an alias
//! and the email already belongs to an existing alias, this request returns an
//! `AliasExistsException` error", `ConfirmSignUp` in this service's model).
//!
//! The trigger function is the forwarder the sibling suite deploys
//! (`crate::custom_email_sender_sign_up_delivery`): a `python3.12` function that relays the
//! event's `triggerSource`, `userName` and `request.code` to a queue and decrypts nothing, so a
//! row that reports a delivery reports one the function really received, and the code is read
//! out of the delivered message alone by a holder of the pool's key.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_email_sender_node_handler::{
    cognito, create_runtime_function, kms, next_report, ok, opened_code, refusal, router, sqs,
    GOOD_PASSWORD,
};
use crate::custom_email_sender_sign_up_delivery::{forwarder_deployment, FORWARDER};

/// How many decimal digits a sign-up's confirmation code carries.
const VERIFICATION_CODE_DIGITS: usize = 6;

/// The `triggerSource` every delivery below carries: the trigger's own name and the stage that
/// issued the code.
const SIGN_UP_SOURCE: &str = "CustomEmailSender_SignUp";

/// The one sentence `ConfirmSignUp` refuses a value that would take another user's alias with
/// (`AliasExistsException`).
const ALIAS_TAKEN_MESSAGE: &str = "An account with the email already exists.";

/// One row: the pool estate the registration is made in, and the account that makes it.
struct Row {
    /// The case every assertion of this row names.
    case: &'static str,
    /// What the pool configures beside its name and the trigger.
    configuration: Value,
    /// The name of a user administratively created holding the address as its VERIFIED alias
    /// before the registration, or `None` for a pool no user of which holds it.
    owner: Option<&'static str>,
    /// The `Username` the registration submits.
    username: &'static str,
    /// The address the registration presents.
    address: &'static str,
    /// Whether this pool mints its users' names itself, which it does when the submitted name
    /// is the value of a sign-in attribute (`UsernameAttributes`): the delivery then names the
    /// minted account rather than what the request submitted.
    mints_the_username: bool,
}

/// RULE: every registration that owes an emailed confirmation on a pool configuring a
/// `CustomEmailSender` hands its code to that function, whatever feature plan the pool is on,
/// however the pool names its users, and whether or not the address is already another user's
/// verified alias.
#[tokio::test]
async fn every_estate_hands_its_sign_up_code_to_the_custom_email_sender() {
    let rows = [
        Row {
            case: "a pool that aliases the address, on the plan a create that names none \
                   configures",
            configuration: json!({
                "AutoVerifiedAttributes": ["email"],
                "AliasAttributes": ["email"],
            }),
            owner: None,
            username: "plain-holder",
            address: "plain-holder@example.test",
            mints_the_username: false,
        },
        Row {
            case: "the same pool on the cheapest feature plan",
            configuration: json!({
                "AutoVerifiedAttributes": ["email"],
                "AliasAttributes": ["email"],
                "UserPoolTier": "LITE",
            }),
            owner: None,
            username: "lite-holder",
            address: "lite-holder@example.test",
            mints_the_username: false,
        },
        Row {
            case: "the cheapest plan, at an address an administratively created user already \
                   holds verified",
            configuration: json!({
                "AutoVerifiedAttributes": ["email"],
                "AliasAttributes": ["email"],
                "UserPoolTier": "LITE",
            }),
            owner: Some("lite-owner"),
            username: "lite-twin",
            address: "lite-owner@example.test",
            mints_the_username: false,
        },
        Row {
            case: "a pool whose users sign in WITH the address",
            configuration: json!({
                "AutoVerifiedAttributes": ["email"],
                "UsernameAttributes": ["email"],
            }),
            owner: None,
            username: "sign-in-name@example.test",
            address: "sign-in-name@example.test",
            mints_the_username: true,
        },
    ];

    let router = router();
    let queue = sqs(
        &router,
        "CreateQueue",
        &json!({ "QueueName": "estate-sign-up-codes" }),
    )
    .await;
    let queue_url = queue["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue must mint a URL, got {queue}"))
        .to_string();
    let created = kms(
        &router,
        "CreateKey",
        &json!({ "Description": "the custom sender's key" }),
    )
    .await;
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateKey must mint a key ARN, got {created}"))
        .to_string();
    let function_arn = create_runtime_function(
        &router,
        "estate-code-forwarder",
        &forwarder_deployment(&queue_url),
        FORWARDER,
    )
    .await;

    let mut delivered: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (user_pool_id, client_id) = sender_pool(
            &router,
            &format!("estate-pool-{index}"),
            row.configuration.clone(),
            &function_arn,
            &key_arn,
        )
        .await;

        // The address is another user's VERIFIED alias before the registration where the row
        // says so — an administrative create, which sends no message of its own.
        if let Some(owner) = row.owner {
            ok(
                &router,
                "AdminCreateUser",
                &json!({
                    "UserPoolId": user_pool_id,
                    "Username": owner,
                    "MessageAction": "SUPPRESS",
                    "UserAttributes": [
                        { "Name": "email", "Value": row.address },
                        { "Name": "email_verified", "Value": "true" },
                    ],
                }),
            )
            .await;
        }

        let registered = ok(
            &router,
            "SignUp",
            &json!({
                "ClientId": client_id,
                "Username": row.username,
                "Password": GOOD_PASSWORD,
                "UserAttributes": [{ "Name": "email", "Value": row.address }],
            }),
        )
        .await;
        assert_eq!(
            (
                registered["UserConfirmed"].as_bool(),
                registered["CodeDeliveryDetails"]["DeliveryMedium"].as_str(),
                registered["CodeDeliveryDetails"]["AttributeName"].as_str(),
            ),
            (Some(false), Some("EMAIL"), Some("email")),
            "case {case:?}: expected an unconfirmed registration owing an emailed code, got \
             {registered}"
        );
        // The account the delivery names is the one the pool STORED: the submitted name, or the
        // name the pool minted where the submitted value is a sign-in value.
        let stored_name = if row.mints_the_username {
            registered["UserSub"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a registration reports its subject"))
                .to_string()
        } else {
            row.username.to_string()
        };

        let report = next_report(&router, case, &queue_url).await;
        assert_eq!(
            (report["source"].as_str(), report["user"].as_str()),
            (Some(SIGN_UP_SOURCE), Some(stored_name.as_str())),
            "case {case:?}: expected the sign-up's own delivery for this account, got {report}"
        );
        let encrypted = report["code"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: expected a code in the delivery, got {report}")
        });
        let code = opened_code(&router, case, encrypted, &key_arn).await;
        assert!(
            code.len() == VERIFICATION_CODE_DIGITS
                && code.chars().all(|digit| digit.is_ascii_digit()),
            "case {case:?}: expected the {VERIFICATION_CODE_DIGITS} digits a confirmation code \
             carries, got {code:?}"
        );
        assert!(
            !delivered.contains(&code),
            "case {case:?}: expected a code of this registration's own, got one already \
             delivered ({code:?})"
        );
        delivered.push(code.clone());

        // The delivered code is the credential `ConfirmSignUp` acts on, and what it EARNS is
        // decided by the address rather than by the delivery: a registration whose address
        // another confirmed user holds as its verified alias is the one refused.
        let (status, answered) = cognito(
            &router,
            "ConfirmSignUp",
            &json!({
                "ClientId": client_id,
                "Username": row.username,
                "ConfirmationCode": code,
            }),
        )
        .await;
        if row.owner.is_some() {
            assert_eq!(
                (status, refusal(&answered)),
                (
                    400,
                    (
                        "AliasExistsException".to_string(),
                        ALIAS_TAKEN_MESSAGE.to_string()
                    )
                ),
                "case {case:?}: expected the confirmation that would take the alias to be \
                 refused, got {status} with {answered}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delivered code to confirm the account, got \
                 {status} with {answered}"
            );
        }
    }
}

/// The pool a row registers in: what the row configures, plus the trigger every row shares —
/// the function `function_arn` names, with `key_arn` wrapping the codes it is handed — and an
/// app client to register through.
async fn sender_pool(
    router: &MultiServiceRouter,
    pool_name: &str,
    configuration: Value,
    function_arn: &str,
    key_arn: &str,
) -> (String, String) {
    let mut request = configuration.as_object().cloned().unwrap_or_default();
    request.insert("PoolName".to_string(), json!(pool_name));
    request.insert(
        "LambdaConfig".to_string(),
        json!({
            "CustomEmailSender": { "LambdaVersion": "V1_0", "LambdaArn": function_arn },
            "KMSKeyID": key_arn,
        }),
    );
    let pool = ok(router, "CreateUserPool", &Value::Object(request)).await;
    let user_pool_id = pool["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {pool}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": "estate-app" }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();
    (user_pool_id, client_id)
}
