// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the MODELLED BOUND a supplied trace header is held to, driven over
//! this service's own wire (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The RULE under test: **a value a caller supplies for `traceHeader` is held to that
//! member's modelled constraints whichever source carried it — the `X-Amzn-Trace-Id` HTTP
//! header the member's documentation names as the preferred one as much as the request
//! body — so a start whose supplied header is longer than the modelled maximum is refused
//! with a 400 `ValidationException` stating the submitted value and that maximum, and no
//! execution enters state for it.** A value AT the maximum breaks nothing and starts a run.
//!
//! The rows differ along what the rule generalises over: the LENGTH of the supplied value
//! at and past the published bound, the FORM it takes (a tracing header of X-Ray's own
//! shape, and opaque text that names no chain), and the start OPERATION that carries it —
//! both of the two whose model documents the header as a source.
//!
//! What follows from the refusal is asserted through the read APIs: the execution the
//! refused start would have created is reported by none of them, which is the half of the
//! rule a client enumerating a state machine's runs observes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sfn_awsstepfunctions::EmulatedService;

use crate::state_machine_lifecycle::error_code;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// A role ARN inside the modelled `Arn` length (1..256).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/StepFunctionsRole";

/// A definition whose single `Pass` state succeeds, so a run of either workflow type ends
/// without anything standing in for work.
const ONE_STATE: &str = r#"{"StartAt":"Only","States":{"Only":{"Type":"Pass","End":true}}}"#;

/// The modelled `TraceHeader` bound, from
/// `smithy_query(query="shape",shape="TraceHeader")`: `@length(min 0, max 256)` with
/// `@pattern` `^\p{ASCII}*$`. Written out here, from the model, because the point of a row
/// is that the number the refusal states is the member's modelled maximum.
const MAX_TRACE_HEADER_CHARS: usize = 256;

/// The HTTP header a tracing context travels on, which `traceHeader`'s own documentation
/// names: "all Amazon Web Services services use the X-Amzn-Trace-Id header from the HTTP
/// request".
const TRACE_HEADER: &str = "x-amzn-trace-id";

/// A trace id of X-Ray's own form (`1-<8 hex>-<24 hex>`), for the rows whose supplied value
/// is a tracing header rather than opaque text.
const SUPPLIED_ROOT: &str = "1-5759e988-bd862e3fe1be46a994272793";

/// The two operations whose model documents the HTTP header as a source of `traceHeader`,
/// with the workflow type each needs: `StartSyncExecution` serves EXPRESS workflows alone.
///
/// `(the operation, the workflow type of the state machine it is called on)`
const START_OPERATIONS: &[(&str, &str)] = &[
    ("StartExecution", "STANDARD"),
    ("StartSyncExecution", "EXPRESS"),
];

/// `leading`, padded with `q` or cut, to exactly `characters` ASCII characters.
///
/// Shared with the other suites over this member, which hold their values to the same bound
/// (`crate::execution_trace_header_round_trip`).
pub(crate) fn padded(leading: &str, characters: usize) -> String {
    let mut value = leading.to_string();
    value.truncate(characters);
    while value.len() < characters {
        value.push('q');
    }
    value
}

/// A tracing header of X-Ray's own form, padded out to `characters` with a field of the
/// caller's own — the shape a client's real header has.
///
/// Shared with the other suites over this member
/// (`crate::execution_trace_header_round_trip`).
pub(crate) fn tracing_header_of(characters: usize) -> String {
    padded(
        &format!("Root={SUPPLIED_ROOT};Sampled=0;Fill="),
        characters,
    )
}

/// The whole message a supplied trace header past the modelled maximum is refused with.
///
/// No member path: the value arrived in an HTTP header rather than at a member of the
/// input shape, so the clause states the value and the requirement alone.
fn over_maximum(value: &str) -> String {
    format!(
        "1 validation error detected: Value {value} failed to satisfy constraint: Member \
         must have length less than or equal to {MAX_TRACE_HEADER_CHARS}"
    )
}

// ---------------------------------------------------------------------------
// The bound
// ---------------------------------------------------------------------------

