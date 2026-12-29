// SPDX-License-Identifier: CC0-1.0

//! The trace header a run reports back, over every value the modelled member admits.
//!
//! The RULE under test: **an execution reports a `traceHeader` whenever its start was GIVEN
//! a value for that member — in either source the member's documentation names, at any
//! length the modelled `TraceHeader` (`@length` min 0, max 256, `@pattern` `^\p{ASCII}*$`)
//! admits, the empty value at its minimum included — and reports none only for a start that
//! was given no value at all on a state machine that is not tracing.** What it reports is
//! the chain the run belongs to: the caller's own value where that value NAMES a chain in
//! X-Ray's own form, and a chain started for the run where it names none, so the member a
//! client reads back is always one a trace can be taken out of.
//!
//! Every row below runs on a state machine whose `tracingConfiguration` is DISABLED, so the
//! value the start was given is the whole reason the run has a trace at all — which is what
//! tells this rule apart from "a traced state machine traces its runs".
//!
//! The rows differ along what the rule generalises over: the LENGTH of the supplied value at
//! both ends of the modelled bound and inside it, the FORM it takes (a tracing header of
//! X-Ray's own shape, and opaque text naming no chain), and the SOURCE it arrives through
//! (the `X-Amzn-Trace-Id` HTTP header and the request body's own member). Each row is driven
//! through both report surfaces: `StartExecution` read back with `DescribeExecution`, and
//! `StartSyncExecution`, whose own response is the only report a synchronous caller gets.
//!
//! The emulator, the call and the readings of a tracing header are this crate's shared
//! trace-header harness ([`crate::execution_trace_header_chain`]), borrowed rather than
//! copied.

use serde_json::{json, Value};

use crate::execution_trace_header_chain::{
    field_of, is_trace_id, text, Emulator, MAX_TRACE_HEADER_CHARS, SUPPLIED_ROOT, TRACE_HEADER,
};
use crate::supplied_trace_header_bound::{padded, tracing_header_of};

/// The value at the bound's own minimum: the modelled `TraceHeader` is `@length(min 0, max
/// 256)` (`smithy_query(query="shape",shape="TraceHeader")`), so the shortest value a caller
/// may supply is the empty one.
const AT_THE_MINIMUM: &str = "";

/// The source a start carries the supplied value through — the two the member's own
/// documentation names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// "all Amazon Web Services services use the X-Amzn-Trace-Id header from the HTTP
    /// request".
    HttpHeader,
    /// "StartExecution and StartSyncExecution API operations can also use traceHeader from
    /// the body of the request payload".
    Body,
}

/// One row of the supplied-value table.
struct Row {
    case: &'static str,
    /// The value the start is given for the member.
    supplied: String,
    /// Where the start carries it.
    source: Source,
    /// Whether that value itself names a chain in X-Ray's own form, in which case it is the
    /// chain the run belongs to and is reported as written.
    names_a_chain: bool,
}

/// Every value a start may be given for the member, across the lengths, forms and sources
/// the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The minimum the modelled length admits: a value the caller supplied, whatever
            // its length.
            case: "the empty value at the bound's minimum, in the body",
            supplied: AT_THE_MINIMUM.to_string(),
            source: Source::Body,
            names_a_chain: false,
        },
        Row {
            case: "the empty value at the bound's minimum, in the HTTP header",
            supplied: AT_THE_MINIMUM.to_string(),
            source: Source::HttpHeader,
            names_a_chain: false,
        },
        Row {
            case: "a single character",
            supplied: "r".to_string(),
            source: Source::Body,
            names_a_chain: false,
        },
        Row {
            case: "opaque text naming no chain",
            supplied: "an-opaque-correlation-id".to_string(),
            source: Source::HttpHeader,
            names_a_chain: false,
        },
        Row {
            case: "opaque text one character inside the bound's maximum",
            supplied: padded("correlation-", MAX_TRACE_HEADER_CHARS - 1),
            source: Source::Body,
            names_a_chain: false,
        },
        Row {
            case: "opaque text at the bound's maximum",
            supplied: padded("correlation-", MAX_TRACE_HEADER_CHARS),
            source: Source::HttpHeader,
            names_a_chain: false,
        },
        Row {
            case: "a chain of X-Ray's own form",
            supplied: format!("Root={SUPPLIED_ROOT};Sampled=1"),
            source: Source::Body,
            names_a_chain: true,
        },
        Row {
            case: "a chain of X-Ray's own form at the bound's maximum",
            supplied: tracing_header_of(MAX_TRACE_HEADER_CHARS),
            source: Source::HttpHeader,
            names_a_chain: true,
        },
    ]
}

/// One start carrying the row's value through the source that row names.
async fn start(emulator: &Emulator, operation: &str, request: &Value, row: &Row) -> Value {
    match row.source {
        Source::HttpHeader => {
            emulator
                .sfn_with(operation, request, &[(TRACE_HEADER, &row.supplied)])
                .await
        }
        Source::Body => {
            let mut request = request.clone();
            if let Some(object) = request.as_object_mut() {
                object.insert("traceHeader".to_string(), json!(row.supplied));
            }
            emulator.sfn(operation, &request).await
        }
    }
}

