// SPDX-License-Identifier: CC0-1.0

//! Synchronizing a job TO the source control repository that holds its artifacts
//! (`UpdateSourceControlFromJob`), and the round trip a client manages a job definition in a
//! repository with, end to end.
//!
//! The rule under test: a push TAKES the definition this service holds for the job and commits
//! it to the repository the coordinates name, as the `<job name>.json` document that repository
//! keeps for the job with the code the definition runs beside it, leaving the job carrying those
//! coordinates and the commit the push wrote — so a later synchronization FROM the same
//! coordinates puts that definition and that code back, however the definition changed in
//! between. A repository this emulator hosts holds the artifacts itself, so they are the files
//! that repository serves; one hosted elsewhere is reached by nothing in this process, so the
//! artifacts the push was handed are held for those coordinates and read back from there.
//!
//! The second rule under test: a synchronize — in either direction — needs the token it
//! authenticates to the repository with, and the service judges that BEFORE it resolves the job
//! the call names, so a request owing a token is refused for the token and not for the job. The
//! repositories of this cloud's own provider are reached with the caller's own credentials, so
//! no token is owed for one.
//!
//! The tables' rows differ along what the rule generalises over: the provider holding the
//! repository (each one the model declares — `smithy_query shape=SourceControlProvider`:
//! GITHUB, AWS_CODE_COMMIT, GITLAB, BITBUCKET), which direction the synchronization runs in,
//! and whether the request names a provider at all.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages;
use smithy_server_runtime::MultiServiceRouter;

use crate::job_source_control_pull::{
    code_commit, emulator_with_repositories, given_job, given_repository_and_bucket, object_at,
    BRANCH, BUCKET, DESCRIPTION_IN_GLUE, PROVIDER, REPOSITORY, ROLE_ARN, SCRIPT_IN_GLUE,
};
use crate::wire::{call, error_code, error_message, ok, s3_client};

/// The token a request authenticates to a repository hosted outside this emulator with. It is a
/// value the caller sends, never one this emulator mints.
const AUTH_TOKEN: &str = "a-personal-access-token";

/// What the definition is changed to between the push and the pull, so a pull that restored
/// nothing is told apart from one that restored the pushed definition.
const DESCRIPTION_AFTER_THE_PUSH: &str = "the definition Glue held after the push";

/// And the code, for the same reason.
const SCRIPT_AFTER_THE_PUSH: &str = "print('the code Glue held after the push')\n";

/// The coordinates a synchronization of `job` runs against, with the token a provider hosted
/// outside this emulator needs.
fn request_for(job: &str, provider: &str) -> Value {
    let mut request = json!({
        "JobName": job,
        "Provider": provider,
        "RepositoryName": REPOSITORY,
        "BranchName": BRANCH,
    });
    if provider != PROVIDER {
        request["AuthToken"] = json!(AUTH_TOKEN);
    }
    request
}

/// The `SourceControlDetails` a `GetJob` reports for `job`.
async fn details_of(router: &MultiServiceRouter, job: &str) -> Value {
    let read = ok(router, "GetJob", &json!({ "JobName": job })).await;
    read["Job"]["SourceControlDetails"].clone()
}

