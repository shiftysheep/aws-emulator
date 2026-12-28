// SPDX-License-Identifier: CC0-1.0

//! What `DescribeApplicationOperation` reports, driven end to end over the wire this service
//! speaks.
//!
//! THE RULE: the reader answers from the stored log of the application the request names —
//! the record the writer that performed the operation appended to it. Its `Operation` is the
//! API operation that wrote the record, its `OperationStatus` is that record's status (an
//! operation the clock still owes a completion reports `IN_PROGRESS` until the completion is
//! due and `SUCCESSFUL` afterwards, one that landed inside its own call reports `SUCCESSFUL`
//! straight away), its `StartTime` and `EndTime` are the record's instants, and its
//! `ApplicationVersionChangeDetails` is "information about the version changes that the
//! operation applied to the application" — present for an operation that minted a new
//! version and absent for one that moved none. An `OperationId` the named application's log
//! holds no record of names no operation, whatever another application's log holds.
//!
//! The rows differ along what the rule generalises over: WHICH writer recorded the operation
//! (the two lifecycle calls, the configuration update and both CloudWatch logging-option
//! changes), whether the application was RUNNING when the call landed — so the record stays
//! outstanding until the clock settles it rather than being complete on the spot — and
//! whether the operation minted a version.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The runtime every application below runs on: one this API creates applications on, and a
/// Managed Service for Apache Flink one, which is the kind this operation reads an operation
/// log of.
const RUNTIME: &str = "FLINK-1_20";

/// The `ServiceExecutionRole` every create below carries. No IAM is mounted here, so nothing
/// is known about the role and it decides nothing.
const ROLE: &str = "arn:aws:iam::000000000000:role/kda-service-role";

/// `OperationStatus` values this module asserts on, spelled as the model's enum does
/// (`smithy_query(query="shape",shape="OperationStatus")`).
const IN_PROGRESS: &str = "IN_PROGRESS";
const SUCCESSFUL: &str = "SUCCESSFUL";

/// How long a case waits for a status the clock owes before giving up. Generous on purpose:
/// every wait below polls the CONDITION, so a loaded host waits longer rather than failing.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before reading again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// This service alone, on a fresh engine.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // In-process tests sign with a placeholder key; signature verification is a front-door
    // setting, not part of what this module is about.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    router
}

/// Call one operation of this service and return `(http status, parsed body)`.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header(
            "x-amz-target",
            format!("KinesisAnalytics_20180523.{operation}"),
        )
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/us-east-1/kinesisanalytics/\
             aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, parsed)
}

/// The wire error code of an error body (`__type` on `awsJson1_1`), as a bare shape name.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `Message` a modelled exception of this service carries.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Create an application: a Flink one carrying the code its runtime would run, so it can be
/// STARTED, and a Studio notebook carrying none — a notebook's `TextContent` has to be a
/// Zeppelin note, which nothing here is about.
async fn create(router: &MultiServiceRouter, case: &str, name: &str, runtime: &str) {
    let notebook = runtime.starts_with("ZEPPELIN-");
    let mut body = json!({
        "ApplicationName": name,
        "RuntimeEnvironment": runtime,
        "ApplicationMode": if notebook { "INTERACTIVE" } else { "STREAMING" },
        "ServiceExecutionRole": ROLE,
    });
    if !notebook {
        body["ApplicationConfiguration"] = json!({
            "ApplicationCodeConfiguration": {
                "CodeContentType": "PLAINTEXT",
                "CodeContent": {"TextContent": "-- the application's code"},
            },
        });
    }
    let (status, created) = call(router, "CreateApplication", &body).await;
    assert_eq!(
        status, 200,
        "case {case}: CreateApplication got {status} {created}"
    );
}

