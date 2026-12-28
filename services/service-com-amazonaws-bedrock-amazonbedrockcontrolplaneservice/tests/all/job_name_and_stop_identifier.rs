// SPDX-License-Identifier: CC0-1.0

//! The job NAME a create may take, the identifier a stop reads, and the sentence a stop of a
//! job that cannot be stopped states — driven end to end over the same `MultiServiceRouter`
//! the emulator boots.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one recorded
//! request:
//!
//! 1. **A job name is unique inside the account and Region while the job holding it is
//!    stored**: a second create under a name a stored job of either family holds is refused
//!    `400 ConflictException` in the sentence that family states — the optimization job names
//!    the name it refused (`Job with name '<jobName>' already exists`) and the batch inference
//!    job states that the name is in use — mints nothing, and leaves the job holding the name
//!    exactly as it was. The rows span the two families the name rule covers, the FORM of the
//!    name, and what else the second request carries.
//! 2. **A batch inference token answers only for the job of the name it was used with**: the
//!    same `clientRequestToken` under ANOTHER `jobName` submits a second, distinct job and
//!    answers a new `jobArn`, while under the SAME name it answers the first job's
//!    (recorded behaviour of this API, which is why the name is part of what the token
//!    answers inside).
//! 3. **`StopModelInvocationJob` addresses a job by its ARN**: its `jobIdentifier` documents
//!    "The Amazon Resource Name (ARN) of the batch inference job to stop"
//!    (`smithy_query(query="doc",shape="StopModelInvocationJobRequest",member="jobIdentifier")`),
//!    so the bare 12-character id the member's `@pattern` admits beside the ARN is refused
//!    `400 ValidationException` — whether or not a job of the account answers to it — and the
//!    job it names is left untouched.
//! 4. **A stop of an optimization job that is not in progress states the transition it
//!    failed**: `Job <jobArn> cannot be stopped because it is in <status> status`, naming the
//!    job's own ARN and the status the store holds it in, over both non-running statuses a
//!    stop itself produces and both identifier spellings the read admits.
//!
//! The requests go through `crate::support` — the ONE harness every suite in this crate
//! drives the emulator with.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};

/// What a create of either job family answers for a `jobName` another stored job holds,
/// written out here rather than read off the crate so the recorded sentences are pinned by this
/// suite independently of the constants that produce them: the optimization job states the name
/// it refused, while the batch inference job states that the name is in use and carries no part
/// of the request.
fn already_exists(family: Family, job_name: &str) -> String {
    match family {
        Family::Optimization => format!("Job with name '{job_name}' already exists"),
        Family::BatchInference => "The provided job name is currently in use.".to_string(),
    }
}

/// What this service answers for a `jobIdentifier` it cannot read as the job's ARN.
const ARN_INVALID: &str = "The provided ARN is invalid.";

/// `AdvancedPromptOptimizationJobStatus` values a stop itself produces.
const STOPPING: &str = "Stopping";
const STOPPED: &str = "Stopped";

/// How long a case polls a job for before it concludes the move the clock owes is stuck: an
/// absolute bound, generous next to the span this service arms.
const POLL_BUDGET: Duration = Duration::from_secs(45);

/// How long a case waits between two reads of a job while it polls it.
const POLL_STEP: Duration = Duration::from_millis(50);

/// A `CreateAdvancedPromptOptimizationJob` body under `job_name`.
fn optimization_body(job_name: &str, models: usize) -> Value {
    json!({
        "jobName": job_name,
        "inputConfig": { "s3Uri": "s3://prompt-optimization-input/templates.jsonl" },
        "outputConfig": { "s3Uri": "s3://prompt-optimization-output/results/" },
        "modelConfigurations": (0..models.max(1))
            .map(|_| json!({ "modelId": "anthropic.claude-v2" }))
            .collect::<Vec<_>>(),
    })
}

/// A `CreateModelInvocationJob` body under `job_name`, naming a model the published catalog
/// offers.
fn batch_body(job_name: &str, token: Option<&str>) -> Value {
    let model_id = service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state::FOUNDATION_MODELS
        .first()
        .map(|model| model.model_id)
        .expect("the published catalog must carry a model");
    let mut body = json!({
        "jobName": job_name,
        "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/bedrock-batch-inference"),
        "modelId": model_id,
        "inputDataConfig": {
            "s3InputDataConfig": { "s3Uri": "s3://batch-inference-in/prompts.jsonl" }
        },
        "outputDataConfig": {
            "s3OutputDataConfig": { "s3Uri": "s3://batch-inference-out/" }
        },
    });
    if let Some(token) = token {
        body["clientRequestToken"] = json!(token);
    }
    body
}

