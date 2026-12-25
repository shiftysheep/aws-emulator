// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the AUTOMATIC release channel a job definition can sit on, and for the
//! auto-upgrade ASSESSMENT the service runs while it does.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rules under test:
//!
//! * "Set `GlueVersion` to `auto` to turn on automatic version upgrades for the job … for the
//!   job requirements, see Before you start" (`Job$GlueVersion`) — the channel serves only a
//!   Spark ETL job that can be RETRIED, so a write of a definition the channel cannot serve is
//!   refused with `InvalidInputException`, whichever write submitted it;
//! * "`AutoUpgradeMetadata` … is null when the job is not configured to auto" — a definition ON
//!   the channel is observed by exactly one assessment, which exists for as long as it sits
//!   there: the write owes it and the clock makes it due a span later, pinning a concrete
//!   release ENDS it, and a later write back onto the channel begins another;
//! * an analysis is addressed by the job it belongs to together with its `AnalysisId`, so an id
//!   another job's analysis carries names no analysis of this one;
//! * a consent is the answer to ONE analysis, so a `StartJobUpgradeAnalysis` that states one
//!   names the analysis it is consenting to, and a consent outside the modelled enum states no
//!   decision at all.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the write that
//! submitted the definition, the command it names, the retry budget it states, and the way the
//! assessment is ended.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    ComAmazonawsGlueAwsglueState, AUTO_UPGRADE_STATUS_OBSERVING, AUTO_UPGRADE_STATUS_STOPPED,
    AUTO_UPGRADE_STATUS_SUCCEEDED, AUTO_UPGRADE_STATUS_UPGRADING,
    AUTO_UPGRADE_STATUS_WAITING_FOR_CONSENT, DEFAULT_GLUE_VERSION, UPGRADE_CONSENT_APPROVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, emulator_on, error_code, error_message, ok};

/// The IAM role every job of these suites runs as.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/GlueJobRole";

/// The script every command of these suites points at.
const SCRIPT_LOCATION: &str = "s3://etl-scripts/etl.py";

/// An emulator and the engine behind it, so a suite can move a due instant the clock has not
/// reached yet instead of waiting for it.
fn emulator_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    (emulator_on(engine.clone()), engine)
}

/// A `CreateJob` body for `name` with `extra` applied over the three required members.
fn create_body(name: &str, extra: Value) -> Value {
    let mut body = json!({
        "Name": name,
        "Role": ROLE_ARN,
        "Command": { "Name": "glueetl", "ScriptLocation": SCRIPT_LOCATION },
    });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            body[member] = value.clone();
        }
    }
    body
}

/// An `UpdateJob` body submitting the same definition with `extra` applied over it.
fn update_body(name: &str, extra: Value) -> Value {
    let mut update = json!({
        "Role": ROLE_ARN,
        "Command": { "Name": "glueetl", "ScriptLocation": SCRIPT_LOCATION },
    });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            update[member] = value.clone();
        }
    }
    json!({ "JobName": name, "JobUpdate": update })
}

/// The `Job` `GetJob` reports for `name`.
async fn get_job(router: &MultiServiceRouter, name: &str) -> Value {
    let body = ok(router, "GetJob", &json!({ "JobName": name })).await;
    body.get("Job")
        .cloned()
        .unwrap_or_else(|| panic!("GetJob must report a Job, got {body}"))
}

/// Make the assessment every job of `region` is owed DUE, so a suite reads what the clock would
/// have reached without waiting for the span out.
fn make_upgrade_analyses_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = state.lock();
    let names: Vec<String> = store
        .jobs_in(crate::wire::REGION)
        .iter()
        .map(|job| job.name.clone())
        .collect();
    // One second back, not more: the window the assessment then OBSERVES the job for runs from
    // the instant it began, so a due instant far in the past would make the assessment ask for
    // a decision at once rather than observe the job at all.
    let past = SystemTime::now() - Duration::from_secs(1);
    for name in names {
        if let Some(job) = store.job_mut(crate::wire::REGION, &name) {
            if job.upgrade_analysis_due_at.is_some() {
                job.upgrade_analysis_due_at = Some(past);
            }
        }
    }
}

