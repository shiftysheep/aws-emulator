// SPDX-License-Identifier: CC0-1.0

//! The EFFECTIVE `parameters` of a command execution: what `StartCommandExecution`
//! persists for a command that DECLARES a value for a parameter the start does not
//! supply.
//!
//! The rule under test: the parameters of the execution a start creates are the ones
//! the request supplied PLUS the value every parameter the command declares that the
//! request did not supply assumes — `iot:CommandParameter$defaultValue` is "the default
//! value used to describe the command. This is the value assumed by the parameter if no
//! other value is assigned to it" — and a value the request DID supply is the one the
//! execution carries for that parameter. A parameter the command declares no value for
//! contributes nothing.
//!
//! Those effective parameters are what the device is handed, so each row reads the
//! execution back the way the device does (`DescribeJobExecution` with
//! `includeJobDocument`), which is the same stored document the IoT control plane reports
//! as the execution's `parameters`.
//!
//! The rows differ along what the rule generalises over: whether the start supplies
//! parameters at all, whether it supplies a parameter the command declares (the override)
//! or one it does not, which modelled `CommandParameterValue` member the declared value
//! sets (`S`, `B`, `I`, `L`, `D`, `BIN`, `UL`), how an unsigned long is SPELLED (it is a
//! decimal string, so the parameter holds the number those digits spell), and the form of
//! the parameter's NAME (`CommandParameterName`, `^[.$a-zA-Z0-9_-]+$`, so a dotted and a
//! `$`-prefixed name are names as much as a plain one).
//!
//! Every request goes over the wire (restJson1 through the multi-service router), so what
//! is asserted is the HTTP behaviour a client and a device see.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_iotjobsdataplane_iotlaserthingjobmanagerexternalservice::state::{
    command_registry,
    iot_commands::{CommandFacts, CommandParameterValue},
};

use crate::support::Emulator;

/// The command every row starts an execution of; the declared values differ per row, so
/// each row gets its own emulator holding this one command.
const COMMAND_ARN: &str = "arn:aws:iot:us-east-1:111122223333:command/parameterised";

/// A declared value that sets only `S`.
fn string_value(value: &str) -> CommandParameterValue {
    CommandParameterValue {
        s: Some(value.to_string()),
        ..CommandParameterValue::default()
    }
}

/// One row of the effective-parameters table.
struct Row {
    case: &'static str,
    /// The value each parameter the command declares assumes when a start assigns it
    /// none — the write `iot:CreateCommand` makes for its `mandatoryParameters`.
    declared: Vec<(&'static str, CommandParameterValue)>,
    /// The `parameters` the start carries, or `None` for a start that carries none.
    supplied: Option<Value>,
    /// The `parameters` object the persisted job document must then carry.
    expected: Value,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a declared default and a start that supplies nothing",
            declared: vec![("mode", string_value("eco"))],
            supplied: None,
            expected: json!({ "mode": { "S": "eco" } }),
        },
        Row {
            case: "a declared value for every modelled member and a start that supplies nothing",
            declared: vec![
                ("s", string_value("on")),
                (
                    "b",
                    CommandParameterValue {
                        b: Some(false),
                        ..CommandParameterValue::default()
                    },
                ),
                (
                    "i",
                    CommandParameterValue {
                        i: Some(3),
                        ..CommandParameterValue::default()
                    },
                ),
                (
                    "l",
                    CommandParameterValue {
                        l: Some(9_000_000_000),
                        ..CommandParameterValue::default()
                    },
                ),
                (
                    "d",
                    CommandParameterValue {
                        d: Some(0.5),
                        ..CommandParameterValue::default()
                    },
                ),
                (
                    "bin",
                    CommandParameterValue {
                        bin: Some(vec![0x00, 0x01, 0x02]),
                        ..CommandParameterValue::default()
                    },
                ),
                // A dotted name carrying an unsigned long at the full width its shape
                // declares (`UnsignedLongParameterValue`, len 1..20), which the model
                // carries as a decimal STRING and no JSON number holds.
                (
                    "pump.rate_1-a",
                    CommandParameterValue {
                        ul: Some("18446744073709551615".to_string()),
                        ..CommandParameterValue::default()
                    },
                ),
                ("$version", string_value("2")),
            ],
            supplied: None,
            expected: json!({
                "s": { "S": "on" },
                "b": { "B": false },
                "i": { "I": 3 },
                "l": { "L": 9_000_000_000_i64 },
                "d": { "D": 0.5 },
                "bin": { "BIN": "AAEC" },
                "pump.rate_1-a": { "UL": "18446744073709551615" },
                "$version": { "S": "2" },
            }),
        },
        Row {
            case: "a start supplying a parameter the command declares no value for",
            declared: vec![("mode", string_value("eco"))],
            supplied: Some(json!({ "level": { "I": 7 } })),
            expected: json!({ "mode": { "S": "eco" }, "level": { "I": 7 } }),
        },
        Row {
            case: "a start supplying its own value for a parameter the command declares",
            declared: vec![("mode", string_value("eco")), ("retries", string_value("1"))],
            supplied: Some(json!({ "mode": { "S": "turbo" } })),
            expected: json!({ "mode": { "S": "turbo" }, "retries": { "S": "1" } }),
        },
        Row {
            case: "a start supplying a dotted name the command also declares",
            declared: vec![(
                "pump.rate_1-a",
                CommandParameterValue {
                    ul: Some("42".to_string()),
                    ..CommandParameterValue::default()
                },
            )],
            supplied: Some(json!({ "pump.rate_1-a": { "UL": "99999999999999999999" } })),
            expected: json!({ "pump.rate_1-a": { "UL": "99999999999999999999" } }),
        },
        Row {
            case: "a command that declares no value at all",
            declared: Vec::new(),
            supplied: Some(json!({ "level": { "S": "high" } })),
            expected: json!({ "level": { "S": "high" } }),
        },
        Row {
            case: "a command that declares no value at all and a start that supplies none",
            declared: Vec::new(),
            supplied: None,
            expected: json!({}),
        },
        Row {
            case: "an unsigned long spelled with leading zeros, supplied and declared",
            declared: vec![(
                "gain",
                CommandParameterValue {
                    ul: Some("000007".to_string()),
                    ..CommandParameterValue::default()
                },
            )],
            supplied: Some(json!({ "pump.rate_1-a": { "UL": "0000000000000000042" } })),
            // `UL` carries an unsigned long as a decimal string, so the parameter holds
            // the NUMBER those digits spell whichever way it was written.
            expected: json!({ "gain": { "UL": "7" }, "pump.rate_1-a": { "UL": "42" } }),
        },
    ]
}

