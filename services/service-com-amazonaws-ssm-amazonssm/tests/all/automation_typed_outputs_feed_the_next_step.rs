// SPDX-License-Identifier: CC0-1.0

//! What an Automation step's input is handed when it NAMES a value the runbook typed.
//!
//! RULE under test: **a step input whose whole value is one `{{ … }}` reference is handed the
//! value that reference names IN THE TYPE its own declaration states — a number for an
//! `Integer`, a truth value for a `Boolean`, a list for a `StringList` or a `MapList`, a mapping
//! for a `StringMap` — so an earlier step's typed output and a typed document parameter reach
//! the API the next step calls as that API's own type; a reference MENTIONED inside a longer
//! text, a reference INSIDE a list or mapping the content itself wrote, and a value that does
//! not read as the type its declaration states are each substituted as text.**
//!
//! Why it matters: the `Type` a runbook declares for a parameter and for a step's `outputs` is
//! what makes one step's answer the next step's input. Handed as text, a value that names a
//! number is refused by the API the step calls ("expected number, got string") and a list
//! becomes one string, so a runbook that chains two API steps — the ordinary shape of an
//! Automation runbook — fails at the second of them while the service reports the first a
//! success.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body — and the API calls the steps
//! make travel over the emulator's own in-process callback back into this same service, so what
//! a step was handed is what that API really received.

use serde_json::{json, Value};

use super::automation_step_actions::{at_rest, runbook, started, step, text};
use crate::parameter_store::call;

/// The parameter the chain's first step reads, and the parameter its value points at.
const POINTER: &str = "/typed/pointer";

/// See [`POINTER`].
const TARGET: &str = "/typed/target";

/// A parameter name no parameter of this store carries, so a read of it is answered as a
/// parameter the store holds none of.
const ABSENT: &str = "/typed/absent";