/// Replace the definition and the code this service holds for `job`, so what a pull restores is
/// visible.
async fn given_the_definition_changed(router: &MultiServiceRouter, job: &str, location: &str) {
    ok(
        router,
        "UpdateJob",
        &json!({
            "JobName": job,
            "JobUpdate": {
                "Role": ROLE_ARN,
                "Command": { "Name": "glueetl", "ScriptLocation": location },
                "Description": DESCRIPTION_AFTER_THE_PUSH,
                "GlueVersion": "3.0",
            },
        }),
    )
    .await;
    s3_client(router)
        .put_object()
        .bucket(BUCKET)
        .key(
            location
                .strip_prefix(&format!("s3://{BUCKET}/"))
                .expect("the script location names the suite's bucket"),
        )
        .body(aws_sdk_s3::primitives::ByteStream::from(
            SCRIPT_AFTER_THE_PUSH.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("the job's script must be replaced, got {error:?}"));
}

// ---------------------------------------------------------------------------
// The push commits the definition, and a pull puts it back
// ---------------------------------------------------------------------------

/// A push followed by a pull restores the definition and the code the push took, for every
/// provider the model declares.
#[tokio::test]
async fn a_push_then_a_pull_restores_the_definition_the_push_took() {
    // Every `SourceControlProvider` the model declares, the one this emulator hosts among them.
    for provider in ["AWS_CODE_COMMIT", "GITHUB", "GITLAB", "BITBUCKET"] {
        let router = emulator_with_repositories();
        given_repository_and_bucket(&router).await;
        let job = format!("pushed-to-{}", provider.to_ascii_lowercase());
        let script_location = format!("s3://{BUCKET}/{job}.py");
        given_job(&router, &job, &script_location, None).await;

        let request = request_for(&job, provider);
        let answered = ok(&router, "UpdateSourceControlFromJob", &request).await;
        assert!(
            answered["JobName"].as_str() == Some(job.as_str()),
            "case {provider}: the push must answer the job's name, got {answered}"
        );

        // The job is left carrying the coordinates it was pushed to and the commit the push
        // wrote, which is a commit id of the width a repository's own ids have.
        let details = details_of(&router, &job).await;
        let pushed_commit = details["LastCommitId"].as_str().unwrap_or_default().to_string();
        assert!(
            details["Provider"].as_str() == Some(provider)
                && details["Repository"].as_str() == Some(REPOSITORY)
                && details["Branch"].as_str() == Some(BRANCH)
                && pushed_commit.len() == 40
                && pushed_commit.chars().all(|digit| digit.is_ascii_hexdigit()),
            "case {provider}: expected the coordinates the push ran against and the commit it \
             wrote, got {details}"
        );

        // The repository this emulator hosts serves the artifacts the push committed: the
        // document that defines the job, and the code beside it.
        if provider == PROVIDER {
            for (path, expected) in [
                (format!("/{job}.json"), None),
                (format!("/{job}.py"), Some(SCRIPT_IN_GLUE)),
            ] {
                let file = code_commit(&router)
                    .get_file()
                    .repository_name(REPOSITORY)
                    .file_path(&path)
                    .send()
                    .await
                    .unwrap_or_else(|error| {
                        panic!("case {provider}: the repository must serve {path}, got {error:?}")
                    });
                let content = String::from_utf8(file.file_content.as_ref().to_vec())
                    .unwrap_or_else(|error| panic!("case {provider}: {path} is text, {error:?}"));
                match expected {
                    Some(code) => assert!(
                        content == code,
                        "case {provider}: expected the job's code at {path}, got {content:?}"
                    ),
                    None => {
                        let document: Value = serde_json::from_str(&content).unwrap_or_else(|error| {
                            panic!("case {provider}: {path} is a job definition, {error:?}")
                        });
                        assert!(
                            document["Description"].as_str() == Some(DESCRIPTION_IN_GLUE)
                                && document["Command"]["ScriptLocation"].as_str()
                                    == Some(script_location.as_str())
                                && document["Role"].as_str() == Some(ROLE_ARN),
                            "case {provider}: expected the pushed definition at {path}, got \
                             {document}"
                        );
                    }
                }
            }
        }

        // The definition and the code then change in this service, and the pull puts back what
        // the push committed.
        given_the_definition_changed(&router, &job, &script_location).await;
        let answered = ok(&router, "UpdateJobFromSourceControl", &request).await;
        assert!(
            answered["JobName"].as_str() == Some(job.as_str()),
            "case {provider}: the pull must answer the job's name, got {answered}"
        );
        let read = ok(&router, "GetJob", &json!({ "JobName": job })).await;
        let job_read = &read["Job"];
        assert!(
            job_read["Description"].as_str() == Some(DESCRIPTION_IN_GLUE)
                && job_read["GlueVersion"].as_str() == Some("3.0")
                && job_read["Command"]["ScriptLocation"].as_str() == Some(script_location.as_str()),
            "case {provider}: expected the definition the push committed, got {job_read}"
        );
        let stored = object_at(&router, &script_location).await;
        assert!(
            stored.as_deref() == Some(SCRIPT_IN_GLUE),
            "case {provider}: expected the code the push committed, got {stored:?}"
        );
        let details = details_of(&router, &job).await;
        assert!(
            details["LastCommitId"].as_str() == Some(pushed_commit.as_str()),
            "case {provider}: expected the commit the pull read at ({pushed_commit}), got \
             {details}"
        );
    }
}

/// The definition the push committed is the one this service held AT THE TIME OF THE PUSH: a
/// second push after the definition changed moves the repository on, and a pull then restores
/// the later definition.
#[tokio::test]
async fn a_pull_restores_the_definition_the_last_push_took() {
    let router = emulator_with_repositories();
    given_repository_and_bucket(&router).await;
    let job = "pushed-twice";
    let script_location = format!("s3://{BUCKET}/{job}.py");
    given_job(&router, job, &script_location, None).await;
    let request = request_for(job, PROVIDER);

    ok(&router, "UpdateSourceControlFromJob", &request).await;
    given_the_definition_changed(&router, job, &script_location).await;
    ok(&router, "UpdateSourceControlFromJob", &request).await;
    // The definition is put back to what the FIRST push took, so a pull that read the first
    // commit rather than the branch as it stands would be visible.
    ok(
        &router,
        "UpdateJob",
        &json!({
            "JobName": job,
            "JobUpdate": {
                "Role": ROLE_ARN,
                "Command": { "Name": "glueetl", "ScriptLocation": script_location },
                "Description": DESCRIPTION_IN_GLUE,
            },
        }),
    )
    .await;

    ok(&router, "UpdateJobFromSourceControl", &request).await;
    let read = ok(&router, "GetJob", &json!({ "JobName": job })).await;
    assert!(
        read["Job"]["Description"].as_str() == Some(DESCRIPTION_AFTER_THE_PUSH),
        "expected the definition the last push committed, got {read}"
    );
    let stored = object_at(&router, &script_location).await;
    assert!(
        stored.as_deref() == Some(SCRIPT_AFTER_THE_PUSH),
        "expected the code the last push committed, got {stored:?}"
    );
}

// ---------------------------------------------------------------------------
// What a synchronization is refused for
// ---------------------------------------------------------------------------

/// A synchronize that owes the token it authenticates to the repository with is refused for that
/// token — in either direction, whatever else the request names, and whether or not the job it
/// names exists, because the token is judged before the job is resolved.
#[tokio::test]
async fn a_synchronize_owing_an_auth_token_is_refused_for_the_token() {
    let router = emulator_with_repositories();
    given_repository_and_bucket(&router).await;
    let job = "linked-to-a-token-provider";
    given_job(&router, job, &format!("s3://{BUCKET}/{job}.py"), None).await;

    // Each provider whose repositories are reached with a token, plus a request naming no
    // provider at all — which names no repository this cloud holds either, so it owes one too.
    let providers = [Some("GITHUB"), Some("GITLAB"), Some("BITBUCKET"), None];
    for operation in ["UpdateJobFromSourceControl", "UpdateSourceControlFromJob"] {
        for provider in providers {
            // The job the request names exists in one row and not in the other: the token is
            // judged first either way.
            for (case, job_name) in [("an existing job", job), ("no such job", "no-such-job")] {
                let mut request = json!({ "JobName": job_name, "RepositoryName": REPOSITORY });
                if let Some(provider) = provider {
                    request["Provider"] = json!(provider);
                }
                let (status, body) = call(&router, operation, &request).await;
                let code = error_code(&body);
                let message = error_message(&body);
                assert!(
                    status == 400
                        && code.ends_with("InvalidInputException")
                        && message == messages::SYNCHRONIZATION_NAMES_NO_AUTH_TOKEN,
                    "case {operation}/{provider:?}/{case}: expected a 400 InvalidInputException \
                     saying {:?}, got {status} {code} with {body}",
                    messages::SYNCHRONIZATION_NAMES_NO_AUTH_TOKEN
                );
            }
        }
    }
}

/// A synchronize against the repositories of this cloud's own provider owes no token: they are
/// reached with the caller's own credentials, so such a request is judged on what it addresses —
/// a job that does not exist is reported as the synchronization component's own failure to get
/// it, naming the job (`tests/all/source_control_job_miss.rs` pins that sentence over a table of
/// names).
#[tokio::test]
async fn a_synchronize_against_this_cloud_s_own_repositories_owes_no_token() {
    let router = emulator_with_repositories();
    given_repository_and_bucket(&router).await;
    for operation in ["UpdateJobFromSourceControl", "UpdateSourceControlFromJob"] {
        let (status, body) = call(
            &router,
            operation,
            &json!({
                "JobName": "no-such-job",
                "Provider": PROVIDER,
                "RepositoryName": REPOSITORY,
            }),
        )
        .await;
        let code = error_code(&body);
        let message = error_message(&body);
        assert!(
            status == 400
                && code.ends_with("ValidationException")
                && message == messages::source_control_cannot_read_job("no-such-job"),
            "case {operation}: expected the job miss, got {status} {code} with {body}"
        );
    }
}

/// A push with nothing to push to: a repository this emulator hosts that holds no repository of
/// that name will not take the commit, and the job is left as it was.
#[tokio::test]
async fn a_push_to_a_repository_that_does_not_exist_is_refused() {
    let router = emulator_with_repositories();
    given_repository_and_bucket(&router).await;
    let job = "pushed-nowhere";
    let script_location = format!("s3://{BUCKET}/{job}.py");
    given_job(&router, job, &script_location, None).await;

    let (status, body) = call(
        &router,
        "UpdateSourceControlFromJob",
        &json!({
            "JobName": job,
            "Provider": PROVIDER,
            "RepositoryName": "no-such-repository",
            "BranchName": BRANCH,
        }),
    )
    .await;
    let code = error_code(&body);
    assert!(
        status == 400 && code.ends_with("InvalidInputException"),
        "expected a 400 InvalidInputException, got {status} {code} with {body}"
    );
    let message = error_message(&body);
    let expected = messages::job_artifacts_not_committed("no-such-repository", "");
    let prefix = expected.trim_end_matches('.');
    assert!(
        message.starts_with(prefix),
        "expected a refusal naming the repository ({prefix:?}), got {message:?}"
    );
    let read = ok(&router, "GetJob", &json!({ "JobName": job })).await;
    assert!(
        read["Job"]["Description"].as_str() == Some(DESCRIPTION_IN_GLUE)
            && read["Job"]["SourceControlDetails"].is_null(),
        "a refused push must leave the job as it was, got {read}"
    );
}

/// A push that names no job at all is refused by the layer in front of the service, over the
/// member it was given no value for — the same report the synchronization in the other direction
/// answers with.
#[tokio::test]
async fn a_push_that_names_no_job_is_refused_for_the_member() {
    let router = emulator_with_repositories();
    let (status, body) = call(
        &router,
        "UpdateSourceControlFromJob",
        &json!({ "Provider": PROVIDER, "RepositoryName": REPOSITORY }),
    )
    .await;
    let code = error_code(&body);
    let message = crate::wire::constraint_message(&body);
    assert!(
        status == 400
            && code.ends_with("ValidationException")
            && message == messages::synchronization_names_no_job(),
        "expected the report over the member the request left out, got {status} {code} with \
         {body}"
    );
}
