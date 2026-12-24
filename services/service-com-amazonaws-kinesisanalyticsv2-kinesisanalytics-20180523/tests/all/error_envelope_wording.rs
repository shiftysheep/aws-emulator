// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the 4xx envelopes a client reads: the exception type the model
//! declares for each failure class, and the message AWS states for it.
//!
//! Every test drives the service the way a client does — one `POST /` per call through the
//! real `MultiServiceRouter`, with `X-Amz-Target: KinesisAnalytics_20180523.<Operation>` —
//! so what is asserted is the wire envelope: the HTTP status, the `__type` a client
//! dispatches on, and the message text.
//!
//! The rules, each asserted over a SET of inputs rather than over one recorded request:
//!
//! * a create refused because the name is already stored states the resource the request
//!   named, quoted, and that it already exists, as a sentence ending in a period;
//! * a sentence about one application's SNAPSHOT quotes the snapshot the request named and
//!   names the application it belongs to plainly, as the scope the snapshot was looked up
//!   in;
//! * snapshot creation requires the application to be RUNNING, and a request for one
//!   against an application in any other status is the modelled
//!   `InvalidRequestException`, stating the status the application is in and the status the
//!   operation requires;
//! * a value outside an enumerated type's set is refused with that set stated in
//!   lexicographic order, whatever order the model declares its members in — except for a
//!   shape whose own refusal of this service states it otherwise, which
//!   `stated_enum_value_set.rs` owns;
//! * a per-KPU parallelism past the one this service runs an application at states the
//!   application the configuration was supplied for and the supported LIMIT, with the
//!   ceiling stated directly after the word "limit";
//! * an absent ENHANCED snapshot is worded per SURFACE: the operations addressing the
//!   snapshot itself state the account the name was resolved in, while the ones reading a
//!   snapshot's OPERATIONS state only that the snapshot does not exist;
//! * an absent application is stated to the snapshot operations as the `accountId` it was
//!   resolved under, with neither value quoted;
//! * an operation admitting one filter per request words the collision its own way:
//!   `ListSnapshots` names the filters the request carried back to the caller, while
//!   `ListSnapshotOperations`, which admits one of only two, names both as fixed text;
//! * a snapshot name in the reserved prefix space is refused naming the reserved prefix and
//!   the OPERATION, and not the name it rejected;
//! * a collection member carrying no element is quoted as the collection it is in the
//!   constraint clause the validation envelope states;
//! * the ENHANCED create refuses an application that is not RUNNING with a fixed sentence
//!   naming neither the application nor the status it is in;
//! * a `NextToken` this service did not issue is refused naming the token and the account it
//!   was supplied for;
//! * the application a snapshot would be taken of is resolved before the snapshot's own tag
//!   ceiling is applied.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_kinesisanalyticsv2_kinesisanalytics_20180523::ops::types::{
    APPLICATION_MODE_VALUES, APPLICATION_RESTORE_TYPE_VALUES, CODE_CONTENT_TYPE_VALUES,
    URL_TYPE_VALUES,
};
// The ceiling the parallelism refusal states is the service's own supported per-KPU
// parallelism, read from the one place the handlers bound the member by, so the sentence a
// client reads and the predicate that produced it cannot state different numbers.
use service_com_amazonaws_kinesisanalyticsv2_kinesisanalytics_20180523::state::MAX_PARALLELISM_PER_KPU;
// The snapshot tag ceiling is the service's own, read from the one place the handlers hold a
// request to it, so a row past the ceiling is past the one the service applies.
use service_com_amazonaws_kinesisanalyticsv2_kinesisanalytics_20180523::state::MAX_USER_TAGS;

use super::harness::{
    application_arn, await_status, call, create_body, create_body_carrying, create_startable,
    describe, error_code, error_message, router, runtime_mode, with_code_content, ACCOUNT,
    SETTLE_WAIT,
};
use super::stated_enum_value_set::{
    NAMED_RUNTIME_ENVIRONMENT_VALUES, STATED_LOG_LEVEL_VALUES,
};

// ---------------------------------------------------------------------------
// A name the store already holds
// ---------------------------------------------------------------------------

/// A second `CreateApplication` for a stored name is refused with HTTP 400
/// `ResourceInUseException`, stating the name the request supplied — quoted — and that an
/// application already exists under it, and leaves the stored application as it was.
///
/// The rows span the `ApplicationName` space (len 1..128, `^[a-zA-Z0-9_.-]+$`): the
/// shortest name, one carrying every admitted separator, a digits-only name and the
/// longest, each re-created under a DIFFERENT runtime so the refusal is about the name and
/// nothing else.
#[tokio::test]
async fn a_second_create_of_a_stored_name_states_that_it_already_exists() {
    let longest = "n".repeat(128);
    // (case, name, the runtime it was stored with, the runtime the second create asks for)
    let rows: [(&str, &str, &str, &str); 4] = [
        ("the shortest name", "a", "FLINK-1_20", "FLINK-1_8"),
        (
            "every admitted separator",
            "probe.app_2-dup",
            "FLINK-1_8",
            "ZEPPELIN-FLINK-3_0",
        ),
        ("a digits-only name", "42", "FLINK-2_3", "FLINK-1_11"),
        (
            "the longest name",
            longest.as_str(),
            "FLINK-1_11",
            "FLINK-1_20",
        ),
    ];

    let router = router();
    for (case, name, stored_runtime, second_runtime) in rows {
        let (status, created) =
            call(&router, "CreateApplication", &create_body(name, stored_runtime)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateApplication got {status} {created}"
        );

        let (status, refused) =
            call(&router, "CreateApplication", &create_body(name, second_runtime)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a stored name, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceInUseException",
            "case {case:?}: expected ResourceInUseException, got {refused}"
        );
        let expected = format!("Application '{name}' already exists.");
        let actual = error_message(&refused);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );

        // The refused create changed nothing: the stored application is still the one the
        // first call created.
        let stored = describe(&router, name).await;
        assert_eq!(
            stored["RuntimeEnvironment"].as_str(),
            Some(stored_runtime),
            "case {case:?}: a refused create must leave the stored application alone, got \
             {stored}"
        );
        assert_eq!(
            stored["ApplicationVersionId"].as_i64(),
            Some(1),
            "case {case:?}: a refused create must not version the application, got {stored}"
        );
    }
}

