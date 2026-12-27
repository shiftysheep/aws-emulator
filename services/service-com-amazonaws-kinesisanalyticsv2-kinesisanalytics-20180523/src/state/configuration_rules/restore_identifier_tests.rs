// SPDX-License-Identifier: CC0-1.0

//! The snapshot a restarting application is restored FROM, and what a run configuration can be
//! applied to at all — both driven end to end over the wire this service speaks.
//!
//! THE RULES:
//!
//! 1. `ApplicationRestoreConfiguration`'s `SnapshotName` and `SnapshotArn` are the same selector
//!    expressed under the two snapshot modes, so a restore configuration whose
//!    `ApplicationRestoreType` is the custom-snapshot one names exactly one of them — neither
//!    zero nor both. A request naming a restore configuration that does not is refused HTTP 400
//!    `InvalidArgumentException` with the fixed sentence below, before anything is written, and
//!    the refusal is the same whichever operation of this service wrote the run configuration.
//! 2. a run configuration describes the parameters of a RUN, so an `UpdateApplication` carrying
//!    one is applied only to an application that is RUNNING; one carrying it for an application
//!    in any other status is refused HTTP 400 `InvalidArgumentException`.
//! 3. a refused update mints no version, so the version id the caller already holds is still the
//!    one in force and the SAME request earns the SAME argument refusal rather than a version
//!    conflict.
//!
//! The first table's rows span every `ApplicationRestoreType` the model declares (read from the
//! generated `APPLICATION_RESTORE_TYPE_VALUES`, so a later enum member is covered here without
//! an edit) crossed with each of the four ways a configuration can name the two identifiers —
//! neither, one, the other, both — and each row is driven through BOTH operations that write a
//! run configuration, so the rule is one rule and not two. The second table's rows span the
//! statuses an application settles at, and the update that carries no run configuration at all,
//! so what rule 2 refuses is the combination and not either part of it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ops::types::APPLICATION_RESTORE_TYPE_VALUES;

use super::super::test_wire::{
    await_application_status, call, create_application, create_body, describe_application,
    error_code, error_message, router, ACCOUNT, REGION,
};
use super::RESTORE_FROM_CUSTOM_SNAPSHOT;

/// The sentence this service answers a restore configuration that does not name exactly one
/// snapshot with, spelled out here rather than read from the source, so the suite pins the
/// wording a client reads and not merely that two expressions agree.
const REFUSAL: &str = "Exactly one of SnapshotName (for APPLICATION_SNAPSHOTS_LEGACY \
                       SnapshotMode) or SnapshotArn (for ENHANCED_SNAPSHOTS SnapshotMode) must \
                       be provided for the application restore type : \
                       RESTORE_FROM_CUSTOM_SNAPSHOT";

/// The sentence this service answers an update that applies a run configuration to an
/// application that is not running with.
const NOT_RUNNING_REFUSAL: &str =
    "RunConfigurationUpdate can only be applied to applications that are in RUNNING state.";

/// The name of the snapshot a row restores from, when the row names one at all.
const SNAPSHOT: &str = "restore-source-snapshot";

/// The two operations of this service that WRITE a run configuration, and so carry an
/// `ApplicationRestoreConfiguration` the rule governs.
const WRITERS: [&str; 2] = ["UpdateApplication", "StartApplication"];

/// The snapshot ARN a row restores from, in the form this service mints one in.
fn snapshot_arn() -> String {
    format!("arn:aws:kinesisanalytics:{REGION}:{ACCOUNT}:snapshot/{SNAPSHOT}")
}

/// A `CreateApplication` configuration that takes ENHANCED snapshots and carries the inline code
/// a startable application needs, so one application serves both writers: the enhanced mode is
/// what lets a row naming a `SnapshotArn` reach the rule under test rather than the separate
/// rule that such a snapshot is a capability of an application taking enhanced snapshots.
fn restorable_configuration() -> Value {
    json!({
        "ApplicationSnapshotConfiguration": {
            "SnapshotsEnabled": true,
            "SnapshotMode": "ENHANCED_SNAPSHOTS",
        },
        "ApplicationCodeConfiguration": {
            "CodeContentType": "PLAINTEXT",
            "CodeContent": {"TextContent": "-- the application's code"},
        },
    })
}

