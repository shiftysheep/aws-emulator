// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT a read of a job's upgrade analysis answers with.
//!
//! The rule under test: a read of an analysis reports the WHOLE stored assessment — beside its
//! identity and status, the instants it was created and last changed at, the release the job is
//! RUNNING while the assessment has not upgraded it, where the assessment writes its results, and
//! the configuration blocks it runs under (its encryption, logging and run settings, and the data
//! quality check it validates the upgrade against). None of those members is derived from the
//! request: each is read off the record the store holds, so two reads of one analysis answer the
//! same thing and a read changes nothing.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the status the
//! assessment has reached, the release the definition came from, and whether the definition
//! states where the service writes its artefacts. Every call goes over the wire through the
//! shared [`crate::wire`] harness, and the due instants the lifecycle turns on are moved THROUGH
//! THE STORE rather than slept for, so nothing here depends on how fast the host runs.

use serde_json::{json, Value};

use service_com_amazonaws_glue_awsglue::state::{
    AUTO_UPGRADE_STATUS_OBSERVING, AUTO_UPGRADE_STATUS_STOPPED, AUTO_UPGRADE_STATUS_SUCCEEDED,
    AUTO_UPGRADE_STATUS_UPGRADING, AUTO_UPGRADE_STATUS_WAITING_FOR_CONSENT, DEFAULT_GLUE_VERSION,
    UPGRADE_CONSENT_APPROVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_auto_version_upgrade_analysis::{
    emulator_with_engine, make_consent_due, make_upgrades_due, observed_metadata,
};
use crate::wire::{ok, ACCOUNT_ID, REGION};

/// The IAM role every job of this suite runs as.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/GlueJobRole";

/// The script every command of this suite points at.
const SCRIPT_LOCATION: &str = "s3://etl-scripts/etl.py";

/// The argument a definition states the location the service writes its artefacts under:
/// "specifies an Amazon S3 path to a bucket that can be used as a temporary directory for the
/// job" (the `--TempDir` special job parameter). Spelled out here rather than read from the
/// crate's own constant, so this suite pins the key.
const TEMP_DIR_ARGUMENT: &str = "--TempDir";

/// The definition `name` is submitted with: a Spark ETL job that can be retried, on `version`,
/// with `arguments` as its default arguments.
fn definition(version: &str, arguments: &Value) -> Value {
    json!({
        "Role": ROLE_ARN,
        "Command": { "Name": "glueetl", "ScriptLocation": SCRIPT_LOCATION },
        "GlueVersion": version,
        "MaxRetries": 1,
        "DefaultArguments": arguments,
    })
}

/// Create `name` pinned to `pinned` and then SWITCH it onto the automatic release channel, which
/// is the write that owes an assessment, keeping `arguments` across both writes.
///
/// Returns the `AnalysisId` of the assessment that switch began.
async fn given_job_switched_to_auto_with(
    router: &MultiServiceRouter,
    name: &str,
    pinned: &str,
    arguments: &Value,
) -> String {
    let mut create = definition(pinned, arguments);
    create["Name"] = json!(name);
    ok(router, "CreateJob", &create).await;
    ok(
        router,
        "UpdateJob",
        &json!({ "JobName": name, "JobUpdate": definition("auto", arguments) }),
    )
    .await;
    let metadata = observed_metadata(router, name).await;
    metadata
        .get("AnalysisId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the assessment of {name:?} must name its analysis, got {metadata}"))
        .to_string()
}

/// A read of the analysis `analysis_id` of `job`.
async fn read_analysis(router: &MultiServiceRouter, job: &str, analysis_id: &str) -> Value {
    ok(
        router,
        "GetJobUpgradeAnalysis",
        &json!({ "jobName": job, "analysisId": analysis_id }),
    )
    .await
}

