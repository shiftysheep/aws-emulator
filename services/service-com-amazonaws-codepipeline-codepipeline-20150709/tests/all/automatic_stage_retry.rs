// SPDX-License-Identifier: CC0-1.0

//! What a stage whose declaration asks for a failure to be RETRIED does with one — end to
//! end over the wire each service speaks, with Amazon S3 mounted beside CodePipeline so the
//! run really sources its artifact.
//!
//! RULE: `StageDeclaration$onFailure` carries a `FailureConditions` whose `result` says what
//! the stage does with a failure and whose `retryConfiguration` says which actions a `RETRY`
//! re-runs (`StageRetryMode` `FAILED_ACTIONS`, `ALL_ACTIONS`). So a failed action of a stage
//! declaring `RETRY` does not end the run: the SERVICE re-runs the actions that mode names,
//! the stage goes on running, and `GetPipelineState` reports that attempt as the service's
//! own (`RetryStageMetadata` `autoStageRetryAttempt` with `latestRetryTrigger`
//! `AutomatedStageRetry`). ONE such attempt per run of the stage: while it is in flight the
//! stage holds no failed action, so `RetryStageExecution` is refused as not retryable and the
//! caller's own attempt count is untouched, and a re-run that fails again IS the stage's
//! outcome — which is then a caller's to retry, reported as `manualStageRetryAttempt` with
//! `latestRetryTrigger` `ManualStageRetry`.
//!
//! The rows differ along what the rule generalises over: WHICH mode the stage declares, how
//! many actions it holds and how many of them fail, and what a stage that declares another
//! `Result` (or none at all) does with the same failure.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_codepipeline_codepipeline_20150709::state::{
    stage_not_retryable_message, RETRY_TRIGGER_AUTOMATED, RETRY_TRIGGER_MANUAL,
};

use crate::execution_engine::{artifact_bucket, creation_run, declaration, source_stage, Emulator, WAIT};

/// How often a wait looks again.
const LOOK: Duration = Duration::from_millis(25);

/// The bucket the source object lives in.
const SOURCE_BUCKET: &str = "auto-retry-source";

/// The source object's key.
const SOURCE_KEY: &str = "drop.zip";

/// The artifact the source action produces.
const ARTIFACT: &str = "Bundle";

/// The stage whose failure each row drives.
const REVIEW: &str = "Review";

/// The approval action each row rejects.
const REJECTED: &str = "Risky";

/// The sibling approval action a two-action row approves.
const APPROVED: &str = "Safe";

/// One manual-approval action: it holds its run order until `PutApprovalResult` answers the
/// token it publishes, so a row decides its outcome and nothing else does.
fn approval(name: &str) -> Value {
    json!({
        "name": name,
        "actionTypeId": {
            "category": "Approval", "owner": "AWS", "provider": "Manual", "version": "1",
        },
    })
}

/// The review stage: `actions` at one run order, with the `onFailure` the row declares.
fn review_stage(actions: Vec<Value>, on_failure: Option<Value>) -> Value {
    let mut stage = json!({"name": REVIEW, "actions": actions});
    if let Some(declared) = on_failure {
        stage["onFailure"] = declared;
    }
    stage
}

/// An `onFailure` stating `result`, with the `retryConfiguration` `retry_mode` names.
fn on_failure(result: &str, retry_mode: Option<&str>) -> Value {
    let mut declared = json!({"result": result});
    if let Some(mode) = retry_mode {
        declared["retryConfiguration"] = json!({"retryMode": mode});
    }
    declared
}

/// Create the pipeline `name` — an S3 source stage and the review stage — and answer the id
/// of the run its creation started.
async fn pipeline_with(emulator: &Emulator, name: &str, review: Value) -> String {
    emulator.bucket(SOURCE_BUCKET).await;
    emulator.bucket(&artifact_bucket(name)).await;
    emulator.put_object(SOURCE_BUCKET, SOURCE_KEY, b"drop").await;
    emulator
        .ok(
            "CreatePipeline",
            &declaration(
                name,
                json!([source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT), review]),
                None,
            ),
        )
        .await;
    creation_run(emulator, name).await
}

/// What `GetPipelineState` reports for the review stage right now.
async fn review_state(emulator: &Emulator, pipeline: &str) -> Value {
    let state = emulator
        .ok("GetPipelineState", &json!({"name": pipeline}))
        .await;
    state["stageStates"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|stage| stage["stageName"] == json!(REVIEW))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The approval token each action of the review stage is waiting on right now, by action
/// name — empty for an action that is not waiting on one.
fn open_tokens(stage: &Value) -> BTreeMap<String, String> {
    stage["actionStates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|action| {
            let latest = &action["latestExecution"];
            (latest["status"] == json!("InProgress")).then_some((
                action["actionName"].as_str()?.to_string(),
                latest["token"].as_str()?.to_string(),
            ))
        })
        .collect()
}

