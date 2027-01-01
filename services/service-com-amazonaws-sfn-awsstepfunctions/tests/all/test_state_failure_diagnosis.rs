// SPDX-License-Identifier: CC0-1.0

//! What `TestState` reports for a state that FAILED, driven over this service's own wire
//! protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`)
//! through the production `MultiServiceRouter`, so what is asserted is what a signed AWS
//! SDK request observes.
//!
//! The rules under test:
//!
//! 1. a REFERENCE PATH is APPLIED to the document it names a place in one step at a
//!    time, so a step that cannot be applied — a member of a value that is not an object
//!    or that does not carry that member, an index of a value that is not an array or
//!    that the array does not reach — fails with `States.ReferencePathConflict` and the
//!    conflict's own sentence, naming the step and the WHOLE document the path was
//!    applied to, whichever step of it failed;
//! 2. the state's own error handling is matched against the error the state REPORTED:
//!    the first `Retry` entry naming it decides, and `Catch` is consulted only once no
//!    retrier has an attempt left, the FIRST matching catcher taking the failure over.
//!    For a failure the request's own `mock` named, the fallback wildcard
//!    `States.TaskFailed` answers whichever name the mock gave it: nothing was invoked
//!    and no clock of this service closed, so the exception the language documents for
//!    that wildcard — a closure of the task's own clock — is not what happened here;
//! 3. a catcher that took the failure over reports its position, its `Next` and the
//!    document its own `ResultPath` placed; a `ResultPath` that cannot be applied to the
//!    state's input leaves the answer without an `output`, and the error and cause the
//!    state reported stand;
//! 4. `States.Format` renders a template whose every bare `{` the next character closes,
//!    and refuses one that leaves a brace unclosed with the service's fixed sentence for
//!    it rather than rendering the broken template;
//! 5. a document `States.StringToJson` cannot read is reported by the parse's own
//!    diagnostic: a document that stops on — or runs out inside — an unquoted word where
//!    a value belongs names that word, the classes a value could have begun with, and the
//!    position the word STARTS at;
//! 6. a payload-template field whose name ends in `.$` and whose value is neither a
//!    JSONPath nor an intrinsic invocation is reported at the object that CARRIES the
//!    field, nested members included.
//!
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds; `tests/all/main.rs` is this binary's crate root, so
//! it is reached through `crate::<suite>`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// The error a reference-path step that could not be applied reports.
const CONFLICT: &str = "States.ReferencePathConflict";

/// The error every other failure of a state's own expressions reports.
const RUNTIME: &str = "States.Runtime";

/// The mocked cause every mocked failure of this suite carries.
const MOCKED_CAUSE: &str = "the mock said so";

/// `TestState` over one single-state definition and one input, at the level that reports
/// the data-flow stages and the handler positions.
fn request(definition: &str, input: &str) -> Value {
    json!({
        "definition": definition,
        "input": input,
        "roleArn": ROLE_ARN,
        "inspectionLevel": "DEBUG",
    })
}

/// The `inspectionData.errorDetails` member `member`, or `None` when the answer carries
/// no such object or no such member.
fn detail(answered: &Value, member: &str) -> Option<i64> {
    answered
        .get("inspectionData")
        .and_then(|data| data.get("errorDetails"))
        .filter(|details| !details.is_null())
        .and_then(|details| details.get(member))
        .and_then(Value::as_i64)
}

// ---------------------------------------------------------------------------
// Rule 1: a reference path is APPLIED, step by step
// ---------------------------------------------------------------------------

/// One row of the reference-path table: the `ItemsPath` the `Map` state reads its items
/// through, the input it reads it against, and the step the path could not apply —
/// `None` where every step applies.
struct PathRow {
    case: &'static str,
    items_path: &'static str,
    input: &'static str,
    conflict: Option<&'static str>,
}

