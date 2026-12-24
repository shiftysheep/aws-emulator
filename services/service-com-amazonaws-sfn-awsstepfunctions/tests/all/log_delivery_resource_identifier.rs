// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the one condition of a `loggingConfiguration` that is about the
//! STATE MACHINE rather than about the configuration's own members: a configuration that
//! DELIVERS sets a delivery up with CloudWatch Logs for that state machine, and the
//! resource a delivery is set up for is identified to CloudWatch Logs by its ARN — so a
//! state machine whose ARN carries a character outside the class that service admits in
//! such an identifier is one no delivery can be set up for.
//!
//! The rules under test, over `CreateStateMachine`, `UpdateStateMachine` and
//! `DescribeStateMachine`, driven over this service's own wire protocol (`awsJson1_0`,
//! `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`:
//!
//! 1. a `name` is bounded by the modelled `Name` alone (`@length` 1..80, NO `@pattern` —
//!    `smithy_query(query="shape", shape="com.amazonaws.sfn#Name")`), so a name carrying
//!    characters of any script is created and its ARN carries that name verbatim;
//! 2. a configuration that delivers — any `level` other than `OFF` — is refused with the
//!    modelled `InvalidLoggingConfiguration` when the state machine's ARN is not an
//!    identifier a delivery can be set up for, which is what `name`'s own documentation
//!    restricts ("To enable logging with CloudWatch Logs, the name should only contain
//!    0-9, A-Z, a-z, - and _"), and NOTHING is stored;
//! 3. a configuration that delivers nothing is applied to any name at all, and what a
//!    describe reports is that state machine's OWN stored configuration — `OFF` for a
//!    machine created without one — never a level another create asked for.

use serde_json::{json, Value};
use service_com_amazonaws_sfn_awsstepfunctions::state::observability::{
    names_a_deliverable_resource, DELIVERY_RESOURCE_ID_PATTERN, DELIVERY_RESOURCE_MEMBER,
};

use crate::state_machine_lifecycle::{
    error_code, string, Emulator, ACCOUNT, HELLO_DEFINITION, REGION, ROLE_ARN,
};

/// The expression the refusal QUOTES: the identifier's own, exactly as the service that
/// reads the identifier publishes it — a whole-value expression, so the `^`…`$` pair is
/// part of the published text and is quoted with it, unlike a `@pattern` of THIS model
/// (`[!-~]+` for a `clientToken`'s `^[!-~]+$`).
///
/// Spelled out here rather than derived, so the sentence this suite asserts is the
/// sentence a client reads and not a second rendering of the same code.
const QUOTED_DELIVERY_RESOURCE_ID_PATTERN: &str = r"^[0-9A-Za-z.\\/\-_:]+$";

/// One log destination naming a CloudWatch Logs log group, the form `logGroupArn`
/// documents ("the ARN must end with `:*`").
fn log_destination() -> Value {
    json!({ "cloudWatchLogsLogGroup": { "logGroupArn":
        format!("arn:aws:logs:{REGION}:{ACCOUNT}:log-group:/aws/vendedlogs/states/probe:*") } })
}

/// A `CreateStateMachine` request for `name` carrying `options` on top of the required
/// members.
fn create_request(name: &str, options: Value) -> Value {
    let mut request = json!({
        "name": name,
        "definition": HELLO_DEFINITION,
        "roleArn": ROLE_ARN,
    });
    if let Some(members) = options.as_object() {
        for (member, value) in members {
            request[member] = value.clone();
        }
    }
    request
}

/// The ARN a state machine named `name` is held under in the region every request here
/// signs for.
fn state_machine_arn(name: &str) -> String {
    format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:{name}")
}

/// The whole message a refusal of a delivery for `arn` states: this service's opening for
/// an invalid logging configuration, then the identifier's own constraint clause in the
/// standard validation envelope, quoting the state machine ARN at the member CloudWatch
/// Logs reports it at.
fn expected_message(arn: &str) -> String {
    format!(
        "Invalid Logging Configuration: 1 validation error detected: Value '{arn}' at \
         '{DELIVERY_RESOURCE_MEMBER}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {QUOTED_DELIVERY_RESOURCE_ID_PATTERN}."
    )
}

/// The expression the refusal quotes is the published one, whole: the pair belongs to the
/// declaring service's text, so the two spellings this suite reads cannot drift apart.
#[test]
fn the_quoted_expression_is_the_published_one() {
    assert_eq!(
        DELIVERY_RESOURCE_ID_PATTERN, QUOTED_DELIVERY_RESOURCE_ID_PATTERN,
        "expected the refusal to quote the published expression \
         {QUOTED_DELIVERY_RESOURCE_ID_PATTERN:?}, got {DELIVERY_RESOURCE_ID_PATTERN:?}"
    );
}