/// The seconds since the epoch a timestamp member of `read` carries, as the awsJson1.1 wire form
/// renders one: a number.
fn epoch_seconds(read: &Value, member: &str, case: &str) -> f64 {
    let value = read
        .get(member)
        .unwrap_or_else(|| panic!("case {case:?}: the read must report {member}, got {read}"));
    value.as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: {member} must be an epoch timestamp, got {value}")
    })
}

/// Every member of the record a read answers with, over the statuses an assessment reaches and
/// the two ways a definition states where its artefacts go.
#[tokio::test]
async fn a_read_of_an_analysis_reports_the_whole_stored_record() {
    // (case, the release the definition came from, the location it states for its artefacts, the
    // status the assessment is driven to)
    let rows: [(&str, &str, Option<&str>, &str); 6] = [
        (
            "an assessment still observing the job",
            "4.0",
            None,
            AUTO_UPGRADE_STATUS_OBSERVING,
        ),
        (
            "an assessment of a job that states where its artefacts go",
            "4.0",
            Some("s3://etl-scratch/temp/"),
            AUTO_UPGRADE_STATUS_OBSERVING,
        ),
        (
            "an assessment waiting for the caller's decision",
            "5.0",
            None,
            AUTO_UPGRADE_STATUS_WAITING_FOR_CONSENT,
        ),
        (
            "an assessment whose upgrade is under way",
            "3.0",
            Some("s3://another-bucket/scratch"),
            AUTO_UPGRADE_STATUS_UPGRADING,
        ),
        (
            "an assessment whose upgrade is done",
            "4.0",
            None,
            AUTO_UPGRADE_STATUS_SUCCEEDED,
        ),
        (
            "an assessment a stop ended",
            "5.0",
            None,
            AUTO_UPGRADE_STATUS_STOPPED,
        ),
    ];

    for (index, (case, pinned, stated_location, status)) in rows.into_iter().enumerate() {
        let (router, engine) = emulator_with_engine();
        let job = format!("reported-{index}");
        let arguments = match stated_location {
            Some(location) => json!({ TEMP_DIR_ARGUMENT: location }),
            None => json!({}),
        };
        let analysis_id =
            given_job_switched_to_auto_with(&router, &job, pinned, &arguments).await;

        match status {
            AUTO_UPGRADE_STATUS_OBSERVING => {}
            AUTO_UPGRADE_STATUS_WAITING_FOR_CONSENT => make_consent_due(&engine, &job),
            AUTO_UPGRADE_STATUS_UPGRADING | AUTO_UPGRADE_STATUS_SUCCEEDED => {
                make_consent_due(&engine, &job);
                ok(
                    &router,
                    "StartJobUpgradeAnalysis",
                    &json!({
                        "jobName": job,
                        "analysisId": analysis_id,
                        "upgradeConsent": UPGRADE_CONSENT_APPROVE,
                    }),
                )
                .await;
                if status == AUTO_UPGRADE_STATUS_SUCCEEDED {
                    make_upgrades_due(&engine, &job);
                }
            }
            _ => {
                ok(
                    &router,
                    "StopJobUpgradeAnalysis",
                    &json!({ "jobName": job, "analysisId": analysis_id }),
                )
                .await;
            }
        }

        let read = read_analysis(&router, &job, &analysis_id).await;
        assert_eq!(
            read.get("status").and_then(Value::as_str),
            Some(status),
            "case {case:?}: the assessment must be {status} before the read, got {read}"
        );

        // The release the job is RUNNING: the one it came from for as long as the upgrade this
        // assessment proposes has not been carried out, and the one the assessment targeted once
        // it has.
        let expected_current = if status == AUTO_UPGRADE_STATUS_SUCCEEDED {
            DEFAULT_GLUE_VERSION
        } else {
            pinned
        };
        assert_eq!(
            read.get("currentVersion").and_then(Value::as_str),
            Some(expected_current),
            "case {case:?}: expected currentVersion {expected_current:?}, got {read}"
        );
        assert_eq!(
            read.get("sourceVersion").and_then(Value::as_str),
            Some(pinned),
            "case {case:?}: the assessment names the release it would upgrade from, got {read}"
        );

        // The timestamps are the record's own, and run forward: nothing is last modified before
        // it was created.
        let created = epoch_seconds(&read, "createdOn", case);
        let modified = epoch_seconds(&read, "lastModifiedOn", case);
        assert!(
            created > 0.0,
            "case {case:?}: createdOn must be a real instant, got {created}"
        );
        assert!(
            modified >= created,
            "case {case:?}: expected lastModifiedOn at or after createdOn, got {modified} \
             and {created}"
        );

        // Where the assessment writes its results: the location the definition stated, and
        // otherwise the service's own for this account, Region and analysis.
        let result_path = read
            .get("resultPath")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the read must report resultPath, got {read}"));
        match stated_location {
            Some(location) => assert_eq!(
                result_path, location,
                "case {case:?}: expected the stated location {location:?}, got {result_path:?}"
            ),
            None => assert!(
                result_path.starts_with("s3://")
                    && result_path.contains(ACCOUNT_ID)
                    && result_path.contains(REGION)
                    && result_path.ends_with(&format!("{analysis_id}/")),
                "case {case:?}: expected an Amazon S3 location naming the account, the Region \
                 and {analysis_id}, got {result_path:?}"
            ),
        }

        // The configuration blocks the assessment runs under: an assessment the channel runs by
        // itself states no encryption, logging or run settings of its own, and validates the
        // upgrade against the data quality check the service applies when none is asked for.
        for member in ["encryptionSettings", "logConfiguration", "runConfiguration"] {
            assert_eq!(
                read.get(member),
                Some(&json!({})),
                "case {case:?}: expected {member} as the empty block, got {read}"
            );
        }
        assert_eq!(
            read.get("validationConfigurations"),
            Some(&json!({ "DataQualityCheckType": "NONE" })),
            "case {case:?}: expected the default validation configuration, got {read}"
        );

        // A read REPORTS: a second one answers the same record, timestamps and all.
        let again = read_analysis(&router, &job, &analysis_id).await;
        assert_eq!(
            read, again,
            "case {case:?}: two reads of one analysis answer the same record, got {read} \
             and {again}"
        );
    }
}

