// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how the service REFUSES a call on a job's upgrade analysis, and for
//! what a delete of the job leaves of one.
//!
//! The rules under test:
//!
//! * an analysis is addressed by the PAIRING of its `AnalysisId` and the job it belongs to, and
//!   every operation that addresses one refuses `EntityNotFoundException` whenever that pairing
//!   resolves to nothing, whichever way it fails to resolve — in the sentence THAT operation
//!   states for the miss: the two reads name the ANALYSIS as the missing subject and neither of
//!   the two values asked for, so the refusal a client matches does not depend on the request,
//!   while the call that RESUMES one analysis states which pairing it could not resolve;
//! * a `StartJobUpgradeAnalysis` recording a consent against an analysis that is not awaiting
//!   one is refused naming the ANALYSIS the request asked for and the STATUS that analysis is
//!   really in, so a caller can tell which analysis was refused and what blocked it
//!   ("the analysis must be in WAITING_FOR_CONSENT status",
//!   `StartJobUpgradeAnalysisRequest$AnalysisId`);
//! * `DeleteJob` STOPS the analysis of the definition it removes rather than discarding it, so
//!   the analysis still reads back under the same job name and analysis id with the status that
//!   stop left — including once a create has taken the job's name again, which opens an analysis
//!   of its own.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: which operation
//! addresses the analysis and how the pairing fails to resolve, and which status the analysis is
//! in when the consent reaches it. Every call goes over the wire through the shared
//! [`crate::wire`] harness, and the due instants the analysis lifecycle turns on are moved
//! THROUGH THE STORE rather than slept for, so nothing here depends on how fast the host runs.

use serde_json::{json, Value};

use service_com_amazonaws_glue_awsglue::state::{
    AUTO_UPGRADE_STATUS_OBSERVING, AUTO_UPGRADE_STATUS_STOPPED, AUTO_UPGRADE_STATUS_SUCCEEDED,
    AUTO_UPGRADE_STATUS_UPGRADING, UPGRADE_CONSENT_APPROVE, UPGRADE_CONSENT_DECLINE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_auto_version_upgrade_analysis::{
    create_body, emulator_with_engine, given_job_switched_to_auto, make_consent_due,
    make_upgrades_due, observed_metadata,
};
use crate::wire::{call, error_code, error_message, ok};

/// The WHOLE sentence a READ of an analysis states for a pairing that resolves to none. Written
/// out here rather than read from the crate's own constant, so this suite pins the wording.
const READ_NOT_FOUND: &str = "Analysis Id for Job name is not found.";

/// The WHOLE sentence a STOP states for the same miss — the read's sentence in the stop's own
/// words, which is why neither operation may borrow the other's.
const STOP_NOT_FOUND: &str = "AnalysisId for job name is not found";

/// An `AnalysisId` of the published form (`^ja-[0-9a-f]{8}-…$`) that no job holds.
const ABSENT_ANALYSIS: &str = "ja-11111111-2222-3333-4444-555555555555";

/// The sentence a `StartJobUpgradeAnalysis` states for a pairing that resolves to no analysis:
/// fixed text around the analysis and the job the request named.
fn resume_not_found(analysis_id: &str, job_name: &str) -> String {
    format!("Analysis {analysis_id} not found for job {job_name}.")
}

/// The `AnalysisId` the assessment of `name` reports.
async fn analysis_of(router: &MultiServiceRouter, name: &str) -> String {
    let metadata = observed_metadata(router, name).await;
    metadata
        .get("AnalysisId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the assessment of {name:?} must name its analysis"))
        .to_string()
}

/// The `status` a read of the analysis `analysis_id` of `job` reports.
async fn read_status(router: &MultiServiceRouter, job: &str, analysis_id: &str) -> String {
    let read = ok(
        router,
        "GetJobUpgradeAnalysis",
        &json!({ "jobName": job, "analysisId": analysis_id }),
    )
    .await;
    read.get("status")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a read of {analysis_id:?} must report its status, got {read}"))
        .to_string()
}

