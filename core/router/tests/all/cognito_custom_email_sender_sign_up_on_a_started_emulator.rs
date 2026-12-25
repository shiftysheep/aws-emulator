// SPDX-License-Identifier: CC0-1.0

//! The sign-up code a pool's custom email sender is handed, on the emulator a customer STARTS.
//!
//! The rule pinned here: a `CustomEmailSender` "routes all email notifications from a user pool
//! to a Lambda function" (`LambdaConfigType$CustomEmailSender`, the Cognito model), so every
//! registration owing an emailed confirmation hands its code to that function — and the estate
//! that receives it is the one a client really builds: a key the codes are wrapped with, a
//! queue, an execution role IAM holds, the trigger function deployed on a managed runtime, and
//! the resource-based policy that admits Cognito's own principal to invoke it.
//!
//! It needs four services at once (Cognito, the key service, Lambda and Amazon SQS) and the
//! started binary, which is why it is a suite of this crate: the delivery crosses all four, and
//! only the started emulator exercises the front door, the published credentials and the
//! signature verification a client's calls go through.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{deployed, output, Started};

/// The `triggerSource` the registration's delivery carries.
const SIGN_UP_SOURCE: &str = "CustomEmailSender_SignUp";

/// The environment variable the forwarder reads the queue it relays to from.
const CODE_QUEUE: &str = "CODE_QUEUE";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// How long a condition is waited for. Generous: every wait here is on a CONDITION, never on
/// the clock.
const SETTLE_DEADLINE: Duration = Duration::from_secs(150);

/// How long ONE look at the queue waits for something to arrive on it, which is also the
/// look-again interval of the loop below, so nothing sleeps on its own.
const LOOK_WAIT_SECONDS: i64 = 2;

/// The trigger function: it relays the trigger source, the account and the encrypted code to
/// the queue and decrypts nothing, so a delivery that happened leaves a document a client reads
/// off that queue and one that did not leaves nothing.
const FORWARDER: &str = r#"import json
import os

import boto3


def handler(event, context):
    boto3.client("sqs").send_message(
        QueueUrl=os.environ["CODE_QUEUE"],
        MessageBody=json.dumps({
            "source": event["triggerSource"],
            "user": event["userName"],
            "code": event["request"]["code"],
        }),
    )
"#;

/// One Cognito call, as its status and parsed body.
fn cognito(emulator: &Started, operation: &str, body: &Value) -> (u16, Value) {
    let (status, text) = emulator.rpc(
        "cognito-idp",
        &format!("AWSCognitoIdentityProviderService.{operation}"),
        "application/x-amz-json-1.1",
        body,
    );
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// One Cognito call that must answer 200.
fn cognito_ok(emulator: &Started, operation: &str, body: &Value) -> Value {
    let (status, answered) = cognito(emulator, operation, body);
    assert_eq!(
        status, 200,
        "Cognito {operation} must answer 200, got {status} with {answered}; the emulator's \
         log:\n{}",
        emulator.log()
    );
    answered
}

/// One Amazon SQS call that must answer 200.
fn sqs(emulator: &Started, operation: &str, body: &Value) -> Value {
    let (status, text) = emulator.rpc(
        "sqs",
        &format!("AmazonSQS.{operation}"),
        "application/x-amz-json-1.0",
        body,
    );
    assert_eq!(
        status, 200,
        "Amazon SQS {operation} must answer 200, got {status} with {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// One key-service call that must answer 200.
fn kms(emulator: &Started, operation: &str, body: &Value) -> Value {
    let (status, text) = emulator.rpc(
        "kms",
        &format!("TrentService.{operation}"),
        "application/x-amz-json-1.1",
        body,
    );
    assert_eq!(
        status, 200,
        "the key service's {operation} must answer 200, got {status} with {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// One Lambda `restJson1` call, as its status and parsed body.
fn lambda(emulator: &Started, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
    let payload = body.map(Value::to_string).unwrap_or_default();
    let (status, text) = emulator.call(
        "lambda",
        method,
        path,
        &[("content-type", "application/json")],
        payload.into_bytes(),
    );
    let parsed = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The stack the trigger function is deployed from: the execution role Lambda assumes, granted
/// the send the handler makes, and the function itself reading the queue it relays to out of
/// its own environment. A template states a function's SOURCE in `Code.ZipFile`, which the
/// deployment archives into the package.
fn forwarder_stack(queue_arn: &str, queue_url: &str) -> Value {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "ForwarderRole": {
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
                        "PolicyName": "relay-the-delivered-code",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": ["sqs:SendMessage"],
                                "Resource": queue_arn,
                            }],
                        },
                    }],
                },
            },
            "Forwarder": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": { "Fn::GetAtt": ["ForwarderRole", "Arn"] },
                    "Timeout": 60,
                    "Environment": { "Variables": { CODE_QUEUE: queue_url } },
                    "Code": { "ZipFile": FORWARDER },
                },
            },
        },
        "Outputs": {
            "FunctionName": { "Value": { "Ref": "Forwarder" } },
            "FunctionArn": { "Value": { "Fn::GetAtt": ["Forwarder", "Arn"] } },
        },
    })
}