/// The `AutoUpgradeMetadata` `GetJob` reports for `name`, once the assessment the write owed
/// has been made due.
async fn observed_metadata(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) -> Value {
    make_upgrade_analyses_due(engine);
    let job = get_job(router, name).await;
    job.get("AutoUpgradeMetadata")
        .cloned()
        .unwrap_or_else(|| panic!("a job on the channel must report its assessment, got {job}"))
}

/// Create `name` pinned to a release and then SWITCH it onto the automatic release channel,
/// which is the write that owes an assessment: "the source Glue runtime version the job was
/// running before auto-version was enabled" (`AutoUpgradeMetadata$SourceVersion`) is what the
/// assessment would upgrade it FROM.
async fn given_job_switched_to_auto(router: &MultiServiceRouter, name: &str, pinned: &str) {
    ok(
        router,
        "CreateJob",
        &create_body(name, json!({ "GlueVersion": pinned, "MaxRetries": 1 })),
    )
    .await;
    ok(
        router,
        "UpdateJob",
        &update_body(name, json!({ "GlueVersion": "auto", "MaxRetries": 1 })),
    )
    .await;
}

/// Make the assessment of `name` stop OBSERVING and ask for the caller's decision, which is the
/// status a consent answers (`StartJobUpgradeAnalysisRequest$AnalysisId`: "the analysis must be
/// in WAITING_FOR_CONSENT status") — the clock makes it due one window out
/// ([`JOB_UPGRADE_ANALYSIS_OBSERVES_FOR`]), so a suite moves that instant instead of waiting.
fn make_consent_due(engine: &Arc<engine::InMemoryEngine>, job: &str) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(60);
    if let Some(entry) = store.job_mut(crate::wire::REGION, job) {
        for analysis in &mut entry.upgrade_analyses {
            if analysis.waits_for_consent_at.is_some() {
                analysis.waits_for_consent_at = Some(past);
            }
        }
    }
}

/// Make the upgrade an APPROVED analysis of `job` asked about DUE, so a suite reads what the
/// clock would have reached without waiting the span out
/// ([`JOB_UPGRADE_ANALYSIS_UPGRADES_FOR`]).
fn make_upgrades_due(engine: &Arc<engine::InMemoryEngine>, job: &str) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    if let Some(entry) = store.job_mut(crate::wire::REGION, job) {
        for analysis in &mut entry.upgrade_analyses {
            if analysis.completes_at.is_some() {
                analysis.completes_at = Some(past);
            }
        }
    }
}