async fn create_optimization(emu: &Emulator, body: Value) -> Reply {
    emu.call("POST", "/advanced-prompt-optimization-jobs", Some(body))
        .await
}

async fn create_batch(emu: &Emulator, body: Value) -> Reply {
    emu.call("POST", "/model-invocation-job", Some(body)).await
}

async fn stop_batch(emu: &Emulator, identifier: &str) -> Reply {
    emu.call(
        "POST",
        &format!("/model-invocation-job/{}/stop", label(identifier)),
        None,
    )
    .await
}

async fn read_batch(emu: &Emulator, identifier: &str) -> Reply {
    emu.call(
        "GET",
        &format!("/model-invocation-job/{}", label(identifier)),
        None,
    )
    .await
}

async fn stop_optimization(emu: &Emulator, identifier: &str) -> Reply {
    emu.call(
        "POST",
        &format!("/advanced-prompt-optimization-jobs/{}/stop", label(identifier)),
        None,
    )
    .await
}

async fn read_optimization(emu: &Emulator, identifier: &str) -> Reply {
    emu.call(
        "GET",
        &format!("/advanced-prompt-optimization-jobs/{}", label(identifier)),
        None,
    )
    .await
}

/// The 12-character minted id inside a job ARN: the other spelling the identifier's own
/// `@pattern` admits.
fn job_id_of(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// Which family a name-conflict row drives.
#[derive(Clone, Copy, Debug)]
enum Family {
    /// `CreateAdvancedPromptOptimizationJob`, `POST /advanced-prompt-optimization-jobs`.
    Optimization,
    /// `CreateModelInvocationJob`, `POST /model-invocation-job`.
    BatchInference,
}

/// RULE 1: a second create under a name a stored job holds is the conflict with that job.
///
/// The rows span the two families, the form of the name — `AdvancedPromptOptimizationJobName`
/// is `^[a-zA-Z0-9][a-zA-Z0-9.+-]*$` and `ModelInvocationJobName` is
/// `^[a-zA-Z0-9]{1,63}(-*[a-zA-Z0-9\+\-\.]){0,63}$`
/// (`smithy_query(query="shape",shape="AdvancedPromptOptimizationJobName,ModelInvocationJobName")`)
/// — and what the second request carries beside the name: the first request's own members, and
/// a body asking for something else.
#[tokio::test]
async fn a_second_create_under_a_held_job_name_is_the_conflict_with_that_job() {
    let emu = emulator();

    // (case, the family, the name both creates carry, how many models the SECOND create asks
    //  for — 1 repeats the first request, 3 asks for another job)
    let rows: &[(&str, Family, &str, usize)] = &[
        ("the shortest optimization name", Family::Optimization, "a", 1),
        (
            "an optimization name carrying every separator its pattern admits",
            Family::Optimization,
            "held.job+one-2",
            3,
        ),
        (
            "an optimization name of digits alone",
            Family::Optimization,
            "20261218",
            1,
        ),
        ("a batch inference name", Family::BatchInference, "heldbatch1", 1),
        (
            "a batch inference name carrying separators",
            Family::BatchInference,
            "held-batch.job2",
            1,
        ),
    ];

    for (case, family, name, second_models) in rows.iter().copied() {
        let (first, second) = match family {
            Family::Optimization => (
                create_optimization(&emu, optimization_body(name, 1)).await,
                create_optimization(&emu, optimization_body(name, second_models)).await,
            ),
            Family::BatchInference => (
                create_batch(&emu, batch_body(name, None)).await,
                create_batch(&emu, batch_body(name, None)).await,
            ),
        };
        assert_eq!(
            first.status, 200,
            "case {case:?}: the first create must be admitted, got {} {:?}",
            first.status, first.body
        );
        let held = first.text("jobArn");

        assert_eq!(
            (second.status, second.error.as_deref()),
            (400, Some("ConflictException")),
            "case {case:?}: a second create under a held name must be refused 400 \
             ConflictException, got {} {:?}",
            second.status,
            second.body
        );
        let expected = already_exists(family, name);
        let stated = second
            .body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the sentence {expected:?}, got {stated:?}"
        );
        assert!(
            second.body.get("jobArn").is_none(),
            "case {case:?}: a refused create mints no job, got {:?}",
            second.body
        );

        // The job holding the name is left exactly as it was.
        let read = match family {
            Family::Optimization => read_optimization(&emu, &held).await,
            Family::BatchInference => read_batch(&emu, &held).await,
        };
        assert_eq!(
            read.status, 200,
            "case {case:?}: the job holding the name must read back, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.text("jobName"),
            name,
            "case {case:?}: the refusal is about the job holding the name, got {:?}",
            read.body
        );
    }
}