/// Send `restore` to `writer` for the application `name`, as the member each of them carries a
/// run configuration in: `UpdateApplication` moves one onto an application at `version`, while
/// `StartApplication` supplies the one the run it begins uses.
async fn write_restore(
    router: &MultiServiceRouter,
    writer: &str,
    name: &str,
    version: i64,
    restore: &Value,
) -> (u16, Value) {
    let body = if writer == "UpdateApplication" {
        json!({
            "ApplicationName": name,
            "CurrentApplicationVersionId": version,
            "RunConfigurationUpdate": {"ApplicationRestoreConfiguration": restore},
        })
    } else {
        json!({
            "ApplicationName": name,
            "RunConfiguration": {"ApplicationRestoreConfiguration": restore},
        })
    };
    call(router, writer, &body).await
}

/// One restore configuration, as the restore type and the identifiers it names.
fn restore_configuration(restore_type: &str, names: bool, arns: bool) -> Value {
    let mut restore = json!({"ApplicationRestoreType": restore_type});
    if names {
        restore["SnapshotName"] = json!(SNAPSHOT);
    }
    if arns {
        restore["SnapshotArn"] = json!(snapshot_arn());
    }
    restore
}

/// Create an application that restores from a snapshot, and answer the version id in force.
async fn restorable_application(router: &MultiServiceRouter, case: &str, name: &str) -> i64 {
    let detail = create_application(
        router,
        case,
        &create_body(name, Some(restorable_configuration())),
    )
    .await;
    detail["ApplicationVersionId"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a version id, got {detail}"))
}

/// Start `name`, which must be startable, and leave it to the clock.
async fn start_application(router: &MultiServiceRouter, case: &str, name: &str) {
    let (status, started) = call(router, "StartApplication", &json!({"ApplicationName": name})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartApplication({name}) must be served, got {status} {started}"
    );
}

/// The `(ApplicationVersionId, ApplicationStatus)` pair a reader reports for `name` right now.
async fn reported(router: &MultiServiceRouter, case: &str, name: &str) -> (Option<i64>, String) {
    let detail = describe_application(router, case, name).await;
    (
        detail["ApplicationVersionId"].as_i64(),
        detail["ApplicationStatus"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

/// RULE 1: a restore from a custom snapshot names exactly one identifier, and every other restore
/// type names what it likes — judged the same way by both operations that write a run
/// configuration.
#[tokio::test]
async fn a_custom_snapshot_restore_names_exactly_one_identifier() {
    // (how the row names the two identifiers): neither, one, the other, both.
    let identifiers: [(&str, bool, bool); 4] = [
        ("naming neither identifier", false, false),
        ("naming the snapshot name", true, false),
        ("naming the snapshot ARN", false, true),
        ("naming both identifiers", true, true),
    ];

    for writer in WRITERS {
        // Every `ApplicationRestoreType` the model declares, crossed with the four ways of
        // naming the identifiers, so the rule is stated over the catalog rather than over the
        // one type it refuses.
        let rows: Vec<(String, &str, bool, bool)> = APPLICATION_RESTORE_TYPE_VALUES
            .iter()
            .flat_map(|restore_type| {
                identifiers.map(|(how, names, arns)| {
                    (format!("{writer} {how} for {restore_type}"), *restore_type, names, arns)
                })
            })
            .collect();

        // One application per row, on one store: an update is applied to a RUNNING application
        // (rule 2), so every one of them is started together and the clock makes them all
        // running at once rather than once per row.
        let router = router();
        let mut applications = Vec::new();
        for (index, (case, ..)) in rows.iter().enumerate() {
            let name = format!("restore-{}-{index}", writer.to_lowercase());
            let version = restorable_application(&router, case, &name).await;
            if writer == "UpdateApplication" {
                start_application(&router, case, &name).await;
            }
            applications.push((name, version));
        }
        if writer == "UpdateApplication" {
            for ((name, _), (case, ..)) in applications.iter().zip(rows.iter()) {
                await_application_status(&router, case, name, "RUNNING").await;
            }
        }

        for ((case, restore_type, names, arns), (name, version)) in
            rows.into_iter().zip(applications)
        {
            let case = case.as_str();
            let refused = restore_type == RESTORE_FROM_CUSTOM_SNAPSHOT && names == arns;
            let restore = restore_configuration(restore_type, names, arns);
            let before = reported(&router, case, &name).await;

            let (status, answered) = write_restore(&router, writer, &name, version, &restore).await;

            if !refused {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the request to be served, got {status} {answered}"
                );
                // A served update is readable back: the configuration it wrote is the one a
                // later reader reports, under the version it minted.
                if writer == "UpdateApplication" {
                    let detail = describe_application(&router, case, &name).await;
                    assert_eq!(
                        (
                            detail["ApplicationVersionId"].as_i64(),
                            &detail["ApplicationConfigurationDescription"]
                                ["RunConfigurationDescription"]
                                ["ApplicationRestoreConfigurationDescription"],
                        ),
                        (Some(version + 1), &restore),
                        "case {case:?}: expected version {} restoring from {restore}, got {detail}",
                        version + 1
                    );
                }
                continue;
            }

            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "InvalidArgumentException"),
                "case {case:?}: expected 400 InvalidArgumentException, got {status} {answered}"
            );
            assert_eq!(
                error_message(&answered),
                REFUSAL,
                "case {case:?}: expected the exactly-one-identifier refusal, got {answered}"
            );
            // Nothing the refused request named was written: the version and the status a later
            // caller reads are the ones it read before the call.
            assert_eq!(
                reported(&router, case, &name).await,
                before,
                "case {case:?}: expected the refused request to leave {before:?} as it was"
            );
        }
    }
}

/// RULE 2: a run configuration is applied only to an application that is RUNNING, and an update
/// carrying none is applied whatever the application is doing.
#[tokio::test]
async fn a_run_configuration_update_is_applied_only_to_a_running_application() {
    // (case, whether the application is started first, whether the update carries a run
    //  configuration, the error code expected — "" when served)
    let rows: [(&str, bool, bool, &str); 3] = [
        (
            "a run configuration for an application that has not been started",
            false,
            true,
            "InvalidArgumentException",
        ),
        ("a run configuration for a running application", true, true, ""),
        (
            "no run configuration at all for an application that has not been started",
            false,
            false,
            "",
        ),
    ];

    for (index, (case, started, carries_run_configuration, expected)) in
        rows.into_iter().enumerate()
    {
        let router = router();
        let name = format!("run-configuration-status-{index}");
        let version = restorable_application(&router, case, &name).await;
        if started {
            start_application(&router, case, &name).await;
            await_application_status(&router, case, &name, "RUNNING").await;
        }

        let restore = restore_configuration(RESTORE_FROM_CUSTOM_SNAPSHOT, true, false);
        let (status, answered) = if carries_run_configuration {
            write_restore(&router, "UpdateApplication", &name, version, &restore).await
        } else {
            call(
                &router,
                "UpdateApplication",
                &json!({
                    "ApplicationName": name,
                    "CurrentApplicationVersionId": version,
                    "ApplicationConfigurationUpdate": {
                        "ApplicationSnapshotConfigurationUpdate": {"SnapshotsEnabledUpdate": false},
                    },
                }),
            )
            .await
        };

        if expected.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} {answered}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, expected),
            "case {case:?}: expected 400 {expected}, got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            NOT_RUNNING_REFUSAL,
            "case {case:?}: expected the not-running refusal, got {answered}"
        );
    }
}

