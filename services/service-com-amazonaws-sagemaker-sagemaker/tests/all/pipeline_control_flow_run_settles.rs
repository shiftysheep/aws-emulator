// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for WHEN a started pipeline execution is already in its terminal
//! status: `StartPipelineExecution` followed by `DescribePipelineExecution` and
//! `ListPipelineExecutions`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets.
//!
//! The rule under test: a run is reported non-terminal only while something is still to
//! account for a step of it — a worker holding a callback token, or a runtime for step work
//! this emulator has none of. A run with neither, every step of which was performed within
//! the start call itself (a condition step's comparison over the values the definition
//! names, a fail step's message, and the steps of a branch the conditions sent control away
//! from, which were not to run at all), is already in its terminal status when the start
//! answers and reports it on the FIRST read, through the reader and through the listing
//! alike. The rows span what the rule generalises over: the outcome the conditions come to,
//! the branch control went to, the kind of step performed, and whether a parameter the start
//! assigned decides the comparison. The other side of the rule — a run that does hold work —
//! is asserted in `pipeline_run_outstanding_work`, whose fixtures this suite shares.

use serde_json::{json, Value};

use super::inference_deployment_lifecycle::{str_field, Emulator};
use super::pipeline_run_outstanding_work::{
    definition_of, described, fail_step, gate, job_step, parameter_reference, run_of, summary_of,
};

/// RULE: a run with nothing left to account for — every step of it performed within the
/// start call — is in its terminal status on the FIRST read of it, with the reason the steps
/// it performed decided, and the listing reports the same status.
#[tokio::test]
async fn a_run_with_no_work_left_is_terminal_on_its_first_read() {
    let emulator = Emulator::new();
    let shard = json!([{ "Name": "ShardCount", "Type": "Integer", "DefaultValue": 7 }]);
    let assigned = json!([{ "Name": "ShardCount", "Value": "7" }]);

    // Rows differ along the outcome the conditions come to, the branch control went to, the
    // kind of step the taken branch holds, whether the comparison reads a parameter the
    // start assigned or the definition's own default, and whether a branch the run did NOT
    // take holds work nothing here performs.
    let cases: Vec<(&str, Value, Value, Value, &str, bool)> = vec![
        (
            "literals that are not equal, both branches empty",
            json!([]),
            json!([gate("LiteralGate", json!(4), json!(5), json!([]), json!([]))]),
            json!([]),
            "Succeeded",
            false,
        ),
        (
            "literals that are equal, both branches empty",
            json!([]),
            json!([gate("LiteralGate", json!(1), json!(1), json!([]), json!([]))]),
            json!([]),
            "Succeeded",
            false,
        ),
        (
            "a parameter the start assigned decides the comparison",
            shard.clone(),
            json!([gate(
                "ShardGate",
                parameter_reference("ShardCount"),
                json!(7),
                json!([]),
                json!([]),
            )]),
            assigned,
            "Succeeded",
            false,
        ),
        (
            "a parameter left at the definition's default decides the comparison",
            shard,
            json!([gate(
                "DefaultGate",
                parameter_reference("ShardCount"),
                json!(7),
                json!([]),
                json!([]),
            )]),
            json!([]),
            "Succeeded",
            false,
        ),
        (
            "the branch control went to holds a fail step",
            json!([]),
            json!([gate(
                "FailingGate",
                json!(1),
                json!(1),
                json!([fail_step("StopHere", "the gate sent control here")]),
                json!([]),
            )]),
            json!([]),
            "Failed",
            true,
        ),
        (
            "a fail step declared beside the pipeline's own steps",
            json!([]),
            json!([fail_step("StopAtOnce", "nothing further to run")]),
            json!([]),
            "Failed",
            true,
        ),
        (
            "the branch control went AWAY from holds work nothing performs",
            json!([]),
            json!([gate(
                "SkippingGate",
                json!(4),
                json!(5),
                json!([job_step("NeverReached")]),
                json!([]),
            )]),
            json!([]),
            "Succeeded",
            false,
        ),
    ];

    for (index, (case, parameters, steps, assignments, expected, says_why)) in
        cases.into_iter().enumerate()
    {
        let name = format!("settled{index}");
        let definition = definition_of(parameters, steps);
        let arn = run_of(&emulator, &name, &definition, assignments).await;

        // The FIRST read of the run: nothing was waited for, because nothing is pending
        // behind the status.
        let first = described(&emulator, &arn).await;
        assert_eq!(
            str_field(&first, "PipelineExecutionStatus"),
            expected,
            "case {case:?}: expected {expected} on the first read, got {first}"
        );
        let reason = first
            .get("FailureReason")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            !reason.is_empty(),
            says_why,
            "case {case:?}: a run that did not succeed says why and one that succeeded \
             reports no reason, got {first}"
        );

        // A read changes nothing a later caller sees: the record is the same again.
        let again = described(&emulator, &arn).await;
        assert_eq!(
            again, first,
            "case {case:?}: the terminal record is stable across reads, got {again}"
        );

        // And the listing reports the run exactly as the reader does.
        let summary = summary_of(&emulator, &name, &arn).await;
        assert_eq!(
            str_field(&summary, "PipelineExecutionStatus"),
            expected,
            "case {case:?}: the listing reports the status the reader does, got {summary}"
        );
    }
}
