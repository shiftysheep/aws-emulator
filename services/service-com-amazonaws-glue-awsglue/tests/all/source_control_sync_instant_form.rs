// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FORM the instant of a source-control synchronization is reported
//! in (`SourceControlDetails$LastSyncTimestamp`).
//!
//! RULE — a member the published wire model does not declare is answered in the form the
//! service really issues it in, and the instant this one carries is issued as a STRING of
//! whole milliseconds since the epoch, never as the epoch-seconds JSON number a modelled
//! `Timestamp` member of this API serialises to. A client that reads the member with the type
//! the service answers therefore parses what it is handed, whichever synchronization wrote it.
//! The instant itself is the service's own clock reading of the call that recorded it: it is
//! absent until a synchronization runs, stays put across reads, and a further synchronization
//! moves it on.
//!
//! The rows differ along what the rule generalises over: the DIRECTION the synchronization ran
//! in (the push of the job's definition to the repository and the pull of it back), whether the
//! call names the repository coordinates or leaves them to the ones the job was created with,
//! and whether those coordinates name a folder of the repository.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_source_control_pull::{
    emulator_with_repositories, given_job, given_repository_and_bucket, BRANCH, BUCKET, PROVIDER,
    REPOSITORY,
};
use crate::wire::ok;

/// How far either side of the window a recorded instant may land: the instant is the service's
/// own clock reading, so the assertion is that it belongs to the span this test ran in, with
/// room enough that no loaded or fast host changes the answer. Nothing here waits for time to
/// pass; the span is only the bound the reading is judged against.
const CLOCK_SLACK: Duration = Duration::from_secs(600);

/// One row: a synchronization of a job with its repository, and how it is addressed.
struct SyncCase {
    /// What this row varies, named in every assertion it drives, and the stem of the job's own
    /// name.
    case: &'static str,
    /// The synchronizing operation this row runs — the push of the definition to the
    /// repository, or the pull of it back.
    operation: &'static str,
    /// Whether the CALL names the repository coordinates; when it does not, the job is created
    /// carrying them.
    coordinates_on_the_call: bool,
    /// The folder of the repository the coordinates name, if any.
    folder: Option<&'static str>,
}

/// The rows of the table.
fn sync_cases() -> Vec<SyncCase> {
    vec![
        SyncCase {
            case: "a push naming the coordinates",
            operation: "UpdateSourceControlFromJob",
            coordinates_on_the_call: true,
            folder: None,
        },
        SyncCase {
            case: "a pull naming the coordinates",
            operation: "UpdateJobFromSourceControl",
            coordinates_on_the_call: true,
            folder: None,
        },
        SyncCase {
            case: "a push inheriting the configured coordinates",
            operation: "UpdateSourceControlFromJob",
            coordinates_on_the_call: false,
            folder: None,
        },
        SyncCase {
            case: "a pull inheriting the configured coordinates",
            operation: "UpdateJobFromSourceControl",
            coordinates_on_the_call: false,
            folder: None,
        },
        SyncCase {
            case: "a push into a folder of the repository",
            operation: "UpdateSourceControlFromJob",
            coordinates_on_the_call: true,
            folder: Some("jobs/nightly"),
        },
    ]
}

/// The `Job` `GetJob` reports for `name`.
async fn get_job(router: &MultiServiceRouter, name: &str) -> Value {
    let body = ok(router, "GetJob", &json!({ "JobName": name })).await;
    body.get("Job")
        .cloned()
        .unwrap_or_else(|| panic!("GetJob must report a Job, got {body}"))
}