/// A supplied header longer than the modelled maximum is refused, whatever its form and
/// whichever start carries it.
#[tokio::test]
async fn a_supplied_trace_header_past_the_modelled_maximum_is_refused() {
    // (case, the supplied header)
    let values = [
        (
            "a tracing header one character past the bound",
            tracing_header_of(MAX_TRACE_HEADER_CHARS + 1),
        ),
        (
            "a tracing header far past the bound",
            tracing_header_of(MAX_TRACE_HEADER_CHARS + 1 + 1_777),
        ),
        (
            "opaque text one character past the bound",
            padded("correlation-", MAX_TRACE_HEADER_CHARS + 1),
        ),
    ];

    let emulator = Emulator::new();
    for (operation, workflow) in START_OPERATIONS {
        let machine = emulator
            .given_state_machine(&format!("past-bound-{workflow}"), workflow)
            .await;
        for (index, (case, value)) in values.iter().enumerate() {
            let case = format!("{case} on {operation}");
            let (status, body) = emulator
                .call(
                    operation,
                    &json!({
                        "stateMachineArn": machine,
                        "name": format!("past-bound-{index}"),
                        "input": "{}",
                    }),
                    &[(TRACE_HEADER, value.as_str())],
                )
                .await;
            let code = error_code(&body);
            assert_eq!(
                (status, code.as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected a 400 ValidationException, got {status} {code:?} \
                 with {body}"
            );
            let actual = message_of(&body);
            let expected = over_maximum(value);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// A supplied header AT the modelled maximum, and anywhere below it, breaks that bound for
/// nothing: the start is served.
///
/// The published bound itself and the lengths around it, beside the rows past it above —
/// which is what tells "refused past the bound" apart from "refused whatever the length".
#[tokio::test]
async fn a_supplied_trace_header_within_the_modelled_maximum_starts_the_execution() {
    // (case, the supplied header)
    let values = [
        (
            "the empty value the bound's minimum admits",
            String::new(),
        ),
        ("a single character", "r".to_string()),
        (
            "a tracing header one character inside the bound",
            tracing_header_of(MAX_TRACE_HEADER_CHARS - 1),
        ),
        (
            "a tracing header at the bound",
            tracing_header_of(MAX_TRACE_HEADER_CHARS),
        ),
        (
            "opaque text at the bound",
            padded("correlation-", MAX_TRACE_HEADER_CHARS),
        ),
    ];

    let emulator = Emulator::new();
    for (operation, workflow) in START_OPERATIONS {
        let machine = emulator
            .given_state_machine(&format!("within-bound-{workflow}"), workflow)
            .await;
        for (index, (case, value)) in values.iter().enumerate() {
            let case = format!("{case} on {operation}");
            let (status, body) = emulator
                .call(
                    operation,
                    &json!({
                        "stateMachineArn": machine,
                        "name": format!("within-bound-{index}"),
                        "input": "{}",
                    }),
                    &[(TRACE_HEADER, value.as_str())],
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the start to be served, got {status} with {body}"
            );
            assert!(
                body.get("executionArn").and_then(Value::as_str).is_some(),
                "case {case:?}: expected an executionArn in {body}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// What the refusal leaves behind: nothing
// ---------------------------------------------------------------------------

/// A refused start enters no execution into state, so the read APIs report none: the
/// execution ARN that start would have carried is unknown to `DescribeExecution`, and
/// `ListExecutions` names the accepted runs alone.
#[tokio::test]
async fn a_refused_start_leaves_no_execution_for_the_read_apis() {
    let emulator = Emulator::new();
    let machine = emulator.given_state_machine("no-phantom", "STANDARD").await;

    // One start AT the bound, which is served, and one past it, which is not.
    let accepted = "header-trace-at-limit";
    let refused = "header-trace-over-limit";
    let (status, body) = emulator
        .call(
            "StartExecution",
            &json!({ "stateMachineArn": machine, "name": accepted, "input": "{}" }),
            &[(
                TRACE_HEADER,
                tracing_header_of(MAX_TRACE_HEADER_CHARS).as_str(),
            )],
        )
        .await;
    assert_eq!(
        status, 200,
        "the start at the bound is served, got {status} with {body}"
    );
    let (status, body) = emulator
        .call(
            "StartExecution",
            &json!({ "stateMachineArn": machine, "name": refused, "input": "{}" }),
            &[(
                TRACE_HEADER,
                tracing_header_of(MAX_TRACE_HEADER_CHARS + 1).as_str(),
            )],
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "the start past the bound is refused, got {status} with {body}"
    );

    // The ARN that start would have carried: a run of this state machine under the name
    // the refused request asked for.
    let phantom = format!(
        "{}:{refused}",
        machine.replace(":stateMachine:", ":execution:")
    );
    let (status, body) = emulator
        .call(
            "DescribeExecution",
            &json!({ "executionArn": phantom }),
            &[],
        )
        .await;
    let code = error_code(&body);
    assert_eq!(
        (status, code.as_str()),
        (400, "ExecutionDoesNotExist"),
        "expected the refused run to be unknown, got {status} {code:?} with {body}"
    );
    let actual = message_of(&body);
    let expected = format!("Execution Does Not Exist: '{phantom}'");
    assert_eq!(
        actual, expected,
        "expected {expected:?} for the refused run, got {actual:?}"
    );

    let (status, listed) = emulator
        .call("ListExecutions", &json!({ "stateMachineArn": machine }), &[])
        .await;
    assert_eq!(
        status, 200,
        "expected the listing to be served, got {status} with {listed}"
    );
    let names: Vec<String> = listed
        .get("executions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an executions list in {listed}"))
        .iter()
        .map(|execution| {
            execution
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        names,
        vec![accepted.to_string()],
        "expected only the accepted run listed, got {names:?} in {listed}"
    );
}

// ---------------------------------------------------------------------------
// The harness
// ---------------------------------------------------------------------------

/// One emulator: Step Functions alone, on its own engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// A SigV4 `Authorization` whose credential scope names this service, which is what
    /// routes the request. The signature itself is never checked here.
    fn authorization() -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/states/\
             aws4_request, SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
        )
    }

    /// One call over this service's `awsJson1_0` wire, with `headers` put on the HTTP
    /// request beside the signed ones, answering `(status, body)` so a refusal is as
    /// readable as a success.
    async fn call(
        &self,
        operation: &str,
        body: &Value,
        headers: &[(&str, &str)],
    ) -> (u16, Value) {
        let host = format!("states.{REGION}.amazonaws.com");
        let mut request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", &host)
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("AWSStepFunctions.{operation}"))
            .header("authorization", Self::authorization());
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One state machine of `workflow` running [`ONE_STATE`], with tracing enabled so a
    /// supplied header is what the run is associated with.
    async fn given_state_machine(&self, name: &str, workflow: &str) -> String {
        let (status, created) = self
            .call(
                "CreateStateMachine",
                &json!({
                    "name": name,
                    "definition": ONE_STATE,
                    "roleArn": ROLE_ARN,
                    "type": workflow,
                    "tracingConfiguration": { "enabled": true },
                }),
                &[],
            )
            .await;
        assert_eq!(
            status, 200,
            "expected the state machine {name:?} created, got {status} with {created}"
        );
        created
            .get("stateMachineArn")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("expected a stateMachineArn in {created}"))
            .to_string()
    }
}

/// The `message` an error body carries.
fn message_of(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}
