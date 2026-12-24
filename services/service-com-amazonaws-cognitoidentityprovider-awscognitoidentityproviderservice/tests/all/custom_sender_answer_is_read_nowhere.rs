// SPDX-License-Identifier: CC0-1.0

//! What a custom sender function RETURNS, read by the function a client really deploys for
//! this trigger: one that delivers the message it was handed and returns nothing.
//!
//! The rule pinned here: a user-pool trigger whose event carries no `response` half is handed
//! nothing to answer, so this service reads no answer out of what its function returned. A
//! custom sender is such a trigger — it "routes all email notifications from a user pool to a
//! Lambda function that delivers the message using custom logic"
//! (`LambdaConfigType$CustomEmailSender`, this service's model), so its function is handed the
//! message to deliver rather than an outcome to amend — and the issuing operation therefore
//! answers its own success whatever document the function returned, the empty answer of a
//! function that returned nothing included. Only an invocation that did not reach the
//! function, or a function that REPORTED an error, is the trigger's failure for the issuing
//! operation to report (`UserLambdaValidationException`, "a user validation exception with the
//! Lambda service", this service's model).
//!
//! The rows differ along what the function returns — nothing at all, the event it was handed,
//! another document, a JSON scalar — and the last row is the control: the same function
//! raising, which IS the trigger's failure. Every delivered row reads the delivery back and
//! then confirms the registration with the code that delivery carried, so what the function
//! returned is shown to decide neither the operation's answer nor the credential it issued.
//!
//! One `python3.12` function serves every row: it forwards the message to a queue and then
//! answers the way the account the event names asks for, so the rows differ in the answer and
//! in nothing else.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_email_sender_node_handler::{
    cognito, create_runtime_function, kms, next_report, ok, opened_code, refusal, router, sqs,
    Deployment, GOOD_PASSWORD,
};

/// The `triggerSource` every row's delivery carries: the trigger's own name and the stage
/// that issued the code.
const SIGN_UP_SOURCE: &str = "CustomEmailSender_SignUp";

/// How many decimal digits a sign-up's confirmation code carries.
const VERIFICATION_CODE_DIGITS: usize = 6;

/// What the control row's function raises, which is the error Lambda reports for it.
const RAISED: &str = "the sender could not deliver the message";

/// The handler every row's invocation runs: it forwards what it was handed to a queue — the
/// delivery this trigger exists for — and then answers the way the account the event names
/// asks for, which is the one thing the rows differ in.
const SENDER: &str = r#"
import json, os, boto3

_sqs = boto3.client("sqs")


def handler(event, context):
    _sqs.send_message(
        QueueUrl=os.environ["CODE_QUEUE"],
        MessageBody=json.dumps({
            "source": event["triggerSource"],
            "user": event["userName"],
            "code": event["request"].get("code"),
        }),
    )
    answers = event["userName"].rsplit("-", 1)[-1]
    if answers == "nothing":
        return
    if answers == "event":
        return event
    if answers == "document":
        return {"delivered": True}
    if answers == "text":
        return "delivered"
    raise RuntimeError("the sender could not deliver the message")
"#;

/// The deployment of that handler: a `python3.12` function reading the queue out of its own
/// environment.
fn sender_deployment(queue_url: &str) -> Deployment<'_> {
    Deployment {
        runtime: "python3.12",
        module: "sender.py",
        handler: "sender.handler",
        variables: json!({ "CODE_QUEUE": queue_url }),
    }
}

/// One row: the account that registers, which fixes what the function answers, and what the
/// registration is then answered with.
struct Row {
    /// The case every assertion of this row names.
    case: &'static str,
    /// The name the registration is made under, whose last segment the function reads as the
    /// answer it is to give.
    username: &'static str,
    /// Whether the registration is answered with its own success.
    registers: bool,
}