/// A write of a job definition asking for the automatic release channel is refused unless the
/// definition meets the channel's own requirements, and the refusal is the modelled one.
///
/// The rows differ along the write that submitted the definition (`CreateJob` and the
/// `UpdateJob` that overwrites it), the command the definition names and the retry budget it
/// states — the two requirements the channel publishes — and the version the write leaves the
/// definition on.
#[tokio::test]
async fn the_automatic_release_channel_is_refused_to_a_definition_it_cannot_serve() {
    // (case, the members the write states, whether the write is admitted)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a Spark ETL job on the channel that can be retried",
            json!({ "GlueVersion": "auto", "MaxRetries": 1 }),
            true,
        ),
        (
            "a Spark ETL job on the channel with a larger retry budget",
            json!({ "GlueVersion": "auto", "MaxRetries": 5 }),
            true,
        ),
        (
            "a Spark ETL job on the channel that cannot be retried",
            json!({ "GlueVersion": "auto", "MaxRetries": 0 }),
            false,
        ),
        (
            "a Spark ETL job on the channel stating no retry budget",
            json!({ "GlueVersion": "auto" }),
            false,
        ),
        (
            "a Python shell job on the channel",
            json!({
                "GlueVersion": "auto",
                "MaxRetries": 1,
                "Command": { "Name": "pythonshell", "ScriptLocation": SCRIPT_LOCATION },
            }),
            false,
        ),
        (
            "a streaming job on the channel",
            json!({
                "GlueVersion": "auto",
                "MaxRetries": 1,
                "Command": { "Name": "gluestreaming", "ScriptLocation": SCRIPT_LOCATION },
            }),
            false,
        ),
        (
            "a Ray job on the channel",
            json!({
                "GlueVersion": "auto",
                "MaxRetries": 1,
                "Command": {
                    "Name": "glueray",
                    "ScriptLocation": SCRIPT_LOCATION,
                    "Runtime": "Ray2.4",
                },
            }),
            false,
        ),
        (
            // Every requirement is the CHANNEL's: a definition on a pinned release states what
            // it likes about its command and its retries.
            "a Python shell job on a pinned release that cannot be retried",
            json!({
                "GlueVersion": "5.0",
                "Command": { "Name": "pythonshell", "ScriptLocation": SCRIPT_LOCATION },
            }),
            true,
        ),
        (
            "a Spark ETL job on a pinned release stating no retry budget",
            json!({ "GlueVersion": "4.0" }),
            true,
        ),
    ];

    for (index, (case, members, admitted)) in rows.iter().enumerate() {
        let router = emulator();
        let name = format!("channel-{index}");
        // The CREATE, then the UPDATE that submits the same definition over a stored one,
        // which is held to the same requirements because it leaves the definition on the same
        // version.
        let (create_status, created) =
            call(&router, "CreateJob", &create_body(&name, members.clone())).await;
        let pinned = format!("{name}-pinned");
        ok(
            &router,
            "CreateJob",
            &create_body(&pinned, json!({ "GlueVersion": "4.0" })),
        )
        .await;
        let (update_status, updated) =
            call(&router, "UpdateJob", &update_body(&pinned, members.clone())).await;

        for (operation, status, answer) in [
            ("CreateJob", create_status, &created),
            ("UpdateJob", update_status, &updated),
        ] {
            if *admitted {
                assert_eq!(
                    status, 200,
                    "case {case:?} / {operation}: the channel admits this definition, got \
                     {status} with {answer}"
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?} / {operation}: expected the channel to refuse this definition, \
                 got {status} with {answer}"
            );
            assert!(
                error_code(answer).ends_with("InvalidInputException"),
                "case {case:?} / {operation}: expected InvalidInputException, got {answer}"
            );
            assert!(
                !error_message(answer).is_empty(),
                "case {case:?} / {operation}: the refusal must say what is wrong, got {answer}"
            );
        }
    }
}

