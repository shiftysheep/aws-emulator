// SPDX-License-Identifier: CC0-1.0

//! The code a pool's CUSTOM EMAIL SENDER is handed, on the emulator a customer STARTS, with the
//! whole estate built through that binary's own front door.
//!
//! The rule pinned here: a `CustomEmailSender` "routes all email notifications from a user pool to
//! a Lambda function" (`LambdaConfigType$CustomEmailSender`, the Amazon Cognito model), so on a
//! pool that configures one every operation that ISSUES an emailed code hands that code to the
//! configured function instead of mailing it — under the stage's own `triggerSource`, for the
//! account the operation registered, and "encrypted with the key that you provided in the
//! KMSKeyID parameter" ("Amazon Cognito uses the key to encrypt codes and temporary passwords sent
//! to `CustomEmailSender` and `CustomSMSSender`", `LambdaConfigType$KMSKeyID`) — so the function
//! is the only place a code of such a pool exists, and a value it was never handed confirms
//! nothing.
//!
//! What only the STARTED process adds over the owning crate's own suites (which drive the same
//! rule over far more rows in process, among them
//! `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/tests/all/custom_email_sender_sign_up_delivery.rs`
//! and `custom_sender_alias_collision_chain.rs`, which takes the delivered codes through the whole
//! alias-collision chain) is the estate a client really builds: a key AWS KMS mints, a queue Amazon
//! SQS holds, an execution role IAM holds whose only grant is the send the handler makes, a
//! `python3.12` function CloudFormation deploys and Lambda runs, the resource-based policy
//! admitting Amazon
//! Cognito's own principal for that pool, and every call of all five services signed and served
//! over the binary's TLS front door. Each row asserts the delivery that reached the function's
//! queue: its trigger source, the account it names, and that `request.code` is a published
//! Encryption SDK message naming the pool's own key as the wrapping key.
//!
//! The rows differ along what the rule generalises over — which stage issues the code, and whether
//! the address the registration presents is already another user's verified alias — and nothing the
//! rule mentions.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use cognito_idp::state::lambda_triggers::esdk;

use crate::cfn_deployed_pipeline_on_a_started_emulator::{deployed, output, Started};

/// How long a row waits for a condition — a function Lambda reports `Active`, a delivery reaching
/// the queue — and how often it looks again. Generous: what is asserted is that the condition
/// holds at all, never how fast the host runs.
const CONDITION_BUDGET: Duration = Duration::from_secs(120);
/// See [`CONDITION_BUDGET`].
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// How long one poll of the queue waits for a message to appear, and how many it takes at a time:
/// the long poll a client of such a sink makes.
const RECEIVE_WAIT_SECONDS: u64 = 10;
/// See [`RECEIVE_WAIT_SECONDS`].
const RECEIVE_AT_A_TIME: u64 = 10;

/// The queue the trigger function forwards every delivery to.
const QUEUE_NAME: &str = "started-custom-sender-codes";

/// The stack that holds the execution role and the trigger function.
const STACK_NAME: &str = "started-custom-sender-estate";

/// The address the alias owner holds verified before any registration is made.
const SHARED_ADDRESS: &str = "started-shared@example.test";

/// The account holding that address as its verified alias.
const ALIAS_OWNER: &str = "started-alias-owner";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The one sentence a confirmation answering a value the pool delivered to nobody is refused with
/// (`CodeMismatchException`).
const MISMATCH_MESSAGE: &str = "Invalid verification code provided, please try again.";

/// The handler the trigger function runs: it forwards the stage, the account and the code it was
/// handed to the queue its environment names, and decrypts nothing — so what a row reads is the
/// delivery this emulator made, byte for byte.
const FORWARDER: &str = r#"import json
import os

import boto3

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
    return event
"#;

/// One row: which stage issues the code, and what the registration it belongs to presents.
struct Row {
    /// The case every assertion of this row names.
    case: &'static str,
    /// The account the code is issued for.
    username: &'static str,
    /// The address its registration presents.
    address: &'static str,
    /// The `triggerSource` the delivery must carry.
    source: &'static str,
    /// Whether the code is issued by a resend rather than by the registration itself.
    resent: bool,
}