/// The analysis of a definition a DELETE removed still reports every member, including where its
/// results went — the record outlives the definition it observed.
#[tokio::test]
async fn the_analysis_of_a_deleted_definition_still_reports_its_record() {
    let (router, _engine) = emulator_with_engine();
    let job = "reported-after-delete";
    let location = "s3://etl-scratch/deleted/";
    let analysis_id = given_job_switched_to_auto_with(
        &router,
        job,
        "4.0",
        &json!({ TEMP_DIR_ARGUMENT: location }),
    )
    .await;
    let before = read_analysis(&router, job, &analysis_id).await;

    ok(&router, "DeleteJob", &json!({ "JobName": job })).await;

    let after = read_analysis(&router, job, &analysis_id).await;
    assert_eq!(
        after.get("status").and_then(Value::as_str),
        Some(AUTO_UPGRADE_STATUS_STOPPED),
        "the delete stops the assessment rather than discarding it, got {after}"
    );
    assert_eq!(
        (
            after.get("resultPath"),
            after.get("createdOn"),
            after.get("currentVersion"),
            after.get("validationConfigurations"),
        ),
        (
            Some(&json!(location)),
            before.get("createdOn"),
            before.get("currentVersion"),
            before.get("validationConfigurations"),
        ),
        "the record the delete left reports what it reported before, got {after} and {before}"
    );
    let created = epoch_seconds(&after, "createdOn", "after the delete");
    let modified = epoch_seconds(&after, "lastModifiedOn", "after the delete");
    assert!(
        modified >= created,
        "the stop is the record's last change, got {modified} and {created}"
    );
}