/// Record the value each parameter of `COMMAND_ARN` assumes when a start assigns it
/// none — the write the control plane's `CreateCommand` makes into the shared command
/// index for the `mandatoryParameters` it was created with.
fn declare_parameters(emulator: &Emulator, declared: &[(&str, CommandParameterValue)]) {
    let defaults: BTreeMap<String, CommandParameterValue> = declared
        .iter()
        .map(|(name, value)| ((*name).to_string(), value.clone()))
        .collect();
    let index = command_registry(&**emulator.engine()).expect("the shared IoT command index");
    assert!(
        index.lock().set_parameter_defaults(COMMAND_ARN, defaults),
        "recording the declared values must find {COMMAND_ARN} registered"
    );
}

/// RULE: a command execution carries the parameters its start supplied plus the value
/// every parameter its command declares that the start did not supply assumes, and the
/// device is handed exactly those.
#[tokio::test]
async fn an_execution_carries_the_values_the_command_declares_for_what_the_start_omitted() {
    for (index, row) in rows().into_iter().enumerate() {
        let Row {
            case,
            declared,
            supplied,
            expected,
        } = row;
        let emulator = Emulator::with_commands(&[(COMMAND_ARN, CommandFacts::default())]);
        declare_parameters(&emulator, &declared);

        let thing = format!("laser-declared-{index}");
        emulator.register_thing(&thing);
        let target = format!("arn:aws:iot:us-east-1:111122223333:thing/{thing}");
        let (status, body) = emulator
            .start_command(&target, COMMAND_ARN, supplied.as_ref())
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the start served, got {status} {body}"
        );
        let execution_id = body["executionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a served start mints an executionId, got {body}"))
            .to_string();

        let (status, described) = emulator
            .describe(&thing, &execution_id, "?includeJobDocument=true")
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected to read the execution back, got {status} {described}"
        );
        let document: Value = described["execution"]["jobDocument"]
            .as_str()
            .map(|document| {
                serde_json::from_str(document).unwrap_or_else(|why| {
                    panic!("case {case:?}: the job document must be JSON: {why}")
                })
            })
            .unwrap_or_else(|| panic!("case {case:?}: expected a job document, got {described}"));
        assert_eq!(
            document["parameters"], expected,
            "case {case:?}: expected the effective parameters {expected}, got {document}"
        );
    }
}
