// SPDX-License-Identifier: CC0-1.0

//! WHEN a started user import job places the users of its file, and what a stop that
//! lands first leaves behind.
//!
//! RULE under test: a started job "has not begun importing users yet" while it is
//! `Pending`, is `InProgress` while "the job is currently importing users" and reaches
//! its terminal status once the import is over
//! (`smithy_query(query="shape",shape="UserImportJobStatusType")`), so the users of its
//! file are placed when that import runs and not when the start was accepted. A job
//! `StopUserImportJob` ends before then — "the job can be stopped while it is in
//! progress" — imports nobody, so a username only that file named resolves to no user of
//! the pool: `AdminGetUser` answers HTTP 400, `UserNotFoundException` and `User does not
//! exist.`, which is what a caller probing for existence before creating the user reads.
//!
//! The rows span what the rule generalises over — how many users the file names, and
//! whether the stop lands before the import runs — rather than one file. Every row proves
//! the import WINDOW has passed with a WITNESS job of the same pool: a second job, started
//! after the first and left alone, whose own import is over only after the first one's
//! would have been, so the absence a stopped row asserts is an absence after the instant
//! the import was due rather than one that has yet to happen.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// The endpoint host this suite's requests address, which the upload locator this
/// service hands out also names.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// A request's SigV4 credential scope is what routes it to this service. Nothing is
/// signed here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-target, Signature=0000";

/// A CloudWatch Logs role this emulator holds no IAM record of: the roles are not what
/// this rule is about, and no IAM is registered beside this service here.
const IMPORT_ROLE: &str = "arn:aws:iam::000000000000:role/cognito-import";

/// The status an imported user is created in: "the user is confirmed, but the user must
/// request a code and reset their password before they can sign in"
/// (`smithy_query(query="shape",shape="UserStatusType")`).
const IMPORTED_USER_STATUS: &str = "RESET_REQUIRED";

/// The wire code and the sentence a lookup of a user the pool does not hold is refused
/// with.
const USER_NOT_FOUND: &str = "UserNotFoundException";

/// The sentence a job the developer stopped reports as its completion message.
const STOPPED_MESSAGE: &str = "The Import Job was stopped by the developer.";

/// The statuses a job settles in.
const SUCCEEDED: &str = "Succeeded";

/// How long a poll for a status the clock owes keeps looking before it gives up.
/// Generous: the spans it waits out are a few seconds at most, and the loop stops as soon
/// as the status holds.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long one look at the stored job waits before the next one.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// This service and the OBJECT STORE its pre-signed CSV upload addresses name, on one
/// engine: a file uploaded to a job's address resolves in the service that holds it.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// Call `operation` with `body` and return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", ENDPOINT_HOST)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// Create a job of `user_pool_id`, write `file` to the address its create published, and
/// answer the job id — the documented upload procedure, through the address this service
/// signed.
async fn uploaded_job(
    router: &MultiServiceRouter,
    case: &str,
    user_pool_id: &str,
    job_name: &str,
    file: &str,
) -> String {
    let created = ok(
        router,
        case,
        "CreateUserImportJob",
        &json!({
            "UserPoolId": user_pool_id,
            "JobName": job_name,
            "CloudWatchLogsRoleArn": IMPORT_ROLE,
        }),
    )
    .await;
    let job = &created["UserImportJob"];
    let job_id = job["JobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create mints a JobId, got {created}"))
        .to_string();
    let url = job["PreSignedUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create publishes an upload target, got {created}"));
    let path = crate::user_import_csv_presigned_target::locator_target(case, url);
    let (encryption_header, encryption) =
        crate::user_import_csv_presigned_target::ENCRYPTION_HEADER;
    let request = http::Request::builder()
        .method("PUT")
        .uri(&path)
        .header("host", ENDPOINT_HOST)
        .header("content-type", "text/csv")
        .header(encryption_header, encryption)
        .body(Bytes::from(file.as_bytes().to_vec()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "case {case:?}: the published address must take the CSV, got {}",
        String::from_utf8_lossy(response.body())
    );
    job_id
}

/// The import file naming `users`, built on the pool's own header columns.
fn csv_file(users: &[&str]) -> String {
    let mut file = String::from("cognito:username,email,email_verified\n");
    for username in users {
        file.push_str(&format!("{username},{username}@example.com,true\n"));
    }
    file
}

/// Read the stored job until its `Status` is `wanted`, and answer the job as it read
/// then.
///
/// The CONDITION is what this waits for, not a span of time: the clock owes the move, so
/// the loop looks again until the job reports it or [`POLL_DEADLINE`] passes.
async fn poll_until_status(
    router: &MultiServiceRouter,
    case: &str,
    user_pool_id: &str,
    job_id: &str,
    wanted: &str,
) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let read = ok(
            router,
            case,
            "DescribeUserImportJob",
            &json!({ "UserPoolId": user_pool_id, "JobId": job_id }),
        )
        .await;
        let job = read["UserImportJob"].clone();
        if job.get("Status").and_then(Value::as_str) == Some(wanted) {
            return job;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the job to reach {wanted}, last read {job}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the users the started job's file names, and whether a stop lands before its
/// import runs.
struct Row {
    case: &'static str,
    users: &'static [&'static str],
    stopped: bool,
}

