// SPDX-License-Identifier: CC0-1.0

//! What a refusal about an execution SAYS: the sentence an input carrying no document at
//! all earns, and WHICH ARN a refusal that a state machine does not exist names.
//!
//! Driven end to end over this service's own wire protocol through the production router,
//! so what is asserted is what a signed SDK request observes.
//!
//! Two rules:
//!
//! 1. an `input` a request CARRIES and that holds no document at all — the empty string,
//!    whitespace alone — is refused `InvalidExecutionInput` with the service's own fixed
//!    sentence (`Invalid State Machine Execution Input: 'Invalid execution input.'`):
//!    nothing was parsed, so nothing of the request is quoted, where an input that does
//!    carry a document and fails to parse is quoted as the reading of where that parse
//!    stopped (`tests/all/json_parse_diagnostics.rs` is that half of the rule). It holds
//!    on every operation that takes one — both starts and the single-state test — and an
//!    input a request does not carry at all is the empty JSON object and runs;
//! 2. a refusal that a STATE MACHINE does not exist names the state machine: an ARN
//!    qualified with an ALIAS names no resource of its own — an alias is a pointer into
//!    the machine's versions — so the refusal quotes the machine's own unqualified ARN,
//!    while an ARN qualified with a VERSION identifies that version and is quoted as
//!    submitted, under the version's own condition.
//!
//! The rows span what each rule generalises over: which operation reads the input and what
//! the carried value is (empty, a space, a tab, a newline, several spaces), and which form
//! of ARN resolved to nothing (an alias of a deleted machine, an alias of a machine that
//! never existed, a version of a deleted machine, the unqualified ARN itself).
//!
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`, `ACCOUNT`, `REGION`,
//! `HELLO_DEFINITION`) is the one `state_machine_lifecycle` builds; `tests/all/main.rs`
//! picks this file up, so each is reached through `crate::<suite>`.

use std::time::{Duration, Instant};

use serde_json::json;

use service_com_amazonaws_sfn_awsstepfunctions::state::{
    INVALID_EXECUTION_INPUT, INVALID_STATE_MACHINE_EXECUTION_INPUT, STATE_MACHINE_DOES_NOT_EXIST,
    STATE_MACHINE_VERSION_DOES_NOT_EXIST,
};

use crate::state_machine_lifecycle::{
    create_machine, error_code, string, Emulator, ACCOUNT, HELLO_DEFINITION, REGION, ROLE_ARN,
};

/// How often a condition this service owes is looked at again, and how long it is waited
/// for at all: the wait is for the CONDITION, so a host that settles quickly spends none
/// of the deadline and a loaded one is not cut short.
const POLL: Duration = Duration::from_millis(25);
const DEADLINE: Duration = Duration::from_secs(60);

/// The whole message a refusal states: the condition, and the value it is about.
fn stated(condition: &str, value: &str) -> String {
    format!("{condition}: '{value}'")
}

/// An EXPRESS state machine, which is the workflow type the synchronous start serves.
async fn create_express(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .ok(
            "CreateStateMachine",
            &json!({
                "name": name,
                "definition": HELLO_DEFINITION,
                "roleArn": ROLE_ARN,
                "type": "EXPRESS",
            }),
        )
        .await;
    string(&created, "stateMachineArn")
}

/// An `input` that carries no document at all is refused with the service's own fixed
/// sentence, on every operation that reads one.
#[tokio::test]
async fn an_input_carrying_no_document_is_refused_by_the_fixed_sentence() {
    let emulator = Emulator::new();
    let machine = create_machine(&emulator, "blank-input", HELLO_DEFINITION).await;
    let express = create_express(&emulator, "blank-input-express").await;
    let pass_state = r#"{"Type":"Pass","End":true}"#;

    // (case, the value the `input` member carries)
    let blank: Vec<(&str, &str)> = vec![
        // The row the defect was reported against.
        ("the empty string", ""),
        ("a single space", " "),
        ("a tab", "\t"),
        ("a newline", "\n"),
        ("several spaces", "    "),
        ("mixed whitespace", " \t\r\n "),
    ];

    let expected = stated(INVALID_STATE_MACHINE_EXECUTION_INPUT, INVALID_EXECUTION_INPUT);
    for (index, (kind, document)) in blank.iter().enumerate() {
        for (operation, body) in [
            (
                "StartExecution",
                json!({
                    "stateMachineArn": &machine,
                    "name": format!("blank-{index}"),
                    "input": document,
                }),
            ),
            (
                "StartSyncExecution",
                json!({ "stateMachineArn": &express, "input": document }),
            ),
            (
                "TestState",
                json!({ "definition": pass_state, "roleArn": ROLE_ARN, "input": document }),
            ),
        ] {
            let case = format!("{operation} with {kind} as its input");
            let (status, answered) = emulator.call(operation, &body).await;
            let message = string(&answered, "message");
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "InvalidExecutionInput"),
                "case {case:?}: expected 400 InvalidExecutionInput, got {status} with {answered:?}"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected the message {expected:?}, got {message:?}"
            );
        }
    }
}

/// The complement: an `input` the request does not carry at all is the empty JSON object
/// and the call is served, so the rule is about a value that carries no document and not
/// about the member being absent.
#[tokio::test]
async fn an_absent_input_is_served_as_the_empty_object() {
    let emulator = Emulator::new();
    let machine = create_machine(&emulator, "absent-input", HELLO_DEFINITION).await;
    let started = emulator
        .ok(
            "StartExecution",
            &json!({ "stateMachineArn": machine, "name": "no-input" }),
        )
        .await;
    assert!(
        !string(&started, "executionArn").is_empty(),
        "an omitted input must start an execution, got {started:?}"
    );

    let tested = emulator
        .ok(
            "TestState",
            &json!({
                "definition": r#"{"Type":"Pass","End":true}"#,
                "roleArn": ROLE_ARN,
            }),
        )
        .await;
    assert_eq!(
        string(&tested, "output"),
        "{}",
        "an omitted input must test the state on the empty object, got {tested:?}"
    );
}

/// A refusal that a state machine does not exist names the resource the ARN IDENTIFIES:
/// the state machine itself for an alias-qualified ARN, and the version for a
/// version-qualified one.
#[tokio::test]
async fn a_start_that_resolves_nothing_names_the_resource_the_arn_identifies() {
    let emulator = Emulator::new();

    // A state machine with a published version and an alias pointing at it, then deleted:
    // the alias and the version go with the machine.
    let doomed = create_machine(&emulator, "doomed", HELLO_DEFINITION).await;
    let published = emulator
        .ok(
            "PublishStateMachineVersion",
            &json!({ "stateMachineArn": &doomed }),
        )
        .await;
    let version = string(&published, "stateMachineVersionArn");
    emulator
        .ok(
            "CreateStateMachineAlias",
            &json!({
                "name": "live",
                "routingConfiguration": [
                    { "stateMachineVersionArn": &version, "weight": 100 },
                ],
            }),
        )
        .await;
    let alias = format!("{doomed}:live");
    emulator
        .ok("DeleteStateMachine", &json!({ "stateMachineArn": &doomed }))
        .await;
    // The deletion is one the CLOCK owes: it is waited for by looking again until the
    // machine answers for nothing, never by assuming how fast the host runs.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (_, answered) = emulator
            .call("DescribeStateMachine", &json!({ "stateMachineArn": &doomed }))
            .await;
        if error_code(&answered) == "StateMachineDoesNotExist" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the deletion the clock owes must have happened, last read {answered:?}"
        );
        tokio::time::sleep(POLL).await;
    }

    let absent = format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:never-created");
    // (case, the ARN the start addresses, the condition, the ARN the message must quote)
    let rows: Vec<(&str, String, &str, String)> = vec![
        (
            // The row the defect was reported against: the refusal names the machine the
            // alias belonged to, not the alias.
            "an alias of a state machine the clock has removed",
            alias.clone(),
            STATE_MACHINE_DOES_NOT_EXIST,
            doomed.clone(),
        ),
        (
            "an alias of a state machine that never existed",
            format!("{absent}:live"),
            STATE_MACHINE_DOES_NOT_EXIST,
            absent.clone(),
        ),
        (
            "the unqualified ARN of the removed state machine",
            doomed.clone(),
            STATE_MACHINE_DOES_NOT_EXIST,
            doomed.clone(),
        ),
        (
            // A version IS the resource such an ARN identifies, so it is quoted as
            // submitted, under the version's own condition.
            "a version of the state machine the clock has removed",
            version.clone(),
            STATE_MACHINE_VERSION_DOES_NOT_EXIST,
            version.clone(),
        ),
        (
            "a version of a state machine that never existed",
            format!("{absent}:1"),
            STATE_MACHINE_VERSION_DOES_NOT_EXIST,
            format!("{absent}:1"),
        ),
    ];

    for (case, addressed, condition, named) in &rows {
        let (status, answered) = emulator
            .call(
                "StartExecution",
                &json!({ "stateMachineArn": addressed, "name": "after-the-delete" }),
            )
            .await;
        let message = string(&answered, "message");
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "StateMachineDoesNotExist"),
            "case {case:?}: expected 400 StateMachineDoesNotExist, got {status} with {answered:?}"
        );
        let expected = stated(condition, named);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?}"
        );
    }
}