/// The `ApplicationDetail` of one application, asserting the read succeeded.
async fn describe(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let (status, body) = call(
        router,
        "DescribeApplication",
        &json!({"ApplicationName": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: DescribeApplication got {status} {body}"
    );
    body["ApplicationDetail"].clone()
}

/// The application version in force right now.
async fn version_in_force(router: &MultiServiceRouter, case: &str, name: &str) -> i64 {
    let detail = describe(router, case, name).await;
    detail["ApplicationVersionId"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case}: expected an ApplicationVersionId, got {detail}"))
}

/// Look again until `name` reports `settled`, or [`DEADLINE`] passes.
async fn await_application_status(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    settled: &str,
) {
    let give_up_at = tokio::time::Instant::now() + DEADLINE;
    loop {
        let detail = describe(router, case, name).await;
        let observed = detail["ApplicationStatus"].as_str().unwrap_or_default();
        if observed == settled {
            return;
        }
        assert!(
            tokio::time::Instant::now() < give_up_at,
            "case {case}: expected {name} to settle at {settled}, got {observed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `ApplicationOperationInfoDetails` the reader reports for one operation, asserting the
/// read succeeded.
async fn operation_details(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    operation_id: &str,
) -> Value {
    let (status, body) = call(
        router,
        "DescribeApplicationOperation",
        &json!({"ApplicationName": name, "OperationId": operation_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: DescribeApplicationOperation got {status} {body}"
    );
    body["ApplicationOperationInfoDetails"].clone()
}

/// Look again until the operation reports `SUCCESSFUL`, and answer the detail that reported
/// it, or give up after [`DEADLINE`].
async fn await_successful(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    operation_id: &str,
) -> Value {
    let give_up_at = tokio::time::Instant::now() + DEADLINE;
    loop {
        let details = operation_details(router, case, name, operation_id).await;
        if details["OperationStatus"].as_str() == Some(SUCCESSFUL) {
            return details;
        }
        assert!(
            tokio::time::Instant::now() < give_up_at,
            "case {case}: expected the operation to settle at {SUCCESSFUL}, got {details}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What a row's recording call needs standing before it is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Setup {
    /// A created application, left as the create stored it.
    Created,
    /// A created application that has been started and has reached `RUNNING`, so the
    /// recording call lands on a running job.
    Running,
    /// A created application carrying one CloudWatch log stream, the one the recording call
    /// detaches.
    LoggingOption,
}

/// One writer that appends to an application's operation log, and what the reader must then
/// report about the record it appended.
struct Row {
    case: &'static str,
    setup: Setup,
    /// The API operation whose record the reader must report, which is also the call this
    /// row makes.
    operation: &'static str,
    /// Whether the application is RUNNING when the call lands, so its job has to restart
    /// before the change is in force and the record stays outstanding until the clock makes
    /// that due.
    outstanding: bool,
    /// Whether the operation mints a new application version, which the record then reports
    /// as the version change it applied.
    mints_version: bool,
}

/// Every writer of this service that records an operation, spanning both ways a record is
/// completed (by the clock, and inside the call itself) and both answers to whether the
/// operation moved a version.
const ROWS: [Row; 6] = [
    Row {
        case: "start",
        setup: Setup::Created,
        operation: "StartApplication",
        outstanding: true,
        mints_version: false,
    },
    Row {
        case: "stop",
        setup: Setup::Running,
        operation: "StopApplication",
        outstanding: true,
        mints_version: false,
    },
    Row {
        case: "update-ready",
        setup: Setup::Created,
        operation: "UpdateApplication",
        outstanding: false,
        mints_version: true,
    },
    Row {
        case: "update-running",
        setup: Setup::Running,
        operation: "UpdateApplication",
        outstanding: true,
        mints_version: true,
    },
    Row {
        case: "add-logging-option",
        setup: Setup::Created,
        operation: "AddApplicationCloudWatchLoggingOption",
        outstanding: false,
        mints_version: true,
    },
    Row {
        case: "delete-logging-option",
        setup: Setup::LoggingOption,
        operation: "DeleteApplicationCloudWatchLoggingOption",
        outstanding: false,
        mints_version: true,
    },
];

/// A CloudWatch Logs log-stream ARN, the only member `CloudWatchLoggingOption` carries
/// (`@required`, 1..2048, `^arn:`).
fn stream(application: &str) -> String {
    format!(
        "arn:aws:logs:us-east-1:000000000000:log-group:/aws/kinesis-analytics/\
         {application}:log-stream:errors"
    )
}

/// Attach one log stream and answer the `CloudWatchLoggingOptionId` the service assigned it.
async fn attach_stream(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let version = version_in_force(router, case, name).await;
    let (status, answered) = call(
        router,
        "AddApplicationCloudWatchLoggingOption",
        &json!({
            "ApplicationName": name,
            "CurrentApplicationVersionId": version,
            "CloudWatchLoggingOption": {"LogStreamARN": stream(name)},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: AddApplicationCloudWatchLoggingOption got {status} {answered}"
    );
    answered["CloudWatchLoggingOptionDescriptions"][0]["CloudWatchLoggingOptionId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case}: expected a CloudWatchLoggingOptionId, got {answered}")
        })
        .to_string()
}

/// The request body of a row's recording call, addressed to the version in force.
fn recording_body(row: &Row, name: &str, version: i64, logging_option_id: &str) -> Value {
    match row.operation {
        "StartApplication" | "StopApplication" => json!({"ApplicationName": name}),
        "UpdateApplication" => json!({
            "ApplicationName": name,
            "CurrentApplicationVersionId": version,
            "ApplicationConfigurationUpdate": {
                "ApplicationSnapshotConfigurationUpdate": {"SnapshotsEnabledUpdate": true},
            },
        }),
        "AddApplicationCloudWatchLoggingOption" => json!({
            "ApplicationName": name,
            "CurrentApplicationVersionId": version,
            "CloudWatchLoggingOption": {"LogStreamARN": stream(name)},
        }),
        "DeleteApplicationCloudWatchLoggingOption" => json!({
            "ApplicationName": name,
            "CurrentApplicationVersionId": version,
            "CloudWatchLoggingOptionId": logging_option_id,
        }),
        other => panic!("case {}: no body is written for {other}", row.case),
    }
}

/// The reader reports the record the writer stored: the operation that wrote it, the status
/// that record is in, its instants and the version change it applied.
#[tokio::test]
async fn the_reader_reports_the_record_the_writer_stored() {
    for row in &ROWS {
        let router = router();
        let name = format!("operation-{}", row.case);
        create(&router, row.case, &name, RUNTIME).await;

        let mut logging_option_id = String::new();
        match row.setup {
            Setup::Created => {}
            Setup::Running => {
                let (status, started) = call(
                    &router,
                    "StartApplication",
                    &json!({"ApplicationName": name}),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {}: StartApplication got {status} {started}",
                    row.case
                );
                await_application_status(&router, row.case, &name, "RUNNING").await;
            }
            Setup::LoggingOption => {
                logging_option_id = attach_stream(&router, row.case, &name).await;
            }
        }

        let version = version_in_force(&router, row.case, &name).await;
        let body = recording_body(row, &name, version, &logging_option_id);
        let (status, answered) = call(&router, row.operation, &body).await;
        assert_eq!(
            status, 200,
            "case {}: expected {body} to be accepted, got {status} {answered}",
            row.case
        );
        let operation_id = answered["OperationId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {}: expected {} to answer an OperationId, got {answered}",
                    row.case, row.operation
                )
            })
            .to_string();

        // Read straight back: the record is the one this call appended, and an operation the
        // clock still owes a completion is reported as outstanding.
        let details = operation_details(&router, row.case, &name, &operation_id).await;
        assert_eq!(
            details["Operation"].as_str(),
            Some(row.operation),
            "case {}: expected the record of {}, got {details}",
            row.case,
            row.operation
        );
        let expected_status = if row.outstanding {
            IN_PROGRESS
        } else {
            SUCCESSFUL
        };
        assert_eq!(
            details["OperationStatus"].as_str(),
            Some(expected_status),
            "case {}: expected {expected_status} on the record read straight back, got \
             {details}",
            row.case
        );
        let start_time = details["StartTime"].as_i64().unwrap_or_else(|| {
            panic!("case {}: expected a StartTime, got {details}", row.case)
        });
        let end_time = details["EndTime"].as_i64().unwrap_or_else(|| {
            panic!("case {}: expected an EndTime, got {details}", row.case)
        });
        assert!(
            end_time >= start_time,
            "case {}: expected an end at or after the start {start_time}, got {end_time}",
            row.case
        );

        // The version change is the one the operation applied, read off the application it
        // was applied to: the version it moved on from and the one now in force.
        let expected_change = row
            .mints_version
            .then(|| json!({
                "ApplicationVersionUpdatedFrom": version,
                "ApplicationVersionUpdatedTo": version + 1,
            }));
        assert_eq!(
            details.get("ApplicationVersionChangeDetails").cloned(),
            expected_change,
            "case {}: expected the version change {expected_change:?}, got {details}",
            row.case
        );

        // Nothing this service accepts fails, so no record carries failure details.
        assert_eq!(
            details.get("OperationFailureDetails"),
            None,
            "case {}: expected no failure details on an accepted operation, got {details}",
            row.case
        );

        // An outstanding record completes on the clock, without any further write, and a
        // completed one is reported identically however often it is read: a read reports
        // state, it does not change it.
        let settled = await_successful(&router, row.case, &name, &operation_id).await;
        assert!(
            settled["EndTime"].as_i64().unwrap_or_default() >= start_time,
            "case {}: expected the settled end at or after the start {start_time}, got \
             {settled}",
            row.case
        );
        let read_again = operation_details(&router, row.case, &name, &operation_id).await;
        assert_eq!(
            read_again, settled,
            "case {}: expected a second read to report the same record, got {read_again}",
            row.case
        );
    }
}

/// Every operation of one application is readable by its own id, each reporting the writer
/// that recorded it: the reader resolves the id against the log rather than answering about
/// the latest change.
#[tokio::test]
async fn each_recorded_operation_is_read_back_by_its_own_id() {
    let router = router();
    let name = "operation-log";
    create(&router, "log", name, RUNTIME).await;

    // Three writers in turn, so the log holds three records and the version has moved twice.
    let mut recorded: Vec<(String, String)> = Vec::new();
    for operation in [
        "UpdateApplication",
        "AddApplicationCloudWatchLoggingOption",
        "StartApplication",
    ] {
        let version = version_in_force(&router, "log", name).await;
        let row = Row {
            case: "log",
            setup: Setup::Created,
            operation,
            outstanding: false,
            mints_version: false,
        };
        let body = recording_body(&row, name, version, "");
        let (status, answered) = call(&router, operation, &body).await;
        assert_eq!(
            status, 200,
            "case log/{operation}: expected {body} to be accepted, got {status} {answered}"
        );
        let operation_id = answered["OperationId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case log/{operation}: expected an OperationId, got {answered}")
            })
            .to_string();
        recorded.push((operation.to_string(), operation_id));
    }

    for (operation, operation_id) in &recorded {
        let details = operation_details(&router, "log", name, operation_id).await;
        assert_eq!(
            details["Operation"].as_str(),
            Some(operation.as_str()),
            "case log/{operation}: expected the id to resolve to its own record, got \
             {details}"
        );
    }
    let ids: Vec<&String> = recorded.iter().map(|(_, id)| id).collect();
    assert_eq!(
        ids.iter().collect::<std::collections::BTreeSet<_>>().len(),
        ids.len(),
        "case log: expected one id per recorded operation, got {ids:?}"
    );

    // An id another application's log holds names no operation of THIS one: an operation is
    // read within the application it was performed on.
    let other = "operation-log-other";
    create(&router, "log/other", other, RUNTIME).await;
    let (_, foreign_id) = recorded.first().expect("the log holds a record").clone();
    let (status, refused) = call(
        &router,
        "DescribeApplicationOperation",
        &json!({"ApplicationName": other, "OperationId": foreign_id}),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ResourceNotFoundException"),
        "case log/other: expected another application's id to name no operation, got \
         {status} {refused}"
    );
}

/// What the reader refuses, and with which modelled error: an application this account holds
/// no record of, an `OperationId` the application's log holds no record of, and an
/// application of a kind this operation is not supported for.
#[tokio::test]
async fn the_reader_refuses_what_it_cannot_resolve() {
    let router = router();
    create(&router, "absent-operation", "operation-reads", RUNTIME).await;
    // A Studio notebook, the kind of application this operation is not supported for.
    create(&router, "notebook", "operation-notebook", "ZEPPELIN-FLINK-3_0").await;

    // An id of the form the API hands out that no log holds, so what is refused is the
    // LOOKUP and not the shape of the value.
    let absent_id = "0000ffff-1111-2222-3333-444455556666";

    // (case, request, expected code, expected message)
    let refusals: [(&str, Value, &str, String); 3] = [
        (
            "no such application",
            json!({"ApplicationName": "no-such-application", "OperationId": absent_id}),
            "ResourceNotFoundException",
            "Application 'no-such-application' does not exist.".to_string(),
        ),
        (
            "no such operation",
            json!({"ApplicationName": "operation-reads", "OperationId": absent_id}),
            "ResourceNotFoundException",
            format!(
                "Application operation '{absent_id}' does not exist for app \
                 'operation-reads' under account {}",
                engine::emulator_account_id()
            ),
        ),
        (
            "a Studio notebook",
            json!({"ApplicationName": "operation-notebook", "OperationId": absent_id}),
            "UnsupportedOperationException",
            "DescribeApplicationOperation is not supported for applications with runtime \
             environment ZEPPELIN-FLINK-3_0."
                .to_string(),
        ),
    ];

    for (case, request, expected_code, expected_message) in refusals {
        let (status, refused) = call(&router, "DescribeApplicationOperation", &request).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, expected_code),
            "case {case}: expected {request} to be refused with 400 {expected_code}, got \
             {status} {refused}"
        );
        assert_eq!(
            error_message(&refused),
            expected_message,
            "case {case}: expected the refusal to be worded as the API words it, got {refused}"
        );
    }
}

/// THE RULE: an `OperationId` an existing application's log holds no record of is refused
/// with the sentence naming the id the request asked for and the application it was looked
/// for in, both single-quoted, and the account the lookup was resolved in, named as the
/// `accountId` it is and unquoted, with no closing period — whatever the id and the
/// application name look like.
///
/// The rows differ along what the rule generalises over: the FORM of the `OperationId` (a
/// dotted version-like id, a uuid, a value carrying a space, and both published bounds of
/// `OperationId`'s `@length` 1..64 —
/// `smithy_query(query="shape",shape="OperationId")`) and the form of the
/// `ApplicationName` (the separators its `^[a-zA-Z0-9_.-]+$` pattern admits, and both
/// published bounds of its `@length` 1..128 —
/// `smithy_query(query="shape",shape="ApplicationName")`). None of them is the value the
/// account is read from: that comes from the emulator's state, the same for every row.
#[tokio::test]
async fn an_absent_operation_is_refused_naming_the_app_and_the_account() {
    let router = router();

    // (case, application name, operation id the application holds no record of)
    let rows: [(&str, String, String); 6] = [
        (
            "dotted id",
            "operation-miss".to_string(),
            "1.1".to_string(),
        ),
        (
            "uuid id",
            "operation_miss.dotted-name".to_string(),
            "0000ffff-1111-2222-3333-444455556666".to_string(),
        ),
        // `OperationId` carries no pattern, so a value with a space is a lookup miss and not
        // a malformed value.
        (
            "spaced id",
            "operation-miss-spaced".to_string(),
            "op 42".to_string(),
        ),
        // The shortest id and the shortest application name the model admits.
        ("shortest", "a".to_string(), "1".to_string()),
        // The longest id the model admits, and the longest application name.
        (
            "longest id",
            "operation-miss-long-id".to_string(),
            "o".repeat(64),
        ),
        (
            "longest name",
            format!("app-{}", "n".repeat(124)),
            "7".to_string(),
        ),
    ];

    for (case, application, operation_id) in &rows {
        create(&router, case, application, RUNTIME).await;
        let (status, refused) = call(
            &router,
            "DescribeApplicationOperation",
            &json!({"ApplicationName": application, "OperationId": operation_id}),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case}: expected the absent operation to be refused with 400 \
             ResourceNotFoundException, got {status} {refused}"
        );
        let expected = format!(
            "Application operation '{operation_id}' does not exist for app '{application}' \
             under account {}",
            engine::emulator_account_id()
        );
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case}: expected {expected:?}, got {:?}",
            error_message(&refused)
        );
    }
}