/// The rows: a file of one user and a file of several, each both stopped and left to run.
const ROWS: &[Row] = &[
    Row {
        case: "one user, stopped before the import runs",
        users: &["stopped-ada"],
        stopped: true,
    },
    Row {
        case: "two users, stopped before the import runs",
        users: &["stopped-bob", "stopped-cleo"],
        stopped: true,
    },
    Row {
        case: "one user, left to run",
        users: &["kept-dana"],
        stopped: false,
    },
    Row {
        case: "two users, left to run",
        users: &["kept-evan", "kept-finn"],
        stopped: false,
    },
];

/// The user the WITNESS job of a row imports, which is what proves the import window of
/// the row's own job has passed.
const WITNESS_USER: &str = "witness-user";

/// RULE: a started import places its file's users when its import runs, and a job stopped
/// before then places none — so a username only a stopped job's file named resolves to no
/// user at all.
#[tokio::test]
async fn a_stopped_import_places_none_of_its_files_users() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = router();
        let created = ok(
            &router,
            case,
            "CreateUserPool",
            &json!({ "PoolName": format!("stopped-import-pool-{index}") }),
        )
        .await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {created}"))
            .to_string();

        let job_id = uploaded_job(
            &router,
            case,
            &user_pool_id,
            "the-stopped-job",
            &csv_file(row.users),
        )
        .await;
        ok(
            &router,
            case,
            "StartUserImportJob",
            &json!({ "UserPoolId": user_pool_id, "JobId": job_id }),
        )
        .await;
        if row.stopped {
            let stopped = ok(
                &router,
                case,
                "StopUserImportJob",
                &json!({ "UserPoolId": user_pool_id, "JobId": job_id }),
            )
            .await;
            assert_eq!(
                stopped["UserImportJob"]["CompletionMessage"].as_str(),
                Some(STOPPED_MESSAGE),
                "case {case:?}: a stopped job states that the developer stopped it, got \
                 {stopped}"
            );
        }

        // The WITNESS: started after the row's own job and left alone, so its import is
        // over only once the row's job's import was due. Waiting for it is waiting for a
        // condition the clock owes, not for a span of time.
        let witness_id = uploaded_job(
            &router,
            case,
            &user_pool_id,
            "the-witness-job",
            &csv_file(&[WITNESS_USER]),
        )
        .await;
        ok(
            &router,
            case,
            "StartUserImportJob",
            &json!({ "UserPoolId": user_pool_id, "JobId": witness_id }),
        )
        .await;
        let witness = poll_until_status(&router, case, &user_pool_id, &witness_id, SUCCEEDED).await;
        assert_eq!(
            witness["ImportedUsers"].as_i64(),
            Some(1),
            "case {case:?}: the witness job imports the one user its file names, got {witness}"
        );

        // What the row's own job did, read where every client reads it.
        let job = if row.stopped {
            ok(
                &router,
                case,
                "DescribeUserImportJob",
                &json!({ "UserPoolId": user_pool_id, "JobId": job_id }),
            )
            .await["UserImportJob"]
                .clone()
        } else {
            poll_until_status(&router, case, &user_pool_id, &job_id, SUCCEEDED).await
        };
        let imported = i64::try_from(row.users.len()).expect("a row count");
        assert_eq!(
            job["ImportedUsers"].as_i64(),
            Some(if row.stopped { 0 } else { imported }),
            "case {case:?}: expected the job to report the users its import placed, got {job}"
        );

        // And the users themselves, read through the lookup a caller probes existence
        // with.
        for username in row.users {
            let (status, payload) = call(
                &router,
                "AdminGetUser",
                &json!({ "UserPoolId": user_pool_id, "Username": username }),
            )
            .await;
            if row.stopped {
                assert_eq!(
                    (
                        status,
                        payload["__type"].as_str(),
                        payload["message"].as_str(),
                    ),
                    (
                        400,
                        Some(USER_NOT_FOUND),
                        Some(cognito_idp::state::USER_NOT_FOUND_MESSAGE),
                    ),
                    "case {case:?}: the stopped job placed no user, so {username:?} must \
                     resolve to none, got {status} with {payload}"
                );
            } else {
                assert_eq!(
                    (status, payload["UserStatus"].as_str()),
                    (200, Some(IMPORTED_USER_STATUS)),
                    "case {case:?}: the imported user {username:?} must be readable, got \
                     {status} with {payload}"
                );
            }
        }

        // The witness user is there whatever the row did, so a row's absence is the stop's
        // doing and not an import that places nothing at all.
        let (status, witness_user) = call(
            &router,
            "AdminGetUser",
            &json!({ "UserPoolId": user_pool_id, "Username": WITNESS_USER }),
        )
        .await;
        assert_eq!(
            (status, witness_user["UserStatus"].as_str()),
            (200, Some(IMPORTED_USER_STATUS)),
            "case {case:?}: the witness job's user must be readable, got {status} with \
             {witness_user}"
        );
    }
}