/// RULE 3: a refused restore update mints no version, so the version id the caller holds is still
/// the one in force and the same request earns the same ARGUMENT refusal rather than a version
/// conflict.
#[tokio::test]
async fn a_refused_restore_update_mints_no_version() {
    let case = "an update restoring from a custom snapshot it does not name";
    let router = router();
    let name = "restore-version-hold";
    let version = restorable_application(&router, case, name).await;
    start_application(&router, case, name).await;
    await_application_status(&router, case, name, "RUNNING").await;
    let restore = restore_configuration(RESTORE_FROM_CUSTOM_SNAPSHOT, false, false);

    // The SAME request, twice, against the SAME version id: the second attempt is the one that
    // would be answered as a stale version had the first minted one.
    for attempt in 1..=2 {
        let (status, answered) =
            write_restore(&router, "UpdateApplication", name, version, &restore).await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "InvalidArgumentException"),
            "case {case:?} attempt {attempt}: expected 400 InvalidArgumentException, got {status} \
             {answered}"
        );
        assert_eq!(
            error_message(&answered),
            REFUSAL,
            "case {case:?} attempt {attempt}: expected the exactly-one-identifier refusal, got \
             {answered}"
        );
        assert_eq!(
            describe_application(&router, case, name).await["ApplicationVersionId"].as_i64(),
            Some(version),
            "case {case:?} attempt {attempt}: expected the version still at {version}"
        );
    }

    // And the version the caller holds is still the one an update IS accepted against, which is
    // what the refusals above left intact.
    let served = restore_configuration(RESTORE_FROM_CUSTOM_SNAPSHOT, true, false);
    let (status, answered) =
        write_restore(&router, "UpdateApplication", name, version, &served).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the corrected update to be served against version {version}, got \
         {status} {answered}"
    );
}