/// A definition SWITCHED onto the channel is observed by exactly one assessment, which the
/// write OWES and the clock makes due a span later: a read taken straight after the write
/// reports none, and a read once the span has passed reports the analysis, the release it would
/// move the job to and the release it came from. A definition CREATED on the channel was
/// running no release before it, so nothing assesses it.
#[tokio::test]
async fn an_assessment_becomes_due_a_span_after_the_write_that_asked_for_the_channel() {
    let (router, engine) = emulator_with_engine();
    let name = "owed-assessment";
    given_job_switched_to_auto(&router, name, "4.0").await;

    let created = get_job(&router, name).await;
    assert_eq!(
        created.get("AutoUpgradeMetadata"),
        None,
        "a read taken before the span the assessment is owed after reports none, got {created}"
    );

    let metadata = observed_metadata(&router, &engine, name).await;
    assert_eq!(
        metadata.get("Status").and_then(Value::as_str),
        Some(AUTO_UPGRADE_STATUS_OBSERVING),
        "the assessment of a job on the channel observes it, got {metadata}"
    );
    assert_eq!(
        metadata.get("TargetVersion").and_then(Value::as_str),
        Some(DEFAULT_GLUE_VERSION),
        "the assessment names the release the service runs a job on the channel on, got \
         {metadata}"
    );
    assert_eq!(
        metadata.get("SourceVersion").and_then(Value::as_str),
        Some("4.0"),
        "the assessment names the release the definition was pinned to, got {metadata}"
    );
    let analysis_id = metadata
        .get("AnalysisId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the assessment names its analysis, got {metadata}"));
    assert!(
        analysis_id.starts_with("ja-") && analysis_id.len() == 39,
        "the analysis id has the published form, got {analysis_id:?}"
    );

    // A definition CREATED on the channel is assessed by nothing: it was running no release
    // before it, so there is no upgrade to assess.
    let born = "born-on-the-channel";
    ok(
        &router,
        "CreateJob",
        &create_body(born, json!({ "GlueVersion": "auto", "MaxRetries": 1 })),
    )
    .await;
    make_upgrade_analyses_due(&engine);
    let read_born = get_job(&router, born).await;
    assert_eq!(
        read_born.get("AutoUpgradeMetadata"),
        None,
        "a definition created on the channel is assessed by nothing, got {read_born}"
    );

    // The analysis is a resource of its own, read back under the job it belongs to.
    let read = ok(
        &router,
        "GetJobUpgradeAnalysis",
        &json!({ "jobName": name, "analysisId": analysis_id }),
    )
    .await;
    assert_eq!(
        (
            read.get("analysisId").and_then(Value::as_str),
            read.get("jobName").and_then(Value::as_str),
            read.get("status").and_then(Value::as_str),
            read.get("targetVersion").and_then(Value::as_str),
            read.get("analysisType").and_then(Value::as_str),
        ),
        (
            Some(analysis_id),
            Some(name),
            Some(AUTO_UPGRADE_STATUS_OBSERVING),
            Some(DEFAULT_GLUE_VERSION),
            Some("AUTO_UPGRADE"),
        ),
        "the read of the analysis reports the record the job carries, got {read}"
    );
    // A second read reports the same analysis: a report changes nothing.
    let again = ok(
        &router,
        "GetJobUpgradeAnalysis",
        &json!({ "jobName": name, "analysisId": analysis_id }),
    )
    .await;
    assert_eq!(
        read, again,
        "two reads of one analysis report the same record, got {read} and {again}"
    );
}

/// Every way an assessment ENDS leaves it ended, and the job reports none while it is not on
/// the channel: the rows differ along what ended it.
#[tokio::test]
async fn an_assessment_ends_with_the_jobs_place_on_the_channel() {
    // (case, how the assessment is ended)
    let endings = ["a pinned release", "a submitted stop", "a declining consent"];
    for (index, case) in endings.iter().enumerate() {
        let (router, engine) = emulator_with_engine();
        let name = format!("ended-{index}");
        given_job_switched_to_auto(&router, &name, "4.0").await;
        let metadata = observed_metadata(&router, &engine, &name).await;
        let analysis_id = metadata
            .get("AnalysisId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the assessment names its analysis"))
            .to_string();

        match *case {
            "a pinned release" => {
                ok(
                    &router,
                    "UpdateJob",
                    &update_body(&name, json!({ "GlueVersion": "5.0", "MaxRetries": 1 })),
                )
                .await;
            }
            "a submitted stop" => {
                ok(
                    &router,
                    "StopJobUpgradeAnalysis",
                    &json!({ "jobName": name, "analysisId": analysis_id }),
                )
                .await;
            }
            _ => {
                make_consent_due(&engine, &name);
                ok(
                    &router,
                    "StartJobUpgradeAnalysis",
                    &json!({
                        "jobName": name,
                        "analysisId": analysis_id,
                        "upgradeConsent": "DECLINE",
                    }),
                )
                .await;
            }
        }

        let read = ok(
            &router,
            "GetJobUpgradeAnalysis",
            &json!({ "jobName": name, "analysisId": analysis_id }),
        )
        .await;
        assert_eq!(
            read.get("status").and_then(Value::as_str),
            Some(AUTO_UPGRADE_STATUS_STOPPED),
            "case {case:?}: the ended analysis reports the status that ended it, got {read}"
        );

        let job = get_job(&router, &name).await;
        if *case == "a pinned release" {
            assert_eq!(
                job.get("AutoUpgradeMetadata"),
                None,
                "case {case:?}: a job off the channel reports no assessment, got {job}"
            );
        }
    }
}