/// Wait until Lambda reports `name` `Active`, which is the state an invocation needs: that
/// transition is the CLOCK's, so this looks again until it holds.
fn awaited_active(emulator: &Started, name: &str) {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (_, read) = lambda(
            emulator,
            "GET",
            &format!("/2015-03-31/functions/{name}/configuration"),
            None,
        );
        if read["State"].as_str() == Some("Active") {
            return;
        }
        assert!(
            Instant::now() < giving_up_at,
            "the function {name:?} never became Active, got {read}; the emulator's log:\n{}",
            emulator.log()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Every document the forwarder has relayed to the queue by the end of ONE long poll, taken off
/// it as they are read.
fn relayed(emulator: &Started, queue_url: &str) -> Vec<Value> {
    let received = sqs(
        emulator,
        "ReceiveMessage",
        &json!({
            "QueueUrl": queue_url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": LOOK_WAIT_SECONDS,
        }),
    );
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut documents = Vec::with_capacity(messages.len());
    for message in messages {
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                emulator,
                "DeleteMessage",
                &json!({ "QueueUrl": queue_url, "ReceiptHandle": handle }),
            );
        }
        let body = message["Body"].as_str().unwrap_or_default().to_string();
        documents.push(serde_json::from_str(&body).unwrap_or(Value::String(body)));
    }
    documents
}

/// RULE: a registration owing an emailed confirmation on a pool configuring a
/// `CustomEmailSender` hands its code to that function, on the emulator a client starts and
/// through the estate a client builds.
#[test]
fn a_started_emulator_hands_the_sign_up_code_to_the_pools_custom_email_sender() {
    let emulator = Started::start();

    let created = kms(
        &emulator,
        "CreateKey",
        &json!({ "Description": "the custom sender's key" }),
    );
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateKey minted no ARN: {created}"))
        .to_string();
    let queue = sqs(
        &emulator,
        "CreateQueue",
        &json!({ "QueueName": "started-sign-up-codes" }),
    );
    let queue_url = queue["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue minted no url: {queue}"))
        .to_string();
    let read = sqs(
        &emulator,
        "GetQueueAttributes",
        &json!({ "QueueUrl": &queue_url, "AttributeNames": ["QueueArn"] }),
    );
    let queue_arn = read["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("the queue reports no ARN: {read}"))
        .to_string();
    let case = "the sign-up code handed over on a started emulator";
    let outputs = deployed(
        &emulator,
        case,
        "started-code-forwarder",
        &forwarder_stack(&queue_arn, &queue_url).to_string(),
    );
    let function_name = output(&outputs, case, "FunctionName");
    let function_arn = output(&outputs, case, "FunctionArn");
    awaited_active(&emulator, &function_name);

    // The pool a client that takes over its own code delivery configures: it aliases and
    // auto-verifies the address, is on the cheapest feature plan, and routes the medium's
    // messages to the function with the key that wraps the codes.
    let pool = cognito_ok(
        &emulator,
        "CreateUserPool",
        &json!({
            "PoolName": "started-custom-sender-pool",
            "AutoVerifiedAttributes": ["email"],
            "AliasAttributes": ["email"],
            "UserPoolTier": "LITE",
            "LambdaConfig": {
                "CustomEmailSender": { "LambdaVersion": "V1_0", "LambdaArn": function_arn },
                "KMSKeyID": key_arn,
            },
        }),
    );
    let user_pool_id = pool["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool minted no id: {pool}"))
        .to_string();
    let pool_arn = pool["UserPool"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool minted no ARN: {pool}"))
        .to_string();
    // Amazon Cognito invokes a trigger as its OWN service principal, so the function's
    // resource-based policy has to admit it, for this pool.
    let (status, granted) = lambda(
        &emulator,
        "POST",
        &format!("/2015-03-31/functions/{function_name}/policy"),
        Some(&json!({
            "StatementId": "cognito-idp-invoke",
            "Action": "lambda:InvokeFunction",
            "Principal": "cognito-idp.amazonaws.com",
            "SourceArn": pool_arn,
        })),
    );
    assert!(
        (200..300).contains(&status),
        "AddPermission must be served, got {status} with {granted}"
    );
    let client = cognito_ok(
        &emulator,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": &user_pool_id, "ClientName": "started-app" }),
    );
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient minted no client id: {client}"))
        .to_string();

    // An owner already holds the address as its verified alias, which is what makes the
    // registration below a claim of a taken alias — and its create sends no message of its own.
    cognito_ok(
        &emulator,
        "AdminCreateUser",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": "owner",
            "MessageAction": "SUPPRESS",
            "UserAttributes": [
                { "Name": "email", "Value": "shared@example.test" },
                { "Name": "email_verified", "Value": "true" },
            ],
        }),
    );
    let registered = cognito_ok(
        &emulator,
        "SignUp",
        &json!({
            "ClientId": &client_id,
            "Username": "newcomer",
            "Password": GOOD_PASSWORD,
            "UserAttributes": [{ "Name": "email", "Value": "shared@example.test" }],
        }),
    );
    assert_eq!(
        registered["CodeDeliveryDetails"]["DeliveryMedium"].as_str(),
        Some("EMAIL"),
        "the registration must report the code it handed over, got {registered}"
    );

    // The delivery the function received: the registration's own trigger source, the account it
    // stored, and a code to carry.
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    let mut seen: Vec<Value> = Vec::new();
    let delivery = loop {
        seen.extend(relayed(&emulator, &queue_url));
        if let Some(found) = seen
            .iter()
            .find(|document| document["source"].as_str() == Some(SIGN_UP_SOURCE))
        {
            break found.clone();
        }
        assert!(
            Instant::now() < giving_up_at,
            "no {SIGN_UP_SOURCE} delivery reached the queue; deliveries seen {seen:?}; the \
             function logged:\n{}\nthe emulator's log:\n{}",
            emulator.logged(&function_name),
            emulator.log()
        );
    };
    assert_eq!(
        delivery["user"].as_str(),
        Some("newcomer"),
        "the delivery must name the account the registration stored, got {delivery}"
    );
    assert!(
        delivery["code"]
            .as_str()
            .is_some_and(|code| !code.is_empty()),
        "the delivery must carry the encrypted code, got {delivery}"
    );
}
