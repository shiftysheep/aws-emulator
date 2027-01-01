// SPDX-License-Identifier: CC0-1.0

//! The NOTIFICATION CONFIGURATION a `SendCommand` may carry, and the ROLE those notifications
//! would be published by, end to end.
//!
//! RULE 1: **a notification configuration needs every member the publishing takes. "Run
//! Command pushes notifications about command status changes to this topic"
//! (`NotificationConfig$NotificationArn`) with "the ARN of the Identity and Access Management
//! (IAM) service role to use to publish Amazon Simple Notification Service (Amazon SNS)
//! notifications for Run Command commands" (`SendCommandRequest$ServiceRoleArn`), so a send
//! that asks for notifications without naming the topic to publish them TO, or the role to
//! publish them BY, configures notifications nothing could ever publish: it is refused (HTTP
//! 400) naming the member that is missing — about the block (`InvalidNotificationConfig`) for
//! the topic and about the role (`InvalidRole`) for the role — and no command is minted.**
//!
//! RULE 2: **the role a send hands over is a role SYSTEMS MANAGER takes on to publish with, so
//! a role whose trust policy admits some other principal is a role the publishing could never
//! be done as: such a send is refused `InvalidRole` (HTTP 400), and the identical send is
//! served once that policy trusts this service. A send that ASKS FOR NOTIFICATIONS is held to
//! more: the role has to exist, so a value naming a role this account's IAM holds nothing under
//! is refused the same way — while a send carrying no notification configuration names a role
//! nothing of it publishes by, and that one is not resolved at all (a service role is routinely
//! provisioned out of band).**
//!
//! Why it matters beyond the refusals: a command accepted with notifications that can never be
//! delivered tells the caller its notifications are configured and then delivers none, which is
//! exactly the failure a client cannot see from the API.
//!
//! Every case goes through the front door: `AmazonSSM.SendCommand` and `AmazonSSM.ListCommands`
//! over `awsJson1_1`, with the roles and their trust policies made and rewritten through IAM's
//! own `awsQuery` operations — so the document this service reads is the one IAM wrote. The ONE
//! thing seeded through the engine is a registered managed node
//! ([`crate::custom_inventory::register`]), because no call of this service registers one.
//!
//! The rows differ along what the rules generalise over: WHICH member of the configuration is
//! missing, whether the block names the topic, the events, the type or all three, and WHAT the
//! role's trust policy says — another service's principal, this service's own, a role IAM holds
//! nothing under (with a configuration and without one), and the same role once its policy is
//! rewritten to trust this service.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_inventory::register;
use crate::just_in_time_node_access::{emulator_on, query};
use crate::parameter_store::{call_in_region, error_code, error_message, ACCOUNT, REGION};

/// The managed node every send below is addressed to: registered, so a send that is refused
/// can only be refused about the configuration it carried.
const NODE: &str = "i-0abcdef0123456789";

/// The document every send runs — one Systems Manager publishes, so no create is needed.
const DOCUMENT: &str = "AWS-RunShellScript";

/// The sentence a configuration missing a member the publishing needs is refused with: fixed
/// text naming that member and nothing else of the request.
fn required_to_enable(member: &str) -> String {
    format!("{member} is a required parameter to enable notification.")
}

/// The sentence a role this service could not publish as is refused with: fixed text naming
/// the member alone.
const ROLE_IS_NOT_VALID: &str = "ServiceRoleArn is not valid";

/// A trust policy admitting `principal` the assume of the role it is attached to.
fn trusting(principal: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"{principal}\"}},\"Action\":\"sts:AssumeRole\"}}]}}"
    )
}

/// The ARN of the role `name` under this account.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// The topic the configurations below publish to.
fn topic() -> String {
    format!("arn:aws:sns:{REGION}:{ACCOUNT}:command-status")
}

/// Create an IAM role whose trust policy admits `principal`, and answer its ARN.
async fn role_trusting(router: &MultiServiceRouter, name: &str, principal: &str) -> String {
    query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trusting(principal)),
        ],
    )
    .await;
    role_arn(name)
}

/// Rewrite `name`'s trust policy so it admits `principal` instead — the change a client makes
/// after such a refusal.
async fn retrust(router: &MultiServiceRouter, name: &str, principal: &str) {
    query(
        router,
        "iam",
        "2010-05-08",
        "UpdateAssumeRolePolicy",
        &[
            ("RoleName", name.to_string()),
            ("PolicyDocument", trusting(principal)),
        ],
    )
    .await;
}

/// `SendCommand` with `extra` folded into the body a send always carries.
async fn send(router: &MultiServiceRouter, extra: &Value) -> (u16, Value) {
    let mut body = json!({
        "DocumentName": DOCUMENT,
        "InstanceIds": [NODE],
        "Parameters": { "commands": ["echo hello"] },
    });
    for (member, value) in extra.as_object().expect("a row sets members") {
        body[member.as_str()] = value.clone();
    }
    call_in_region(router, REGION, "SendCommand", &body).await
}

/// How many commands this endpoint holds — what says a refused send minted none.
async fn command_count(router: &MultiServiceRouter) -> usize {
    let (status, body) = call_in_region(router, REGION, "ListCommands", &json!({})).await;
    assert_eq!(
        status, 200,
        "ListCommands must be served, got {status} with {body}"
    );
    body["Commands"].as_array().map_or(0, Vec::len)
}

/// What a row expects of its send: served, or refused with this code and sentence.
enum Expected {
    Served,
    Refused(&'static str, String),
}

/// RULE 1 and RULE 2 over one table: which configuration a send may carry, and which role it
/// may be published by.
#[tokio::test]
async fn a_send_is_refused_for_a_notification_it_could_never_publish() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    register(&engine, REGION, NODE);