/// What `AdminGetUser` reports as `username`'s status.
async fn status_of(router: &MultiServiceRouter, user_pool_id: &str, username: &str) -> String {
    let read = ok(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    read["UserStatus"].as_str().unwrap_or("<absent>").to_string()
}

/// RULE: a custom sender's function is handed the message to deliver and no outcome to amend,
/// so the operation that issued the code answers its own success whatever that function
/// returned — nothing at all included — while a function that reports an error is the
/// trigger's failure the operation reports.
#[tokio::test]
async fn what_a_custom_sender_returns_decides_nothing() {
    let rows = [
        Row {
            // The answer a function written for this trigger gives: it delivers the message
            // and returns nothing.
            case: "a function that returns nothing at all",
            username: "sender-answers-nothing",
            registers: true,
        },
        Row {
            case: "a function that returns the event it was handed",
            username: "sender-answers-event",
            registers: true,
        },
        Row {
            case: "a function that returns a document that is not the event",
            username: "sender-answers-document",
            registers: true,
        },
        Row {
            case: "a function that returns a JSON scalar",
            username: "sender-answers-text",
            registers: true,
        },
        Row {
            // The control: the same function RAISING, which is a function reporting an error
            // rather than one answering nothing, and is the trigger's failure.
            case: "a function that raises",
            username: "sender-answers-failure",
            registers: false,
        },
    ];

    let router = router();
    let queue = sqs(
        &router,
        "CreateQueue",
        &json!({ "QueueName": "custom-sender-answers" }),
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
        "custom-sender-answers",
        &sender_deployment(&queue_url),
        SENDER,
    )
    .await;
    let pool = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "custom-sender-answer-pool",
            "AutoVerifiedAttributes": ["email"],
            "LambdaConfig": {
                "CustomEmailSender": { "LambdaVersion": "V1_0", "LambdaArn": function_arn },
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
        &json!({ "UserPoolId": user_pool_id, "ClientName": "answer-app" }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();

    for row in &rows {
        let case = row.case;
        let (status, answered) = cognito(
            &router,
            "SignUp",
            &json!({
                "ClientId": client_id,
                "Username": row.username,
                "Password": GOOD_PASSWORD,
                "UserAttributes": [
                    { "Name": "email", "Value": format!("{}@example.test", row.username) },
                ],
            }),
        )
        .await;

        if !row.registers {
            // A function that REPORTED an error is the trigger's own failure, which the
            // issuing operation answers with the modelled error for a function that ran and
            // reported one — naming the trigger and the error the function reported.
            let (code, message) = refusal(&answered);
            assert_eq!(
                (status, code.as_str()),
                (400, "UserLambdaValidationException"),
                "case {case:?}: expected HTTP 400 UserLambdaValidationException, got {status} \
                 {code:?} ({answered})"
            );
            assert!(
                message.starts_with("CustomEmailSender failed with error ")
                    && message.contains(RAISED),
                "case {case:?}: expected the trigger's failure to name the trigger and the \
                 error the function reported, got {message:?}"
            );
            continue;
        }

        // The registration is answered with its own success, announcing the delivery the
        // sender was handed.
        assert_eq!(
            (
                status,
                answered["UserConfirmed"].as_bool(),
                answered["CodeDeliveryDetails"]["DeliveryMedium"].as_str(),
                answered["CodeDeliveryDetails"]["AttributeName"].as_str(),
            ),
            (200, Some(false), Some("EMAIL"), Some("email")),
            "case {case:?}: expected an unconfirmed registration owing an emailed code, got \
             {status} ({answered})"
        );

        // The delivery the function received, which is what the trigger exists for: this
        // stage's own source, the account registered, and the code encrypted under the pool's
        // key.
        let report = next_report(&router, case, &queue_url).await;
        assert_eq!(
            (report["source"].as_str(), report["user"].as_str()),
            (Some(SIGN_UP_SOURCE), Some(row.username)),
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

        // And that delivered code is the credential the confirmation accepts, so the
        // registration the function answered nothing about is a complete one.
        let (status, confirmed) = cognito(
            &router,
            "ConfirmSignUp",
            &json!({
                "ClientId": client_id,
                "Username": row.username,
                "ConfirmationCode": code,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delivered code to confirm the registration, got \
             {status} ({confirmed})"
        );
        let stored = status_of(&router, &user_pool_id, row.username).await;
        assert_eq!(
            stored, "CONFIRMED",
            "case {case:?}: expected the confirmed registration to read back CONFIRMED, got \
             {stored:?}"
        );
    }
}