/// The stack this suite deploys: the execution role the trigger function runs as, whose only
/// grant is the send its handler makes, and the function itself on a managed runtime, reading the
/// queue it forwards to out of its own environment.
fn estate(queue_url: &str, queue_arn: &str) -> Value {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "SenderRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "forward-the-codes",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": "sqs:SendMessage",
                                "Resource": queue_arn,
                            }],
                        },
                    }],
                },
            },
            "Sender": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": { "Fn::GetAtt": ["SenderRole", "Arn"] },
                    "Timeout": 30,
                    "Environment": { "Variables": { "CODE_QUEUE": queue_url } },
                    "Code": { "ZipFile": FORWARDER },
                },
            },
        },
        "Outputs": {
            "FunctionName": { "Value": { "Ref": "Sender" } },
            "FunctionArn": { "Value": { "Fn::GetAtt": ["Sender", "Arn"] } },
        },
    })
}

/// RULE: on the started emulator, every stage that issues an emailed code for a pool configuring a
/// `CustomEmailSender` hands that code to the configured function — under the stage's own trigger
/// source, for the account the operation names, as a published Encryption SDK message wrapped by
/// the pool's configured key — and a value that function was never handed confirms nothing.
#[test]
fn a_started_emulator_hands_every_issued_code_to_the_pools_custom_email_sender() {
    let rows = [
        Row {
            case: "a registration at an address no user of the pool holds",
            username: "started-free-address",
            address: "started-free-address@example.test",
            source: "CustomEmailSender_SignUp",
            resent: false,
        },
        Row {
            case: "a registration at an address another user holds as its verified alias",
            username: "started-alias-twin",
            address: SHARED_ADDRESS,
            source: "CustomEmailSender_SignUp",
            resent: false,
        },
        Row {
            case: "the code a resend issues for that same registration",
            username: "started-alias-twin",
            address: SHARED_ADDRESS,
            source: "CustomEmailSender_ResendCode",
            resent: true,
        },
    ];

    let emulator = Started::start();

    // The queue the function forwards to, and the ARN the role's one grant is written on.
    let queue = sqs_ok(
        &emulator,
        "the estate",
        "CreateQueue",
        &json!({ "QueueName": QUEUE_NAME }),
    );
    let queue_url = text(&queue, "QueueUrl", "CreateQueue");
    let attributes = sqs_ok(
        &emulator,
        "the estate",
        "GetQueueAttributes",
        &json!({ "QueueUrl": queue_url, "AttributeNames": ["QueueArn"] }),
    );
    let queue_arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("GetQueueAttributes must report the ARN, got {attributes}"))
        .to_string();

    // The execution role the function runs as — trusted by Lambda, granted the one send its
    // handler makes and nothing else — and the function itself, deployed and settled through the
    // shared harness, which states the `CAPABILITY_IAM` this template's role needs and waits for a
    // terminal `StackStatus`.
    let outputs = deployed(
        &emulator,
        "the estate",
        STACK_NAME,
        &estate(&queue_url, &queue_arn).to_string(),
    );
    let function_name = output(&outputs, "the estate", "FunctionName");
    let function_arn = output(&outputs, "the estate", "FunctionArn");
    // An invocation only reaches a function Lambda reports as `Active`, and that transition is the
    // clock's, so the wait is for that condition with a generous deadline.
    let giving_up_at = Instant::now() + CONDITION_BUDGET;
    loop {
        let (_, read) = lambda(
            &emulator,
            "GET",
            &format!("/2015-03-31/functions/{function_name}/configuration"),
            &Value::Null,
        );
        if read["State"].as_str() == Some("Active") {
            break;
        }
        assert!(
            Instant::now() < giving_up_at,
            "the function never became Active within {CONDITION_BUDGET:?}, last read {read}"
        );
        std::thread::sleep(LOOK_AGAIN);
    }

    // The key whose codes the pool wraps with, and the pool that routes its email to the function.
    let key = kms_ok(
        &emulator,
        "CreateKey",
        &json!({ "Description": "the custom sender's key" }),
    );
    let key_arn = key["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateKey must mint a key ARN, got {key}"))
        .to_string();
    let pool = cognito_ok(
        &emulator,
        "the estate",
        "CreateUserPool",
        &json!({
            "PoolName": "started-custom-sender-pool",
            "UserPoolTier": "LITE",
            "AliasAttributes": ["email"],
            "AutoVerifiedAttributes": ["email"],
            "LambdaConfig": {
                "CustomEmailSender": { "LambdaVersion": "V1_0", "LambdaArn": function_arn },
                "KMSKeyID": key_arn,
            },
        }),
    );
    let user_pool_id = text(&pool["UserPool"], "Id", "CreateUserPool");
    let pool_arn = text(&pool["UserPool"], "Arn", "CreateUserPool");

    // Amazon Cognito invokes a trigger as its OWN service principal, so the function's
    // resource-based policy has to admit that principal for this pool.
    let (status, granted) = lambda(
        &emulator,
        "POST",
        &format!("/2015-03-31/functions/{function_name}/policy"),
        &json!({
            "StatementId": "cognito-idp-trigger-invoke",
            "Action": "lambda:InvokeFunction",
            "Principal": "cognito-idp.amazonaws.com",
            "SourceArn": pool_arn,
        }),
    );
    assert!(
        (200..300).contains(&status),
        "AddPermission must be served, got {status} with {granted}"
    );
    let client = cognito_ok(
        &emulator,
        "the estate",
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": "started-sender-app" }),
    );
    let client_id = text(&client["UserPoolClient"], "ClientId", "CreateUserPoolClient");

    // The address one account already holds as its VERIFIED alias, created administratively with
    // the invitation suppressed, so nothing is issued for it.
    cognito_ok(
        &emulator,
        "the estate",
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": ALIAS_OWNER,
            "MessageAction": "SUPPRESS",
            "UserAttributes": [
                { "Name": "email", "Value": SHARED_ADDRESS },
                { "Name": "email_verified", "Value": "true" },
            ],
        }),
    );

    let mut wrapped_keys: BTreeSet<Vec<u8>> = BTreeSet::new();
    for row in &rows {
        let case = row.case;
        if row.resent {
            let resent = cognito_ok(
                &emulator,
                case,
                "ResendConfirmationCode",
                &json!({ "ClientId": client_id, "Username": row.username }),
            );
            assert_eq!(
                (
                    resent["CodeDeliveryDetails"]["DeliveryMedium"].as_str(),
                    resent["CodeDeliveryDetails"]["AttributeName"].as_str(),
                ),
                (Some("EMAIL"), Some("email")),
                "case {case:?}: expected the resend to report the delivery it made, got {resent}"
            );
        } else {
            let registered = cognito_ok(
                &emulator,
                case,
                "SignUp",
                &json!({
                    "ClientId": client_id,
                    "Username": row.username,
                    "Password": GOOD_PASSWORD,
                    "UserAttributes": [{ "Name": "email", "Value": row.address }],
                }),
            );
            assert_eq!(
                (
                    registered["UserConfirmed"].as_bool(),
                    registered["CodeDeliveryDetails"]["DeliveryMedium"].as_str(),
                    registered["CodeDeliveryDetails"]["AttributeName"].as_str(),
                ),
                (Some(false), Some("EMAIL"), Some("email")),
                "case {case:?}: expected a registration owing an emailed confirmation, got \
                 {registered}"
            );
        }

        // The delivery the function received: this stage's own trigger source, the account the
        // operation names, and a code only the function was handed.
        let delivered = next_delivery(&emulator, case, &queue_url, row.username, row.source);
        let encoded = delivered["code"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: expected a code in the delivery, got {delivered}")
        });
        let bytes = aws_smithy_types::base64::decode(encoded).unwrap_or_else(|error| {
            panic!("case {case:?}: expected the code to travel base64-encoded ({error})")
        });
        // The message is read by the ONE reader of that format this tree has, which is what the
        // pool's own writer is the inverse of.
        let message = esdk::parse(&bytes).unwrap_or_else(|fault| {
            panic!("case {case:?}: expected a published-format message, got one that is not: {fault}")
        });
        assert_eq!(
            message.key_provider_id,
            esdk::KEY_PROVIDER_ID,
            "case {case:?}: expected the key service as the message's key provider, got {:?}",
            message.key_provider_id
        );
        assert_eq!(
            message.key_provider_info, key_arn,
            "case {case:?}: expected the pool's own key to wrap the code, got {:?}",
            message.key_provider_info
        );
        assert!(
            wrapped_keys.insert(message.encrypted_data_key.clone()),
            "case {case:?}: expected a data key of this delivery's own, got one already delivered"
        );
    }

    // A value the pool handed to nobody is not a code of this pool at all: it confirms nothing,
    // and the account that holds the address keeps it.
    let (status, refused) = cognito(
        &emulator,
        "ConfirmSignUp",
        &json!({
            "ClientId": client_id,
            "Username": "started-alias-twin",
            "ConfirmationCode": "135790",
        }),
    );
    assert_eq!(
        (status, refusal(&refused)),
        (
            400,
            (
                "CodeMismatchException".to_string(),
                MISMATCH_MESSAGE.to_string()
            )
        ),
        "expected a confirmation of an undelivered value to be refused, got {status} with {refused}"
    );
    assert_eq!(
        status_of(&emulator, &user_pool_id, "started-alias-twin"),
        "UNCONFIRMED",
        "expected the registration to still owe its confirmation"
    );
    assert_eq!(
        attribute_of(&emulator, &user_pool_id, ALIAS_OWNER, "email_verified"),
        "true",
        "expected the alias to still be the owner's"
    );
}

