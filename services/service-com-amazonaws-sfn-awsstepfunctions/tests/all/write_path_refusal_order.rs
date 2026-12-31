// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service's write paths judge a request in, and the sentence each refusal
//! states — driven over this service's own wire protocol through the production router,
//! so what is asserted is what a signed AWS SDK request observes.
//!
//! The rules under test:
//!
//! 1. a configuration selecting the AWS owned key may carry no member of a CUSTOMER
//!    managed key, and the refusal states that a CUSTOM setting of that member is not
//!    allowed under the key type the request selected — one sentence for every such
//!    member, wherever an `encryptionConfiguration` is accepted;
//! 2. a structure's OWN members are read before the members the request owes beside it,
//!    and the resource the request ADDRESSES is resolved before the members an update
//!    would have to carry to change anything;
//! 3. a reply to a task is read for the TOKEN it addresses before the payload it carries;
//! 4. members that cannot be sent TOGETHER are refused for the combination, which is
//!    judged on the members the request carries rather than on what they hold — so a
//!    value outside a member's own declared set does not change the answer.
//!
//! The harness (`Emulator`, `error_code`, `string`) is the one `state_machine_lifecycle`
//! builds; `tests/all/main.rs` is this binary's crate root, so it is reached through
//! `crate::<suite>`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, error_code, string, Emulator, HELLO_DEFINITION, ROLE_ARN,
};

/// The key type whose data keys this service owns, under which no member of a customer
/// managed key applies.
const AWS_OWNED_KEY: &str = "AWS_OWNED_KEY";

/// The sentence such a configuration is refused with, for the member it carried.
fn custom_member_refused(member: &str) -> String {
    format!(
        "Invalid Encryption Configuration: Custom {member} is not allowed when selecting \
         {AWS_OWNED_KEY}."
    )
}