/// RULE 1: every step of a reference path is APPLIED to the value it reaches, so one that
/// names no place in that value is the conflict `States.ReferencePathConflict` reports,
/// naming the step and the document the path was applied to — the state's input WHOLE,
/// and never the sub-document the traversal had narrowed to by the step that failed.
///
/// The rows differ along what the rule generalises over: WHICH step fails (a member, an
/// index), WHY it fails (the value is of the wrong kind, or does not carry the place), the
/// TYPE it was applied to (object, array, string, number), how DEEP in the path it sits,
/// and the form the path writes it in — with a path every step of which applies as the
/// control.
#[tokio::test]
async fn a_reference_path_step_that_names_no_place_is_the_conflict_it_is() {
    let rows = [
        PathRow {
            case: "a member the object it applies to does not carry",
            items_path: "$.v",
            input: r#"{"xs": [{"v": 1}, {"v": 2}]}"#,
            conflict: Some("v"),
        },
        PathRow {
            case: "the same member written in its bracket form",
            items_path: "$['v']",
            input: r#"{"xs":[1]}"#,
            conflict: Some("v"),
        },
        PathRow {
            case: "a member applied to a value that is not an object",
            items_path: "$.v",
            input: r#""just text""#,
            conflict: Some("v"),
        },
        PathRow {
            case: "a SECOND member the nested object does not carry",
            items_path: "$.batch.items",
            input: r#"{"batch":{"other":[1]}}"#,
            conflict: Some("items"),
        },
        PathRow {
            case: "a second member applied to a number",
            items_path: "$.batch.items",
            input: r#"{"batch":7}"#,
            conflict: Some("items"),
        },
        PathRow {
            case: "an index past the end of the array it applies to",
            items_path: "$.items[3]",
            input: r#"{"items":[1,2]}"#,
            conflict: Some("3"),
        },
        PathRow {
            case: "an index applied to a value that is not an array",
            items_path: "$.items[0]",
            input: r#"{"items":{"a":1}}"#,
            conflict: Some("0"),
        },
        // The control: every step applies and names a place the document carries.
        PathRow {
            case: "a path every step of which names a place the input carries",
            items_path: "$.items",
            input: r#"{"items":[1,2]}"#,
            conflict: None,
        },
    ];

    let emulator = Emulator::new();
    for PathRow {
        case,
        items_path,
        input,
        conflict,
    } in rows
    {
        let definition = json!({
            "Type": "Map",
            "ItemsPath": items_path,
            "ItemProcessor": {
                "StartAt": "P",
                "States": { "P": { "Type": "Pass", "End": true } },
            },
            "End": true,
        })
        .to_string();
        let mut body = request(&definition, input);
        // A `Map` state is tested through the mocked outcome of its iterations, which is
        // one result per item its own data flow derives.
        body["mock"] = json!({ "result": "[1,2]" });
        let answered = emulator.ok("TestState", &body).await;

        match conflict {
            Some(step) => {
                assert_eq!(
                    (
                        answered.get("status").and_then(Value::as_str),
                        answered.get("error").and_then(Value::as_str),
                    ),
                    (Some("FAILED"), Some(CONFLICT)),
                    "case {case:?}: expected FAILED with {CONFLICT}, got {answered:?}"
                );
                // The document the cause names is the one the path was applied to, as the
                // request wrote it — not the value the failing step was reached at.
                let expected = format!("Unable to apply step \"{step}\" to input {input}");
                let cause = string(&answered, "cause");
                assert_eq!(
                    cause, expected,
                    "case {case:?}: expected the cause {expected:?}, got {cause:?}"
                );
            }
            None => assert_eq!(
                answered.get("status").and_then(Value::as_str),
                Some("SUCCEEDED"),
                "case {case:?}: expected the state to run its items, got {answered:?}"
            ),
        }
    }
}

// ---------------------------------------------------------------------------
// Rules 2 and 3: which handler of the state answers for the failure
// ---------------------------------------------------------------------------

/// One row of the handler table: the error handling the `Task` state declares, the error
/// the mock raises, and what the trial must report for it.
struct HandlerRow {
    case: &'static str,
    /// The `Retry` and `Catch` members of the state under test.
    handlers: &'static str,
    /// The input the state is tested on, which a catcher's `ResultPath` is applied to.
    input: &'static str,
    error: &'static str,
    status: &'static str,
    next_state: Option<&'static str>,
    retry_index: Option<i64>,
    catch_index: Option<i64>,
    /// The `output` the answer must carry, written as JSON — `None` where it carries none.
    output: Option<&'static str>,
}

