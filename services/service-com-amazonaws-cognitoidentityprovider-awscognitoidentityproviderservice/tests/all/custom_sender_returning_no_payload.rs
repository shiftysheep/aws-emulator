// SPDX-License-Identifier: CC0-1.0

//! The custom sender function that RETURNS NOTHING, which is the ordinary way one is written.
//!
//! The rule pinned here: a custom sender trigger is handed a message to DELIVER, not an
//! outcome to amend — "this trigger routes all email notifications from a user pool to a
//! Lambda function" (`LambdaConfigType$CustomEmailSender`) and "this trigger routes all SMS
//! notifications from a user pool to a Lambda function that delivers the message using custom
//! logic" (`LambdaConfigType$CustomSMSSender`, both from this service's model), and the event
//! such a function is handed carries no response half for it to fill in. So the function's
//! REPLY is not read: an invocation that completed without returning a document at all — the
//! handler that falls off its end, the one that returns `null` — delivered the message exactly
//! as one that returned a document did, and the operation that issued the code answers its own
//! 2xx. `InvalidLambdaResponseException`, which Amazon Cognito "encounters an invalid Lambda
//! response" with (this service's model), belongs to the triggers whose reply it does read.
//!
//! Two tables, differing along the two things the rule generalises over:
//!
//! * what the function RETURNS — nothing at all, `null`, an empty document, and a document
//!   that is not an object — each driven through the same registration;
//! * which STAGE issued the code — a sign-up, a resend, an administrative invitation over the
//!   SMS sender, an attribute-verification code, a password reset and an attribute update —
//!   each against a function that returns nothing.
//!
//! Nothing here asserts a value baked into a service: the key ARN, the queue URL, the function
//! ARN, the pool and client ids and the users all come back from the state these calls created,
//! and every delivery is read out of what the function itself forwarded.
//!
//! The function is deployed through the one spelling of a trigger function's deployment this
//! crate has (`crate::custom_email_sender_node_handler`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_email_sender_node_handler::{
    cognito, create_function, kms, next_report, ok, router, sqs, GOOD_PASSWORD,
};

/// What the function answers with, keyed by the first segment of the account the event names,
/// so one deployed function serves every row of the payload table.
///
/// `silent` falls off the end of the handler, which is the handler AWS's own documentation
/// writes for this trigger and the one a client deploys: an invocation payload of nothing.
fn handler_source(queue_url: &str) -> String {
    format!(
        r#"
import {{ SQSClient, SendMessageCommand }} from "@aws-sdk/client-sqs";

const QUEUE_URL = "{queue_url}";

const sqs = new SQSClient({{}});

export const handler = async (event) => {{
    await sqs.send(new SendMessageCommand({{
        QueueUrl: QUEUE_URL,
        MessageBody: JSON.stringify({{
            source: event.triggerSource,
            user: event.userName,
            type: event.request.type,
            carriesCode: typeof event.request.code === "string",
        }}),
    }}));
    const answers = event.userName.split("-")[0];
    if (answers === "silent") {{ return; }}
    if (answers === "nothing") {{ return null; }}
    if (answers === "empty") {{ return {{}}; }}
    if (answers === "text") {{ return "delivered"; }}
    return event;
}};
"#
    )
}

/// The queue the function forwards to, the key the pool wraps its codes under, the pool that
/// routes BOTH media to that function, and an app client of it.
async fn harness(name: &str) -> (MultiServiceRouter, String, String, String) {
    let router = router();
    let queue = sqs(
        &router,
        "CreateQueue",
        &json!({ "QueueName": format!("{name}-deliveries") }),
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
    let function_arn = create_function(&router, name, &handler_source(&queue_url)).await;
    let pool = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": format!("{name}-pool"),
            "AutoVerifiedAttributes": ["email"],
            "LambdaConfig": {
                "CustomEmailSender": { "LambdaVersion": "V1_0", "LambdaArn": function_arn },
                "CustomSMSSender": { "LambdaVersion": "V1_0", "LambdaArn": function_arn },
                "KMSKeyID": key_arn,
            },
        }),
    )
    .await;
    let user_pool_id = pool["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {pool}"))
        .to_string();
    let client = ok(
        &router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": format!("{name}-app"),
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();
    (router, queue_url, user_pool_id, client_id)
}