/// RULE 1, the control that bounds it: the refusal turns on the name being the one a stored
/// job HOLDS, so a name that merely resembles a held one is a name of its own and is admitted.
#[tokio::test]
async fn a_job_name_that_only_resembles_a_held_one_is_admitted() {
    let emu = emulator();
    let held = "held.job-1";
    let first = create_optimization(&emu, optimization_body(held, 1)).await;
    assert_eq!(
        first.status, 200,
        "the create holding {held:?} must be admitted, got {} {:?}",
        first.status, first.body
    );

    let mut minted = vec![first.text("jobArn")];
    for candidate in ["held.job-2", "held.job", "heldjob-1", "held+job-1"] {
        let reply = create_optimization(&emu, optimization_body(candidate, 1)).await;
        assert_eq!(
            reply.status, 200,
            "case {candidate:?}: a name no job holds must be admitted, got {} {:?}",
            reply.status, reply.body
        );
        let arn = reply.text("jobArn");
        assert!(
            !minted.contains(&arn),
            "case {candidate:?}: the create must mint a job of its own, got {arn:?} among \
             {minted:?}"
        );
        minted.push(arn);
    }
}

/// RULE 2: a batch inference token answers for the job of the name it was used with — the same
/// name answers the first job, another name submits a second one.
#[tokio::test]
async fn a_batch_inference_token_answers_for_the_job_of_its_own_name() {
    let emu = emulator();
    let token = "BatchToken1";

    let first = create_batch(&emu, batch_body("token-batch-one", Some(token))).await;
    assert_eq!(
        first.status, 200,
        "the first submission must be admitted, got {} {:?}",
        first.status, first.body
    );
    let first_arn = first.text("jobArn");

    // The same token under the SAME name is the job that token already submitted.
    let replay = create_batch(&emu, batch_body("token-batch-one", Some(token))).await;
    assert_eq!(
        replay.status, 200,
        "a replay under the same name must be admitted, got {} {:?}",
        replay.status, replay.body
    );
    assert_eq!(
        replay.text("jobArn"),
        first_arn,
        "a replay under the same name must answer with the job the token submitted"
    );

    // The same token under ANOTHER name is a second, distinct job.
    for name in ["token-batch-two", "token-batch-three"] {
        let second = create_batch(&emu, batch_body(name, Some(token))).await;
        assert_eq!(
            second.status, 200,
            "case {name:?}: a submission under another name must be admitted, got {} {:?}",
            second.status, second.body
        );
        let second_arn = second.text("jobArn");
        assert_ne!(
            second_arn, first_arn,
            "case {name:?}: a token reused under another jobName must submit a second job"
        );
        // And that second job really exists, under the name its own submission carried.
        let read = read_batch(&emu, &second_arn).await;
        assert_eq!(
            (read.status, read.text("jobName")),
            (200, name.to_string()),
            "case {name:?}: the second job must read back under its own name, got {} {:?}",
            read.status,
            read.body
        );
    }
}

