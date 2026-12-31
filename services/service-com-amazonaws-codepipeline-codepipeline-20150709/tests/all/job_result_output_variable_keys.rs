// SPDX-License-Identifier: CC0-1.0

//! The constraint `OutputVariablesMap`'s KEY shape declares, as a job worker's report is
//! held to it — end to end over the wire the service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! RULE: a constraint a map's KEY shape declares is a requirement of every entry's key, so a
//! report carrying a key outside `OutputVariablesKey`'s expression is refused with
//! `ValidationException` stating that key shape's constraint set at the map MEMBER's own
//! path — no key of the caller's quoted back, one clause however many keys broke it — and
//! the refusal is decided on the request alone: nothing of the job it names is read, so the
//! job stays exactly as it stood and a later report with admitted keys is accepted and
//! published as the action's `outputVariables`.
//!
//! The rows differ along what the rule generalises over: WHERE the offending character sits
//! in the key, which character it is, how many keys the map carries and how many of them
//! break the expression.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_codepipeline_codepipeline_20150709::state::map_key_constraints::{
    map_key_clause, OUTPUT_VARIABLES_KEY_PATTERN, OUTPUT_VARIABLES_MEMBER,
};

use crate::pipeline_lifecycle::{Emulator, ROLE_ARN};

/// How long a wait for a step the clock owes looks for it before reporting what it saw.
const WAIT: Duration = Duration::from_secs(20);

/// How often such a wait looks again.
const LOOK: Duration = Duration::from_millis(25);

/// The custom action type the fixture pipeline's source action declares. Its work is
/// performed by a job worker of this account, which is what gives the suite a job to report
/// for without any other service being mounted.
const CATEGORY: &str = "Source";
/// See [`CATEGORY`].
const PROVIDER: &str = "KeyWorker";

/// The pipeline every row reports a job of.
const PIPELINE: &str = "variable-keys";

/// The worker-driven action whose job the rows report for.
const ACTION: &str = "Fetch";

/// The action type the worker polls for.
fn action_type() -> Value {
    json!({"category": CATEGORY, "owner": "Custom", "provider": PROVIDER, "version": "1"})
}

/// The expression the refusal quotes for the key shape: as the service publishes it — the
/// expression the model's whole-value pair encloses
/// (`smithy_query(query="shape", shape="OutputVariablesKey")`: `^[A-Za-z0-9@\-_]+$`).
const PUBLISHED_KEY_PATTERN: &str = r"[A-Za-z0-9@\-_]+";