/// Store `name` at `value` through the front door.
async fn given_parameter(case: &str, router: &smithy_server_runtime::MultiServiceRouter, name: &str, value: &str) {
    let (status, put) = call(
        router,
        "PutParameter",
        &json!({"Name": name, "Value": value, "Type": "String", "Overwrite": true}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the parameter {name} must be stored first, got {status} with {put}"
    );
}

/// RULE: a typed output of one API step is handed to the next step's API call as that type —
/// a number where the API takes a number and a list where it takes a list — and the run's own
/// outputs report what each step produced.
///
/// The rows of this case are the STEPS of one runbook, each feeding the next along a different
/// declared type: a `String` output naming the next read's parameter, an `Integer` output
/// bounding a page size, and a `StringList` output becoming the list of names the last step
/// reads.
#[tokio::test]
async fn a_typed_output_reaches_the_next_steps_api_as_that_type() {
    let router = crate::parameter_store::router();
    let case = "a chain of API steps";
    given_parameter(case, &router, POINTER, TARGET).await;
    given_parameter(case, &router, TARGET, "the-held-value").await;

    let content = json!({
        "schemaVersion": "0.3",
        "description": "typed outputs feed the next step and the run outputs",
        "parameters": {
            "Pointer": {"type": "String", "default": POINTER},
            "Absent": {"type": "String", "default": ABSENT},
        },
        "mainSteps": [
            {
                "name": "ReadPointer",
                "action": "aws:executeAwsApi",
                "inputs": {"Service": "ssm", "Api": "GetParameter", "Name": "{{ Pointer }}"},
                "outputs": [
                    {"Name": "Target", "Selector": "$.Parameter.Value", "Type": "String"},
                    {"Name": "Version", "Selector": "$.Parameter.Version", "Type": "Integer"},
                ],
            },
            {
                // The Integer output bounds this read's page size, which the API takes as a
                // number.
                "name": "History",
                "action": "aws:executeAwsApi",
                "inputs": {
                    "Service": "ssm",
                    "Api": "GetParameterHistory",
                    "Name": "{{ Pointer }}",
                    "MaxResults": "{{ ReadPointer.Version }}",
                },
                "outputs": [
                    {"Name": "First", "Selector": "$.Parameters[0].Name", "Type": "String"},
                ],
            },
            {
                // The String output names one of the parameters this read asks for; the other
                // is a parameter the store holds none of, which the answer reports as invalid.
                "name": "Survey",
                "action": "aws:executeAwsApi",
                "inputs": {
                    "Service": "ssm",
                    "Api": "GetParameters",
                    "Names": ["{{ ReadPointer.Target }}", "{{ Absent }}"],
                },
                "outputs": [
                    {"Name": "Held", "Selector": "$.Parameters[0].Value", "Type": "String"},
                    {"Name": "Missing", "Selector": "$.InvalidParameters", "Type": "StringList"},
                ],
            },
            {
                // And the StringList output IS the list of names this read asks for.
                "name": "Recheck",
                "action": "aws:executeAwsApi",
                "inputs": {
                    "Service": "ssm",
                    "Api": "GetParameters",
                    "Names": "{{ Survey.Missing }}",
                },
                "outputs": [
                    {
                        "Name": "StillMissing",
                        "Selector": "$.InvalidParameters",
                        "Type": "StringList",
                    },
                ],
            },
        ],
        "outputs": ["ReadPointer.Target", "Survey.Held", "Recheck.StillMissing"],
    });
    runbook(&router, "TypedOutputs-Chain", &content).await;
    let id = started(&router, case, &json!({"DocumentName": "TypedOutputs-Chain"})).await;
    let settled = at_rest(&router, case, &id).await;

    assert_eq!(
        text(&settled, "AutomationExecutionStatus"),
        "Success",
        "case {case:?}: expected every step of the chain to be served what it named, got \
         {settled}"
    );
    // (the step, the input member, the JSON LITERAL the step was handed — `StepExecution$Inputs`
    //  reports each resolved value as the JSON it is, so a number is `1` and a string `"1"`)
    let rows: Vec<(&str, &str, Value)> = vec![
        ("ReadPointer", "Name", json!(format!("{POINTER:?}"))),
        ("History", "MaxResults", json!("1")),
        (
            "Survey",
            "Names",
            json!(format!("[{TARGET:?},{ABSENT:?}]")),
        ),
        ("Recheck", "Names", json!(format!("[{ABSENT:?}]"))),
    ];
    for (name, member, handed) in rows {
        assert_eq!(
            step(&settled, name)["Inputs"][member],
            handed,
            "case {case:?}: expected the {member} of step {name} to be handed {handed}, got \
             {settled}"
        );
    }
    assert_eq!(
        settled["Outputs"],
        json!({
            "ReadPointer.Target": [TARGET],
            "Survey.Held": ["the-held-value"],
            "Recheck.StillMissing": [ABSENT],
        }),
        "case {case:?}: expected the run to report what its steps produced, got {settled}"
    );
}

/// RULE: the type a reference is handed as is the one its own DECLARATION states, over every
/// type a runbook declares — and a reference mentioned inside a longer text, and a value that
/// does not read as its declared type, are text.
///
/// The rows differ along what the rule generalises over: the declared type, how many values the
/// reference holds, whether the reference is the whole input or part of a text, and whether the
/// value reads as the type it was declared with.
#[tokio::test]
async fn an_input_that_names_a_value_is_handed_it_in_its_declared_type() {
    let router = crate::parameter_store::router();
    let case = "a step naming one value per declared type";

    // The types a runbook's parameters and outputs are declared with, from the `Type` values
    // the Systems Manager Automation documentation publishes for a step's `outputs`: String,
    // Integer, Boolean, StringList, StringMap and MapList.
    let content = json!({
        "schemaVersion": "0.3",
        "description": "one input per declared type",
        "parameters": {
            "Count": {"type": "Integer", "default": "7"},
            "Flag": {"type": "Boolean", "default": "true"},
            "Zones": {"type": "StringList", "default": ["a", "b"]},
            "Mapping": {"type": "StringMap", "default": {"k": "v"}},
            "Rows": {"type": "MapList", "default": [{"one": "1"}, {"two": "2"}]},
            "Label": {"type": "String", "default": "plain"},
            "NotANumber": {"type": "Integer", "default": "seven"},
        },
        "mainSteps": [{
            "name": "only",
            "action": "aws:sleep",
            "inputs": {
                "Duration": "PT0S",
                "NamedCount": "{{ Count }}",
                "NamedFlag": "{{ Flag }}",
                "NamedZones": "{{ Zones }}",
                "NamedMapping": "{{ Mapping }}",
                "NamedRows": "{{ Rows }}",
                "NamedLabel": "{{ Label }}",
                "MentionedCount": "there are {{ Count }} of them",
                "MentionedZones": "the zones are {{ Zones }}",
                "NestedZones": ["{{ Zones }}"],
                "NestedCount": {"held": "{{ Count }}"},
                "NamedNotANumber": "{{ NotANumber }}",
            },
        }],
    });
    runbook(&router, "TypedOutputs-Members", &content).await;
    let id = started(&router, case, &json!({"DocumentName": "TypedOutputs-Members"})).await;
    let settled = at_rest(&router, case, &id).await;
    assert_eq!(
        text(&settled, "AutomationExecutionStatus"),
        "Success",
        "case {case:?}: expected the step to run, got {settled}"
    );
    let handed = step(&settled, "only")["Inputs"].clone();

    // (case, the input member, the JSON LITERAL the step was handed)
    let rows: Vec<(&str, &str, &str)> = vec![
        ("an Integer parameter named by the whole input", "NamedCount", "7"),
        ("a Boolean one", "NamedFlag", "true"),
        ("a StringList of two values", "NamedZones", r#"["a","b"]"#),
        ("a StringMap", "NamedMapping", r#"{"k":"v"}"#),
        ("a MapList of two maps", "NamedRows", r#"[{"one":"1"},{"two":"2"}]"#),
        ("a String, which is text already", "NamedLabel", r#""plain""#),
        (
            "an Integer MENTIONED inside a longer text",
            "MentionedCount",
            r#""there are 7 of them""#,
        ),
        (
            "a StringList mentioned inside one, which is its values as text",
            "MentionedZones",
            r#""the zones are a,b""#,
        ),
        (
            "a value that does not read as the Integer it was declared",
            "NamedNotANumber",
            r#""seven""#,
        ),
    ];
    for (row, member, expected) in rows {
        let held = handed[member].as_str().unwrap_or("<unset>");
        assert_eq!(
            held, expected,
            "case {row:?}: expected the {member} input to be handed {expected}, got {held:?} in \
             {handed}"
        );
    }

    // A reference INSIDE a list or a mapping the content itself wrote is a place the content
    // gave a shape to, so the text of the value goes there rather than a list nested inside the
    // list the runbook wrote — which is what the API that takes such an input receives.
    let nested: Vec<(&str, &str, &str)> = vec![
        (
            "a StringList named inside a list the runbook wrote",
            "NestedZones",
            r#"["a,b"]"#,
        ),
        (
            "an Integer named inside a mapping the runbook wrote",
            "NestedCount",
            r#"{"held":"7"}"#,
        ),
    ];
    for (row, member, expected) in nested {
        let held = handed[member].as_str().unwrap_or("<unset>");
        assert_eq!(
            held, expected,
            "case {row:?}: expected the {member} input to be handed {expected}, got {held:?} in \
             {handed}"
        );
    }
}