// ---------------------------------------------------------------------------
// Snapshot creation and the application's status
// ---------------------------------------------------------------------------

/// Ask for a snapshot and return `(status, body)`.
async fn snapshot(
    router: &smithy_server_runtime::MultiServiceRouter,
    application: &str,
    name: &str,
) -> (u16, Value) {
    call(
        router,
        "CreateApplicationSnapshot",
        &json!({"ApplicationName": application, "SnapshotName": name}),
    )
    .await
}

/// Read a snapshot back and return `(status, body)`.
async fn described_snapshot(
    router: &smithy_server_runtime::MultiServiceRouter,
    application: &str,
    name: &str,
) -> (u16, Value) {
    call(
        router,
        "DescribeApplicationSnapshot",
        &json!({"ApplicationName": application, "SnapshotName": name}),
    )
    .await
}

/// Drive the rule over whatever status `application` is in at this instant, and return
/// that status: a snapshot of a RUNNING application is taken and readable, and in any
/// other status it is refused with the modelled `InvalidRequestException` stating that
/// status, storing nothing.
///
/// The status is READ rather than passed in, so a phase whose transient status the clock
/// has already settled is still asserted — against the status the service reports for it —
/// rather than racing the transition.
async fn assert_snapshot_rule(
    router: &smithy_server_runtime::MultiServiceRouter,
    application: &str,
    phase: &str,
) -> String {
    let status = describe(router, application).await["ApplicationStatus"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let snapshot_name = format!("snap-at-{phase}");
    let (http_status, body) = snapshot(router, application, &snapshot_name).await;

    if status == "RUNNING" {
        assert_eq!(
            http_status, 200,
            "case {phase:?}/RUNNING: expected the snapshot to be taken, got {http_status} \
             {body}"
        );
        let (http_status, described) = described_snapshot(router, application, &snapshot_name).await;
        assert_eq!(
            (http_status, described["SnapshotDetails"]["SnapshotName"].as_str()),
            (200, Some(snapshot_name.as_str())),
            "case {phase:?}/RUNNING: expected the snapshot to be stored, got {http_status} \
             {described}"
        );
        return status;
    }

    assert_eq!(
        http_status, 400,
        "case {phase:?}/{status}: expected HTTP 400, got {http_status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidRequestException",
        "case {phase:?}/{status}: expected InvalidRequestException, got {body}"
    );
    let expected = format!(
        "Application {application} is in {status} status. Snapshot creation is only \
         allowed when application is in RUNNING status"
    );
    let actual = error_message(&body);
    assert_eq!(
        actual, expected,
        "case {phase:?}/{status}: expected {expected:?}, got {actual:?}"
    );

    let (http_status, described) = described_snapshot(router, application, &snapshot_name).await;
    assert_eq!(
        (http_status, error_code(&described).as_str()),
        (400, "ResourceNotFoundException"),
        "case {phase:?}/{status}: a refused snapshot must store nothing, got {http_status} \
         {described}"
    );
    status
}

/// `CreateApplicationSnapshot` takes a snapshot of a RUNNING application and refuses one
/// of an application in any other status with HTTP 400 `InvalidRequestException`, stating
/// the status it is in and the status required.
///
/// The phases span the lifecycle an application is driven through — a create (which leaves
/// it READY, where a snapshot is refused), straight after a start and straight after a
/// stop (the transient STARTING and STOPPING, or the settled status if the clock got there
/// first), and the settled RUNNING, where the snapshot is taken and read back — so the
/// rule is asserted about the status the service reports and not about one recorded run.
#[tokio::test]
async fn a_snapshot_outside_running_is_refused_as_an_invalid_request() {
    let router = router();
    let application = "gate-app";
    create_startable(&router, application, "FLINK-1_20").await;

    // A create leaves the application READY: it holds no running state yet, and nothing
    // has been asked of it, so no transition is pending.
    let status = assert_snapshot_rule(&router, application, "created").await;
    assert_eq!(
        status, "READY",
        "case \"created\": a create leaves the application READY, got {status:?}"
    );

    // Straight after the start: the start is asynchronous, so this is the transient
    // STARTING until the clock makes RUNNING due.
    let (http_status, started) = call(
        &router,
        "StartApplication",
        &json!({"ApplicationName": application}),
    )
    .await;
    assert_eq!(
        http_status, 200,
        "StartApplication got {http_status} {started}"
    );
    assert_snapshot_rule(&router, application, "starting").await;

    // RUNNING is the status a snapshot is taken in.
    tokio::time::sleep(SETTLE_WAIT).await;
    let status = assert_snapshot_rule(&router, application, "running").await;
    assert_eq!(
        status, "RUNNING",
        "case \"running\": the clock owed RUNNING, got {status:?}"
    );

    // Straight after the stop: on the way out of RUNNING there is no longer a running
    // state to capture.
    let (http_status, stopped) = call(
        &router,
        "StopApplication",
        &json!({"ApplicationName": application}),
    )
    .await;
    assert_eq!(http_status, 200, "StopApplication got {http_status} {stopped}");
    let status = assert_snapshot_rule(&router, application, "stopping").await;
    assert_ne!(
        status, "RUNNING",
        "case \"stopping\": a stopped application is no longer RUNNING, got {status:?}"
    );
}

// ---------------------------------------------------------------------------
// A snapshot the application holds no record of
// ---------------------------------------------------------------------------

/// `DescribeApplicationSnapshot` reports a snapshot the application holds no record of
/// with HTTP 400 `ResourceNotFoundException`, quoting the snapshot the request named and
/// naming the application plainly — the scope the snapshot was looked up in — while a
/// request naming an application that is not stored at all is answered about the
/// APPLICATION instead: the parameter violation the snapshot operations give an
/// application miss, stated over the account the name was resolved in.
///
/// The rows span the `SnapshotName` space (len 1..256, `^[a-zA-Z0-9_.-]+$`) and the
/// `ApplicationName` space, and one stored snapshot of each application is read back
/// successfully, so the rule is about absence and not about refusing every read.
#[tokio::test]
async fn a_snapshot_nothing_stored_is_stated_over_its_application() {
    let longest_snapshot = "s".repeat(256);
    let absent_snapshots = [
        ("the shortest name", "s"),
        ("every admitted separator", "snap.2_final-copy"),
        ("a digits-only name", "7"),
        ("the longest name", longest_snapshot.as_str()),
    ];

    let router = router();
    for application in ["probe-app", "probe.app_2-reader"] {
        create_startable(&router, application, "FLINK-1_20").await;
        let (status, started) = call(
            &router,
            "StartApplication",
            &json!({"ApplicationName": application}),
        )
        .await;
        assert_eq!(status, 200, "StartApplication got {status} {started}");
        tokio::time::sleep(SETTLE_WAIT).await;
        let (status, taken) = snapshot(&router, application, "stored-snap").await;
        assert_eq!(status, 200, "CreateApplicationSnapshot got {status} {taken}");

        // The snapshot that IS stored reads back, so a miss is a miss about this record.
        let (status, described) = described_snapshot(&router, application, "stored-snap").await;
        assert_eq!(
            (status, described["SnapshotDetails"]["SnapshotName"].as_str()),
            (200, Some("stored-snap")),
            "case {application:?}: expected the stored snapshot, got {status} {described}"
        );

        for (case, name) in absent_snapshots {
            let (status, refused) = described_snapshot(&router, application, name).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {refused}"
            );
            let expected =
                format!("Snapshot '{name}' does not exist for application {application}.");
            let actual = error_message(&refused);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                !actual.contains(&format!("'{application}'")),
                "case {case:?}: the application a snapshot belongs to is named plainly, got \
                 {actual:?}"
            );
        }
    }

    // A name no application is stored under is reported about the APPLICATION, whichever
    // snapshot was asked for: the snapshot operations refuse it as a parameter that names
    // no application in this account.
    for (case, name) in absent_snapshots {
        let (status, refused) = described_snapshot(&router, "no-such-app", name).await;
        let expected =
            format!("Application 'no-such-app' does not exist under account '{ACCOUNT}'.");
        let actual = error_message(&refused);
        assert_eq!(
            (status, error_code(&refused).as_str(), actual.as_str()),
            (400, "InvalidArgumentException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} {refused}"
        );
    }
}