/// One row of the table: the case, the operation, and the member of a customer managed
/// key the configuration carries beside the AWS owned key, with its value.
type CustomKeyRow = (&'static str, &'static str, Option<(&'static str, Value)>);

/// Every operation that accepts an `encryptionConfiguration` refuses a member of the
/// customer managed key beside the AWS owned key, in one sentence naming that member.
///
/// The rows span the two members that belong to a customer managed key
/// (`kmsDataKeyReusePeriodSeconds`, within its own 60..900 bound so no other rule decides
/// the row, and `kmsKeyId`), the three operations that take the structure, and a
/// configuration that carries neither member, which is served.
#[tokio::test]
async fn the_aws_owned_key_refuses_every_customer_key_member() {
    // (case, the operation, the member the configuration carries and its value)
    let rows: [CustomKeyRow; 8] = [
        (
            "an activity on a data key reuse period",
            "CreateActivity",
            Some(("kmsDataKeyReusePeriodSeconds", json!(300))),
        ),
        (
            "an activity on a key of its own",
            "CreateActivity",
            Some((
                "kmsKeyId",
                json!("arn:aws:kms:us-west-2:000000000000:key/11111111-2222-3333-4444-555555555555"),
            )),
        ),
        ("an activity on the key this service owns", "CreateActivity", None),
        (
            "a state machine on a data key reuse period",
            "CreateStateMachine",
            Some(("kmsDataKeyReusePeriodSeconds", json!(900))),
        ),
        (
            "a state machine on a key of its own",
            "CreateStateMachine",
            Some(("kmsKeyId", json!("alias/orders"))),
        ),
        ("a state machine on the key this service owns", "CreateStateMachine", None),
        (
            "an update onto a data key reuse period",
            "UpdateStateMachine",
            Some(("kmsDataKeyReusePeriodSeconds", json!(60))),
        ),
        (
            "an update onto a key of its own",
            "UpdateStateMachine",
            Some(("kmsKeyId", json!("alias/orders"))),
        ),
    ];

    let emulator = Emulator::new();
    let standing = create_machine(&emulator, "encryption-order", HELLO_DEFINITION).await;
    for (index, (case, operation, carried)) in rows.into_iter().enumerate() {
        let mut configuration = json!({ "type": AWS_OWNED_KEY });
        if let Some((member, value)) = carried.clone() {
            configuration[member] = value;
        }
        let request = match operation {
            "CreateActivity" => json!({
                "name": format!("activity-{index}"),
                "encryptionConfiguration": configuration,
            }),
            "CreateStateMachine" => json!({
                "name": format!("machine-{index}"),
                "definition": HELLO_DEFINITION,
                "roleArn": ROLE_ARN,
                "encryptionConfiguration": configuration,
            }),
            _ => json!({
                "stateMachineArn": &standing,
                // The definition an update carrying a configuration owes: the refusal
                // under test must not be the one about THAT member.
                "definition": HELLO_DEFINITION,
                "encryptionConfiguration": configuration,
            }),
        };
        let (status, body) = emulator.call(operation, &request).await;

        let Some((member, _)) = carried else {
            assert_eq!(
                status, 200,
                "case {case:?}: a configuration carrying no customer-key member is served, got \
                 {status} with {body:?}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidEncryptionConfiguration"),
            "case {case:?}: expected a 400 InvalidEncryptionConfiguration, got {status} with \
             {body:?}"
        );
        let expected = custom_member_refused(member);
        let actual = string(&body, "message");
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the refusal {expected:?}, got {actual:?}"
        );
    }
}

/// `UpdateStateMachine` reads the configuration's own members before the members the
/// request owes beside it, and resolves the state machine it addresses before the members
/// an update would have to name to change anything.
///
/// The rows span what the request leaves out (the definition a configuration is handed
/// with, every member an update may name), whether the state machine exists, and a
/// configuration whose own members disagree beside each of those.
#[tokio::test]
async fn an_update_is_judged_in_the_order_the_service_judges_it() {
    let emulator = Emulator::new();
    let standing = create_machine(&emulator, "update-order", HELLO_DEFINITION).await;
    let absent = format!(
        "arn:aws:states:us-west-2:000000000000:stateMachine:{}",
        "no-such-machine"
    );
    let broken = json!({ "type": AWS_OWNED_KEY, "kmsDataKeyReusePeriodSeconds": 300 });

    // (case, the request, the error code and the sentence it is refused with)
    let rows: [(&str, Value, &str, String); 5] = [
        (
            // The configuration's own members are judged before the definition it would
            // have to be handed with, so the caller is told what is wrong with the
            // configuration rather than being sent to fetch a definition for it.
            "a broken configuration with no definition",
            json!({ "stateMachineArn": &standing, "encryptionConfiguration": &broken }),
            "InvalidEncryptionConfiguration",
            custom_member_refused("kmsDataKeyReusePeriodSeconds"),
        ),
        (
            "a sound configuration with no definition",
            json!({
                "stateMachineArn": &standing,
                "encryptionConfiguration": json!({ "type": AWS_OWNED_KEY }),
            }),
            "MissingRequiredParameter",
            "The definition must be specified when updating the EncryptionConfiguration".to_string(),
        ),
        (
            // The state machine the request addresses is resolved before the members an
            // update owes: a request naming none of them against an ARN this account
            // holds nothing under is answered for the resource.
            "no member at all, on a state machine that is absent",
            json!({ "stateMachineArn": &absent }),
            "StateMachineDoesNotExist",
            format!("State Machine Does Not Exist: '{absent}'"),
        ),
        (
            "no member at all, on a state machine that exists",
            json!({ "stateMachineArn": &standing }),
            "MissingRequiredParameter",
            "Either the definition, the role ARN, the LoggingConfiguration, or the \
             TracingConfiguration must be specified"
                .to_string(),
        ),
        (
            // And the configuration's own members are judged before even that: the
            // structure is a defect of the request whatever the ARN names.
            "a broken configuration on a state machine that is absent",
            json!({ "stateMachineArn": &absent, "encryptionConfiguration": &broken }),
            "InvalidEncryptionConfiguration",
            custom_member_refused("kmsDataKeyReusePeriodSeconds"),
        ),
    ];

    for (case, request, code, message) in rows {
        let (status, body) = emulator.call("UpdateStateMachine", &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, code),
            "case {case:?}: expected a 400 {code}, got {status} with {body:?}"
        );
        let actual = string(&body, "message");
        assert_eq!(
            actual, message,
            "case {case:?}: expected the refusal {message:?}, got {actual:?}"
        );
    }
}