/// The CHECK reads the published expression's own character class: every character that
/// expression lists names a deliverable resource and every other character does not, and
/// an empty identifier satisfies no `+` run.
#[test]
fn the_check_reads_the_published_class() {
    // Rows walk the class the published expression writes — digits, both letter cases and
    // each piece of punctuation it lists or escapes — and characters just outside it,
    // including ASCII punctuation this service's own name rule admits and letters of
    // another script.
    let cases: Vec<(&str, char, bool)> = vec![
        ("a digit", '7', true),
        ("a lower case letter", 'z', true),
        ("an upper case letter", 'Q', true),
        ("the dot the expression lists", '.', true),
        ("the backslash the expression escapes", '\\', true),
        ("the slash the expression lists", '/', true),
        ("the hyphen the expression escapes", '-', true),
        ("the underscore the expression lists", '_', true),
        ("the colon an ARN separates with", ':', true),
        ("an at sign, outside the class", '@', false),
        ("a plus sign, outside the class", '+', false),
        ("an exclamation mark, outside the class", '!', false),
        ("an equals sign, outside the class", '=', false),
        ("a space, outside the class", ' ', false),
        ("an accented Latin letter", '\u{e9}', false),
        ("a letter of another script", '\u{30c6}', false),
    ];
    for (case, character, expected) in cases {
        let value = format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:probe{character}sfn");
        let actual = names_a_deliverable_resource(&value);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected names_a_deliverable_resource({value:?}) to be {expected}, \
             got {actual}"
        );
    }
    assert!(
        !names_a_deliverable_resource(""),
        "case \"the empty identifier\": expected no deliverable resource, got one"
    );
}

/// A create that asks for DELIVERY under a name CloudWatch Logs cannot identify the state
/// machine by is refused, and stores nothing; one whose name that service admits is
/// served.
#[tokio::test]
async fn log_delivery_needs_a_name_cloudwatch_logs_can_identify() {
    let emulator = Emulator::new();

    // Rows vary along the SCRIPT and the position of the characters outside the class,
    // along ASCII punctuation this service's own name rule admits but the loggable set
    // does not, and along the delivering `level` they ask for — every value the modelled
    // `LogLevel` enum declares other than `OFF` (`smithy_query(query="shape",
    // shape="com.amazonaws.sfn#LogLevel")` reports ALL, ERROR, FATAL, OFF).
    let refused: Vec<(&str, &str, &str)> = vec![
        (
            "a name ending in characters of another script",
            "probe-sfn-na-\u{30c6}\u{30b9}\u{30c8}",
            "ALL",
        ),
        (
            "a name whose every character is of another script",
            "\u{30ef}\u{30fc}\u{30af}\u{30d5}\u{30ed}\u{30fc}",
            "ERROR",
        ),
        (
            "a name carrying one accented Latin letter",
            "caf\u{e9}-workflow",
            "FATAL",
        ),
        (
            "a name opening with a character outside the class",
            "\u{420}ussian-workflow",
            "ALL",
        ),
        (
            "a name carrying an at sign, admitted by the name rule alone",
            "probe@sfn",
            "FATAL",
        ),
        (
            "a name carrying a plus sign, admitted by the name rule alone",
            "probe+sfn",
            "ERROR",
        ),
        (
            "a name carrying a parenthesis, admitted by the name rule alone",
            "probe(sfn)",
            "ALL",
        ),
    ];
    for (case, name, level) in refused {
        let (status, body) = emulator
            .call(
                "CreateStateMachine",
                &create_request(
                    name,
                    json!({ "loggingConfiguration": {
                        "level": level,
                        "destinations": [log_destination()],
                    } }),
                ),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidLoggingConfiguration"),
            "case {case:?}: expected 400 InvalidLoggingConfiguration, got {status} with body \
             {body:?}"
        );
        let expected = expected_message(&state_machine_arn(name));
        let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?}"
        );

        // NOTHING was stored: the refused create left no record behind.
        let (status, body) = emulator
            .call(
                "DescribeStateMachine",
                &json!({ "stateMachineArn": state_machine_arn(name) }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "StateMachineDoesNotExist"),
            "case {case:?}: a refused create must store nothing, got {status} with body {body:?}"
        );
    }

    // The control: a name inside the documented loggable set is served WITH delivery, so
    // the rule is about the identifier and not about refusing log delivery. The rows walk
    // that whole set — digits, both letter cases, `-` and `_`.
    let served: Vec<(&str, &str, &str)> = vec![
        ("letters, digits, '-' and '_'", "probe_sfn-7", "ALL"),
        ("upper case letters and digits alone", "PROBE42", "ERROR"),
        ("a dot, which the published class admits", "probe.sfn", "FATAL"),
    ];
    for (case, name, level) in served {
        let configuration = json!({ "level": level, "destinations": [log_destination()] });
        let created = emulator
            .ok(
                "CreateStateMachine",
                &create_request(name, json!({ "loggingConfiguration": configuration.clone() })),
            )
            .await;
        let arn = string(&created, "stateMachineArn");
        assert_eq!(
            arn,
            state_machine_arn(name),
            "case {case:?}: expected the ARN to carry the submitted name, got {created:?}"
        );
        let described = emulator
            .ok("DescribeStateMachine", &json!({ "stateMachineArn": &arn }))
            .await;
        assert_eq!(
            described.get("loggingConfiguration").and_then(|logging| logging.get("level")),
            configuration.get("level"),
            "case {case:?}: expected the stored level back, got {described:?}"
        );
    }
}