// ---------------------------------------------------------------------------
// The order an enumerated value set is stated in
// ---------------------------------------------------------------------------

/// The value set `values` is stated in: lexicographic order, whatever order it arrives in.
fn stated_order(values: &[&str]) -> String {
    let mut sorted: Vec<&str> = values.to_vec();
    sorted.sort_unstable();
    sorted.join(", ")
}

/// One member a request can carry a value outside its enumerated type's set in: where it
/// sits (`operation`, `path`), the request that carries it, the value submitted, and the
/// set the type admits.
struct EnumCase {
    case: &'static str,
    operation: &'static str,
    body: Value,
    path: &'static str,
    submitted: &'static str,
    values: &'static [&'static str],
    /// Whether `values` is already written in the order the refusal states it — true for a
    /// shape this service's own refusal pins the order of (`stated_enum_value_set.rs`), false
    /// for one stated lexicographically, which is sorted here rather than written out.
    as_listed: bool,
}

/// A value outside a modelled enumerated type is refused with HTTP 400
/// `ValidationException` whose clause states the admissible set in LEXICOGRAPHIC order —
/// not the order the model declares the type's members in.
///
/// The rows span the enumerated types this model binds into a request and the ways a
/// member reaches one: two members of the top-level `CreateApplication` input, two nested
/// inside its `ApplicationConfiguration`, and one in each of two other operations — so the
/// rule is about every enum of this service rather than the one the issue cited. Each
/// expected set is the generated value list for that type
/// (`src/ops/types/shared_types.rs`, which the model's own enum shapes generate), sorted
/// here rather than taken as it is listed — except the shapes whose set or order the SERVICE
/// states rather than the model (`RuntimeEnvironment` and `LogLevel`;
/// `stated_enum_value_set.rs` owns that rule).
#[tokio::test]
async fn an_enumerated_value_set_is_stated_in_lexicographic_order() {
    let base = create_body("enum-probe", "FLINK-1_20");
    let rows: [EnumCase; 6] = [
        EnumCase {
            case: "the runtime a create names",
            operation: "CreateApplication",
            body: create_body("enum-probe", "FLINK-99_9"),
            path: "runtimeEnvironment",
            submitted: "FLINK-99_9",
            values: NAMED_RUNTIME_ENVIRONMENT_VALUES,
            as_listed: true,
        },
        EnumCase {
            case: "the mode a create names",
            operation: "CreateApplication",
            body: {
                let mut body = base.clone();
                body["ApplicationMode"] = json!("BATCH");
                body
            },
            path: "applicationMode",
            submitted: "BATCH",
            values: APPLICATION_MODE_VALUES,
            as_listed: false,
        },
        EnumCase {
            case: "a member nested in the application configuration",
            operation: "CreateApplication",
            body: {
                let mut body = base.clone();
                body["ApplicationConfiguration"] = json!({
                    "ApplicationCodeConfiguration": {"CodeContentType": "JARFILE"}
                });
                body
            },
            path: "applicationConfiguration.applicationCodeConfiguration.codeContentType",
            submitted: "JARFILE",
            values: CODE_CONTENT_TYPE_VALUES,
            as_listed: false,
        },
        EnumCase {
            case: "a member nested three structures deep",
            operation: "CreateApplication",
            body: {
                let mut body = base.clone();
                body["ApplicationConfiguration"] = json!({
                    "FlinkApplicationConfiguration": {
                        "MonitoringConfiguration": {
                            "ConfigurationType": "CUSTOM",
                            "LogLevel": "TRACE"
                        }
                    }
                });
                body
            },
            path: "applicationConfiguration.flinkApplicationConfiguration.\
                   monitoringConfiguration.logLevel",
            submitted: "TRACE",
            values: STATED_LOG_LEVEL_VALUES,
            as_listed: true,
        },
        EnumCase {
            case: "the url type a presigned-url request names",
            operation: "CreateApplicationPresignedUrl",
            body: json!({"ApplicationName": "enum-probe", "UrlType": "FLINK_SQL_URL"}),
            path: "urlType",
            submitted: "FLINK_SQL_URL",
            values: URL_TYPE_VALUES,
            as_listed: false,
        },
        EnumCase {
            case: "the restore type a start names",
            operation: "StartApplication",
            body: json!({
                "ApplicationName": "enum-probe",
                "RunConfiguration": {
                    "ApplicationRestoreConfiguration": {
                        "ApplicationRestoreType": "RESTORE_FROM_ANY_SNAPSHOT"
                    }
                }
            }),
            path: "runConfiguration.applicationRestoreConfiguration.applicationRestoreType",
            submitted: "RESTORE_FROM_ANY_SNAPSHOT",
            values: APPLICATION_RESTORE_TYPE_VALUES,
            as_listed: false,
        },
    ];

    let router = router();
    let (status, created) = call(
        &router,
        "CreateApplication",
        &with_code_content(base.clone()),
    )
    .await;
    assert_eq!(status, 200, "CreateApplication got {status} {created}");

    for EnumCase {
        case,
        operation,
        body,
        path,
        submitted,
        values,
        as_listed,
    } in rows
    {
        let (status, refused) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {refused}"
        );
        let stated = if as_listed {
            values.join(", ")
        } else {
            stated_order(values)
        };
        let expected = format!(
            "1 validation error detected: Value '{submitted}' at '{path}' failed to \
             satisfy constraint: Member must satisfy enum value set: [{stated}]"
        );
        let actual = error_message(&refused);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // The model declares `RuntimeEnvironment` in release order, oldest family first, so
    // that order is what a set stated as the model declares it would open with.
    let (_, refused) = call(
        &router,
        "CreateApplication",
        &create_body("enum-probe", "FLINK-99_9"),
    )
    .await;
    let actual = error_message(&refused);
    assert!(
        !actual.contains("SQL-1_0, FLINK-1_6"),
        "case \"declaration order\": the set must not be stated as the model declares it, \
         got {actual:?}"
    );
}