/// The `SourceControlDetails$LastSyncTimestamp` a read of `job` reports, as the JSON value it
/// is — so an assertion can ask what TYPE the member carries, not only what it says.
async fn reported_sync_instant(router: &MultiServiceRouter, job: &str) -> Value {
    get_job(router, job)
        .await
        .get("SourceControlDetails")
        .and_then(|details| details.get("LastSyncTimestamp"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The milliseconds a reported value states, after asserting it is the STRING form this member
/// carries: a JSON string of decimal digits, which is what makes it parseable at all.
fn parsed_millis(case: &str, reported: &Value) -> i64 {
    let text = reported.as_str().unwrap_or_else(|| {
        panic!(
            "case {case}: LastSyncTimestamp must be a string-typed instant, got the {} {reported}",
            if reported.is_number() {
                "JSON number"
            } else {
                "value"
            }
        )
    });
    assert!(
        !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()),
        "case {case}: LastSyncTimestamp states whole milliseconds since the epoch, got {text:?}"
    );
    text.parse::<i64>().unwrap_or_else(|error| {
        panic!("case {case}: LastSyncTimestamp must be a whole number, got {text:?}: {error}")
    })
}

/// The host clock as milliseconds since the epoch.
fn now_millis() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("the host clock is past the epoch")
            .as_millis(),
    )
    .expect("this era fits in a 64-bit millisecond count")
}

/// The synchronization that runs the OTHER way round: the two directions a job and its
/// repository are brought into agreement in, so a row can run both.
fn other_direction(operation: &str) -> &'static str {
    if operation == "UpdateSourceControlFromJob" {
        "UpdateJobFromSourceControl"
    } else {
        "UpdateSourceControlFromJob"
    }
}

/// A synchronization records the instant it ran as a STRING of whole milliseconds since the
/// epoch: the member is absent until one runs, the value a read reports parses as an instant of
/// the span this test ran in, a second read reports the same value, and a further
/// synchronization moves it on.
#[tokio::test]
async fn a_synchronization_reports_its_instant_as_a_string_of_epoch_milliseconds() {
    let router = emulator_with_repositories();
    given_repository_and_bucket(&router).await;
    let opened_at = now_millis()
        - i64::try_from(CLOCK_SLACK.as_millis()).expect("the slack fits in a millisecond count");

    for SyncCase {
        case,
        operation,
        coordinates_on_the_call,
        folder,
    } in sync_cases()
    {
        let job = format!("sync-instant-{}", case.replace(' ', "-"));
        let script_location = format!("s3://{BUCKET}/{job}.py");
        let mut configured = json!({
            "Provider": PROVIDER,
            "Repository": REPOSITORY,
            "Branch": BRANCH,
        });
        if let Some(folder) = folder {
            configured["Folder"] = json!(folder);
        }
        given_job(
            &router,
            &job,
            &script_location,
            (!coordinates_on_the_call).then(|| configured.clone()),
        )
        .await;

        // The member records a synchronization, and none has run.
        assert_eq!(
            reported_sync_instant(&router, &job).await,
            Value::Null,
            "case {case}: a job nothing has synchronized carries no synchronization instant"
        );

        let mut call_body = json!({ "JobName": &job });
        if coordinates_on_the_call {
            call_body["Provider"] = json!(PROVIDER);
            call_body["RepositoryName"] = json!(REPOSITORY);
            call_body["BranchName"] = json!(BRANCH);
            if let Some(folder) = folder {
                call_body["FolderName"] = json!(folder);
            }
        }

        ok(&router, operation, &call_body).await;
        let reported = reported_sync_instant(&router, &job).await;
        let first = parsed_millis(case, &reported);
        assert!(
            first >= opened_at
                && first
                    <= now_millis()
                        + i64::try_from(CLOCK_SLACK.as_millis())
                            .expect("the slack fits in a millisecond count"),
            "case {case}: expected an instant of the span this test ran in, got {first} from \
             {reported}"
        );

        // A read records nothing: the next one reports the same value, verbatim.
        assert_eq!(
            reported_sync_instant(&router, &job).await,
            reported,
            "case {case}: a read must not move the synchronization instant"
        );

        // A further synchronization is a further moment, reported in the same form. It runs in
        // the OTHER direction, because both directions record the instant alike and a second
        // push of a definition the repository already holds has nothing to commit.
        let further = other_direction(operation);
        ok(&router, further, &call_body).await;
        let again = reported_sync_instant(&router, &job).await;
        let second = parsed_millis(case, &again);
        assert!(
            second >= first,
            "case {case}: a further synchronization ({further}) records an instant no earlier \
             than the last one, got {again} after {reported}"
        );
    }
}
