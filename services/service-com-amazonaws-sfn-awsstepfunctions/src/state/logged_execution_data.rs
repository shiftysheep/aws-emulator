// SPDX-License-Identifier: CC0-1.0

//! Whether a state machine has execution DATA included in what it LOGS, which is the one
//! thing its `loggingConfiguration` decides about that data — and WHAT of a delivered
//! record that decision takes out.
//!
//! "Determines whether execution data is included in your log. When set to false, data is
//! excluded": the documents an execution was handed and produced travel to the log group
//! with the records of that execution exactly where this member asks for them, and the
//! delivery drops them from a vended event's detail where it does not
//! ([`super::observability`]). What the service WRITES about an execution — the history it
//! answers, and the cause it generates for a failed run-a-job child, which is that child's
//! own execution report — is not a log, so this member decides nothing about THOSE: it
//! decides what reaches the GROUP, and one delivery of a record is where it is applied.
//!
//! A record carries the execution's data in two places, and [`redact`] takes both out of a
//! delivery that excludes it:
//!
//! * the detail members that are themselves a payload ([`PAYLOAD_DETAIL_MEMBERS`]) — the
//!   document a step was handed or produced, the request a task's payload template built,
//!   and the `*Details` member that says whether that document was truncated, which says
//!   nothing once the document itself is not delivered;
//! * the data members INSIDE a `cause` the service generated as an execution's own report
//!   ([`REPORTED_DATA_MEMBERS`]): the cause of a failed run-a-job child is that child's
//!   `DescribeExecution` document, so the payload it carries is the same execution data
//!   under other member names, and a delivery that excludes data would otherwise carry the
//!   whole of a child's input into the group. Everything else that document reports — the
//!   child's identity, the dates it ran between, its status and the error and cause it
//!   ended on — is the OUTCOME rather than the payload, so it is delivered either way, as
//!   the `error` beside it and every other non-payload member of the detail is.
//!
//! A state machine that configures no logging at all includes no execution data, which
//! is the member's own default.

use ::serde_json::{Map, Value};

use super::LoggingConfiguration;

/// Whether `configuration` — a state machine's `loggingConfiguration`, and `None` for a
/// state machine that configures no logging — asks for execution data to be included in
/// what that state machine logs.
pub fn logged_execution_data(configuration: Option<&LoggingConfiguration>) -> bool {
    configuration.is_some_and(|configuration| configuration.include_execution_data)
}

/// The members of a vended event's `details` that carry the execution's own PAYLOAD.
///
/// The data is the document a step was handed or produced — the input, the output, and the
/// request a task's payload template built — together with the `*Details` member that
/// states whether that document was truncated, which the event carries only for the members
/// the model gives one. Everything else an event reports (the state it happened in, the
/// work it named, the error and the cause of a failure) is the TRANSITION rather than the
/// payload, so a configuration that excludes execution data still delivers it.
pub const PAYLOAD_DETAIL_MEMBERS: &[&str] = &[
    "input",
    "inputDetails",
    "output",
    "outputDetails",
    "parameters",
];

/// The members of an execution REPORT that carry that execution's own payload.
///
/// A `cause` the service generates for a failed run-a-job child is the child's own
/// execution report, written in the convention a task's result is read in, so the payload
/// in it sits under the report's member names: the documents the child was handed and
/// produced, each beside the member that says whether that document was included. They are
/// the data members of `DescribeExecution`'s own output
/// (`smithy_query(query="operation",operation="DescribeExecution")`: `input` with
/// `inputDetails`, `output` with `outputDetails`), and the rest of that output — the ARNs,
/// the name, the status, the dates and the error and cause the child ended on — is what it
/// ENDED as rather than what it carried.
pub const REPORTED_DATA_MEMBERS: &[&str] = &["Input", "InputDetails", "Output", "OutputDetails"];