/// Poll until every action in `wanted` waits on a token that is not in `spent`, answering
/// the tokens they are waiting on.
async fn fresh_tokens(
    emulator: &Emulator,
    pipeline: &str,
    wanted: &[&str],
    spent: &BTreeMap<String, String>,
    case: &str,
) -> BTreeMap<String, String> {
    let deadline = Instant::now() + WAIT;
    loop {
        let stage = review_state(emulator, pipeline).await;
        let open = open_tokens(&stage);
        let all_fresh = wanted.iter().all(|name| {
            open.get(*name)
                .is_some_and(|token| spent.get(*name) != Some(token))
        });
        if all_fresh {
            return open;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {wanted:?} never waited on a fresh approval within {WAIT:?}, last \
             {stage}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Answer one action's approval, with the decision `status` names.
async fn answer(emulator: &Emulator, pipeline: &str, action: &str, token: &str, status: &str) {
    emulator
        .ok(
            "PutApprovalResult",
            &json!({
                "pipelineName": pipeline,
                "stageName": REVIEW,
                "actionName": action,
                "token": token,
                "result": {"summary": "decided", "status": status},
            }),
        )
        .await;
}

/// Poll until the review stage reports `status`.
async fn wait_for_stage(emulator: &Emulator, pipeline: &str, status: &str, case: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let stage = review_state(emulator, pipeline).await;
        if stage["latestExecution"]["status"] == json!(status) {
            return stage;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the review stage never reported {status:?} within {WAIT:?}, last \
             {stage}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// One row of the automatic-retry table: the case, the `StageRetryMode` the stage declares
/// (`None` for a `RETRY` stating none), the approval actions the stage holds, and the ones
/// the service's own attempt opens again.
type RetryRow = (&'static str, Option<&'static str>, Vec<&'static str>, Vec<&'static str>);

/// RULE (above): a stage declaring `RETRY` re-runs the actions its mode names once, by
/// itself, and reports that attempt as its own.
#[tokio::test]
async fn a_stage_declaring_retry_reruns_its_failed_actions_once() {
    // (case, the mode the stage declares, the actions it holds, the actions the re-run
    // opens again)
    let rows: [RetryRow; 4] = [
        (
            "FAILED_ACTIONS beside an approved sibling",
            Some("FAILED_ACTIONS"),
            vec![REJECTED, APPROVED],
            vec![REJECTED],
        ),
        (
            "ALL_ACTIONS beside an approved sibling",
            Some("ALL_ACTIONS"),
            vec![REJECTED, APPROVED],
            vec![REJECTED, APPROVED],
        ),
        (
            "FAILED_ACTIONS on the only action of the stage",
            Some("FAILED_ACTIONS"),
            vec![REJECTED],
            vec![REJECTED],
        ),
        (
            "a RETRY stating no mode re-runs the failed actions",
            None,
            vec![REJECTED, APPROVED],
            vec![REJECTED],
        ),
    ];

    for (index, (case, mode, declared, rerun)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("auto-retry-{index}");
        let actions = declared.iter().map(|name| approval(name)).collect();
        let execution = pipeline_with(
            &emulator,
            &pipeline,
            review_stage(actions, Some(on_failure("RETRY", mode))),
        )
        .await;

        // The first attempt: every declared approval waits on its own token, the sibling is
        // approved and the risky one rejected.
        let first = fresh_tokens(&emulator, &pipeline, &declared, &BTreeMap::new(), case).await;
        for name in &declared {
            let decision = match *name == REJECTED {
                true => "Rejected",
                false => "Approved",
            };
            answer(&emulator, &pipeline, name, &first[*name], decision).await;
        }

        // The service re-runs the actions the mode names, on FRESH tokens, and the stage is
        // running rather than failed.
        let open = fresh_tokens(&emulator, &pipeline, &rerun, &first, case).await;
        let stage = review_state(&emulator, &pipeline).await;
        assert_eq!(
            stage["latestExecution"]["status"],
            json!("InProgress"),
            "case {case:?}: the stage goes on running through its own retry, got {stage}"
        );
        assert_eq!(
            stage["retryStageMetadata"],
            json!({
                "autoStageRetryAttempt": 1,
                "latestRetryTrigger": RETRY_TRIGGER_AUTOMATED,
            }),
            "case {case:?}: the stage reports the service's own attempt, got {stage}"
        );
        // Only the actions the mode names are open again: an approved sibling a
        // `FAILED_ACTIONS` retry leaves alone stays settled.
        let settled: Vec<&str> = declared
            .iter()
            .copied()
            .filter(|name| !rerun.contains(name))
            .collect();
        for name in settled {
            assert!(
                !open.contains_key(name),
                "case {case:?}: {name} is not re-run by a {mode:?} retry, got {open:?}"
            );
        }

        // While the service's attempt is in flight the stage holds no failed action, so a
        // caller's retry is refused — and nothing of the metadata moves.
        let (status, answer_body) = emulator
            .cp(
                "RetryStageExecution",
                &json!({
                    "pipelineName": pipeline,
                    "stageName": REVIEW,
                    "pipelineExecutionId": execution,
                    "retryMode": "FAILED_ACTIONS",
                }),
            )
            .await;
        let code = answer_body["__type"]
            .as_str()
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            (
                status,
                code.as_str(),
                answer_body["message"].as_str().unwrap_or_default(),
            ),
            (
                400,
                "StageNotRetryableException",
                stage_not_retryable_message(&pipeline, REVIEW, &execution).as_str(),
            ),
            "case {case:?}: a retry during the service's own attempt is refused, got {status} \
             with {answer_body}"
        );
        let during = review_state(&emulator, &pipeline).await;
        assert_eq!(
            during["retryStageMetadata"],
            json!({
                "autoStageRetryAttempt": 1,
                "latestRetryTrigger": RETRY_TRIGGER_AUTOMATED,
            }),
            "case {case:?}: the refused retry counts no attempt of its own, got {during}"
        );

        // The re-run fails too: ONE automatic attempt per run of the stage, so this is the
        // stage's outcome.
        for name in &rerun {
            let decision = match *name == REJECTED {
                true => "Rejected",
                false => "Approved",
            };
            answer(&emulator, &pipeline, name, &open[*name], decision).await;
        }
        let failed = wait_for_stage(&emulator, &pipeline, "Failed", case).await;
        assert_eq!(
            failed["retryStageMetadata"],
            json!({
                "autoStageRetryAttempt": 1,
                "latestRetryTrigger": RETRY_TRIGGER_AUTOMATED,
            }),
            "case {case:?}: the spent attempt stays the service's own, got {failed}"
        );

        // Now the caller's own retry is admitted, and it is counted as the caller's.
        emulator
            .ok(
                "RetryStageExecution",
                &json!({
                    "pipelineName": pipeline,
                    "stageName": REVIEW,
                    "pipelineExecutionId": execution,
                    "retryMode": "FAILED_ACTIONS",
                }),
            )
            .await;
        let manual = fresh_tokens(&emulator, &pipeline, &[REJECTED], &open, case).await;
        let retried = review_state(&emulator, &pipeline).await;
        assert_eq!(
            retried["retryStageMetadata"],
            json!({
                "autoStageRetryAttempt": 1,
                "manualStageRetryAttempt": 1,
                "latestRetryTrigger": RETRY_TRIGGER_MANUAL,
            }),
            "case {case:?}: the caller's attempt is reported beside the service's, got {retried}"
        );

        // Approved this time, the stage succeeds — so the retried action really ran again.
        answer(&emulator, &pipeline, REJECTED, &manual[REJECTED], "Approved").await;
        wait_for_stage(&emulator, &pipeline, "Succeeded", case).await;
    }
}

/// RULE (above): a stage that does NOT declare a `RETRY` result keeps the failure as its
/// outcome — nothing is re-run and no attempt of the service's is reported.
#[tokio::test]
async fn a_stage_declaring_no_retry_keeps_the_failure() {
    // (case, the `onFailure` the stage declares)
    let rows: [(&str, Option<Value>); 4] = [
        ("no onFailure at all", None),
        ("result FAIL", Some(on_failure("FAIL", None))),
        (
            "result FAIL beside a retry configuration",
            Some(on_failure("FAIL", Some("FAILED_ACTIONS"))),
        ),
        (
            "a retry configuration with no result",
            Some(json!({"retryConfiguration": {"retryMode": "FAILED_ACTIONS"}})),
        ),
    ];

    for (index, (case, declared)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("no-auto-retry-{index}");
        pipeline_with(
            &emulator,
            &pipeline,
            review_stage(vec![approval(REJECTED)], declared),
        )
        .await;

        let first = fresh_tokens(&emulator, &pipeline, &[REJECTED], &BTreeMap::new(), case).await;
        answer(&emulator, &pipeline, REJECTED, &first[REJECTED], "Rejected").await;

        let failed = wait_for_stage(&emulator, &pipeline, "Failed", case).await;
        assert!(
            failed["retryStageMetadata"].is_null(),
            "case {case:?}: a stage nothing retried reports no retry metadata, got {failed}"
        );
        assert!(
            open_tokens(&failed).is_empty(),
            "case {case:?}: nothing is re-run, got {failed}"
        );
    }
}