/// RULES 2 and 3: the state's own `Retry` and `Catch` are matched against the error the
/// state reported, the first match of each deciding, and a caught failure reports the
/// catcher's position, its `Next` and the document its `ResultPath` placed.
///
/// The rows differ along what the rules generalise over: which handler names the error (the
/// name itself, the `States.ALL` wildcard, the `States.TaskFailed` fallback), WHERE the
/// matching entry sits in its array, whether a retrier still owes an attempt, which of two
/// matching catchers wins, and whether the catcher's `ResultPath` can be applied to the
/// input at all.
#[tokio::test]
async fn the_states_own_handlers_answer_for_the_error_the_state_reported() {
    const CATCH_ALL: &str = r#""Catch":[{"ErrorEquals":["States.ALL"],"Next":"H"}]"#;
    const CATCH_WILDCARD: &str = r#""Catch":[{"ErrorEquals":["States.TaskFailed"],"Next":"H"}]"#;
    const CATCH_TWO: &str = r#""Catch":[{"ErrorEquals":["States.TaskFailed"],"Next":"A","ResultPath":"$"},{"ErrorEquals":["States.ALL"],"Next":"B","ResultPath":null}]"#;
    const CATCH_INTO_A_MEMBER: &str =
        r#""Catch":[{"ErrorEquals":["States.ALL"],"Next":"H","ResultPath":"$.sub"}]"#;
    const RETRY_WILDCARD: &str = r#""Retry":[{"ErrorEquals":["Other.Error"]},{"ErrorEquals":["States.TaskFailed"],"IntervalSeconds":1,"BackoffRate":2,"MaxAttempts":2}]"#;

    let rows = [
        HandlerRow {
            case: "a catcher naming the error itself",
            handlers: r#""Catch":[{"ErrorEquals":["Probe.Bad"],"Next":"H","ResultPath":"$"}]"#,
            input: r#"{"k":1}"#,
            error: "Probe.Bad",
            status: "CAUGHT_ERROR",
            next_state: Some("H"),
            retry_index: None,
            catch_index: Some(0),
            output: Some(r#"{"Error":"Probe.Bad","Cause":"the mock said so"}"#),
        },
        HandlerRow {
            case: "the States.ALL wildcard over a custom error",
            handlers: CATCH_ALL,
            input: r#"{"k":1}"#,
            error: "Probe.Bad",
            status: "CAUGHT_ERROR",
            next_state: Some("H"),
            retry_index: None,
            catch_index: Some(0),
            // "ResultPath (Optional) ... The default value is $, which matches the entire
            // input", so the error output replaces it.
            output: Some(r#"{"Error":"Probe.Bad","Cause":"the mock said so"}"#),
        },
        HandlerRow {
            case: "the task wildcard over the name the service's own clock closure carries",
            handlers: CATCH_WILDCARD,
            input: r#"{"k":1}"#,
            error: "States.Timeout",
            status: "CAUGHT_ERROR",
            next_state: Some("H"),
            retry_index: None,
            catch_index: Some(0),
            output: Some(r#"{"Error":"States.Timeout","Cause":"the mock said so"}"#),
        },
        HandlerRow {
            case: "the FIRST of two matching catchers takes the failure over",
            handlers: CATCH_TWO,
            input: r#"{"k":1}"#,
            error: "States.Timeout",
            status: "CAUGHT_ERROR",
            next_state: Some("A"),
            retry_index: None,
            catch_index: Some(0),
            output: Some(r#"{"Error":"States.Timeout","Cause":"the mock said so"}"#),
        },
        HandlerRow {
            case: "a retrier that still owes an attempt is consulted before any catcher",
            handlers: RETRY_WILDCARD,
            input: r#"{"k":1}"#,
            error: "States.Timeout",
            status: "RETRIABLE",
            next_state: None,
            retry_index: Some(1),
            catch_index: None,
            output: None,
        },
        HandlerRow {
            case: "a catcher whose ResultPath cannot be applied still took the failure over",
            handlers: CATCH_INTO_A_MEMBER,
            input: "1",
            error: "Probe.Bad",
            status: "CAUGHT_ERROR",
            next_state: Some("H"),
            retry_index: None,
            catch_index: Some(0),
            output: None,
        },
        HandlerRow {
            case: "a string input a catcher's ResultPath cannot be applied to either",
            handlers: CATCH_INTO_A_MEMBER,
            input: r#""x""#,
            error: "Probe.Bad",
            status: "CAUGHT_ERROR",
            next_state: Some("H"),
            retry_index: None,
            catch_index: Some(0),
            output: None,
        },
        // The control: nothing of the state names the error, so the state fails with it.
        HandlerRow {
            case: "no handler of the state names the error",
            handlers: r#""Catch":[{"ErrorEquals":["Other.Error"],"Next":"H"}]"#,
            input: r#"{"k":1}"#,
            error: "Probe.Bad",
            status: "FAILED",
            next_state: None,
            retry_index: None,
            catch_index: None,
            output: None,
        },
    ];

    let emulator = Emulator::new();
    for row in rows {
        let case = row.case;
        let definition = format!(
            r#"{{"Type":"Task","Resource":"arn:aws:states:::lambda:invoke","Parameters":{{"FunctionName":"greet"}},{},"End":true}}"#,
            row.handlers
        );
        let mut body = request(&definition, row.input);
        body["mock"] = json!({ "errorOutput": { "error": row.error, "cause": MOCKED_CAUSE } });
        let answered = emulator.ok("TestState", &body).await;

        assert_eq!(
            answered.get("status").and_then(Value::as_str),
            Some(row.status),
            "case {case:?}: expected status {:?}, got {answered:?}",
            row.status
        );
        // The error the STATE reported is the error the answer names, whatever its own
        // handlers then did with it.
        assert_eq!(
            (
                answered.get("error").and_then(Value::as_str),
                answered.get("cause").and_then(Value::as_str),
            ),
            (Some(row.error), Some(MOCKED_CAUSE)),
            "case {case:?}: expected the mocked error output, got {answered:?}"
        );
        assert_eq!(
            answered.get("nextState").and_then(Value::as_str),
            row.next_state,
            "case {case:?}: expected nextState {:?}, got {answered:?}",
            row.next_state
        );
        assert_eq!(
            detail(&answered, "retryIndex"),
            row.retry_index,
            "case {case:?}: expected errorDetails.retryIndex {:?}, got {answered:?}",
            row.retry_index
        );
        assert_eq!(
            detail(&answered, "catchIndex"),
            row.catch_index,
            "case {case:?}: expected errorDetails.catchIndex {:?}, got {answered:?}",
            row.catch_index
        );
        let output = answered
            .get("output")
            .filter(|output| !output.is_null())
            .and_then(Value::as_str)
            .map(|text| {
                serde_json::from_str::<Value>(text).unwrap_or_else(|_| {
                    panic!("case {case:?}: expected the output to be a JSON document, got {text:?}")
                })
            });
        let expected = row.output.map(|text| {
            serde_json::from_str::<Value>(text).expect("the expected output is written as JSON")
        });
        assert_eq!(
            output, expected,
            "case {case:?}: expected the output {expected:?}, got {answered:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 4: the template `States.Format` renders
// ---------------------------------------------------------------------------

/// RULE 4: a bare `{` of a `States.Format` template that the next character does not close
/// is a template the function cannot render, refused with the service's fixed sentence for
/// it; a brace an escape made data, and one a placeholder closes, render as before.
///
/// The rows differ along where the unclosed brace sits (the start, the middle, the end of
/// the template), what follows it (a word, a quote, nothing), and whether the braces
/// around it are escaped or closed.
#[tokio::test]
async fn states_format_refuses_a_template_whose_brace_is_not_closed() {
    /// The sentence the service states for such a template, word for word.
    const UNCLOSED: &str = "Invalid template in States.Format: matching '}' not found for '{'.";

    // (case, the invocation, the rendered text, or None where the template is refused)
    let rows: [(&str, &str, Option<&str>); 7] = [
        (
            "a brace followed by a word",
            r"States.Format('{} \\{x\\} {}', $.a, $.b)",
            None,
        ),
        (
            "a brace at the very start of the template",
            r"States.Format('\\{oops', $.a)",
            None,
        ),
        (
            "a brace at the very end of the template",
            r"States.Format('end \\{', $.a)",
            None,
        ),
        // The braces a template CAN carry: a placeholder, and a brace an escape made data.
        (
            "bare placeholders take their arguments",
            "States.Format('{} and {}', $.a, $.b)",
            Some("1 and 2"),
        ),
        (
            "escaped braces are data and consume no argument",
            r"States.Format('x\{\} {}', $.a)",
            Some("x{} 1"),
        ),
        (
            "a template with no brace at all",
            "States.Format('plain text')",
            Some("plain text"),
        ),
        (
            "a closing brace with no opening one is data",
            "States.Format('closed } here')",
            Some("closed } here"),
        ),
    ];

    let emulator = Emulator::new();
    for (case, invocation, rendered) in rows {
        let definition = json!({
            "Type": "Pass",
            "Parameters": { "out.$": invocation },
            "End": true,
        })
        .to_string();
        let answered = emulator
            .ok("TestState", &request(&definition, r#"{"a":1,"b":2}"#))
            .await;

        match rendered {
            Some(text) => {
                let output = string(&answered, "output");
                let expected = json!({ "out": text }).to_string();
                assert_eq!(
                    output, expected,
                    "case {case:?}: expected the output {expected:?}, got {answered:?}"
                );
            }
            None => {
                assert_eq!(
                    (
                        answered.get("status").and_then(Value::as_str),
                        answered.get("error").and_then(Value::as_str),
                    ),
                    (Some("FAILED"), Some(RUNTIME)),
                    "case {case:?}: expected FAILED with {RUNTIME}, got {answered:?}"
                );
                let cause = string(&answered, "cause");
                let expected = format!(
                    "There was an error while evaluating the intrinsic function: {invocation}. \
                     {UNCLOSED}"
                );
                assert_eq!(
                    cause, expected,
                    "case {case:?}: expected the cause {expected:?}, got {cause:?}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 5: the parse defect a document `States.StringToJson` cannot read carries
// ---------------------------------------------------------------------------

/// RULE 5: a document `States.StringToJson` cannot read is reported by the parse's own
/// diagnostic — the unquoted word the parse stopped on where a value belongs, the classes a
/// value could have begun with, and the position that WORD begins at, for a word the
/// document ran out inside as much as for one more text follows.
///
/// The rows differ along how far into the word the parse got (a literal spelled short, a
/// word spelling no literal at all), whether the document ran out inside it, where the word
/// sits (the whole document, a member's value, a later line) and which other fault class
/// the document carries.
#[tokio::test]
async fn string_to_json_names_the_word_it_could_not_read_and_where_it_begins() {
    /// The classes a diagnostic about a value position lists, word for word.
    const CLASSES: &str =
        "JSON String, Number, Array, Object or token 'null', 'true' or 'false'";
    /// The source a location clause names where the document it read is WITHHELD.
    const REDACTED: &str = "REDACTED (`StreamReadFeature.INCLUDE_SOURCE_IN_LOCATION` disabled)";

    // (case, the document the function is handed, the word named, its line and column)
    let rows: [(&str, &str, &str, usize, usize); 5] = [
        // The document ran out INSIDE the word: a literal spelled short and nothing after
        // it.
        ("a literal the document ran out inside", "nul", "nul", 1, 1),
        ("a word spelling no literal", "nope", "nope", 1, 1),
        (
            "a literal spelled short inside an object",
            r#"{"a": tru}"#,
            "tru",
            1,
            7,
        ),
        (
            "a word a template left unsubstituted",
            r#"{"a": $value}"#,
            "$value",
            1,
            7,
        ),
        (
            "a word on the document's second line",
            "{\n  \"a\": oops\n}",
            "oops",
            2,
            8,
        ),
    ];

    let emulator = Emulator::new();
    for (case, document, word, line, column) in rows {
        let definition = json!({
            "Type": "Pass",
            "Parameters": { "out.$": "States.StringToJson($.text)" },
            "End": true,
        })
        .to_string();
        let input = json!({ "text": document }).to_string();
        let answered = emulator.ok("TestState", &request(&definition, &input)).await;

        assert_eq!(
            (
                answered.get("status").and_then(Value::as_str),
                answered.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(RUNTIME)),
            "case {case:?}: expected FAILED with {RUNTIME}, got {answered:?}"
        );
        let cause = string(&answered, "cause");
        let expected = format!(
            "There was an error while evaluating the intrinsic function: \
             States.StringToJson($.text). Cannot convert String to Json in \
             States.StringToJson, caused by: Unrecognized token '{word}': was expecting \
             ({CLASSES})\n at [Source: {REDACTED}; line: {line}, column: {column}]"
        );
        assert_eq!(
            cause, expected,
            "case {case:?}: expected the cause {expected:?}, got {cause:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 6: where a reference field's diagnostic is located
// ---------------------------------------------------------------------------

/// RULE 6: the diagnostic for a `"<name>.$"` field whose value is neither a JSONPath nor an
/// intrinsic invocation is located at the object that CARRIES the field — the payload
/// template itself for a field at its top level, and the nested member for one written
/// inside it.
///
/// The rows differ along how deeply the field is nested (the template itself, one member
/// in, two members in, inside an array element) and along which template carries it
/// (`Parameters`, `ResultSelector`).
#[tokio::test]
async fn a_reference_field_is_reported_at_the_object_that_carries_it() {
    /// The sentence the service states about such a field, word for word.
    fn said(field: &str) -> String {
        format!(
            "The value for the field '{field}' must be a valid JSONPath or a valid intrinsic \
             function call"
        )
    }

    // (case, the state's members, the field named, the pointer the diagnostic is located at)
    let rows: [(&str, Value, &str, &str); 4] = [
        (
            "a field at the top of the template",
            json!({ "Type": "Pass", "Parameters": { "v.$": "nope" }, "End": true }),
            "v.$",
            "/States/S/Parameters",
        ),
        (
            "a field one member in",
            json!({
                "Type": "Pass",
                "Parameters": { "outer": { "v.$": "nope" } },
                "End": true,
            }),
            "v.$",
            "/States/S/Parameters/outer",
        ),
        (
            "a field two members in",
            json!({
                "Type": "Pass",
                "Parameters": { "outer": { "inner": { "v.$": 7 } } },
                "End": true,
            }),
            "v.$",
            "/States/S/Parameters/outer/inner",
        ),
        (
            "a field inside an array element of a result selector",
            json!({
                "Type": "Task",
                "Resource": "arn:aws:states:::lambda:invoke",
                "ResultSelector": { "list": [{ "v.$": "nope" }] },
                "End": true,
            }),
            "v.$",
            "/States/S/ResultSelector/list[0]",
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, state, field, location)) in rows.into_iter().enumerate() {
        let definition = json!({ "StartAt": "S", "States": { "S": state } }).to_string();
        let reported = emulator
            .ok(
                "ValidateStateMachineDefinition",
                &json!({ "definition": definition }),
            )
            .await;
        assert_eq!(
            reported.get("result").and_then(Value::as_str),
            Some("FAIL"),
            "case {case:?}: expected a FAIL result, got {reported:?}"
        );
        let diagnostics = reported
            .get("diagnostics")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected diagnostics in {reported:?}"));
        let located: Vec<(&str, &str)> = diagnostics
            .iter()
            .filter_map(|diagnostic| {
                Some((
                    diagnostic.get("message").and_then(Value::as_str)?,
                    diagnostic.get("location").and_then(Value::as_str)?,
                ))
            })
            .collect();
        let wanted = said(field);
        assert!(
            located
                .iter()
                .any(|(message, at)| *message == wanted && *at == location),
            "case {case:?}: expected {wanted:?} located at {location:?}, got {located:?}"
        );

        // And the refusal `CreateStateMachine` answers carries the same subject and the
        // same place.
        let (status, body) = emulator
            .call(
                "CreateStateMachine",
                &json!({
                    "name": format!("reference-field-{index}"),
                    "definition": definition,
                    "roleArn": ROLE_ARN,
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} with {body:?}"
        );
        let message = string(&body, "message");
        let expected = format!("{wanted} at {location}");
        assert!(
            message.contains(&expected),
            "case {case:?}: expected the refusal to carry {expected:?}, got {message:?}"
        );
    }
}