/// A name of any script is created and read back when the request asks for no delivery,
/// and the describe reports that machine's OWN logging configuration.
#[tokio::test]
async fn a_name_outside_the_delivery_class_is_created_without_delivery() {
    let emulator = Emulator::new();

    // Rows vary along the configuration a create that delivers nothing may carry: none at
    // all, the level spelled out, and the level spelled out beside a destination it does
    // not deliver to. Each is created under a name of another script, and each reads back
    // `OFF` — the level a state machine with no active logging configuration is in force
    // at.
    let accepted: Vec<(&str, &str, Value)> = vec![
        (
            "no loggingConfiguration at all",
            "probe-sfn-na-\u{30c6}\u{30b9}\u{30c8}",
            json!({}),
        ),
        (
            "the OFF level with no destination",
            "caf\u{e9}-workflow",
            json!({ "loggingConfiguration": { "level": "OFF" } }),
        ),
        (
            "the OFF level with a destination it does not deliver to",
            "\u{30ef}\u{30fc}\u{30af}\u{30d5}\u{30ed}\u{30fc}",
            json!({ "loggingConfiguration": {
                "level": "OFF",
                "destinations": [log_destination()],
            } }),
        ),
        (
            "a name the loggable set excludes, created with no delivery at all",
            "probe@sfn",
            json!({}),
        ),
    ];
    for (case, name, options) in accepted {
        let created = emulator
            .ok("CreateStateMachine", &create_request(name, options))
            .await;
        let arn = string(&created, "stateMachineArn");
        assert_eq!(
            arn,
            state_machine_arn(name),
            "case {case:?}: expected the ARN's resource segment to be the submitted name, got \
             {created:?}"
        );
        assert!(
            created.get("creationDate").is_some(),
            "case {case:?}: expected a creationDate, got {created:?}"
        );

        let described = emulator
            .ok("DescribeStateMachine", &json!({ "stateMachineArn": &arn }))
            .await;
        assert_eq!(
            string(&described, "name"),
            name,
            "case {case:?}: expected the submitted name back, got {described:?}"
        );
        assert_eq!(
            described
                .get("loggingConfiguration")
                .and_then(|logging| logging.get("level"))
                .and_then(Value::as_str),
            Some("OFF"),
            "case {case:?}: expected the machine's own level OFF, got {described:?}"
        );
    }
}

/// The same condition on `UpdateStateMachine`: a state machine CloudWatch Logs cannot
/// identify cannot be given a delivering configuration later either, and the refused
/// update changes nothing.
#[tokio::test]
async fn an_update_cannot_turn_delivery_on_for_such_a_name() {
    let emulator = Emulator::new();
    let name = "probe-sfn-na-\u{30c6}\u{30b9}\u{30c8}";
    let created = emulator
        .ok("CreateStateMachine", &create_request(name, json!({})))
        .await;
    let arn = string(&created, "stateMachineArn");

    // Rows vary along the delivering level the update asks for; each is the configuration
    // no delivery can be set up for under this state machine's ARN.
    for level in ["ALL", "ERROR", "FATAL"] {
        let (status, body) = emulator
            .call(
                "UpdateStateMachine",
                &json!({
                    "stateMachineArn": &arn,
                    "loggingConfiguration": {
                        "level": level,
                        "destinations": [log_destination()],
                    },
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidLoggingConfiguration"),
            "case {level:?}: expected 400 InvalidLoggingConfiguration, got {status} with body \
             {body:?}"
        );
        let expected = expected_message(&arn);
        let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {level:?}: expected the message {expected:?}, got {message:?}"
        );

        // The refused update changed nothing: the record still logs nothing.
        let described = emulator
            .ok("DescribeStateMachine", &json!({ "stateMachineArn": &arn }))
            .await;
        assert_eq!(
            described
                .get("loggingConfiguration")
                .and_then(|logging| logging.get("level"))
                .and_then(Value::as_str),
            Some("OFF"),
            "case {level:?}: a refused update must leave the stored level alone, got {described:?}"
        );
    }

    // The control: an update that delivers nothing is applied to the same state machine.
    emulator
        .ok(
            "UpdateStateMachine",
            &json!({
                "stateMachineArn": &arn,
                "loggingConfiguration": { "level": "OFF" },
            }),
        )
        .await;
    let described = emulator
        .ok("DescribeStateMachine", &json!({ "stateMachineArn": &arn }))
        .await;
    assert_eq!(
        described
            .get("loggingConfiguration")
            .and_then(|logging| logging.get("level"))
            .and_then(Value::as_str),
        Some("OFF"),
        "case \"an update that delivers nothing\": expected the level OFF, got {described:?}"
    );
}
