// SPDX-License-Identifier: CC0-1.0

//! Synchronizing a job FROM the source control repository that holds its artifacts
//! (`UpdateJobFromSourceControl`), end to end.
//!
//! The rule under test: the synchronization READS the artifacts the remote repository holds
//! for the job — the `<job name>.json` document that defines it and the code beside it — and
//! writes them into the service's own stores, so a later `GetJob` reports the definition the
//! repository holds and the job's script location holds the code it holds, while the job is
//! left carrying the repository coordinates the synchronization ran against (each one the
//! call named, over the ones the job was already configured with) and the commit it read at.
//! A repository that holds no artifact for the job holds nothing to synchronize from, so the
//! call applies nothing and still answers the job it synchronized; a call this service cannot
//! serve at all is refused.
//!
//! CodeCommit is mounted beside Glue on the SAME engine, as the assembled emulator mounts
//! them, because the repository is that service's resource: the artifacts this suite commits
//! through its own API are the ones the synchronization reads. Amazon S3 is mounted beside
//! them because the code a pull applies belongs at the job's script location, which is an
//! object that service owns.
//!
//! The table's rows differ along what the rule generalises over: where in the repository the
//! artifacts sit (the root, a named folder, a folder of the job's own), how the artifact
//! document spells the job's members (the published camel case nested under the job's
//! configuration, and the API's own Pascal case), how the code beside it is named (after the
//! job, and after the script location the definition states), and whether the call names the
//! repository coordinates or leaves them to the ones the job was created with.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator_on, error_code, error_message, ok, s3_client, REGION};

/// The role the jobs in this suite are created with.
pub(crate) const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/sim2real-glue-job-role";

/// The bucket every job's script location names.
pub(crate) const BUCKET: &str = "glue-source-control-suite";

/// The repository the artifacts are committed to.
pub(crate) const REPOSITORY: &str = "glue-jobs";

/// The branch they are committed on.
pub(crate) const BRANCH: &str = "main";

/// The provider that hosts the repository: `SourceControlProvider`'s own value for
/// CodeCommit (`smithy_query shape=SourceControlProvider`).
pub(crate) const PROVIDER: &str = "AWS_CODE_COMMIT";

/// The description a job is CREATED with, which a synchronization from the repository
/// replaces: a read that still reports it is a pull that applied nothing.
pub(crate) const DESCRIPTION_IN_GLUE: &str = "the definition Glue held before the pull";

/// The code a job's script location holds before the pull, for the same reason.
pub(crate) const SCRIPT_IN_GLUE: &str = "print('the code Glue held before the pull')\n";