/// Assert that the delivery `case` owed reached the function, with the stage's own trigger
/// source, the account it was issued for and a code to deliver.
async fn delivered(
    router: &MultiServiceRouter,
    case: &str,
    queue_url: &str,
    username: &str,
    source: &str,
    request_type: &str,
) {
    let report = next_report(router, case, queue_url).await;
    assert_eq!(
        (
            report["source"].as_str(),
            report["user"].as_str(),
            report["type"].as_str(),
            report["carriesCode"].as_bool(),
        ),
        (Some(source), Some(username), Some(request_type), Some(true)),
        "case {case:?}: expected this stage's own delivery for this account, got {report}"
    );
}

/// RULE: a custom sender's reply is not read, so a registration whose sender function returned
/// NO document — nothing at all, `null`, an empty document, or a document that is not an
/// object — is served its own 200 with the delivery it announced, and the function was invoked
/// once for it.
#[tokio::test]
async fn a_sign_up_is_served_whatever_its_custom_sender_returned() {
    // (case, the account the row registers, which is what decides the function's return value)
    let rows = [
        ("a handler that returns nothing at all", "silent-signup"),
        ("a handler that returns null", "nothing-signup"),
        ("a handler that returns an empty document", "empty-signup"),
        (
            "a handler that returns a document that is no object",
            "text-signup",
        ),
    ];

    let (router, queue_url, _user_pool_id, client_id) = harness("returned-payload-shapes").await;
    for (case, username) in rows {
        let (status, registered) = cognito(
            &router,
            "SignUp",
            &json!({
                "ClientId": client_id,
                "Username": username,
                "Password": GOOD_PASSWORD,
                "UserAttributes": [
                    { "Name": "email", "Value": format!("{username}@example.test") },
                ],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registration to be served, got {status} with {registered}"
        );
        assert_eq!(
            (
                registered["UserConfirmed"].as_bool(),
                registered["UserSub"].as_str().is_some(),
                registered["CodeDeliveryDetails"]["DeliveryMedium"].as_str(),
                registered["CodeDeliveryDetails"]["AttributeName"].as_str(),
            ),
            (Some(false), true, Some("EMAIL"), Some("email")),
            "case {case:?}: expected an unconfirmed registration announcing its emailed code, \
             got {registered}"
        );
        delivered(
            &router,
            case,
            &queue_url,
            username,
            "CustomEmailSender_SignUp",
            "customEmailSenderRequestV1",
        )
        .await;
    }
}

/// RULE, over the stages: EVERY operation that hands a code to a custom sender answers its own
/// 2xx when the function returned nothing, whichever stage and whichever medium's sender it
/// was — the reply of a sender is read by nothing at any stage.
#[tokio::test]
async fn every_stage_is_served_when_its_custom_sender_returns_nothing() {
    let (router, queue_url, user_pool_id, client_id) = harness("returned-no-payload-stages").await;

    // A registration: the stage the report was filed against, answered with the delivery it
    // announced.
    let case = "a sign-up's confirmation code";
    let registered = ok(
        &router,
        "SignUp",
        &json!({
            "ClientId": client_id,
            "Username": "silent-signup",
            "Password": GOOD_PASSWORD,
            "UserAttributes": [{ "Name": "email", "Value": "silent-signup@example.test" }],
        }),
    )
    .await;
    assert_eq!(
        registered["CodeDeliveryDetails"]["DeliveryMedium"].as_str(),
        Some("EMAIL"),
        "case {case:?}: expected the registration to announce its emailed code, got {registered}"
    );
    delivered(
        &router,
        case,
        &queue_url,
        "silent-signup",
        "CustomEmailSender_SignUp",
        "customEmailSenderRequestV1",
    )
    .await;

    // The same code issued again.
    let case = "the code a resend issues";
    let resent = ok(
        &router,
        "ResendConfirmationCode",
        &json!({ "ClientId": client_id, "Username": "silent-signup" }),
    )
    .await;
    assert_eq!(
        resent["CodeDeliveryDetails"]["AttributeName"].as_str(),
        Some("email"),
        "case {case:?}: expected the resend to announce its emailed code, got {resent}"
    );
    delivered(
        &router,
        case,
        &queue_url,
        "silent-signup",
        "CustomEmailSender_ResendCode",
        "customEmailSenderRequestV1",
    )
    .await;

    // An administrative invitation over the SMS sender: the pool routes that medium to a
    // function too, so the temporary password travels to it and nothing of Amazon SNS is
    // involved at all.
    let case = "an administrative invitation's temporary password over SMS";
    let invited = ok(
        &router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": "silent-invitee",
            "DesiredDeliveryMediums": ["SMS"],
            "UserAttributes": [{ "Name": "phone_number", "Value": "+15555550123" }],
        }),
    )
    .await;
    assert_eq!(
        (
            invited["User"]["Username"].as_str(),
            invited["User"]["UserStatus"].as_str(),
        ),
        (Some("silent-invitee"), Some("FORCE_CHANGE_PASSWORD")),
        "case {case:?}: expected the invited account to be reported, got {invited}"
    );
    delivered(
        &router,
        case,
        &queue_url,
        "silent-invitee",
        "CustomSMSSender_AdminCreateUser",
        "customSMSSenderRequestV1",
    )
    .await;

    // A signed-in user, created with its address already vouched for — an administrator that
    // submits `email_verified` "skip[s] the verification message"
    // (`AdminCreateUser$UserAttributes`) — so the setup owes no delivery of its own.
    let token = signed_in_user(&router, &user_pool_id, &client_id, "silent-holder").await;

    let case = "an attribute-verification code asked for by its holder";
    let asked = ok(
        &router,
        "GetUserAttributeVerificationCode",
        &json!({ "AccessToken": token, "AttributeName": "email" }),
    )
    .await;
    assert_eq!(
        asked["CodeDeliveryDetails"]["AttributeName"].as_str(),
        Some("email"),
        "case {case:?}: expected the asked-for code to be announced, got {asked}"
    );
    delivered(
        &router,
        case,
        &queue_url,
        "silent-holder",
        "CustomEmailSender_VerifyUserAttribute",
        "customEmailSenderRequestV1",
    )
    .await;

    let case = "a password-reset code";
    let reset = ok(
        &router,
        "ForgotPassword",
        &json!({ "ClientId": client_id, "Username": "silent-holder" }),
    )
    .await;
    assert_eq!(
        reset["CodeDeliveryDetails"]["DeliveryMedium"].as_str(),
        Some("EMAIL"),
        "case {case:?}: expected the reset to announce its emailed code, got {reset}"
    );
    delivered(
        &router,
        case,
        &queue_url,
        "silent-holder",
        "CustomEmailSender_ForgotPassword",
        "customEmailSenderRequestV1",
    )
    .await;

    let case = "the code an attribute update owes for the new address";
    let updated = ok(
        &router,
        "UpdateUserAttributes",
        &json!({
            "AccessToken": token,
            "UserAttributes": [{ "Name": "email", "Value": "silent-holder-moved@example.test" }],
        }),
    )
    .await;
    assert_eq!(
        updated["CodeDeliveryDetailsList"][0]["AttributeName"].as_str(),
        Some("email"),
        "case {case:?}: expected the update to announce the new address's code, got {updated}"
    );
    delivered(
        &router,
        case,
        &queue_url,
        "silent-holder",
        "CustomEmailSender_UpdateUserAttribute",
        "customEmailSenderRequestV1",
    )
    .await;
}

/// A confirmed user of `user_pool_id` whose address is already vouched for, and the access
/// token it signs in with. The invitation is suppressed, so the setup hands the sender nothing.
async fn signed_in_user(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    client_id: &str,
    username: &str,
) -> String {
    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "MessageAction": "SUPPRESS",
            "UserAttributes": [
                { "Name": "email", "Value": format!("{username}@example.test") },
                { "Name": "email_verified", "Value": "true" },
            ],
        }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in: Value = ok(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    signed_in["AuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the sign-in must issue an access token, got {signed_in}"))
        .to_string()
}