/// An APPROVING consent puts the analysis into the status of an upgrade under way, and a
/// declining one ends it: the caller's decision is what moves the assessment on.
#[tokio::test]
async fn an_approving_consent_moves_the_assessment_to_the_upgrade() {
    let (router, engine) = emulator_with_engine();
    let name = "approved";
    given_job_switched_to_auto(&router, name, "5.0").await;
    let metadata = observed_metadata(&router, &engine, name).await;
    let analysis_id = metadata
        .get("AnalysisId")
        .and_then(Value::as_str)
        .expect("the assessment names its analysis")
        .to_string();
    // A decision is given to an analysis that is WAITING for one: while the assessment is
    // still observing the job there is nothing to decide, so the decision is refused until the
    // assessment has asked for it.
    let (refused_status, refused) = call(
        &router,
        "StartJobUpgradeAnalysis",
        &json!({
            "jobName": name,
            "analysisId": analysis_id,
            "upgradeConsent": UPGRADE_CONSENT_APPROVE,
        }),
    )
    .await;
    assert_eq!(
        refused_status, 400,
        "a decision given to an analysis that is still observing is refused, got \
         {refused_status} with {refused}"
    );
    assert!(
        error_code(&refused).ends_with("ValidationException"),
        "expected ValidationException for an analysis in another status, got {refused}"
    );
    make_consent_due(&engine, name);
    let waiting = observed_metadata(&router, &engine, name).await;
    assert_eq!(
        waiting.get("Status").and_then(Value::as_str),
        Some(AUTO_UPGRADE_STATUS_WAITING_FOR_CONSENT),
        "the assessment asks for the caller's decision once its window has passed, got {waiting}"
    );

    let answered = ok(
        &router,
        "StartJobUpgradeAnalysis",
        &json!({
            "jobName": name,
            "analysisId": analysis_id,
            "upgradeConsent": UPGRADE_CONSENT_APPROVE,
        }),
    )
    .await;
    assert_eq!(
        (
            answered.get("analysisId").and_then(Value::as_str),
            answered.get("jobName").and_then(Value::as_str),
        ),
        (Some(analysis_id.as_str()), Some(name)),
        "the answer names the analysis the consent was given to, got {answered}"
    );

    let read = ok(
        &router,
        "GetJobUpgradeAnalysis",
        &json!({ "jobName": name, "analysisId": analysis_id }),
    )
    .await;
    assert_eq!(
        read.get("status").and_then(Value::as_str),
        Some(AUTO_UPGRADE_STATUS_UPGRADING),
        "an approved analysis reports the upgrade under way, got {read}"
    );

    // A SECOND decision for the same analysis is refused: the upgrade it asked about is already
    // under way, so it is no longer waiting for one.
    let (status, answer) = call(
        &router,
        "StartJobUpgradeAnalysis",
        &json!({
            "jobName": name,
            "analysisId": analysis_id,
            "upgradeConsent": "DECLINE",
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a second decision for one analysis is refused, got {status} with {answer}"
    );
    assert!(
        error_code(&answer).ends_with("ValidationException"),
        "expected ValidationException for a second decision, got {answer}"
    );

    // The upgrade the approval started is DONE one span later, which ENDS the assessment: the
    // job is on the release the analysis named as its target, so the job reports no assessment
    // and the analysis reports the status the upgrade came to.
    make_upgrades_due(&engine, name);
    let completed = ok(
        &router,
        "GetJobUpgradeAnalysis",
        &json!({ "jobName": name, "analysisId": analysis_id }),
    )
    .await;
    assert_eq!(
        completed.get("status").and_then(Value::as_str),
        Some(AUTO_UPGRADE_STATUS_SUCCEEDED),
        "the approved upgrade is done one span later, got {completed}"
    );
    let job = get_job(&router, name).await;
    assert_eq!(
        job.get("AutoUpgradeMetadata"),
        None,
        "an assessment the upgrade ended is no longer observing the job, got {job}"
    );
    assert_eq!(
        job.get("GlueVersion").and_then(Value::as_str),
        Some("auto"),
        "the upgrade moves the RELEASE the job runs on, not the channel it sits on, got {job}"
    );
}

/// A call on an analysis the named job holds none of is the modelled miss, and a consent that
/// names no analysis is refused: the rows differ along what the request got wrong.
#[tokio::test]
async fn a_call_on_an_analysis_the_job_does_not_hold_is_refused() {
    let (router, engine) = emulator_with_engine();
    for name in ["holder", "other"] {
        given_job_switched_to_auto(&router, name, "4.0").await;
    }
    let held = observed_metadata(&router, &engine, "holder").await;
    let held_id = held
        .get("AnalysisId")
        .and_then(Value::as_str)
        .expect("the assessment names its analysis")
        .to_string();
    let absent = "ja-00000000-0000-0000-0000-000000000000";

    // (case, the operation, the body, the error the model names for it, the sentence it carries
    // where the service states one as fixed text)
    let rows: Vec<(&str, &str, Value, &str, Option<&str>)> = vec![
        (
            "a read of an analysis no job holds",
            "GetJobUpgradeAnalysis",
            json!({ "jobName": "holder", "analysisId": absent }),
            "EntityNotFoundException",
            None,
        ),
        (
            "a read of an analysis another job holds",
            "GetJobUpgradeAnalysis",
            json!({ "jobName": "other", "analysisId": held_id }),
            "EntityNotFoundException",
            None,
        ),
        (
            "a stop of an analysis another job holds",
            "StopJobUpgradeAnalysis",
            json!({ "jobName": "other", "analysisId": held_id }),
            "EntityNotFoundException",
            None,
        ),
        (
            "a stop naming a job this account has none of",
            "StopJobUpgradeAnalysis",
            json!({ "jobName": "absent-job", "analysisId": held_id }),
            "EntityNotFoundException",
            None,
        ),
        (
            "a consent for an analysis another job holds",
            "StartJobUpgradeAnalysis",
            json!({
                "jobName": "other",
                "analysisId": held_id,
                "upgradeConsent": UPGRADE_CONSENT_APPROVE,
            }),
            "EntityNotFoundException",
            None,
        ),
        (
            "a consent that names no analysis",
            "StartJobUpgradeAnalysis",
            json!({ "jobName": "holder", "upgradeConsent": UPGRADE_CONSENT_APPROVE }),
            "InvalidInputException",
            // Each pairing refusal names the member that is MISSING, so none of the three can
            // borrow another's sentence.
            Some("AnalysisId is required when UpgradeConsent is provided."),
        ),
        (
            "an analysis that names no consent",
            "StartJobUpgradeAnalysis",
            json!({ "jobName": "holder", "analysisId": held_id }),
            "InvalidInputException",
            Some("UpgradeConsent is required when AnalysisId is provided."),
        ),
        (
            "a request that names neither",
            "StartJobUpgradeAnalysis",
            json!({ "jobName": "holder" }),
            "InvalidInputException",
            Some("AnalysisId and UpgradeConsent are required."),
        ),
        (
            "a consent outside the values the enum declares",
            "StartJobUpgradeAnalysis",
            json!({
                "jobName": "holder",
                "analysisId": held_id,
                "upgradeConsent": "MAYBE",
            }),
            // A value outside `UpgradeConsent`'s own values is refused at the boundary, before
            // the handler judges anything about the analysis.
            "ValidationException",
            None,
        ),
    ];

    for (case, operation, body, expected, sentence) in rows {
        let (status, answer) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {answer}"
        );
        assert!(
            error_code(&answer).ends_with(expected),
            "case {case:?}: expected {expected}, got {answer}"
        );
        match sentence {
            Some(sentence) => assert_eq!(
                error_message(&answer),
                sentence,
                "case {case:?}: expected the sentence {sentence:?}, got {answer}"
            ),
            None => assert!(
                !error_message(&answer).is_empty(),
                "case {case:?}: the refusal must say what is wrong, got {answer}"
            ),
        }
    }

    // The analysis the holder does hold is untouched by every one of those refusals.
    let read = ok(
        &router,
        "GetJobUpgradeAnalysis",
        &json!({ "jobName": "holder", "analysisId": held_id }),
    )
    .await;
    assert_eq!(
        read.get("status").and_then(Value::as_str),
        Some(AUTO_UPGRADE_STATUS_OBSERVING),
        "the refusals must not have moved the analysis, got {read}"
    );

    // And a decision given while the analysis is still OBSERVING is refused: the assessment has
    // not asked for one yet, so there is nothing to decide.
    let (status, answer) = call(
        &router,
        "StartJobUpgradeAnalysis",
        &json!({
            "jobName": "holder",
            "analysisId": held_id,
            "upgradeConsent": UPGRADE_CONSENT_APPROVE,
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a decision given to an analysis that is still observing is refused, got {status} \
         with {answer}"
    );
    assert!(
        error_code(&answer).ends_with("ValidationException"),
        "expected ValidationException for an analysis in another status, got {answer}"
    );
}

/// The DELETE of a definition ends the assessment of it, and the analysis is still reported
/// under the id the job named — a record of its own, exactly as a RUN of that definition is.
#[tokio::test]
async fn deleting_the_definition_ends_the_assessment_and_leaves_it_readable() {
    let (router, engine) = emulator_with_engine();
    let name = "deleted-while-observed";
    given_job_switched_to_auto(&router, name, "4.0").await;
    let metadata = observed_metadata(&router, &engine, name).await;
    let analysis_id = metadata
        .get("AnalysisId")
        .and_then(Value::as_str)
        .expect("the assessment names its analysis")
        .to_string();

    ok(&router, "DeleteJob", &json!({ "JobName": name })).await;

    let read = ok(
        &router,
        "GetJobUpgradeAnalysis",
        &json!({ "jobName": name, "analysisId": analysis_id }),
    )
    .await;
    assert_eq!(
        read.get("status").and_then(Value::as_str),
        Some(AUTO_UPGRADE_STATUS_STOPPED),
        "the delete of the definition ends the assessment of it, got {read}"
    );

    // The DEFINITION is gone all the same.
    let (status, answer) = call(&router, "GetJob", &json!({ "JobName": name })).await;
    assert_eq!(
        status, 400,
        "the definition the delete removed is gone, got {status} with {answer}"
    );
}

/// Re-enabling the channel begins ANOTHER assessment, which names the release the definition
/// was pinned to as the one it came from — so a client that pins and then re-enables reads two
/// analyses and never the same one twice.
#[tokio::test]
async fn re_enabling_the_channel_begins_another_assessment() {
    let (router, engine) = emulator_with_engine();
    let name = "re-enabled";
    given_job_switched_to_auto(&router, name, "5.0").await;
    let first = observed_metadata(&router, &engine, name).await;
    let first_id = first
        .get("AnalysisId")
        .and_then(Value::as_str)
        .expect("the assessment names its analysis")
        .to_string();

    ok(
        &router,
        "UpdateJob",
        &update_body(name, json!({ "GlueVersion": "4.0", "MaxRetries": 1 })),
    )
    .await;
    ok(
        &router,
        "UpdateJob",
        &update_body(name, json!({ "GlueVersion": "auto", "MaxRetries": 1 })),
    )
    .await;

    let second = observed_metadata(&router, &engine, name).await;
    let second_id = second
        .get("AnalysisId")
        .and_then(Value::as_str)
        .expect("the second assessment names its analysis")
        .to_string();
    assert_ne!(
        first_id, second_id,
        "re-enabling the channel begins another assessment, got {second}"
    );
    assert_eq!(
        second.get("SourceVersion").and_then(Value::as_str),
        Some("4.0"),
        "the second assessment names the release the definition came from, got {second}"
    );
    assert_eq!(
        second.get("Status").and_then(Value::as_str),
        Some(AUTO_UPGRADE_STATUS_OBSERVING),
        "the second assessment observes the job, got {second}"
    );

    // The first analysis is still readable under the id the job named it by, ended.
    let ended = ok(
        &router,
        "GetJobUpgradeAnalysis",
        &json!({ "jobName": name, "analysisId": first_id }),
    )
    .await;
    assert_eq!(
        ended.get("status").and_then(Value::as_str),
        Some(AUTO_UPGRADE_STATUS_STOPPED),
        "the analysis the pin ended keeps that status, got {ended}"
    );
}