// ---------------------------------------------------------------------------
// An asynchronous run, read back through DescribeExecution
// ---------------------------------------------------------------------------

/// `DescribeExecution` reports the trace header the start was given, for every value the
/// modelled member admits and whichever source carried it — and reports the same value on
/// every read, because reading an execution changes nothing about it.
#[tokio::test]
async fn describe_execution_reports_the_trace_header_the_start_was_given() {
    let emulator = Emulator::new();
    // Tracing DISABLED: the value the start is given is the whole reason its runs have a
    // trace.
    let machine = emulator
        .given_state_machine("round-trip-standard", "STANDARD", false)
        .await;
    for (index, row) in rows().into_iter().enumerate() {
        let started = start(
            &emulator,
            "StartExecution",
            &json!({
                "stateMachineArn": machine,
                "name": format!("row-{index}"),
                "input": "{}",
            }),
            &row,
        )
        .await;
        let arn = text(&started, "executionArn");
        let described = emulator
            .sfn("DescribeExecution", &json!({ "executionArn": arn }))
            .await;
        assert_reports_a_chain(&row, "DescribeExecution", &described);
        let again = emulator
            .sfn("DescribeExecution", &json!({ "executionArn": arn }))
            .await;
        assert_eq!(
            again.get("traceHeader"),
            described.get("traceHeader"),
            "case {:?}: expected every read to report the same trace header, got {again}",
            row.case
        );
    }
}

// ---------------------------------------------------------------------------
// A synchronous run, whose own response is the whole report
// ---------------------------------------------------------------------------

/// `StartSyncExecution` reports the same value in its own response, which is the only place
/// a synchronous caller can obtain it.
#[tokio::test]
async fn a_synchronous_run_reports_the_trace_header_it_was_given() {
    let emulator = Emulator::new();
    let machine = emulator
        .given_state_machine("round-trip-express", "EXPRESS", false)
        .await;
    for (index, row) in rows().into_iter().enumerate() {
        let answered = start(
            &emulator,
            "StartSyncExecution",
            &json!({
                "stateMachineArn": machine,
                "name": format!("row-{index}"),
                "input": "{}",
            }),
            &row,
        )
        .await;
        assert_reports_a_chain(&row, "StartSyncExecution", &answered);
    }
}

// ---------------------------------------------------------------------------
// The other half of the rule: a start given nothing
// ---------------------------------------------------------------------------

/// A start given NO value for the member, in neither source, on a state machine that is not
/// tracing: the run belongs to no trace, so the optional member is absent from both reports
/// rather than naming a trace no segment belongs to.
#[tokio::test]
async fn a_run_given_no_trace_header_reports_none() {
    let emulator = Emulator::new();
    let standard = emulator
        .given_state_machine("given-none-standard", "STANDARD", false)
        .await;
    let express = emulator
        .given_state_machine("given-none-express", "EXPRESS", false)
        .await;
    let started = emulator
        .sfn(
            "StartExecution",
            &json!({ "stateMachineArn": standard, "name": "given-none", "input": "{}" }),
        )
        .await;
    let arn = text(&started, "executionArn");
    let described = emulator
        .sfn("DescribeExecution", &json!({ "executionArn": arn }))
        .await;
    let answered = emulator
        .sfn(
            "StartSyncExecution",
            &json!({ "stateMachineArn": express, "input": "{}" }),
        )
        .await;
    for (path, body) in [
        ("DescribeExecution", &described),
        ("StartSyncExecution", &answered),
    ] {
        let case = "no value in either source";
        assert_eq!(
            body.get("traceHeader"),
            None,
            "case {case:?} ({path}): a run given no trace header reports none, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// What a report must carry
// ---------------------------------------------------------------------------

/// The run reports a value inside the modelled bound that names a chain, and reports the
/// caller's own value as written where that value named one.
///
/// Which of the two a value naming NO chain gets is the rule
/// [`crate::execution_trace_header_chain`] states and pins across every form of such a value:
/// the run is correlated by the chain started for it, so what a reader takes out of the member
/// is always a trace. These rows hold the same expectation at the bound's own ends rather than
/// restating that rule.
fn assert_reports_a_chain(row: &Row, path: &str, body: &Value) {
    let case = row.case;
    let reported = body
        .get("traceHeader")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?} ({path}): expected a traceHeader, got {body}"));
    assert!(
        !reported.is_empty()
            && reported.is_ascii()
            && reported.chars().count() <= MAX_TRACE_HEADER_CHARS,
        "case {case:?} ({path}): expected a non-empty value inside the modelled TraceHeader \
         bound, got {reported:?}"
    );
    let root = field_of(reported, "Root").unwrap_or_default();
    assert!(
        is_trace_id(root),
        "case {case:?} ({path}): expected a value naming a chain of X-Ray's own form, got \
         {reported:?}"
    );
    if row.names_a_chain {
        assert_eq!(
            reported, row.supplied,
            "case {case:?} ({path}): expected the caller's own header carried as written, \
             got {reported:?}"
        );
    }
}