/// The next delivery on the queue naming `username` under `source`, waited for until
/// [`CONDITION_BUDGET`] is spent. Every message read is deleted, so one row's delivery is never
/// another's.
fn next_delivery(
    emulator: &Started,
    case: &str,
    queue_url: &str,
    username: &str,
    source: &str,
) -> Value {
    let giving_up_at = Instant::now() + CONDITION_BUDGET;
    let mut seen: Vec<Value> = Vec::new();
    loop {
        let received = sqs_ok(
            emulator,
            case,
            "ReceiveMessage",
            &json!({
                "QueueUrl": queue_url,
                "MaxNumberOfMessages": RECEIVE_AT_A_TIME,
                "WaitTimeSeconds": RECEIVE_WAIT_SECONDS,
            }),
        );
        for message in received["Messages"].as_array().into_iter().flatten() {
            if let Some(handle) = message["ReceiptHandle"].as_str() {
                sqs_ok(
                    emulator,
                    case,
                    "DeleteMessage",
                    &json!({ "QueueUrl": queue_url, "ReceiptHandle": handle }),
                );
            }
            let body: Value = serde_json::from_str(message["Body"].as_str().unwrap_or_default())
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: the delivery must be JSON ({error}): {message}")
                });
            if body["user"].as_str() == Some(username) && body["source"].as_str() == Some(source) {
                return body;
            }
            seen.push(body);
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected a {source} delivery for {username:?} within \
             {CONDITION_BUDGET:?}, saw {seen:?}; the emulator's log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// What `AdminGetUser` reports as `username`'s status.
fn status_of(emulator: &Started, user_pool_id: &str, username: &str) -> String {
    let read = cognito_ok(
        emulator,
        "the account's status",
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    );
    read["UserStatus"].as_str().unwrap_or("<absent>").to_string()
}

/// What `AdminGetUser` reports `attribute` as for `username`, or `<absent>`.
fn attribute_of(
    emulator: &Started,
    user_pool_id: &str,
    username: &str,
    attribute: &str,
) -> String {
    let read = cognito_ok(
        emulator,
        "the account's attributes",
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    );
    read["UserAttributes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|held| held["Name"].as_str() == Some(attribute))
        .and_then(|held| held["Value"].as_str())
        .unwrap_or("<absent>")
        .to_string()
}

/// The error class and the sentence a refusal names.
fn refusal(body: &Value) -> (String, String) {
    let class = body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string();
    let message = body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_default()
        .to_string();
    (class, message)
}

/// One Amazon Cognito call, as its status and parsed body.
fn cognito(emulator: &Started, operation: &str, body: &Value) -> (u16, Value) {
    let (status, text) = emulator.rpc(
        "cognito-idp",
        &format!("AWSCognitoIdentityProviderService.{operation}"),
        "application/x-amz-json-1.1",
        body,
    );
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// One Amazon Cognito call that must be served.
fn cognito_ok(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = cognito(emulator, operation, body);
    assert_eq!(
        status,
        200,
        "case {case:?}: {operation} must be served, got {status} with {answered}; the log:\n{}",
        emulator.log()
    );
    answered
}

/// One Amazon SQS call that must be served.
fn sqs_ok(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, text) = emulator.rpc(
        "sqs",
        &format!("AmazonSQS.{operation}"),
        "application/x-amz-json-1.0",
        body,
    );
    let answered: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must be served, got {status} with {answered}"
    );
    answered
}

/// One AWS KMS call that must be served.
fn kms_ok(emulator: &Started, operation: &str, body: &Value) -> Value {
    let (status, text) = emulator.rpc(
        "kms",
        &format!("TrentService.{operation}"),
        "application/x-amz-json-1.1",
        body,
    );
    let answered: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "{operation} must be served, got {status} with {answered}"
    );
    answered
}

/// One AWS Lambda call over its REST surface, as its status and parsed body.
fn lambda(emulator: &Started, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let (status, text) = emulator.call(
        "lambda",
        method,
        path,
        &[("content-type", "application/json")],
        if body.is_null() {
            Vec::new()
        } else {
            body.to_string().into_bytes()
        },
    );
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// The text of `name` in `body`, which the call that answered it must have minted.
fn text(body: &Value, name: &str, operation: &str) -> String {
    body[name]
        .as_str()
        .unwrap_or_else(|| panic!("{operation} must answer {name}, got {body}"))
        .to_string()
}