    // A role that trusts ANOTHER service's principal, and one that trusts this service's own.
    let untrusting = role_trusting(&router, "ssm-notify-lambda", "lambda.amazonaws.com").await;
    let trusted = role_trusting(&router, "ssm-notify-ssm", "ssm.amazonaws.com").await;
    // ... and a value naming a role IAM holds nothing under.
    let unheld = role_arn("ssm-notify-never-created");

    let rows: Vec<(&str, Value, Expected)> = vec![
        (
            "a configuration naming the topic, the events and the type, with no role",
            json!({
                "NotificationConfig": {
                    "NotificationArn": topic(),
                    "NotificationEvents": ["Success", "Failed"],
                    "NotificationType": "Invocation",
                },
            }),
            Expected::Refused("InvalidRole", required_to_enable("ServiceRoleArn")),
        ),
        (
            "a configuration naming the topic alone, with no role",
            json!({ "NotificationConfig": { "NotificationArn": topic() } }),
            Expected::Refused("InvalidRole", required_to_enable("ServiceRoleArn")),
        ),
        (
            "a configuration asking for events alone, with neither topic nor role",
            json!({ "NotificationConfig": { "NotificationEvents": ["Success"] } }),
            Expected::Refused(
                "InvalidNotificationConfig",
                required_to_enable("NotificationArn"),
            ),
        ),
        (
            "a configuration naming the type alone, with neither topic nor role",
            json!({ "NotificationConfig": { "NotificationType": "Command" } }),
            Expected::Refused(
                "InvalidNotificationConfig",
                required_to_enable("NotificationArn"),
            ),
        ),
        (
            "an empty configuration, which asks for nothing",
            json!({ "NotificationConfig": {} }),
            Expected::Served,
        ),
        (
            "a configuration naming the topic and a role that trusts another service",
            json!({
                "ServiceRoleArn": untrusting,
                "NotificationConfig": {
                    "NotificationArn": topic(),
                    "NotificationEvents": ["Success"],
                    "NotificationType": "Command",
                },
            }),
            Expected::Refused("InvalidRole", ROLE_IS_NOT_VALID.to_string()),
        ),
        (
            "a role that trusts another service, with no configuration at all",
            json!({ "ServiceRoleArn": untrusting }),
            Expected::Refused("InvalidRole", ROLE_IS_NOT_VALID.to_string()),
        ),
        (
            "a configuration naming the topic and a role that trusts this service",
            json!({
                "ServiceRoleArn": trusted,
                "NotificationConfig": {
                    "NotificationArn": topic(),
                    "NotificationEvents": ["Success", "Failed"],
                    "NotificationType": "Invocation",
                },
            }),
            Expected::Served,
        ),
        (
            // The role names no role of this account, and the send asks for notifications
            // nothing could ever publish as it.
            "a role this account's IAM holds nothing under, with a configuration",
            json!({
                "ServiceRoleArn": unheld,
                "NotificationConfig": {
                    "NotificationArn": topic(),
                    "NotificationEvents": ["Success"],
                    "NotificationType": "Command",
                },
            }),
            Expected::Refused("InvalidRole", ROLE_IS_NOT_VALID.to_string()),
        ),
        (
            // The same block without the type still asks for notifications, so the role is
            // resolved for it too.
            "a role IAM holds nothing under, with a configuration naming no type",
            json!({
                "ServiceRoleArn": unheld,
                "NotificationConfig": { "NotificationArn": topic() },
            }),
            Expected::Refused("InvalidRole", ROLE_IS_NOT_VALID.to_string()),
        ),
        (
            // Nothing of this send publishes anything, so the role it names is not resolved.
            "a role IAM holds nothing under, with no configuration at all",
            json!({ "ServiceRoleArn": unheld }),
            Expected::Served,
        ),
        (
            "a role IAM holds nothing under, with a configuration that asks for nothing",
            json!({ "ServiceRoleArn": unheld, "NotificationConfig": {} }),
            Expected::Served,
        ),
        (
            "no configuration and no role at all",
            json!({}),
            Expected::Served,
        ),
    ];

    let mut minted = 0usize;
    for (case, extra, expected) in &rows {
        let (status, body) = send(&router, extra).await;
        match expected {
            Expected::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the send to be served, got {status} with {body}"
                );
                assert!(
                    body["Command"]["CommandId"]
                        .as_str()
                        .is_some_and(|id| !id.is_empty()),
                    "case {case:?}: expected the served send to mint a command, got {body}"
                );
                minted += 1;
            }
            Expected::Refused(code, sentence) => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, *code),
                    "case {case:?}: expected the send to be refused {code}, got {status} with \
                     {body}"
                );
                assert_eq!(
                    error_message(&body),
                    *sentence,
                    "case {case:?}: expected the refusal to state {sentence:?}, got {body}"
                );
            }
        }
        // What the endpoint HOLDS after each row: one command per served send and not one
        // more, so no refused send minted one.
        let held = command_count(&router).await;
        assert_eq!(
            held, minted,
            "case {case:?}: expected {minted} command(s) to have been minted, got {held}"
        );
    }

    // The other direction of RULE 2: the send the untrusting role was refused is served once
    // that role's own trust policy admits this service — nothing else about the send changes.
    retrust(&router, "ssm-notify-lambda", "ssm.amazonaws.com").await;
    let (status, body) = send(
        &router,
        &json!({
            "ServiceRoleArn": untrusting,
            "NotificationConfig": {
                "NotificationArn": topic(),
                "NotificationEvents": ["Success"],
                "NotificationType": "Command",
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the identical send to be served once the role trusts this service, got \
         {status} with {body}"
    );
    let held = command_count(&router).await;
    assert_eq!(
        held,
        minted + 1,
        "expected the re-trusted send to have minted one more command, got {held}"
    );
}