// ---------------------------------------------------------------------------
// A per-KPU parallelism past the one the service runs an application at
// ---------------------------------------------------------------------------

/// A `ParallelismPerKPU` past the value this service runs an application at is refused with
/// HTTP 400 `InvalidArgumentException` worded as one sentence: it names the member, the
/// application the configuration was supplied for — taken verbatim from the request — and
/// the supported LIMIT, whose value follows the word "limit" directly.
///
/// The rows span both variable parts of the sentence at once — the `ApplicationName` space
/// (len 1..128, `^[a-zA-Z0-9_.-]+$`) and the magnitudes a value past the supported ceiling
/// takes: the first value past it, a value far past it, and the largest an `integer` carries
/// — and each row is asserted on the create that SUPPLIES the configuration and on the
/// update that REPLACES it, because one rule words both paths. Which values the service runs
/// an application at, and that a refused call stores nothing, is the predicate's own rule,
/// owned by `modeled_client_errors.rs`.
#[tokio::test]
async fn a_parallelism_per_kpu_past_the_ceiling_states_the_supported_limit() {
    let longest = "p".repeat(128);
    // (case, the application the configuration is supplied for, the value configured)
    let rows: [(&str, &str, i32); 4] = [
        (
            "the shortest name, the first value past the ceiling",
            "p",
            MAX_PARALLELISM_PER_KPU + 1,
        ),
        (
            "every admitted separator, a value far past the ceiling",
            "par.probe_2-app",
            4_096,
        ),
        (
            "a digits-only name, the largest an integer carries",
            "7",
            i32::MAX,
        ),
        (
            "the longest name, one past the ceiling",
            longest.as_str(),
            MAX_PARALLELISM_PER_KPU + 1,
        ),
    ];

    for (case, name, per_kpu) in rows {
        let router = router();
        let expected = format!(
            "FlinkApplicationParallelismPerKPU provided for the application {name} should be \
             a positive integer and should not be larger than the supported limit \
             {MAX_PARALLELISM_PER_KPU}"
        );

        let mut body = create_body(name, "FLINK-1_20");
        body["ApplicationConfiguration"] = json!({
            "FlinkApplicationConfiguration": {
                "ParallelismConfiguration": {
                    "ConfigurationType": "CUSTOM",
                    "ParallelismPerKPU": per_kpu,
                }
            }
        });
        let (status, refused) = call(&router, "CreateApplication", &body).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "InvalidArgumentException"),
            "case {case:?}: expected the create to be refused, got {status} {refused}"
        );
        let actual = error_message(&refused);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );

        // The update that replaces the parallelism of a stored application states the same
        // sentence, for the application the update names.
        let (status, created) = call(
            &router,
            "CreateApplication",
            &create_body(name, "FLINK-1_20"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateApplication got {status} {created}"
        );
        let (status, refused) = call(
            &router,
            "UpdateApplication",
            &json!({
                "ApplicationName": name,
                "CurrentApplicationVersionId": 1,
                "ApplicationConfigurationUpdate": {
                    "FlinkApplicationConfigurationUpdate": {
                        "ParallelismConfigurationUpdate": {
                            "ConfigurationTypeUpdate": "CUSTOM",
                            "ParallelismPerKPUUpdate": per_kpu,
                        }
                    }
                },
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "InvalidArgumentException"),
            "case {case:?}: expected the update to be refused, got {status} {refused}"
        );
        let actual = error_message(&refused);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The ENHANCED snapshot surface: one sentence per surface, per refusal class
// ---------------------------------------------------------------------------

/// The `RuntimeEnvironment` an application taking ENHANCED snapshots runs on: Apache Flink
/// 1.20 is the earliest generation the mode is offered on
/// (`ApplicationSnapshotConfiguration$SnapshotMode`: "the application must use Apache Flink
/// version 1.20 or later").
const ENHANCED_RUNTIME: &str = "FLINK-1_20";

/// The `SnapshotMode` an application whose snapshots are account-scoped runs under, as the
/// model's `SnapshotMode` enum spells it.
const ENHANCED_MODE: &str = "ENHANCED_SNAPSHOTS";

/// A `SnapshotCreationTimestamp` for a delete of a snapshot nothing stored: the member is
/// required, and a request that never reaches the stored snapshot is refused about the
/// snapshot rather than about the stamp.
const ANY_CREATION_TIMESTAMP: i64 = 1_767_225_600;

/// Create an application that takes ENHANCED snapshots and start it, so `CreateSnapshot` has
/// a running job to capture: a snapshot is taken only of a RUNNING application.
async fn running_enhanced_application(router: &MultiServiceRouter, case: &str, name: &str) {
    let body = create_body_carrying(
        name,
        ENHANCED_RUNTIME,
        &json!({
            "ApplicationMode": runtime_mode(ENHANCED_RUNTIME),
            "ApplicationConfiguration": {
                "ApplicationSnapshotConfiguration": {
                    "SnapshotsEnabled": true,
                    "SnapshotMode": ENHANCED_MODE,
                },
                "ApplicationCodeConfiguration": {
                    "CodeContentType": "PLAINTEXT",
                    "CodeContent": {"TextContent": "-- the application's code"},
                },
            },
        }),
    );
    let (status, created) = call(router, "CreateApplication", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateApplication({name:?}) got {status} {created}"
    );
    let (status, started) = call(router, "StartApplication", &json!({"ApplicationName": name})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartApplication({name:?}) got {status} {started}"
    );
    await_status(router, case, name, "RUNNING").await;
}

/// Take one enhanced snapshot of a running application, asserting the call was accepted.
async fn take_snapshot(router: &MultiServiceRouter, case: &str, application: &str, name: &str) {
    let (status, taken) = call(
        router,
        "CreateSnapshot",
        &json!({"ApplicationName": application, "SnapshotName": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSnapshot({name:?}) got {status} {taken}"
    );
}

/// An enhanced snapshot this account holds no record of is refused per SURFACE: the
/// operations that address the SNAPSHOT itself state the account the name was resolved in and
/// stop there, while the operations that read one of a snapshot's OPERATIONS state only that
/// the snapshot does not exist, as a sentence ending in a period.
///
/// The rows span both surfaces and the `SnapshotV2Name` space (len 1..100,
/// `^[a-zA-Z0-9_.-]+$`): the shortest name, one carrying every admitted separator, a
/// digits-only name and the longest. One snapshot IS stored first and is read back
/// successfully, so what the rows assert is absence and not a blanket refusal. `ExportSnapshot`
/// words the snapshot surface's sentence from the same one place but resolves the destination
/// bucket in Amazon S3 before it looks the snapshot up, so it is driven by the suites that
/// mount that service.
#[tokio::test]
async fn an_absent_enhanced_snapshot_is_worded_per_surface() {
    let case = "an account holding one enhanced snapshot";
    let router = router();
    let application = "enhanced-refusal-wording";
    running_enhanced_application(&router, case, application).await;
    let stored = "enhanced-refusal-wording-snapshot";
    take_snapshot(&router, case, application, stored).await;

    let (status, described) = call(
        &router,
        "DescribeSnapshot",
        &json!({"SnapshotName": stored}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the snapshot that IS stored is served, got {status} {described}"
    );

    let longest = "n".repeat(100);
    let absent = [
        ("the shortest name", "s"),
        ("every admitted separator", "snap.2_final-copy"),
        ("a digits-only name", "7"),
        ("the longest name", longest.as_str()),
    ];
    for (named, name) in absent {
        let for_account =
            format!("Snapshot '{name}' does not exist for account '{ACCOUNT}'");
        let stated_alone = format!("Snapshot '{name}' does not exist.");
        // (operation, request, the sentence that operation's surface words the miss with)
        let rows: [(&str, Value, &str); 4] = [
            (
                "DescribeSnapshot",
                json!({"SnapshotName": name}),
                for_account.as_str(),
            ),
            (
                "DeleteSnapshot",
                json!({
                    "SnapshotName": name,
                    "SnapshotCreationTimestamp": ANY_CREATION_TIMESTAMP,
                }),
                for_account.as_str(),
            ),
            (
                "DescribeSnapshotOperation",
                json!({"SnapshotName": name, "SnapshotOperationId": "operation-1"}),
                stated_alone.as_str(),
            ),
            (
                "ListSnapshotOperations",
                json!({"SnapshotName": name}),
                stated_alone.as_str(),
            ),
        ];

        for (operation, request, expected) in rows {
            let (status, refused) = call(&router, operation, &request).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ResourceNotFoundException"),
                "case {operation}/{named:?}: expected 400 ResourceNotFoundException, got \
                 {status} {refused}"
            );
            let actual = error_message(&refused);
            assert_eq!(
                actual, expected,
                "case {operation}/{named:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// The four `ListSnapshots` filters, with a value each row can set them to: the application a
/// snapshot was taken from, and one member of each of the three enumerated filters
/// (`SnapshotStatus`, `SnapshotInitiator`, `SnapshotInitiatorOperation`, from
/// `smithy_query(query="operation",operation="ListSnapshots")`).
const LIST_SNAPSHOTS_FILTERS: [(&str, &str); 4] = [
    ("SourceApplicationName", "probe-app"),
    ("SnapshotStatus", "READY"),
    ("SnapshotInitiator", "USER"),
    ("SnapshotInitiatorOperation", "CreateSnapshot"),
];

/// A `ListSnapshots` body naming each member of `members`, in the order given, with that
/// member's value from [`LIST_SNAPSHOTS_FILTERS`].
fn list_snapshots_body(members: &[&str]) -> Value {
    let mut body = json!({});
    for member in members {
        let (_, value) = LIST_SNAPSHOTS_FILTERS
            .iter()
            .find(|(name, _)| name == member)
            .unwrap_or_else(|| panic!("{member} is one of this operation's filters"));
        body[*member] = json!(value);
    }
    body
}

/// `ListSnapshots` admits ONE filter per request, and a request naming more names the
/// offending members back to the caller before enumerating the whole admissible set.
///
/// The rows span every pair of the four filters the model declares, a triple and the whole
/// set, with one row writing its members in a different order from the sentence's, so what is
/// asserted is that the refusal names the filters the REQUEST carried in the one order this
/// operation enumerates them, with the serial comma the sentence takes once more than two
/// collided. Each filter ALONE is served, so the rule is about collision and not about
/// refusing a filtered listing.
#[tokio::test]
async fn list_snapshots_names_the_filters_a_request_collided_on() {
    // (case, the members the request names, the fragment naming them back)
    let rows: [(&str, &[&str], &str); 8] = [
        (
            "the application and the status",
            &["SourceApplicationName", "SnapshotStatus"],
            "SourceApplicationName and SnapshotStatus",
        ),
        (
            "the application and the initiator",
            &["SourceApplicationName", "SnapshotInitiator"],
            "SourceApplicationName and SnapshotInitiator",
        ),
        (
            "the application and the initiating operation",
            &["SourceApplicationName", "SnapshotInitiatorOperation"],
            "SourceApplicationName and SnapshotInitiatorOperation",
        ),
        (
            "the status and the initiator",
            &["SnapshotStatus", "SnapshotInitiator"],
            "SnapshotStatus and SnapshotInitiator",
        ),
        (
            "the status and the initiating operation",
            &["SnapshotStatus", "SnapshotInitiatorOperation"],
            "SnapshotStatus and SnapshotInitiatorOperation",
        ),
        (
            "the initiator and the initiating operation",
            &["SnapshotInitiator", "SnapshotInitiatorOperation"],
            "SnapshotInitiator and SnapshotInitiatorOperation",
        ),
        (
            "three filters, written in another order",
            &["SnapshotInitiator", "SnapshotStatus", "SourceApplicationName"],
            "SourceApplicationName, SnapshotStatus, and SnapshotInitiator",
        ),
        (
            "every filter the model declares",
            &[
                "SourceApplicationName",
                "SnapshotStatus",
                "SnapshotInitiator",
                "SnapshotInitiatorOperation",
            ],
            "SourceApplicationName, SnapshotStatus, SnapshotInitiator, and \
             SnapshotInitiatorOperation",
        ),
    ];

    let router = router();
    for (case, members, named_back) in rows {
        let expected = format!(
            "ListSnapshots accepts one filter per request, but this request specified \
             {named_back}. Specify only one of SourceApplicationName, SnapshotStatus, \
             SnapshotInitiator, or SnapshotInitiatorOperation."
        );
        let (status, refused) = call(&router, "ListSnapshots", &list_snapshots_body(members)).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "InvalidArgumentException"),
            "case {case:?}: expected 400 InvalidArgumentException, got {status} {refused}"
        );
        let actual = error_message(&refused);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    for (member, _) in LIST_SNAPSHOTS_FILTERS {
        let (status, listed) = call(&router, "ListSnapshots", &list_snapshots_body(&[member])).await;
        assert_eq!(
            status, 200,
            "case {member:?} alone: one filter is served, got {status} {listed}"
        );
    }
}

/// `ListSnapshotOperations` admits ONE of its two filters per request, and names both of them
/// as fixed text — there being only one way for a request to break that rule — rather than
/// echoing what the request carried.
///
/// The rows span the enumerated values each filter admits, and the refusal is asserted for a
/// snapshot that exists and for one that does not: the filters are judged on the request
/// alone, so the collision is reported before any snapshot is looked up. Each filter alone is
/// served for the snapshot that exists.
#[tokio::test]
async fn list_snapshot_operations_states_both_its_filters_as_fixed_text() {
    let case = "an account holding one enhanced snapshot";
    let router = router();
    let application = "enhanced-filter-wording";
    running_enhanced_application(&router, case, application).await;
    let stored = "enhanced-filter-wording-snapshot";
    take_snapshot(&router, case, application, stored).await;

    let expected =
        "Only one filter (SnapshotOperation or SnapshotOperationStatus) may be specified at a \
         time";
    // (case, the snapshot the request names, the two filter values it carries)
    let rows: [(&str, &str, &str, &str); 4] = [
        ("a stored snapshot", stored, "CreateSnapshot", "IN_PROGRESS"),
        ("a stored snapshot, other values", stored, "DeleteSnapshot", "SUCCESSFUL"),
        ("a snapshot nothing stored", "never-stored", "ExportSnapshot", "SUCCESSFUL"),
        ("another absent snapshot", "also.never_stored-2", "ImportSnapshot", "IN_PROGRESS"),
    ];
    for (named, snapshot, operation, operation_status) in rows {
        let (status, refused) = call(
            &router,
            "ListSnapshotOperations",
            &json!({
                "SnapshotName": snapshot,
                "SnapshotOperation": operation,
                "SnapshotOperationStatus": operation_status,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "InvalidArgumentException"),
            "case {named:?}: expected 400 InvalidArgumentException, got {status} {refused}"
        );
        let actual = error_message(&refused);
        assert_eq!(
            actual, expected,
            "case {named:?}: expected {expected:?}, got {actual:?}"
        );
    }

    for filter in [
        json!({"SnapshotName": stored, "SnapshotOperation": "CreateSnapshot"}),
        json!({"SnapshotName": stored, "SnapshotOperationStatus": "IN_PROGRESS"}),
    ] {
        let (status, listed) = call(&router, "ListSnapshotOperations", &filter).await;
        assert_eq!(
            status, 200,
            "case {filter}: one filter is served, got {status} {listed}"
        );
    }
}

/// A snapshot name in the space the service reserves for its own snapshots is refused with the
/// one sentence this service states for it: the reserved prefix, the OPERATION the request
/// made, and what to do about it — and not the name it rejected.
///
/// The rows span both operations that mint a snapshot under a caller's name and the forms a
/// reserved name takes (the bare prefix, the prefix with a separator, the prefix run into the
/// rest of the name); a name that merely resembles the prefix is not refused for that reason.
#[tokio::test]
async fn the_reserved_snapshot_name_prefix_is_refused_naming_the_operation() {
    let router = router();
    let reserved = [
        ("the bare prefix", "SYSTEMSNAPSHOT"),
        ("the prefix with a separator", "SYSTEMSNAPSHOT-mine"),
        ("the prefix run into the name", "SYSTEMSNAPSHOTmine"),
    ];
    for (named, name) in reserved {
        // (operation, the request that names `name`)
        let rows: [(&str, Value); 2] = [
            (
                "CreateSnapshot",
                json!({"ApplicationName": "any-application", "SnapshotName": name}),
            ),
            (
                "ImportSnapshot",
                json!({
                    "SnapshotName": name,
                    "ImportSourceConfiguration": {
                        "SourceType": "S3",
                        "ImportRoleArn": "arn:aws:iam::000000000000:role/kda-snapshot-role",
                        "SourceS3PrefixLocation": {
                            "BucketARN": "arn:aws:s3:::kda-enhanced-snapshots",
                            "KeyPrefix": "savepoints/one",
                        },
                    },
                }),
            ),
        ];
        for (operation, request) in rows {
            let expected = format!(
                "SYSTEMSNAPSHOT prefix is not allowed to be used as snapshot name for \
                 {operation} operation. please retry with a different name."
            );
            let (status, refused) = call(&router, operation, &request).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "InvalidArgumentException"),
                "case {operation}/{named:?}: expected 400 InvalidArgumentException, got \
                 {status} {refused}"
            );
            let actual = error_message(&refused);
            assert_eq!(
                actual, expected,
                "case {operation}/{named:?}: expected {expected:?}, got {actual:?}"
            );
            // The rejected name is not echoed: what distinguishes one reserved name from
            // another is what follows the prefix, so the message carries none of it.
            let beyond_the_prefix = &name["SYSTEMSNAPSHOT".len()..];
            assert!(
                beyond_the_prefix.is_empty() || !actual.contains(beyond_the_prefix),
                "case {operation}/{named:?}: the rejected name is not echoed, got {actual:?}"
            );
        }
    }

    // A name whose prefix only resembles the reserved one is not refused for that reason: the
    // application it names is what this create is then refused about.
    let (status, refused) = call(
        &router,
        "CreateSnapshot",
        &json!({"ApplicationName": "any-application", "SnapshotName": "SYSTEM-mine"}),
    )
    .await;
    let actual = error_message(&refused);
    assert_eq!(
        (status, actual.as_str()),
        (
            400,
            format!("Application any-application does not exist under accountId {ACCOUNT}").as_str()
        ),
        "case a name resembling the reserved prefix: expected the application miss, got \
         {status} {refused}"
    );
}

/// A collection member the request carried NO element in is quoted as the collection it is in
/// the constraint clause: `Value '[]' at '<member path>'`, between the word `Value` and the
/// word `at`, rather than a clause with no value half at all.
///
/// The rows span the operations whose input carries a `@length min 1` collection and both
/// member paths those collections are bound at (`tags` and `tagKeys`,
/// `smithy_query(query="operation",operation="TagResource,UntagResource")`), so what is
/// asserted is the clause's shape and not one operation's. A collection carrying an element
/// is served, so the rule is about the empty one.
#[tokio::test]
async fn an_empty_collection_member_is_quoted_in_its_constraint_clause() {
    let router = router();
    let arn = application_arn("empty-collection-probe");
    // (case, operation, the request carrying an empty collection, the member path, the floor)
    let rows: [(&str, &str, Value, &str, i64); 4] = [
        (
            "the tags a snapshot is created with",
            "CreateSnapshot",
            json!({
                "ApplicationName": "empty-collection-probe",
                "SnapshotName": "empty-collection-snapshot",
                "Tags": [],
            }),
            "tags",
            1,
        ),
        (
            "the tags an application is created with",
            "CreateApplication",
            create_body_carrying(
                "empty-collection-probe",
                ENHANCED_RUNTIME,
                &json!({"ApplicationMode": runtime_mode(ENHANCED_RUNTIME), "Tags": []}),
            ),
            "tags",
            1,
        ),
        (
            "the tags a tagging call assigns",
            "TagResource",
            json!({"ResourceARN": arn, "Tags": []}),
            "tags",
            1,
        ),
        (
            "the tag keys an untagging call removes",
            "UntagResource",
            json!({"ResourceARN": arn, "TagKeys": []}),
            "tagKeys",
            1,
        ),
    ];

    for (case, operation, request, path, floor) in rows {
        let expected = format!(
            "1 validation error detected: Value '[]' at '{path}' failed to satisfy constraint: \
             Member must have length greater than or equal to {floor}"
        );
        let (status, refused) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {refused}"
        );
        let actual = error_message(&refused);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // A collection carrying one element clears the bound: the create is served and the clause
    // above is about the EMPTY collection, not about tagging.
    let (status, created) = call(
        &router,
        "CreateApplication",
        &create_body_carrying(
            "empty-collection-probe",
            ENHANCED_RUNTIME,
            &json!({
                "ApplicationMode": runtime_mode(ENHANCED_RUNTIME),
                "Tags": [{"Key": "owner", "Value": "probe"}],
            }),
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case one tag: a collection carrying an element is served, got {status} {created}"
    );
}

/// The ENHANCED create refuses an application that is not RUNNING with the fixed sentence
/// that surface states for it: the status the operation needs and the retry it asks for, and
/// neither the application the request named nor the status it is in.
///
/// The rows span how an eligible application comes to be out of the RUNNING status — never
/// started, and stopped after a run — and the application names `ApplicationName` admits, so
/// what is asserted is one sentence for every such application rather than one per case. The
/// application IS eligible in every row (the runtime and the mode both admit enhanced
/// snapshots), so the status is what each row is refused about.
#[tokio::test]
async fn the_enhanced_create_refuses_an_application_that_is_not_running() {
    let expected = "Application is not in Running state. Please retry when the application is \
                    running.";
    let router = router();
    // (case, the application's name, whether it is run and stopped before the snapshot)
    let rows: [(&str, &str, bool); 3] = [
        ("an application never started", "not-running-probe", false),
        (
            "an application stopped after a run",
            "stopped.after_a-run",
            true,
        ),
        ("the shortest application name", "x", false),
    ];
    for (case, application, run_and_stop) in rows {
        if run_and_stop {
            running_enhanced_application(&router, case, application).await;
            let (status, stopped) = call(
                &router,
                "StopApplication",
                &json!({"ApplicationName": application}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: StopApplication got {status} {stopped}"
            );
            await_status(&router, case, application, "READY").await;
        } else {
            let body = create_body_carrying(
                application,
                ENHANCED_RUNTIME,
                &json!({
                    "ApplicationMode": runtime_mode(ENHANCED_RUNTIME),
                    "ApplicationConfiguration": {
                        "ApplicationSnapshotConfiguration": {
                            "SnapshotsEnabled": true,
                            "SnapshotMode": ENHANCED_MODE,
                        },
                    },
                }),
            );
            let (status, created) = call(&router, "CreateApplication", &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateApplication got {status} {created}"
            );
        }

        let (status, refused) = call(
            &router,
            "CreateSnapshot",
            &json!({
                "ApplicationName": application,
                "SnapshotName": "not-running-snapshot",
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "InvalidApplicationConfigurationException"),
            "case {case:?}: expected 400 InvalidApplicationConfigurationException, got \
             {status} {refused}"
        );
        let actual = error_message(&refused);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains(application),
            "case {case:?}: the application is not named in this sentence, got {actual:?}"
        );
    }
}

/// The application a snapshot would be taken of is resolved BEFORE the snapshot's own tag
/// ceiling is applied: a request naming an application this account holds no record of is
/// refused about that application, whatever its `Tags` carry.
///
/// The rows span tag counts past the ceiling, so the refusal is not about one count, and the
/// ceiling is asserted to still apply to a request naming an application that IS stored —
/// what moved is which refusal answers first, not whether the quota exists.
#[tokio::test]
async fn the_application_is_resolved_before_the_snapshot_tag_ceiling() {
    let case = "a running application taking enhanced snapshots";
    let router = router();
    let application = "tag-ceiling-probe";
    running_enhanced_application(&router, case, application).await;

    let past_the_ceiling: Vec<Value> = (0..=MAX_USER_TAGS)
        .map(|index| json!({"Key": format!("key-{index}"), "Value": "v"}))
        .collect();
    let well_past: Vec<Value> = (0..MAX_USER_TAGS + 10)
        .map(|index| json!({"Key": format!("key-{index}"), "Value": "v"}))
        .collect();

    for (named, tags) in [
        ("one tag past the ceiling", &past_the_ceiling),
        ("ten tags past the ceiling", &well_past),
    ] {
        let (status, refused) = call(
            &router,
            "CreateSnapshot",
            &json!({
                "ApplicationName": "never-created",
                "SnapshotName": "tag-ceiling-snapshot",
                "Tags": tags,
            }),
        )
        .await;
        let expected = format!("Application never-created does not exist under accountId {ACCOUNT}");
        let actual = error_message(&refused);
        assert_eq!(
            (status, error_code(&refused).as_str(), actual.as_str()),
            (400, "InvalidArgumentException", expected.as_str()),
            "case {named:?}: expected the application miss, got {status} {refused}"
        );

        // The same tags, for the application that IS stored, still meet the ceiling.
        let (status, refused) = call(
            &router,
            "CreateSnapshot",
            &json!({
                "ApplicationName": application,
                "SnapshotName": "tag-ceiling-snapshot",
                "Tags": tags,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "TooManyTagsException"),
            "case {named:?}: expected 400 TooManyTagsException for a stored application, got \
             {status} {refused}"
        );
    }
}

/// A `NextToken` that names no page this service issued is refused naming the token the
/// caller sent, quoted, and the account it was supplied for — one sentence for every
/// paginated reader of this service.
///
/// The rows span the three readers that page (`ListSnapshots`, `ListSnapshotOperations` and
/// `ListApplicationVersions`) and the `NextToken` space (len 1..512): the shortest token, one
/// that looks like a name this account might hold, and the longest. The application and the
/// snapshot each reader resolves first DO exist, so what the rows assert is the token's
/// refusal and not the resource's.
#[tokio::test]
async fn an_unissued_pagination_token_is_refused_naming_the_account() {
    let case = "an account holding one enhanced snapshot";
    let router = router();
    let application = "pagination-token-probe";
    running_enhanced_application(&router, case, application).await;
    let stored = "pagination-token-probe-snapshot";
    take_snapshot(&router, case, application, stored).await;

    let longest = "t".repeat(512);
    let tokens = [
        ("the shortest token", "t"),
        ("a token shaped like a stored name", "probe.snap_2-final"),
        ("the longest token", longest.as_str()),
    ];
    for (named, token) in tokens {
        let expected =
            format!("NextToken '{token}' provided for account {ACCOUNT} is invalid");
        let rows: [(&str, Value); 3] = [
            ("ListSnapshots", json!({"NextToken": token})),
            (
                "ListSnapshotOperations",
                json!({"SnapshotName": stored, "NextToken": token}),
            ),
            (
                "ListApplicationVersions",
                json!({"ApplicationName": application, "NextToken": token}),
            ),
        ];
        for (operation, request) in rows {
            let (status, refused) = call(&router, operation, &request).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "InvalidArgumentException"),
                "case {operation}/{named:?}: expected 400 InvalidArgumentException, got \
                 {status} {refused}"
            );
            let actual = error_message(&refused);
            assert_eq!(
                actual, expected,
                "case {operation}/{named:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