/// The member of a vended event's `details` that carries why a step failed, which is a
/// generated execution report for a failed run-a-job child and a sentence for every other
/// failure.
const CAUSE_MEMBER: &str = "cause";

/// Take the execution data out of `details`, the detail object of ONE record being
/// delivered to a log group whose configuration excludes it.
///
/// Called only for such a delivery: a configuration that includes the data delivers the
/// detail as the history holds it.
pub fn redact(details: &mut Map<String, Value>) {
    for member in PAYLOAD_DETAIL_MEMBERS {
        details.remove(*member);
    }
    let redacted = details
        .get(CAUSE_MEMBER)
        .and_then(Value::as_str)
        .and_then(redacted_report);
    if let Some(redacted) = redacted {
        details.insert(CAUSE_MEMBER.to_string(), Value::String(redacted));
    }
}

/// `cause` with the data members of the execution report it holds taken out, and `None`
/// for a cause that is not such a report or carries none of them — which is delivered
/// exactly as the record holds it.
///
/// A cause the service generated from an execution's report is the JSON text of that
/// document ([`REPORTED_DATA_MEMBERS`]); a cause a definition's `Fail` state worded, or
/// this service worded around a diagnosis, is a sentence, and a sentence carries no member
/// to take out.
fn redacted_report(cause: &str) -> Option<String> {
    let Ok(Value::Object(mut reported)) = ::serde_json::from_str::<Value>(cause) else {
        return None;
    };
    let mut excluded = false;
    for member in REPORTED_DATA_MEMBERS {
        excluded |= reported.remove(*member).is_some();
    }
    excluded.then(|| Value::Object(reported).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::json;

    /// The detail object of one delivered record, as the emitter builds it.
    fn details(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    /// RULE: a delivery that excludes execution data carries no payload member of the
    /// record's detail, and everything else of it unchanged.
    #[test]
    fn a_redacted_detail_keeps_everything_that_is_not_a_payload() {
        // One row per detail shape an event type produces, spanning the payload members
        // the model gives an event ([`PAYLOAD_DETAIL_MEMBERS`]) and the non-payload
        // members delivered beside them.
        let rows: &[(&str, Value, Value)] = &[
            (
                "a state's entry",
                json!({ "name": "Note", "input": "{\"secret\":1}", "inputDetails": { "truncated": false } }),
                json!({ "name": "Note" }),
            ),
            (
                "a state's exit",
                json!({
                    "name": "Note",
                    "output": "{\"secret\":1}",
                    "outputDetails": { "truncated": false },
                    "assignedVariables": { "held": "1" },
                }),
                json!({ "name": "Note", "assignedVariables": { "held": "1" } }),
            ),
            (
                "a task's schedule, whose request is its parameters",
                json!({
                    "resourceType": "states",
                    "resource": "startExecution.sync:2",
                    "parameters": "{\"Input\":{\"secret\":1}}",
                    "region": "us-east-1",
                }),
                json!({
                    "resourceType": "states",
                    "resource": "startExecution.sync:2",
                    "region": "us-east-1",
                }),
            ),
            (
                "a failure worded as a sentence",
                json!({ "error": "Boom", "cause": "the run failed on purpose" }),
                json!({ "error": "Boom", "cause": "the run failed on purpose" }),
            ),
            (
                "an event with no payload at all",
                json!({ "redriveCount": 1 }),
                json!({ "redriveCount": 1 }),
            ),
        ];
        for (case, delivered, expected) in rows {
            let mut delivered = details(delivered.clone());
            redact(&mut delivered);
            assert_eq!(
                Value::Object(delivered.clone()),
                *expected,
                "case {case:?}: expected {expected}, got {}",
                Value::Object(delivered)
            );
        }
    }

    /// RULE: the generated cause of a failed run-a-job child is that child's own execution
    /// report, so a delivery that excludes execution data carries it without the report's
    /// data members and with everything the child ENDED as still in it.
    #[test]
    fn a_redacted_cause_drops_the_reports_data_and_keeps_its_outcome() {
        // One row per way a child's report can end: failed with an input alone, failed
        // with both documents, and a report carrying neither.
        let rows: &[(&str, Value, Value)] = &[
            (
                "a child that failed over an input",
                json!({
                    "ExecutionArn": "arn:aws:states:us-east-1:000000000000:execution:child:one",
                    "StateMachineArn": "arn:aws:states:us-east-1:000000000000:stateMachine:child",
                    "Name": "one",
                    "Status": "FAILED",
                    "StartDate": "2026-01-02T03:04:05.000Z",
                    "StopDate": "2026-01-02T03:04:06.000Z",
                    "Input": "{\"marker\":\"secret\"}",
                    "InputDetails": { "Included": true },
                    "Error": "ChildBoom",
                    "Cause": "the child failed on purpose",
                    "RedriveCount": 0,
                    "RedriveStatus": "REDRIVABLE",
                }),
                json!({
                    "ExecutionArn": "arn:aws:states:us-east-1:000000000000:execution:child:one",
                    "StateMachineArn": "arn:aws:states:us-east-1:000000000000:stateMachine:child",
                    "Name": "one",
                    "Status": "FAILED",
                    "StartDate": "2026-01-02T03:04:05.000Z",
                    "StopDate": "2026-01-02T03:04:06.000Z",
                    "Error": "ChildBoom",
                    "Cause": "the child failed on purpose",
                    "RedriveCount": 0,
                    "RedriveStatus": "REDRIVABLE",
                }),
            ),
            (
                "a report carrying both documents",
                json!({
                    "Status": "FAILED",
                    "Input": "{\"marker\":\"secret\"}",
                    "InputDetails": { "Included": true },
                    "Output": "{\"marker\":\"secret\"}",
                    "OutputDetails": { "Included": true },
                }),
                json!({ "Status": "FAILED" }),
            ),
            (
                "a report carrying neither",
                json!({ "Status": "TIMED_OUT", "Error": "States.Timeout" }),
                json!({ "Status": "TIMED_OUT", "Error": "States.Timeout" }),
            ),
        ];
        for (case, reported, expected) in rows {
            let mut delivered = details(json!({
                "resourceType": "states",
                "resource": "startExecution.sync:2",
                "error": "States.TaskFailed",
                "cause": reported.to_string(),
            }));
            redact(&mut delivered);
            let carried = delivered
                .get(CAUSE_MEMBER)
                .and_then(Value::as_str)
                .unwrap_or_default();
            let carried: Value = ::serde_json::from_str(carried).unwrap_or_else(|error| {
                panic!("case {case:?}: the delivered cause stays a JSON document, got {error}")
            });
            assert_eq!(
                carried, *expected,
                "case {case:?}: expected {expected}, got {carried}"
            );
            assert_eq!(
                delivered.get("error").and_then(Value::as_str),
                Some("States.TaskFailed"),
                "case {case:?}: the error name is no payload, got {delivered:?}"
            );
        }
    }

    /// RULE: a state machine includes execution data in its log only where its
    /// `loggingConfiguration` asks for it, and one that configures no logging includes
    /// none.
    #[test]
    fn only_a_configuration_that_asks_for_the_data_includes_it() {
        let configured = |include_execution_data: bool| crate::ops::types::LoggingConfiguration {
            level: Some(super::super::LOG_LEVEL_OFF.to_string()),
            include_execution_data,
            destinations: None,
        };
        let rows: &[(&str, Option<LoggingConfiguration>, bool)] = &[
            ("a configuration that asks for it", Some(configured(true)), true),
            ("a configuration that excludes it", Some(configured(false)), false),
            ("no logging configuration at all", None, false),
        ];
        for (case, configuration, expected) in rows {
            let included = logged_execution_data(configuration.as_ref());
            assert_eq!(
                included, *expected,
                "case {case:?}: expected included={expected}, got {included}"
            );
        }
    }
}