/// An `OperationId` one application's log DOES hold is still a miss for another application,
/// and the refusal names the application the request asked about — not the one the id
/// belongs to — beside the account.
#[tokio::test]
async fn the_refusal_names_the_application_the_request_asked_about() {
    let router = router();
    let owner = "operation-owner";
    let other = "operation-other";
    create(&router, "cross", owner, RUNTIME).await;
    create(&router, "cross", other, RUNTIME).await;

    // One recorded operation of `owner`: the id below is real, just not `other`'s.
    let (status, started) = call(
        &router,
        "StartApplication",
        &json!({"ApplicationName": owner}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case cross: StartApplication got {status} {started}"
    );
    let operation_id = started["OperationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case cross: expected an OperationId, got {started}"))
        .to_string();

    let (status, refused) = call(
        &router,
        "DescribeApplicationOperation",
        &json!({"ApplicationName": other, "OperationId": operation_id}),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ResourceNotFoundException"),
        "case cross: expected another application's id to name no operation, got {status} \
         {refused}"
    );
    let expected = format!(
        "Application operation '{operation_id}' does not exist for app '{other}' under \
         account {}",
        engine::emulator_account_id()
    );
    assert_eq!(
        error_message(&refused),
        expected,
        "case cross: expected {expected:?}, got {:?}",
        error_message(&refused)
    );
}