/// A reply to a task is read for the TOKEN it addresses before the payload it carries: a
/// token this service never issued is refused as that token whatever the reply held.
///
/// The rows span what the reply carries (text that is no JSON document at all, a JSON
/// document, the empty document, a JSON document that is not an object).
#[tokio::test]
async fn a_task_reply_is_read_for_its_token_before_its_payload() {
    // (case, the output the reply carries)
    let rows: [(&str, &str); 4] = [
        ("a payload that is no JSON at all", "not json"),
        ("a payload that is a JSON object", r#"{"ok":true}"#),
        ("the empty payload", ""),
        ("a payload that is a JSON scalar", "7"),
    ];

    let emulator = Emulator::new();
    for (case, output) in rows {
        let (status, body) = emulator
            .call(
                "SendTaskSuccess",
                &json!({ "taskToken": "not-a-token", "output": output }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidToken"),
            "case {case:?}: expected a 400 InvalidToken, got {status} with {body:?}"
        );
        let actual = string(&body, "message");
        assert_eq!(
            actual, "Invalid Token: 'Invalid token'",
            "case {case:?}: expected the token refusal, got {actual:?}"
        );
    }
}

/// `ListExecutions` refuses the members it cannot serve TOGETHER for that combination,
/// whatever values they carry — so a filter sent beside a state machine is refused for
/// the combination even when its value is outside the set the model declares.
///
/// The rows span the two pairs the operation cannot serve (`redriveFilter` with
/// `stateMachineArn`, and the two selectors at once), the values the filter can carry (one
/// the model declares, one it does not), and a request naming one selector alone, which is
/// served.
#[tokio::test]
async fn a_listing_is_refused_for_the_members_it_cannot_serve_together() {
    let emulator = Emulator::new();
    let machine = create_machine(&emulator, "listing-combinations", HELLO_DEFINITION).await;
    let map_run = format!(
        "arn:aws:states:us-west-2:000000000000:mapRun:{}/{}",
        "listing-combinations", "11111111-2222-3333-4444-555555555555"
    );

    // (case, the request, the sentence it is refused with — none where it is served)
    let rows: [(&str, Value, Option<&str>); 5] = [
        (
            "a redrive filter the model declares, beside a state machine",
            json!({ "stateMachineArn": &machine, "redriveFilter": "REDRIVEN" }),
            Some("RedriveFilter cannot be applied to ListExecutions call with StateMachine ARN"),
        ),
        (
            // The same combination, with a value outside the member's declared set: what
            // the request broke is that it sent the member at all.
            "a redrive filter the model does not declare, beside a state machine",
            json!({ "stateMachineArn": &machine, "redriveFilter": "bad" }),
            Some("RedriveFilter cannot be applied to ListExecutions call with StateMachine ARN"),
        ),
        (
            "both selectors at once",
            json!({ "stateMachineArn": &machine, "mapRunArn": &map_run }),
            Some("stateMachineArn and mapRunArn must not both be supplied"),
        ),
        (
            "both selectors at once, with a filter the model does not declare",
            json!({
                "stateMachineArn": &machine,
                "mapRunArn": &map_run,
                "redriveFilter": "bad",
            }),
            Some("stateMachineArn and mapRunArn must not both be supplied"),
        ),
        (
            "one selector alone",
            json!({ "stateMachineArn": &machine }),
            None,
        ),
    ];

    for (case, request, refused) in rows {
        let (status, body) = emulator.call("ListExecutions", &request).await;
        let Some(expected) = refused else {
            assert_eq!(
                status, 200,
                "case {case:?}: a listing scoped to one resource is served, got {status} with \
                 {body:?}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body:?}"
        );
        let actual = string(&body, "message");
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the refusal {expected:?}, got {actual:?}"
        );
    }
}