/// An emulator holding the fixture pipeline, with a claimed job of its worker-driven
/// action: the `(emulator, job id)` every row reports against.
async fn emulator_with_a_claimed_job() -> (Emulator, String) {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateCustomActionType",
            &json!({
                "category": CATEGORY,
                "provider": PROVIDER,
                "version": "1",
                "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 1},
            }),
        )
        .await;
    emulator
        .ok(
            "CreatePipeline",
            &json!({"pipeline": {
                "name": PIPELINE,
                "roleArn": ROLE_ARN,
                "artifactStore": {"type": "S3", "location": "variable-keys-artifacts"},
                "stages": [
                    {"name": "Source", "actions": [{
                        "name": ACTION,
                        "actionTypeId": action_type(),
                        "namespace": "SourceVariables",
                    }]},
                    {"name": "Gate", "actions": [{
                        "name": "Approve",
                        "actionTypeId": {
                            "category": "Approval",
                            "owner": "AWS",
                            "provider": "Manual",
                            "version": "1",
                        },
                    }]},
                ],
            }}),
        )
        .await;
    let deadline = Instant::now() + WAIT;
    loop {
        let polled = emulator
            .ok(
                "PollForJobs",
                &json!({"actionTypeId": action_type(), "maxBatchSize": 10}),
            )
            .await;
        if let Some(job) = polled["jobs"].as_array().and_then(|jobs| jobs.first()) {
            let id = job["id"].as_str().expect("a job carries its id").to_string();
            let nonce = job["nonce"]
                .as_str()
                .expect("a polled job carries the nonce that claims it")
                .to_string();
            emulator
                .ok("AcknowledgeJob", &json!({"jobId": id, "nonce": nonce}))
                .await;
            return (emulator, id);
        }
        assert!(
            Instant::now() < deadline,
            "no job of {ACTION} was served within {WAIT:?}, last {polled}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// What `GetPipelineState` reports for the worker-driven action right now.
async fn action_status(emulator: &Emulator) -> String {
    let state = emulator
        .ok("GetPipelineState", &json!({"name": PIPELINE}))
        .await;
    state["stageStates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|stage| stage["actionStates"].as_array())
        .flatten()
        .find(|action| action["actionName"] == json!(ACTION))
        .and_then(|action| action["latestExecution"]["status"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// RULE (above): a key the key shape's expression does not admit is refused, the job is left
/// as it stood, and a report whose keys the expression admits is then accepted and published.
#[tokio::test]
async fn an_output_variable_key_outside_the_key_shapes_expression_is_refused() {
    let (emulator, job_id) = emulator_with_a_claimed_job().await;

    let expected = format!(
        "1 validation error detected: {}",
        map_key_clause(
            OUTPUT_VARIABLES_MEMBER,
            &format!("Member must satisfy regular expression pattern: {PUBLISHED_KEY_PATTERN}"),
        )
    );

    // The rows differ along where the offending character sits, which one it is, and how
    // many of the map's keys break the expression.
    let rows: [(&str, Value); 7] = [
        ("a space inside the key", json!({"build id": "blue"})),
        ("a space before it", json!({" buildid": "blue"})),
        ("a space after it", json!({"buildid ": "blue"})),
        ("a dot, which the class does not hold", json!({"build.id": "blue"})),
        ("a key carrying no characters at all", json!({"": "blue"})),
        (
            "one key of several outside the expression",
            json!({"ok": "blue", "not ok": "green", "fine": "red"}),
        ),
        (
            "every key outside the expression",
            json!({"a b": "blue", "c d": "green"}),
        ),
    ];

    for (case, variables) in rows {
        let (status, code, message) = emulator
            .refusal(
                "PutJobSuccessResult",
                &json!({"jobId": job_id, "outputVariables": variables}),
            )
            .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: unexpected refusal, got {status} {code} {message:?}"
        );
        // The refusal reads nothing of the job, so the action it belongs to is still
        // running and the worker may report again.
        let status = action_status(&emulator).await;
        assert_eq!(
            status, "InProgress",
            "case {case:?}: a refused report leaves the action running, got {status:?}"
        );
    }

    // The same job, reported with keys the expression admits — one per admitted character
    // class — is accepted and publishes exactly those variables.
    let published = json!({"build-id_1@a": "blue", "BUILD9": "green"});
    emulator
        .ok(
            "PutJobSuccessResult",
            &json!({"jobId": job_id, "outputVariables": published}),
        )
        .await;
    let page = emulator
        .ok("ListActionExecutions", &json!({"pipelineName": PIPELINE}))
        .await;
    let reported = page["actionExecutionDetails"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|detail| detail["actionName"] == json!(ACTION))
        .map(|detail| detail["output"]["outputVariables"].clone())
        .unwrap_or(Value::Null);
    assert_eq!(
        reported, published,
        "the accepted report publishes the variables it carried, got {reported}"
    );
}

/// RULE (above): the expression is the key shape's own, so the refusal is decided for a job
/// the account does not even hold — the request is what breaks the constraint.
#[tokio::test]
async fn the_key_constraint_is_decided_before_the_job_is_looked_up() {
    let emulator = Emulator::new();
    // A well-formed `JobId` the store holds no job for.
    let unissued = "11111111-2222-3333-4444-555566667777";

    let (status, code, _) = emulator
        .refusal(
            "PutJobSuccessResult",
            &json!({"jobId": unissued, "outputVariables": {"build id": "blue"}}),
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "an off-pattern key is refused as a constraint violation, got {status} {code}"
    );

    // The control: the same unissued job with admitted keys gets past the constraint and is
    // answered from state — the job is not there.
    let (status, code, _) = emulator
        .refusal(
            "PutJobSuccessResult",
            &json!({"jobId": unissued, "outputVariables": {"build-id": "blue"}}),
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "JobNotFoundException"),
        "an admitted key leaves the job itself to answer, got {status} {code}"
    );

    // The expression the suite quotes is the model's, unchanged: every admitted key above
    // satisfies it and every refused one does not.
    assert!(
        OUTPUT_VARIABLES_KEY_PATTERN.contains(PUBLISHED_KEY_PATTERN),
        "the published expression is the modelled one without its whole-value pair, got \
         {OUTPUT_VARIABLES_KEY_PATTERN:?}"
    );
}