/// RULE 3: the stop of a batch inference job reads its `jobIdentifier` as the job's ARN, so
/// the bare id spelling is refused and changes nothing.
#[tokio::test]
async fn a_stop_addressed_by_a_bare_job_id_is_refused() {
    let emu = emulator();

    let created = create_batch(&emu, batch_body("stop-by-id", None)).await;
    assert_eq!(
        created.status, 200,
        "the submission must be admitted, got {} {:?}",
        created.status, created.body
    );
    let arn = created.text("jobArn");
    let before = read_batch(&emu, &arn).await;

    // (case, the identifier the stop carries) — every row a value the member's own pattern
    // admits, none of them an ARN.
    let rows = [
        ("the minted id of a stored job", job_id_of(&arn).to_string()),
        ("an id no job of the account answers to", "cccccccccccc".to_string()),
        ("an id of digits alone", "012345678901".to_string()),
    ];
    for (case, identifier) in rows {
        let refused = stop_batch(&emu, &identifier).await;
        assert_eq!(
            (refused.status, refused.error.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: a bare job id is not an ARN this operation reads, so the stop must \
             be refused 400 ValidationException, got {} {:?}",
            refused.status,
            refused.body
        );
        let stated = refused
            .body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            stated, ARN_INVALID,
            "case {case:?}: expected the sentence {ARN_INVALID:?}, got {stated:?}"
        );
    }

    // The refused stops changed nothing: the job is still the one the submission stored, and
    // its ARN still stops it.
    let after = read_batch(&emu, &arn).await;
    assert_eq!(
        after.text("status"),
        before.text("status"),
        "a refused stop must leave the job's status where it was, it was {:?} and is now {:?}",
        before.get("status"),
        after.get("status")
    );
    let accepted = stop_batch(&emu, &arn).await;
    assert_eq!(
        accepted.status, 200,
        "the job's own ARN must still stop it, got {} {:?}",
        accepted.status, accepted.body
    );
}

/// RULE 4: a stop of an optimization job that is not in progress states the transition it
/// failed, naming the job's ARN and the status the store holds it in.
///
/// The rows span both non-running statuses a stop produces and both spellings the identifier
/// admits, because the sentence is read off the STORED job rather than off what the request
/// spelled.
#[tokio::test]
async fn a_stop_of_a_job_that_cannot_be_stopped_states_the_transition() {
    let emu = emulator();

    let created = create_optimization(&emu, optimization_body("twice-stopped-job", 1)).await;
    assert_eq!(
        created.status, 200,
        "the create must be admitted, got {} {:?}",
        created.status, created.body
    );
    let arn = created.text("jobArn");
    assert_eq!(
        stop_optimization(&emu, &arn).await.status,
        200,
        "the first stop must be accepted"
    );

    // While the job is winding down, addressed by its ARN.
    let while_stopping = stop_optimization(&emu, &arn).await;
    assert_eq!(
        (while_stopping.status, while_stopping.error.as_deref()),
        (400, Some("ValidationException")),
        "case a stop while the job is {STOPPING}: it must be refused 400 ValidationException, \
         got {} {:?}",
        while_stopping.status,
        while_stopping.body
    );
    let expected = format!("Job {arn} cannot be stopped because it is in {STOPPING} status");
    assert_eq!(
        while_stopping.text("message"),
        expected,
        "case a stop while the job is {STOPPING}: expected {expected:?}, got {:?}",
        while_stopping.body
    );

    // And once the CLOCK has carried it to `Stopped`, addressed by its bare id: the sentence
    // names the job's own ARN all the same, and the status the store now holds.
    let started = Instant::now();
    loop {
        let read = read_optimization(&emu, &arn).await;
        assert_eq!(
            read.status, 200,
            "the job must stay readable while it is polled, got {} {:?}",
            read.status, read.body
        );
        if read.get("jobStatus") == json!(STOPPED) {
            break;
        }
        assert!(
            started.elapsed() < POLL_BUDGET,
            "a client polling the job must read it {STOPPED} inside {POLL_BUDGET:?}, last read \
             {:?}",
            read.get("jobStatus")
        );
        tokio::time::sleep(POLL_STEP).await;
    }
    let while_stopped = stop_optimization(&emu, job_id_of(&arn)).await;
    assert_eq!(
        (while_stopped.status, while_stopped.error.as_deref()),
        (400, Some("ValidationException")),
        "case a stop of a {STOPPED} job: it must be refused 400 ValidationException, got {} {:?}",
        while_stopped.status,
        while_stopped.body
    );
    let expected = format!("Job {arn} cannot be stopped because it is in {STOPPED} status");
    assert_eq!(
        while_stopped.text("message"),
        expected,
        "case a stop of a {STOPPED} job, addressed by its bare id: expected {expected:?}, got \
         {:?}",
        while_stopped.body
    );
    assert!(
        while_stopped.text("message").contains(REGION),
        "the sentence names the job's own ARN, which carries the region the create addressed, \
         got {:?}",
        while_stopped.body
    );
}