/// An emulator with Glue, CodeCommit and Amazon S3 mounted on one shared engine, with request
/// authentication off (this suite sends no real signature).
pub(crate) fn emulator_with_repositories() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = emulator_on(Arc::clone(&engine));
    router.register_service(
        service_com_amazonaws_codecommit_codecommit_20150413::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// A CodeCommit client over this emulator's own in-process callback — the same seam the
/// synchronization reads the repository through, so what this suite commits is what the pull
/// reads.
pub(crate) fn code_commit(router: &MultiServiceRouter) -> aws_sdk_codecommit::Client {
    let callback = smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
    let config = aws_sdk_codecommit::Config::builder()
        .behavior_version(aws_sdk_codecommit::config::BehaviorVersion::latest())
        .region(aws_sdk_codecommit::config::Region::new(REGION))
        .endpoint_url(format!("https://codecommit.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(aws_sdk_codecommit::config::retry::RetryConfig::disabled())
        .timeout_config(aws_sdk_codecommit::config::timeout::TimeoutConfig::disabled())
        .identity_cache(aws_sdk_codecommit::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            aws_sdk_codecommit::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    aws_sdk_codecommit::Client::from_conf(config)
}

/// Create the suite's repository and the bucket the job scripts live in.
pub(crate) async fn given_repository_and_bucket(router: &MultiServiceRouter) {
    code_commit(router)
        .create_repository()
        .repository_name(REPOSITORY)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the repository must be created, got {error:?}"));
    s3_client(router)
        .create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the bucket must be created, got {error:?}"));
}

/// Commit one file into the repository and answer the commit it was committed in.
///
/// `parent` is the branch tip the commit follows, which CodeCommit requires once the branch
/// has one.
pub(crate) async fn commit_file(
    router: &MultiServiceRouter,
    path: &str,
    content: &[u8],
    parent: Option<String>,
) -> String {
    let put = code_commit(router)
        .put_file()
        .repository_name(REPOSITORY)
        .branch_name(BRANCH)
        .file_path(path)
        .file_content(aws_sdk_codecommit::primitives::Blob::new(content.to_vec()))
        .set_parent_commit_id(parent)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the file {path} must be committed, got {error:?}"));
    put.commit_id
}

/// The body of the object at an `s3://bucket/key` location, or `None` when the store serves
/// no such object.
pub(crate) async fn object_at(router: &MultiServiceRouter, location: &str) -> Option<String> {
    let rest = location.strip_prefix("s3://")?;
    let (bucket, key) = rest.split_once('/')?;
    let object = s3_client(router)
        .get_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .ok()?;
    let bytes = object.body.collect().await.ok()?.into_bytes();
    String::from_utf8(bytes.to_vec()).ok()
}

/// Create one job whose definition and script are the ones Glue held BEFORE a pull, and whose
/// `SourceControlDetails` are `configured`.
pub(crate) async fn given_job(
    router: &MultiServiceRouter,
    name: &str,
    script_location: &str,
    configured: Option<Value>,
) {
    s3_client(router)
        .put_object()
        .bucket(BUCKET)
        .key(
            script_location
                .strip_prefix(&format!("s3://{BUCKET}/"))
                .expect("the script location names the suite's bucket"),
        )
        .body(aws_sdk_s3::primitives::ByteStream::from(
            SCRIPT_IN_GLUE.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("the job's script must be stored, got {error:?}"));
    let mut body = json!({
        "Name": name,
        "Role": ROLE_ARN,
        "Command": { "Name": "glueetl", "ScriptLocation": script_location },
        "Description": DESCRIPTION_IN_GLUE,
        "GlueVersion": "3.0",
        "WorkerType": "G.1X",
        "NumberOfWorkers": 2,
    });
    if let Some(configured) = configured {
        body["SourceControlDetails"] = configured;
    }
    ok(router, "CreateJob", &body).await;
}

/// One row of the pull table.
struct PullCase {
    /// The case name, which is also the job's name and the stem of its artifact document.
    name: &'static str,
    /// The folder in the repository the coordinates name, if any.
    folder: Option<&'static str>,
    /// Where the artifact document is committed.
    artifact_path: String,
    /// Where the code beside it is committed.
    script_path: String,
    /// The artifact document itself.
    document: Value,
    /// The code the repository holds for the job.
    script: String,
    /// The script location the artifact states, which is where the code belongs.
    script_location: String,
    /// The description the artifact states, which is what a read must report after the pull.
    description: &'static str,
    /// Whether the CALL names the repository coordinates; when it does not, the job was
    /// created carrying them.
    coordinates_on_the_call: bool,
}

/// The rows of the pull table.
fn pull_cases() -> Vec<PullCase> {
    vec![
        // The artifact at the repository root, spelled the way a published artifact spells a
        // job's members: camel case, nested under the job's own configuration.
        PullCase {
            name: "root-published-spelling",
            folder: None,
            artifact_path: "/root-published-spelling.json".to_string(),
            script_path: "/root-published-spelling.py".to_string(),
            document: json!({
                "jobConfig": {
                    "name": "root-published-spelling",
                    "description": "the definition committed at the repository root",
                    "role": ROLE_ARN,
                    "command": "glueetl",
                    "scriptLocation": format!("s3://{BUCKET}/root-published-spelling.py"),
                    "version": "4.0",
                    "maxRetries": 2,
                    "timeout": 11,
                    "workerType": "G.2X",
                    "numberOfWorkers": 7,
                    "maxConcurrentRuns": 3,
                    "defaultArguments": { "--enable-metrics": "true" },
                },
            }),
            script: "print('the code committed at the repository root')\n".to_string(),
            script_location: format!("s3://{BUCKET}/root-published-spelling.py"),
            description: "the definition committed at the repository root",
            coordinates_on_the_call: true,
        },
        // The artifact in the folder the job is configured with, spelled the way the API
        // spells a job definition: Pascal case, with the command as its own structure.
        PullCase {
            name: "folder-api-spelling",
            folder: Some("etl"),
            artifact_path: "/etl/folder-api-spelling.json".to_string(),
            script_path: "/etl/folder-api-spelling.py".to_string(),
            document: json!({
                "Description": "the definition committed in the job's folder",
                "Role": ROLE_ARN,
                "Command": {
                    "Name": "glueetl",
                    "ScriptLocation": format!("s3://{BUCKET}/etl/folder-api-spelling.py"),
                    "PythonVersion": "3",
                },
                "GlueVersion": "4.0",
                "MaxRetries": 2,
                "Timeout": 11,
                "WorkerType": "G.2X",
                "NumberOfWorkers": 7,
                "ExecutionProperty": { "MaxConcurrentRuns": 3 },
                "DefaultArguments": { "--enable-metrics": "true" },
            }),
            script: "print('the code committed in the job's folder')\n".to_string(),
            script_location: format!("s3://{BUCKET}/etl/folder-api-spelling.py"),
            description: "the definition committed in the job's folder",
            coordinates_on_the_call: false,
        },
        // The artifact in a folder of the job's OWN, with the code beside it named after the
        // script location the definition states rather than after the job.
        PullCase {
            name: "job-folder-script-named-by-location",
            folder: Some("etl"),
            artifact_path: "/etl/job-folder-script-named-by-location/job-folder-script-named-by-location.json"
                .to_string(),
            script_path: "/etl/job-folder-script-named-by-location/main.py".to_string(),
            document: json!({
                "jobConfig": {
                    "description": "the definition committed in the job's own folder",
                    "role": ROLE_ARN,
                    "command": "glueetl",
                    "scriptLocation": format!("s3://{BUCKET}/etl/job-folder/main.py"),
                    "version": "4.0",
                    "maxRetries": 2,
                    "timeout": 11,
                    "workerType": "G.2X",
                    "numberOfWorkers": 7,
                    "maxConcurrentRuns": 3,
                    "defaultArguments": { "--enable-metrics": "true" },
                },
            }),
            script: "print('the code committed in the job's own folder')\n".to_string(),
            script_location: format!("s3://{BUCKET}/etl/job-folder/main.py"),
            description: "the definition committed in the job's own folder",
            coordinates_on_the_call: true,
        },
    ]
}

// ---------------------------------------------------------------------------
// The pull applies the definition and the code the repository holds
// ---------------------------------------------------------------------------

/// A synchronization writes the repository's definition and its code into the service's own
/// stores, and leaves the job on the coordinates it ran against.
#[tokio::test]
async fn a_pull_applies_the_definition_and_the_code_the_repository_holds() {
    for case in pull_cases() {
        let PullCase {
            name,
            folder,
            artifact_path,
            script_path,
            document,
            script,
            script_location,
            description,
            coordinates_on_the_call,
        } = case;
        let router = emulator_with_repositories();
        given_repository_and_bucket(&router).await;

        let mut coordinates = json!({
            "Provider": PROVIDER,
            "Repository": REPOSITORY,
            "Branch": BRANCH,
        });
        if let Some(folder) = folder {
            coordinates["Folder"] = json!(folder);
        }
        let configured = (!coordinates_on_the_call).then(|| coordinates.clone());
        // The job starts on a script location of its own; the artifact states where the code
        // the pull applies belongs.
        given_job(
            &router,
            name,
            &format!("s3://{BUCKET}/{name}-before-the-pull.py"),
            configured,
        )
        .await;

        let first = commit_file(&router, &artifact_path, document.to_string().as_bytes(), None).await;
        let head = commit_file(&router, &script_path, script.as_bytes(), Some(first)).await;

        let mut request = json!({ "JobName": name });
        if coordinates_on_the_call {
            request["Provider"] = json!(PROVIDER);
            request["RepositoryName"] = json!(REPOSITORY);
            request["BranchName"] = json!(BRANCH);
            if let Some(folder) = folder {
                request["Folder"] = json!(folder);
            }
        }
        let answered = ok(&router, "UpdateJobFromSourceControl", &request).await;
        assert!(
            answered["JobName"].as_str() == Some(name),
            "case {name}: the pull must answer the job's name, got {answered}"
        );

        let read = ok(&router, "GetJob", &json!({ "JobName": name })).await;
        let job = &read["Job"];
        let expected = json!({
            "Description": description,
            "GlueVersion": "4.0",
            "MaxRetries": 2,
            "Timeout": 11,
            "WorkerType": "G.2X",
            "NumberOfWorkers": 7,
            "ExecutionProperty": { "MaxConcurrentRuns": 3 },
            "DefaultArguments": { "--enable-metrics": "true" },
            "Command": { "Name": "glueetl", "ScriptLocation": script_location },
        });
        crate::wire::assert_echoed(name, &expected, job);

        let stored = object_at(&router, &script_location).await;
        assert!(
            stored.as_deref() == Some(script.as_str()),
            "case {name}: expected the committed code at {script_location}, got {stored:?}"
        );

        let details = &job["SourceControlDetails"];
        assert!(
            details["Provider"].as_str() == Some(PROVIDER)
                && details["Repository"].as_str() == Some(REPOSITORY)
                && details["Branch"].as_str() == Some(BRANCH)
                && details["Folder"].as_str() == folder,
            "case {name}: expected the coordinates the pull ran against, got {details}"
        );
        assert!(
            details["LastCommitId"].as_str() == Some(head.as_str()),
            "case {name}: expected the commit the artifacts were read at ({head}), got {details}"
        );
    }
}

/// A pull that names a COMMIT reads the artifacts that commit holds, not the ones the branch
/// has moved on to.
#[tokio::test]
async fn a_pull_reads_the_commit_the_call_names() {
    let router = emulator_with_repositories();
    given_repository_and_bucket(&router).await;
    let job = "pinned-to-a-commit";
    let script_location = format!("s3://{BUCKET}/{job}.py");
    given_job(&router, job, &script_location, None).await;

    let path = format!("/{job}.json");
    let definition = |description: &str| {
        json!({ "jobConfig": { "description": description, "scriptLocation": script_location } })
            .to_string()
    };
    let earlier = commit_file(&router, &path, definition("the earlier definition").as_bytes(), None).await;
    let later = commit_file(
        &router,
        &path,
        definition("the later definition").as_bytes(),
        Some(earlier.clone()),
    )
    .await;

    for (case, commit, expected) in [
        ("the earlier commit", earlier, "the earlier definition"),
        ("the branch tip", later, "the later definition"),
    ] {
        ok(
            &router,
            "UpdateJobFromSourceControl",
            &json!({
                "JobName": job,
                "Provider": PROVIDER,
                "RepositoryName": REPOSITORY,
                "BranchName": BRANCH,
                "CommitId": commit,
            }),
        )
        .await;
        let read = ok(&router, "GetJob", &json!({ "JobName": job })).await;
        let description = read["Job"]["Description"].as_str().map(str::to_string);
        assert!(
            description.as_deref() == Some(expected),
            "case {case}: expected the definition that commit holds, got {description:?}"
        );
        let details = &read["Job"]["SourceControlDetails"];
        assert!(
            details["LastCommitId"].as_str() == Some(commit.as_str()),
            "case {case}: expected the commit the pull read at, got {details}"
        );
    }
}

/// A pull that names NO commit reads the branch as it stands now — including after an earlier
/// pull recorded a commit on the job, because the commit a job carries records where it was
/// brought up to date to and is not what a later pull reads at.
#[tokio::test]
async fn a_pull_that_names_no_commit_reads_the_branch_as_it_stands() {
    let router = emulator_with_repositories();
    given_repository_and_bucket(&router).await;
    let job = "following-the-branch";
    let script_location = format!("s3://{BUCKET}/{job}.py");
    given_job(&router, job, &script_location, None).await;

    let artifact = format!("/{job}.json");
    let script = format!("/{job}.py");
    let definition = |description: &str| {
        json!({ "jobConfig": { "description": description, "scriptLocation": script_location } })
            .to_string()
    };
    let pull = || async {
        ok(
            &router,
            "UpdateJobFromSourceControl",
            &json!({
                "JobName": job,
                "Provider": PROVIDER,
                "RepositoryName": REPOSITORY,
                "BranchName": BRANCH,
            }),
        )
        .await;
        let read = ok(&router, "GetJob", &json!({ "JobName": job })).await;
        (
            read["Job"]["Description"].as_str().map(str::to_string),
            read["Job"]["SourceControlDetails"]["LastCommitId"]
                .as_str()
                .map(str::to_string),
        )
    };

    // The branch moves between the two pulls: each one must apply what the branch holds at the
    // time it runs, and record the commit it read at.
    let mut tip = Some(
        commit_file(
            &router,
            &artifact,
            definition("the first definition on the branch").as_bytes(),
            None,
        )
        .await,
    );
    tip = Some(
        commit_file(
            &router,
            &script,
            b"print('the first code on the branch')\n",
            tip,
        )
        .await,
    );
    for (case, description, code) in [
        (
            "the first pull",
            "the first definition on the branch",
            "print('the first code on the branch')\n",
        ),
        (
            "a pull after the branch moved",
            "a later definition on the branch",
            "print('later code on the branch')\n",
        ),
    ] {
        if case != "the first pull" {
            tip = Some(commit_file(&router, &artifact, definition(description).as_bytes(), tip).await);
            tip = Some(commit_file(&router, &script, code.as_bytes(), tip).await);
        }
        let (read_description, last_commit) = pull().await;
        assert!(
            read_description.as_deref() == Some(description),
            "case {case}: expected the definition the branch holds, got {read_description:?}"
        );
        assert!(
            last_commit == tip,
            "case {case}: expected the commit the pull read at ({tip:?}), got {last_commit:?}"
        );
        let stored = object_at(&router, &script_location).await;
        assert!(
            stored.as_deref() == Some(code),
            "case {case}: expected the code the branch holds, got {stored:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// A pull with nothing to synchronize from applies nothing
// ---------------------------------------------------------------------------

/// One file this suite stages in the repository: where it is committed, and its bytes.
type RepositoryFile = (String, Vec<u8>);

/// One row of the refusal table: the case, the files the repository holds, the request, the
/// error code expected and the wording expected with it.
type RefusalCase<'a> = (&'a str, Vec<RepositoryFile>, Value, &'a str, String);

/// What a pull answers when it cannot read a definition to apply: the code of the refusal and
/// its wording, and the job left exactly as it was.
#[tokio::test]
async fn a_pull_with_nothing_to_read_applies_nothing() {
    let job = "unsynchronized";
    let script_location = format!("s3://{BUCKET}/{job}.py");

    let cases: Vec<RefusalCase> = vec![
        (
            "no job of that name",
            vec![],
            json!({
                "JobName": "no-such-job",
                "Provider": PROVIDER,
                "RepositoryName": REPOSITORY,
            }),
            "ValidationException",
            messages::source_control_cannot_read_job("no-such-job"),
        ),
        (
            "the artifact is no job definition",
            vec![(
                format!("/{job}.json"),
                b"this is not a job definition".to_vec(),
            )],
            json!({
                "JobName": job,
                "Provider": PROVIDER,
                "RepositoryName": REPOSITORY,
            }),
            "InvalidInputException",
            messages::job_artifact_is_no_definition(job),
        ),
        // A call that names no repository at all, carrying the token it would reach one with:
        // what it is refused for is the coordinate it left out.
        (
            "the call names no repository and the job carries none",
            vec![(format!("/{job}.json"), b"{}".to_vec())],
            json!({ "JobName": job, "AuthToken": "a-personal-access-token" }),
            "InvalidInputException",
            messages::synchronization_names_no_repository("Provider"),
        ),
        (
            "the call names no provider for the repository it names",
            vec![(format!("/{job}.json"), b"{}".to_vec())],
            json!({
                "JobName": job,
                "RepositoryName": REPOSITORY,
                "AuthToken": "a-personal-access-token",
            }),
            "InvalidInputException",
            messages::synchronization_names_no_repository("Provider"),
        ),
        // A provider that hosts its repositories elsewhere: nothing in this process connects to
        // one, so the pull reports the repository it did not reach rather than claiming that
        // repository holds nothing. The rows cover each such provider the model declares
        // (`smithy_query shape=SourceControlProvider`: GITHUB, GITLAB, BITBUCKET,
        // AWS_CODE_COMMIT).
        (
            "a provider hosted elsewhere",
            vec![(format!("/{job}.json"), b"{}".to_vec())],
            json!({
                "JobName": job,
                "Provider": "GITHUB",
                "RepositoryName": REPOSITORY,
                "AuthToken": "a-personal-access-token",
            }),
            "InvalidInputException",
            messages::repository_was_not_reached("GITHUB"),
        ),
        (
            "another provider hosted elsewhere",
            vec![(format!("/{job}.json"), b"{}".to_vec())],
            json!({
                "JobName": job,
                "Provider": "GITLAB",
                "RepositoryName": REPOSITORY,
                "AuthToken": "a-personal-access-token",
            }),
            "InvalidInputException",
            messages::repository_was_not_reached("GITLAB"),
        ),
        (
            "the third provider hosted elsewhere",
            vec![(format!("/{job}.json"), b"{}".to_vec())],
            json!({
                "JobName": job,
                "Provider": "BITBUCKET",
                "RepositoryName": REPOSITORY,
                "AuthToken": "a-personal-access-token",
            }),
            "InvalidInputException",
            messages::repository_was_not_reached("BITBUCKET"),
        ),
    ];

    for (case, files, request, expected_code, expected_message) in cases {
        let router = emulator_with_repositories();
        given_repository_and_bucket(&router).await;
        given_job(&router, job, &script_location, None).await;
        let mut parent = None;
        for (path, content) in &files {
            parent = Some(commit_file(&router, path, content, parent).await);
        }

        let (status, body) = call(&router, "UpdateJobFromSourceControl", &request).await;
        assert!(
            status == 400,
            "case {case}: expected a 400 refusal, got {status} with {body}"
        );
        let code = error_code(&body);
        assert!(
            code.ends_with(expected_code),
            "case {case}: expected {expected_code}, got {code} with {body}"
        );
        let message = error_message(&body);
        assert!(
            message == expected_message,
            "case {case}: expected {expected_message:?}, got {message:?}"
        );

        let read = ok(&router, "GetJob", &json!({ "JobName": job })).await;
        assert!(
            read["Job"]["Description"].as_str() == Some(DESCRIPTION_IN_GLUE),
            "case {case}: a refused pull must leave the definition alone, got {read}"
        );
        let stored = object_at(&router, &script_location).await;
        assert!(
            stored.as_deref() == Some(SCRIPT_IN_GLUE),
            "case {case}: a refused pull must leave the code alone, got {stored:?}"
        );
    }
}

/// A pull against a repository that holds no artifact for the job has nothing to synchronize
/// from: it applies nothing, leaves the definition and the code exactly as they were, and still
/// answers the job it synchronized, carrying the coordinates it ran against.
///
/// The rows differ along what the repository holds: nothing at all, another job's artifacts,
/// and the job's own document outside the folder the call points at.
#[tokio::test]
async fn a_pull_with_no_artifact_for_the_job_applies_nothing_and_succeeds() {
    let job = "nothing-to-synchronize";
    let script_location = format!("s3://{BUCKET}/{job}.py");

    let cases: Vec<(&str, Vec<RepositoryFile>, Value)> = vec![
        (
            "an empty repository",
            vec![],
            json!({ "JobName": job, "Provider": PROVIDER, "RepositoryName": REPOSITORY }),
        ),
        (
            "another job's artifacts",
            vec![
                ("/another-job.json".to_string(), b"{\"Description\":\"another job\"}".to_vec()),
                ("/another-job.py".to_string(), b"print('another job')\n".to_vec()),
            ],
            json!({ "JobName": job, "Provider": PROVIDER, "RepositoryName": REPOSITORY }),
        ),
        (
            "the job's document outside the folder the call points at",
            vec![(format!("/{job}.json"), b"{\"Description\":\"at the root\"}".to_vec())],
            json!({
                "JobName": job,
                "Provider": PROVIDER,
                "RepositoryName": REPOSITORY,
                "Folder": "etl",
            }),
        ),
    ];

    for (case, files, request) in cases {
        let router = emulator_with_repositories();
        given_repository_and_bucket(&router).await;
        given_job(&router, job, &script_location, None).await;
        let mut parent = None;
        for (path, content) in &files {
            parent = Some(commit_file(&router, path, content, parent).await);
        }

        let answered = ok(&router, "UpdateJobFromSourceControl", &request).await;
        assert!(
            answered["JobName"].as_str() == Some(job),
            "case {case}: the pull must answer the job's name, got {answered}"
        );

        let read = ok(&router, "GetJob", &json!({ "JobName": job })).await;
        assert!(
            read["Job"]["Description"].as_str() == Some(DESCRIPTION_IN_GLUE),
            "case {case}: a pull with nothing to read must leave the definition alone, got {read}"
        );
        let stored = object_at(&router, &script_location).await;
        assert!(
            stored.as_deref() == Some(SCRIPT_IN_GLUE),
            "case {case}: a pull with nothing to read must leave the code alone, got {stored:?}"
        );
        let details = &read["Job"]["SourceControlDetails"];
        assert!(
            details["Provider"].as_str() == Some(PROVIDER)
                && details["Repository"].as_str() == Some(REPOSITORY),
            "case {case}: expected the coordinates the pull ran against, got {details}"
        );
    }
}

/// A synchronization that names no job at all is refused by the layer in front of the
/// service, over the member it was given no value for.
#[tokio::test]
async fn a_pull_that_names_no_job_is_refused_for_the_member() {
    let router = emulator_with_repositories();
    let (status, body) = call(
        &router,
        "UpdateJobFromSourceControl",
        &json!({ "Provider": PROVIDER, "RepositoryName": REPOSITORY }),
    )
    .await;
    assert!(
        status == 400,
        "expected a 400 refusal, got {status} with {body}"
    );
    let code = error_code(&body);
    assert!(
        code.ends_with("ValidationException"),
        "expected a ValidationException, got {code} with {body}"
    );
    let message = crate::wire::constraint_message(&body);
    assert!(
        message == messages::synchronization_names_no_job(),
        "expected the report over the member the request left out, got {message:?}"
    );
}
