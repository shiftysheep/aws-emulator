// SPDX-License-Identifier: CC0-1.0

//! What a source-control synchronization answers when it cannot read the job it was asked to
//! synchronize (`UpdateSourceControlFromJob`, `UpdateJobFromSourceControl`).
//!
//! RULE: a synchronization between a Glue job and the remote repository holding its artifacts
//! has to read that job out of this service's own stores before it can run, and when it cannot,
//! the refusal is the synchronization component's own — 400 `ValidationException` whose message
//! is the fixed text the component states for a job it was unable to get, followed by the
//! `JobName` the request named, taken exactly as sent. It is NOT the job surface's own miss,
//! which is what a plain job read (`GetJob`) answers: a client branches on the error class and
//! reads the job name back out of this message.
//!
//! Both directions of the synchronization are held to it, because both read the job out of
//! this service's stores before they do anything: one to take its artifacts to the repository,
//! the other to write the repository's artifacts into it.
//!
//! The rows differ along what the rule generalises over: WHICH NAME the request carries (its
//! length up to the modelled maximum of `NameString`, and the characters the member's pattern
//! admits — spaces, punctuation and non-ASCII alike), and WHY the name resolves to nothing (it
//! was never created, it was created and deleted again, or it names a job of another Region).
//! The constraint the names are measured against is
//! `UpdateSourceControlFromJobRequest$JobName`, target `NameString`, `@length` min 1 / max 255,
//! `@pattern ^[\u{0020}-\u{D7FF}\u{E000}-\u{FFFD}\u{D800}\u{DC00}-\u{DBFF}\u{DFFF}\t]*$`
//! (`smithy_query(query="operation", operation="UpdateSourceControlFromJob")`).
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, call_in_region, emulator, error_code, error_message, ok, REGION};

/// The `@length` maximum of the type `JobName` targets (`NameString`), as the model declares it.
const JOB_NAME_MAX_CHARS: usize = 255;

/// The role every job this suite creates is registered with.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/sim2real-glue-job-role";

/// The provider whose repositories are this cloud's own, so a synchronization against one owes
/// no authorization token and is therefore judged on the job it addresses
/// (`smithy_query shape=SourceControlProvider`).
const CODE_COMMIT: &str = "AWS_CODE_COMMIT";

/// Another Region's endpoint, for the row whose job exists in the Region it was created in and
/// nowhere else.
const OTHER_REGION: &str = "eu-west-1";

/// Both directions of the synchronization, as the model names the operations.
const SYNCHRONIZATIONS: [&str; 2] = ["UpdateSourceControlFromJob", "UpdateJobFromSourceControl"];

/// The names the rows send: a case description and the `JobName` itself, each inside the
/// member's modelled length and pattern.
fn job_names() -> Vec<(String, String)> {
    vec![
        ("a one-character name".to_string(), "j".to_string()),
        (
            "an ordinary name".to_string(),
            "sim2real-probe-glue-job".to_string(),
        ),
        (
            "a name carrying spaces and punctuation".to_string(),
            "nightly etl (v2) / step_1.final".to_string(),
        ),
        (
            "a name outside ASCII".to_string(),
            "tâche-dé-données-\u{1F4C8}".to_string(),
        ),
        (
            "a name at the modelled maximum".to_string(),
            "j".repeat(JOB_NAME_MAX_CHARS),
        ),
    ]
}

/// The request one synchronization of `job_name` is made with: the coordinates name the
/// provider whose repositories need no token, so what the call is judged on is the job.
fn synchronize(job_name: &str) -> Value {
    json!({
        "JobName": job_name,
        "Provider": CODE_COMMIT,
        "RepositoryName": "glue-jobs",
        "BranchName": "main",
    })
}

/// Create one job of `name`, so a row can delete it again or address it through another Region.
async fn given_job(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateJob",
        &json!({
            "Name": name,
            "Role": ROLE_ARN,
            "Command": { "Name": "glueetl", "ScriptLocation": "s3://glue-jobs/script.py" },
        }),
    )
    .await;
}

/// Assert that `body` is the synchronization component's refusal for `job_name`.
fn assert_job_miss(case: &str, status: u16, body: &Value, job_name: &str) {
    let expected = messages::source_control_cannot_read_job(job_name);
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400, got {status} with {body}"
    );
    assert!(
        error_code(body).ends_with("ValidationException"),
        "case {case}: expected ValidationException, got {} in {body}",
        error_code(body)
    );
    assert_eq!(
        error_message(body),
        expected,
        "case {case}: expected {expected:?}, got {:?}",
        error_message(body)
    );
}

/// Every name a synchronization can carry, in either direction, is reported back inside the
/// component's own sentence when no job of that name is stored.
#[tokio::test]
async fn a_synchronization_of_an_unstored_job_names_the_job_it_could_not_get() {
    let router = emulator();
    for operation in SYNCHRONIZATIONS {
        for (name_case, job_name) in job_names() {
            let case = format!("{operation}: {name_case}");
            let (status, body) = call(&router, operation, &synchronize(&job_name)).await;
            assert_job_miss(&case, status, &body, &job_name);
        }
    }
}

/// A job that WAS stored and was deleted again resolves to nothing afterwards, so the
/// synchronization reports the same miss for it — the answer is about what the store holds now.
#[tokio::test]
async fn a_synchronization_of_a_deleted_job_reports_the_same_miss() {
    let router = emulator();
    for operation in SYNCHRONIZATIONS {
        let job_name = format!("deleted-before-{operation}");
        given_job(&router, &job_name).await;
        ok(&router, "DeleteJob", &json!({ "JobName": job_name })).await;

        let (status, body) = call(&router, operation, &synchronize(&job_name)).await;
        assert_job_miss(
            &format!("{operation}: a deleted job"),
            status,
            &body,
            &job_name,
        );
    }
}

/// A job exists in the Region it was created in, so a synchronization addressed to another
/// Region's endpoint reads no job of that name and reports the miss naming it.
#[tokio::test]
async fn a_synchronization_in_another_region_reports_the_miss_naming_the_job() {
    let router = emulator();
    for operation in SYNCHRONIZATIONS {
        let job_name = format!("regional-{operation}");
        given_job(&router, &job_name).await;

        let (status, body) =
            call_in_region(&router, OTHER_REGION, operation, &synchronize(&job_name)).await;
        assert_job_miss(
            &format!("{operation}: a job of another Region, read through {OTHER_REGION}"),
            status,
            &body,
            &job_name,
        );
        // The job is still readable where it was created, so the row's refusal is about the
        // Region the call was addressed to and not about the job having gone.
        let read = ok(&router, "GetJob", &json!({ "JobName": job_name })).await;
        assert_eq!(
            read["Job"]["Name"].as_str().unwrap_or_default(),
            job_name,
            "case {operation}: the job must still be readable in {REGION}, got {read}"
        );
    }
}

/// The refusal is about the job the request named and nothing else: a synchronization of a job
/// this service DOES hold is not answered with it.
#[tokio::test]
async fn a_synchronization_of_a_stored_job_is_not_answered_with_the_miss() {
    let router = emulator();
    for operation in SYNCHRONIZATIONS {
        let job_name = format!("stored-for-{operation}");
        given_job(&router, &job_name).await;

        let (status, body) = call(&router, operation, &synchronize(&job_name)).await;
        let message = error_message(&body);
        assert!(
            message != messages::source_control_cannot_read_job(&job_name),
            "case {operation}: a stored job must not be reported as one that could not be read, \
             got {status} with {body}"
        );
    }
}