/// Every operation that addresses an analysis refuses the same way when the pairing of the job
/// and the analysis resolves to nothing, whichever way it fails to resolve — each in the sentence
/// that operation states for the miss.
///
/// The rows differ along which operation addresses the analysis and along how the pairing fails:
/// an id of the published form no job holds, an id another job holds, and a job this endpoint
/// holds none of at all.
#[tokio::test]
async fn a_pairing_that_resolves_to_no_analysis_is_refused_in_each_operations_own_words() {
    let (router, _engine) = emulator_with_engine();
    for name in ["pairing-holder", "pairing-other"] {
        given_job_switched_to_auto(&router, name, "4.0").await;
    }
    let held = analysis_of(&router, "pairing-holder").await;

    // (case, the operation, the body it is called with, the sentence that operation states)
    let rows: Vec<(String, &str, Value, String)> = ["GetJobUpgradeAnalysis", "StopJobUpgradeAnalysis"]
        .into_iter()
        .flat_map(|operation| {
            let sentence = if operation == "GetJobUpgradeAnalysis" {
                READ_NOT_FOUND
            } else {
                STOP_NOT_FOUND
            }
            .to_string();
            [
                (
                    format!("{operation} for an id no job holds"),
                    operation,
                    json!({ "jobName": "pairing-holder", "analysisId": ABSENT_ANALYSIS }),
                    sentence.clone(),
                ),
                (
                    format!("{operation} for an id another job holds"),
                    operation,
                    json!({ "jobName": "pairing-other", "analysisId": held }),
                    sentence.clone(),
                ),
                (
                    format!("{operation} naming a job this endpoint has none of"),
                    operation,
                    json!({ "jobName": "pairing-absent", "analysisId": held }),
                    sentence,
                ),
            ]
        })
        .chain([
            (
                "StartJobUpgradeAnalysis recording a consent for an id no job holds".to_string(),
                "StartJobUpgradeAnalysis",
                json!({
                    "jobName": "pairing-holder",
                    "analysisId": ABSENT_ANALYSIS,
                    "upgradeConsent": UPGRADE_CONSENT_APPROVE,
                }),
                resume_not_found(ABSENT_ANALYSIS, "pairing-holder"),
            ),
            (
                "StartJobUpgradeAnalysis recording a consent for an id another job holds"
                    .to_string(),
                "StartJobUpgradeAnalysis",
                json!({
                    "jobName": "pairing-other",
                    "analysisId": held,
                    "upgradeConsent": UPGRADE_CONSENT_DECLINE,
                }),
                resume_not_found(&held, "pairing-other"),
            ),
            (
                "StartJobUpgradeAnalysis recording a consent for a job this endpoint has none of"
                    .to_string(),
                "StartJobUpgradeAnalysis",
                json!({
                    "jobName": "pairing-absent",
                    "analysisId": held,
                    "upgradeConsent": UPGRADE_CONSENT_APPROVE,
                }),
                resume_not_found(&held, "pairing-absent"),
            ),
        ])
        .collect();

    for (case, operation, body, expected) in rows {
        let (status, answer) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {answer}"
        );
        assert!(
            error_code(&answer).ends_with("EntityNotFoundException"),
            "case {case:?}: expected EntityNotFoundException, got {answer}"
        );
        let message = error_message(&answer);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the sentence {expected:?}, got {message:?}"
        );
        // The two READS state entirely fixed text: neither names the analysis asked about nor
        // the job it was looked for under, where the RESUME names both.
        if operation != "StartJobUpgradeAnalysis" {
            assert!(
                !message.contains(&held) && !message.contains(ABSENT_ANALYSIS),
                "case {case:?}: the refusal must name no analysis id, got {message:?}"
            );
            assert!(
                !message.contains("pairing-"),
                "case {case:?}: the refusal must name no job, got {message:?}"
            );
        }
    }

    // The analysis the holder does hold is untouched by every one of those refusals.
    let status = read_status(&router, "pairing-holder", &held).await;
    assert_eq!(
        status, AUTO_UPGRADE_STATUS_OBSERVING,
        "the refusals must not have moved the analysis, got {status:?}"
    );
}

