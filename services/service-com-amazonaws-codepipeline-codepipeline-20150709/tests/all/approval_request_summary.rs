// SPDX-License-Identifier: CC0-1.0

//! WHOSE statement an action's `summary` is, over the wire the service speaks
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: the message a MANUAL APPROVAL publishes while it waits is the
//! action's own — `ActionExecution$summary` is "a summary of the run of the action"
//! (`smithy_query query="shape" shape="ActionExecution"`), and for an approval waiting to
//! be answered that is the `CustomData` its declaration carries, the message its reviewer
//! sees — whereas `ActionExecutionResult$externalExecutionSummary` is "the action
//! provider's summary for the action execution"
//! (`smithy_query query="shape" shape="ActionExecutionResult"`), which nothing has yet
//! published for a request nobody has answered. So the two projections of one run report
//! two different things: the state reports the request's message, and the execution detail
//! states no result at all until a run reports one — and once the approval IS answered, the
//! reviewer's own summary is what both report.
//!
//! The rows differ along what the rule generalises over: the `ApprovalStatus` the request
//! was answered with (`Approved`, `Rejected`) and the summary that answer carried, each run
//! read through both `GetPipelineState` and `ListActionExecutions` before and after it was
//! answered.
//!
//! The harness is `tests/all/execution_engine.rs`'s, so the approval is reached by the
//! execution plane's own steps and every assertion goes through the router.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::execution_engine::{
    action_detail, artifact_bucket, creation_run, declaration, latest_execution, source_stage,
    Emulator, WAIT,
};

/// The bucket the source object lives in.
const SOURCE_BUCKET: &str = "approval-summary-source";

/// The key of that object.
const SOURCE_KEY: &str = "source.zip";

/// The output artifact the source action produces.
const ARTIFACT: &str = "Bundle";

/// The stage holding the approval, and the approval's name.
const GATE_STAGE: &str = "Hold";
/// See [`GATE_STAGE`].
const GATE_ACTION: &str = "Signoff";

/// The approval's own `CustomData` — the message its reviewer sees — which is what the
/// waiting action reports as its summary.
const CUSTOM_DATA: &str = "Approve the release candidate";

/// The stages each row's pipeline declares: a source stage and the approval that holds the
/// run at its reviewer.
fn stages() -> Value {
    json!([
        source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
        {
            "name": GATE_STAGE,
            "actions": [{
                "name": GATE_ACTION,
                "actionTypeId": {
                    "category": "Approval", "owner": "AWS", "provider": "Manual", "version": "1"
                },
                "configuration": {"CustomData": CUSTOM_DATA},
            }],
        },
    ])
}

/// Poll `GetPipelineState` until the approval of `pipeline` is waiting, answering the
/// token it published.
///
/// The wait is for that CONDITION — the approval the execution plane's own steps reach —
/// rather than for a span of the clock.
async fn waiting_token(emulator: &Emulator, case: &str, pipeline: &str) -> String {
    let deadline = Instant::now() + WAIT;
    loop {
        let reported = latest_execution(emulator, pipeline, GATE_ACTION).await;
        if reported["status"] == json!("InProgress") {
            if let Some(token) = reported["token"].as_str() {
                return token.to_string();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the approval never reached its reviewer within {WAIT:?}, last was \
             {reported}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// RULE: a waiting approval reports its request's message as the action's summary and
/// states no execution result, and an ANSWERED one reports the reviewer's own summary in
/// both projections.
#[tokio::test]
async fn an_approvals_summary_is_its_request_until_a_reviewer_answers_it() {
    let emulator = Emulator::new();
    emulator.bucket(SOURCE_BUCKET).await;
    emulator
        .put_object(SOURCE_BUCKET, SOURCE_KEY, b"the source bytes")
        .await;

    /// One row: how the reviewer answered, and the summary that answer carries.
    struct Row {
        case: &'static str,
        pipeline: &'static str,
        status: &'static str,
        summary: &'static str,
    }

    let rows = [
        Row {
            case: "an approval the reviewer approved",
            pipeline: "approval-summary-approved",
            status: "Approved",
            summary: "shipping it",
        },
        Row {
            case: "an approval the reviewer rejected",
            pipeline: "approval-summary-rejected",
            status: "Rejected",
            summary: "not this candidate",
        },
    ];

    for row in rows {
        emulator.bucket(&artifact_bucket(row.pipeline)).await;
        emulator
            .ok("CreatePipeline", &declaration(row.pipeline, stages(), None))
            .await;
        let execution = creation_run(&emulator, row.pipeline).await;
        let token = waiting_token(&emulator, row.case, row.pipeline).await;

        // WAITING: the state reports the request's own message, and the detail states no
        // result, because nothing has performed the approval yet.
        let reported = latest_execution(&emulator, row.pipeline, GATE_ACTION).await;
        assert_eq!(
            reported["summary"],
            json!(CUSTOM_DATA),
            "case {:?}: a waiting approval reports the message its reviewer sees, got \
             {reported}",
            row.case
        );
        let detail = action_detail(&emulator, row.pipeline, &execution, GATE_ACTION).await;
        assert_eq!(
            (
                detail["output"]["executionResult"].clone(),
                detail["output"]["outputArtifacts"].clone(),
                detail["output"]["outputVariables"].clone(),
            ),
            (Value::Null, json!([]), json!({})),
            "case {:?}: nothing has performed the approval, so its record states no result \
             beside its two empty collections, got {detail}",
            row.case
        );

        // ANSWERED: the reviewer's own summary is what the run reported, so both
        // projections carry it — the detail as the provider's summary for the run.
        emulator
            .ok(
                "PutApprovalResult",
                &json!({
                    "pipelineName": row.pipeline,
                    "stageName": GATE_STAGE,
                    "actionName": GATE_ACTION,
                    "token": token,
                    "result": {"summary": row.summary, "status": row.status},
                }),
            )
            .await;
        let answered = latest_execution(&emulator, row.pipeline, GATE_ACTION).await;
        let detail = action_detail(&emulator, row.pipeline, &execution, GATE_ACTION).await;
        assert_eq!(
            (
                answered["summary"].clone(),
                detail["output"]["executionResult"]["externalExecutionSummary"].clone(),
            ),
            (json!(row.summary), json!(row.summary)),
            "case {:?}: an answered approval reports the reviewer's summary in both \
             projections, got {answered} and {detail}",
            row.case
        );
    }
}