/// A consent recorded against an analysis that is NOT awaiting one is refused naming that
/// analysis and the status it is really in.
///
/// The rows differ along the status the analysis is in when the consent reaches it: still
/// observing the job, with its upgrade already under way, and the two statuses an analysis that
/// has ENDED is in. Every one of them is a status the analysis really reached through the API.
#[tokio::test]
async fn a_consent_for_an_analysis_that_is_not_awaiting_one_names_it_and_its_status() {
    // (case, the status the analysis is to be in, how it is driven there)
    let rows: [(&str, &str); 4] = [
        ("an analysis still observing the job", AUTO_UPGRADE_STATUS_OBSERVING),
        ("an analysis whose upgrade is under way", AUTO_UPGRADE_STATUS_UPGRADING),
        ("an analysis whose upgrade is done", AUTO_UPGRADE_STATUS_SUCCEEDED),
        ("an analysis a stop ended", AUTO_UPGRADE_STATUS_STOPPED),
    ];

    for (index, (case, status)) in rows.into_iter().enumerate() {
        let (router, engine) = emulator_with_engine();
        let job = format!("consent-state-{index}");
        given_job_switched_to_auto(&router, &job, "4.0").await;
        let analysis_id = analysis_of(&router, &job).await;

        match status {
            AUTO_UPGRADE_STATUS_OBSERVING => {}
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
        // The analysis really is in that status before the consent reaches it, read back
        // through the API rather than assumed.
        let reached = read_status(&router, &job, &analysis_id).await;
        assert_eq!(
            reached, status,
            "case {case:?}: the analysis must be {status} before the consent, got {reached:?}"
        );

        let (code, answer) = call(
            &router,
            "StartJobUpgradeAnalysis",
            &json!({
                "jobName": job,
                "analysisId": analysis_id,
                "upgradeConsent": UPGRADE_CONSENT_APPROVE,
            }),
        )
        .await;
        assert_eq!(
            code, 400,
            "case {case:?}: expected 400, got {code} with {answer}"
        );
        assert!(
            error_code(&answer).ends_with("ValidationException"),
            "case {case:?}: expected ValidationException, got {answer}"
        );
        let expected = format!(
            "Cannot record upgrade consent for analysis {analysis_id}: it is not awaiting \
             consent (current status: {status})."
        );
        let message = error_message(&answer);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the sentence {expected:?}, got {message:?}"
        );
        // The refused consent decided nothing: the analysis is in the status it was in.
        let after = read_status(&router, &job, &analysis_id).await;
        assert_eq!(
            after, status,
            "case {case:?}: the refusal must not have moved the analysis, got {after:?}"
        );
    }
}

/// The analysis of a definition a delete removed is STOPPED and still readable under the same
/// job name and analysis id — including once a CREATE has taken that name again, which opens an
/// analysis of its own.
#[tokio::test]
async fn the_analysis_of_a_deleted_definition_reads_back_stopped_under_the_freed_name() {
    let (router, _engine) = emulator_with_engine();
    let job = "deleted-and-recreated";
    given_job_switched_to_auto(&router, job, "4.0").await;
    let first = analysis_of(&router, job).await;
    assert_eq!(
        read_status(&router, job, &first).await,
        AUTO_UPGRADE_STATUS_OBSERVING,
        "the switch onto the channel begins an analysis that observes the job"
    );

    ok(&router, "DeleteJob", &json!({ "JobName": job })).await;
    assert_eq!(
        read_status(&router, job, &first).await,
        AUTO_UPGRADE_STATUS_STOPPED,
        "the delete STOPS the analysis rather than discarding it"
    );

    // A create takes the freed name, and a switch onto the channel opens an analysis of the NEW
    // definition: a different id, observing, while the stopped one still reads back.
    ok(
        &router,
        "CreateJob",
        &create_body(job, json!({ "GlueVersion": "4.0", "MaxRetries": 1 })),
    )
    .await;
    ok(
        &router,
        "UpdateJob",
        &json!({
            "JobName": job,
            "JobUpdate": {
                "Role": "arn:aws:iam::000000000000:role/service-role/GlueJobRole",
                "Command": { "Name": "glueetl", "ScriptLocation": "s3://etl-scripts/etl.py" },
                "GlueVersion": "auto",
                "MaxRetries": 1,
            },
        }),
    )
    .await;
    let second = analysis_of(&router, job).await;
    assert_ne!(
        second, first,
        "the definition created under the freed name opens an analysis of its own"
    );
    assert_eq!(
        read_status(&router, job, &second).await,
        AUTO_UPGRADE_STATUS_OBSERVING,
        "the new definition's analysis observes it"
    );
    assert_eq!(
        read_status(&router, job, &first).await,
        AUTO_UPGRADE_STATUS_STOPPED,
        "the analysis the delete stopped still reads back under the same pairing"
    );
}
