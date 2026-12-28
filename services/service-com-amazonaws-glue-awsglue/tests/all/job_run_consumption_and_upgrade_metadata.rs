// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a read of a job and of its RUNS reports about consumption and
//! about the automatic release channel: `JobRun$DPUSeconds`, the release a run really ran on,
//! `JobRun$UpgradeAnalysisMetadata`, `Job$CurrentGlueVersion` beside `Job$AutoUpgradeMetadata`,
//! and the instant a source-control synchronization ran
//! (`SourceControlDetails$LastSyncTimestamp`).
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rules under test:
//!
//! * "The total time each executor ran during the lifecycle of a job run in seconds, multiplied
//!   by a DPU factor (1 for `G.1X`, 2 for `G.2X`, or 0.25 for `G.025X` workers)"
//!   (`JobRun$DPUSeconds`) — a run reports the seconds it consumed resources for over the DPUs
//!   it was given, so the figure follows the run's own capacity and is zero while it has
//!   consumed nothing;
//! * a definition on the automatic release channel names no runtime of its own, so it reports
//!   the release it is RUNNING (`Job$CurrentGlueVersion`) beside the assessment of its upgrade,
//!   and a run of it reports that same release as the one it ran on together with the
//!   assessment it was observed under (`JobRun$UpgradeAnalysisMetadata`); a definition pinned to
//!   a release reports neither;
//! * "`AutoUpgradeMetadata` … is null when the job is not configured to auto" — a job ON the
//!   channel reports its latest assessment whatever status that assessment has reached, which is
//!   what makes an ended one (`STOPPED`) observable at all;
//! * a synchronization between a job and its repository records WHEN it ran, so every later
//!   read of the job reports that instant and a further synchronization moves it on.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the capacity a
//! run was given and the seconds it consumed, the release a definition was switched onto the
//! channel from, and the direction a synchronization ran in.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    ComAmazonawsGlueAwsglueState, AUTO_UPGRADE_STATUS_OBSERVING, AUTO_UPGRADE_STATUS_STOPPED,
    DEFAULT_GLUE_VERSION,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_runs::{emulator_with_engine, get_run, start_run};
use crate::job_source_control_pull::{
    emulator_with_repositories, given_job, given_repository_and_bucket, BRANCH, PROVIDER,
    REPOSITORY,
};
use crate::wire::{emulator, ok};

/// The IAM role every job of these suites runs as.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/GlueJobRole";

/// The script every command of these suites points at.
const SCRIPT_LOCATION: &str = "s3://etl-scripts/consumption.py";

/// How close two DPU-second figures must be to count as the same number: the figure is a
/// product of a whole second count and a DPU figure, so only the double's own representation is
/// in question.
const DPU_SECONDS_EPSILON: f64 = 1e-9;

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

/// The `Job` `GetJob` reports for `name`.
async fn get_job(router: &MultiServiceRouter, name: &str) -> Value {
    let body = ok(router, "GetJob", &json!({ "JobName": name })).await;
    body.get("Job")
        .cloned()
        .unwrap_or_else(|| panic!("GetJob must report a Job, got {body}"))
}

/// Record, in the store, that the one run of `job_name` consumed resources for `seconds`: an
/// executor ran for it and it finished that many whole seconds after it started.
///
/// The figure a run reports is read off the span it spent consuming resources, so a suite that
/// asks what the figure IS states that span through the store rather than waiting for one to
/// pass — nothing here sleeps, and no assertion depends on how fast the host runs.
fn given_the_run_consumed(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    job_name: &str,
    seconds: u64,
) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = state.lock();
    let job = store
        .job_mut(crate::wire::REGION, job_name)
        .unwrap_or_else(|| panic!("the store must hold job {job_name:?}"));
    for run in &mut job.runs {
        run.executor_ran = true;
        run.completed_on = Some(run.started_on + Duration::from_secs(seconds));
    }
}

/// One row of the consumption table: the capacity a job's runs are given, and the DPUs that
/// comes to.
struct Consumption {
    /// What this row varies, named in every assertion it drives.
    case: &'static str,
    /// The capacity members the definition states.
    capacity: Value,
    /// The DPUs those members come to — "a worker type … maps to" that many
    /// (`CreateJob$WorkerType`), which is also what `MaxCapacity` reports.
    dpus: f64,
    /// The seconds the run is recorded as having consumed resources for.
    consumed: u64,
}

/// The rows: each worker type the factor is published for, a capacity stated as DPUs, and the
/// documented default, over several consumption spans.
fn consumption_rows() -> Vec<Consumption> {
    vec![
        Consumption {
            // "1 for `G.1X`" (`JobRun$DPUSeconds`).
            case: "two G.1X workers over seven seconds",
            capacity: json!({ "WorkerType": "G.1X", "NumberOfWorkers": 2 }),
            dpus: 2.0,
            consumed: 7,
        },
        Consumption {
            // "2 for `G.2X`".
            case: "three G.2X workers over one second",
            capacity: json!({ "WorkerType": "G.2X", "NumberOfWorkers": 3 }),
            dpus: 6.0,
            consumed: 1,
        },
        Consumption {
            // "0.25 for `G.025X` workers", the fractional factor.
            case: "four G.025X workers over ninety seconds",
            capacity: json!({ "WorkerType": "G.025X", "NumberOfWorkers": 4, "GlueVersion": "4.0" }),
            dpus: 1.0,
            consumed: 90,
        },
        Consumption {
            // A Python shell job, whose capacity is a fractional DPU figure rather than
            // workers: "you can allocate either 0.0625 or 1 DPU" (`CreateJob$MaxCapacity`).
            case: "a Python shell job at a fraction of one DPU",
            capacity: json!({
                "Command": { "Name": "pythonshell", "ScriptLocation": SCRIPT_LOCATION },
                "MaxCapacity": 0.0625,
            }),
            dpus: 0.0625,
            consumed: 16,
        },
        Consumption {
            // The documented default for a Spark ETL job: ten DPUs
            // (`CreateJob$MaxCapacity`), which the service fills in.
            case: "the documented default capacity over a long run",
            capacity: json!({}),
            dpus: 10.0,
            consumed: 3_600,
        },
        Consumption {
            case: "a run that consumed no whole second at all",
            capacity: json!({ "WorkerType": "G.1X", "NumberOfWorkers": 5 }),
            dpus: 5.0,
            consumed: 0,
        },
    ]
}

/// The DPU-second figure a reported run carries. The member is there whatever it holds: a run
/// that has consumed nothing reports none consumed rather than no figure at all.
fn reported_dpu_seconds(case: &str, run: &Value) -> f64 {
    run.get("DPUSeconds")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: expected DPUSeconds on the run, got {run}"))
}

/// A run reports the resources it consumed: the seconds it spent consuming them over the DPUs
/// its capacity comes to, and zero while it has consumed none.
#[tokio::test]
async fn a_run_reports_the_dpu_seconds_its_capacity_consumed() {
    let (router, engine) = emulator_with_engine();

    for (index, row) in consumption_rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("consumption-{index}");
        ok(&router, "CreateJob", &create_body(&name, row.capacity)).await;
        let run_id = start_run(&router, &json!({ "JobName": name })).await;

        // Nothing has been consumed yet, so the figure is zero rather than absent — and the
        // capacity the run was given is the one the row states.
        let started = get_run(&router, &name, &run_id).await;
        assert!(
            reported_dpu_seconds(case, &started).abs() < DPU_SECONDS_EPSILON,
            "case {case:?}: a run that has consumed nothing reports no consumption, got {started}"
        );
        assert_eq!(
            started.get("MaxCapacity").and_then(Value::as_f64),
            Some(row.dpus),
            "case {case:?}: expected the run to be given {} DPUs, got {started}",
            row.dpus
        );

        given_the_run_consumed(&engine, &name, row.consumed);
        let consumed = get_run(&router, &name, &run_id).await;
        let expected = row.consumed as f64 * row.dpus;
        assert_eq!(
            consumed.get("ExecutionTime").and_then(Value::as_i64),
            Some(row.consumed as i64),
            "case {case:?}: expected the run to have consumed {} seconds, got {consumed}",
            row.consumed
        );
        let reported = reported_dpu_seconds(case, &consumed);
        assert!(
            (reported - expected).abs() < DPU_SECONDS_EPSILON,
            "case {case:?}: expected DPUSeconds {expected}, got {reported} in {consumed}"
        );

        // A read changes nothing: the same figure comes back on the next read.
        let again = get_run(&router, &name, &run_id).await;
        assert_eq!(
            again.get("DPUSeconds"),
            consumed.get("DPUSeconds"),
            "case {case:?}: a second read must report the same consumption, got {again}"
        );
    }
}

/// One row of the channel table: the release a definition was switched onto the automatic
/// channel from.
struct Channel {
    /// What this row varies, named in every assertion it drives.
    case: &'static str,
    /// The release the definition was pinned to before the switch, which is the release it goes
    /// on running until an upgrade is carried out.
    pinned: &'static str,
}

/// A definition on the automatic release channel reports the release it RUNS and the assessment
/// of its upgrade, and its runs report that same release beside the assessment they were
/// observed under; a definition pinned to a release reports neither.
///
/// The rows differ along the release the definition came from, which is what the channel would
/// upgrade it off.
#[tokio::test]
async fn a_job_on_the_channel_reports_the_release_it_runs_and_its_assessment() {
    let rows = [
        Channel {
            case: "switched onto the channel from 4.0",
            pinned: "4.0",
        },
        Channel {
            case: "switched onto the channel from 5.0",
            pinned: "5.0",
        },
        Channel {
            case: "switched onto the channel from 2.0",
            pinned: "2.0",
        },
    ];

    let router = emulator();
    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let name = format!("on-the-channel-{index}");
        ok(
            &router,
            "CreateJob",
            &create_body(&name, json!({ "GlueVersion": row.pinned, "MaxRetries": 1 })),
        )
        .await;
        ok(
            &router,
            "UpdateJob",
            &json!({
                "JobName": name,
                "JobUpdate": {
                    "Role": ROLE_ARN,
                    "Command": { "Name": "glueetl", "ScriptLocation": SCRIPT_LOCATION },
                    "GlueVersion": "auto",
                    "MaxRetries": 1,
                },
            }),
        )
        .await;

        let job = get_job(&router, &name).await;
        assert_eq!(
            job.get("GlueVersion").and_then(Value::as_str),
            Some("auto"),
            "case {case:?}: the definition sits on the channel, got {job}"
        );
        assert_eq!(
            job.get("CurrentGlueVersion").and_then(Value::as_str),
            Some(row.pinned),
            "case {case:?}: expected the release the job still runs on ({}), got {job}",
            row.pinned
        );
        let metadata = job
            .get("AutoUpgradeMetadata")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected the assessment, got {job}"));
        assert_eq!(
            (
                metadata.get("Status").and_then(Value::as_str),
                metadata.get("SourceVersion").and_then(Value::as_str),
                metadata.get("TargetVersion").and_then(Value::as_str),
            ),
            (
                Some(AUTO_UPGRADE_STATUS_OBSERVING),
                Some(row.pinned),
                Some(DEFAULT_GLUE_VERSION),
            ),
            "case {case:?}: expected the assessment of the upgrade off {}, got {metadata}",
            row.pinned
        );
        let analysis_id = metadata
            .get("AnalysisId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the assessment names its analysis"))
            .to_string();

        // A run of such a job ran on the release the job is running, not on the channel's own
        // name, and reports the assessment it was observed under.
        let run_id = start_run(&router, &json!({ "JobName": name })).await;
        let run = get_run(&router, &name, &run_id).await;
        assert_eq!(
            run.get("GlueVersion").and_then(Value::as_str),
            Some(row.pinned),
            "case {case:?}: expected the run to report the release it ran on, got {run}"
        );
        let observed = run
            .get("UpgradeAnalysisMetadata")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected the run's assessment, got {run}"));
        assert_eq!(
            (
                observed.get("AnalysisId").and_then(Value::as_str),
                observed.get("GlueVersion").and_then(Value::as_str),
                observed.get("ScriptLocation").and_then(Value::as_str),
            ),
            (
                Some(analysis_id.as_str()),
                Some(row.pinned),
                Some(SCRIPT_LOCATION),
            ),
            "case {case:?}: expected the analysis, release and code this run was observed \
             under, got {observed}"
        );
    }

    // A definition PINNED to a release is on no channel: it reports the release under
    // `GlueVersion` alone, no assessment, and its runs carry no assessment either.
    let pinned = "pinned-to-a-release";
    ok(
        &router,
        "CreateJob",
        &create_body(pinned, json!({ "GlueVersion": "4.0" })),
    )
    .await;
    let job = get_job(&router, pinned).await;
    assert_eq!(
        (
            job.get("CurrentGlueVersion"),
            job.get("AutoUpgradeMetadata")
        ),
        (None, None),
        "a definition pinned to a release reports neither the channel's current release nor an \
         assessment, got {job}"
    );
    let run_id = start_run(&router, &json!({ "JobName": pinned })).await;
    let run = get_run(&router, pinned, &run_id).await;
    assert_eq!(
        (
            run.get("GlueVersion").and_then(Value::as_str),
            run.get("UpgradeAnalysisMetadata")
        ),
        (Some("4.0"), None),
        "a run of a pinned definition reports the pinned release and no assessment, got {run}"
    );
}

/// An assessment that has ENDED is still the assessment the job reports, in the status that
/// ended it — a job on the channel reports one whatever status it has reached — and a write that
/// pins a concrete release is what makes the job report none.
#[tokio::test]
async fn an_ended_assessment_is_still_the_one_a_job_on_the_channel_reports() {
    let router = emulator();
    let name = "assessment-stopped";
    ok(
        &router,
        "CreateJob",
        &create_body(name, json!({ "GlueVersion": "4.0", "MaxRetries": 1 })),
    )
    .await;
    let switch = json!({
        "JobName": name,
        "JobUpdate": {
            "Role": ROLE_ARN,
            "Command": { "Name": "glueetl", "ScriptLocation": SCRIPT_LOCATION },
            "GlueVersion": "auto",
            "MaxRetries": 1,
        },
    });
    ok(&router, "UpdateJob", &switch).await;
    let job = get_job(&router, name).await;
    let analysis_id = job["AutoUpgradeMetadata"]["AnalysisId"]
        .as_str()
        .unwrap_or_else(|| panic!("the assessment names its analysis, got {job}"))
        .to_string();

    ok(
        &router,
        "StopJobUpgradeAnalysis",
        &json!({ "jobName": name, "analysisId": analysis_id }),
    )
    .await;

    let stopped = get_job(&router, name).await;
    assert_eq!(
        (
            stopped["AutoUpgradeMetadata"]["Status"].as_str(),
            stopped["AutoUpgradeMetadata"]["AnalysisId"].as_str(),
            stopped.get("CurrentGlueVersion").and_then(Value::as_str),
        ),
        (
            Some(AUTO_UPGRADE_STATUS_STOPPED),
            Some(analysis_id.as_str()),
            Some("4.0"),
        ),
        "a stopped assessment is still the one the job on the channel reports, got {stopped}"
    );

    // Pinning a release takes the job off the channel, and with it both members.
    ok(
        &router,
        "UpdateJob",
        &json!({
            "JobName": name,
            "JobUpdate": {
                "Role": ROLE_ARN,
                "Command": { "Name": "glueetl", "ScriptLocation": SCRIPT_LOCATION },
                "GlueVersion": "5.0",
                "MaxRetries": 1,
            },
        }),
    )
    .await;
    let off = get_job(&router, name).await;
    assert_eq!(
        (off.get("AutoUpgradeMetadata"), off.get("CurrentGlueVersion")),
        (None, None),
        "a definition off the channel reports neither member, got {off}"
    );
}

/// A synchronization between a job and its repository records WHEN it ran, in either
/// direction: every later read of the job reports that instant, and a further synchronization
/// moves it on.
#[tokio::test]
async fn a_synchronization_records_the_instant_it_ran() {
    let router = emulator_with_repositories();
    given_repository_and_bucket(&router).await;
    let job = "synchronized-job";
    let script_location = format!("s3://glue-source-control-suite/{job}.py");
    given_job(&router, job, &script_location, None).await;

    // Before any synchronization the job carries no such instant: the member records a
    // synchronization, and none has run.
    let before = get_job(&router, job).await;
    assert_eq!(
        before["SourceControlDetails"]["LastSyncTimestamp"],
        Value::Null,
        "a job nothing has synchronized carries no synchronization instant, got {before}"
    );

    let coordinates = json!({
        "JobName": job,
        "Provider": PROVIDER,
        "RepositoryName": REPOSITORY,
        "BranchName": BRANCH,
    });

    // (case, the synchronization that runs)
    let synchronizations = ["UpdateSourceControlFromJob", "UpdateJobFromSourceControl"];
    let mut recorded: Vec<i64> = Vec::new();
    for operation in synchronizations {
        ok(&router, operation, &coordinates).await;
        let read = get_job(&router, job).await;
        // The member is one the published wire model does not declare, and the service reports
        // it as a STRING of whole milliseconds since the epoch —
        // `tests/all/source_control_sync_instant_form.rs` pins that form over every
        // synchronization; here it is read back as the moment it states.
        let stated = read["SourceControlDetails"]["LastSyncTimestamp"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {operation}: expected the synchronization instant, got {read}")
            })
            .to_string();
        let at = stated.parse::<i64>().unwrap_or_else(|error| {
            panic!("case {operation}: expected whole milliseconds, got {stated:?}: {error}")
        });
        // The instant is the service's own clock reading, so what is asserted is that it IS one
        // — a whole instant of this era, not a figure derived from the request.
        let epoch_millis = i64::try_from(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .expect("the host clock is past the epoch")
                .as_millis(),
        )
        .expect("this era fits in a 64-bit millisecond count");
        assert!(
            at > 0 && at <= epoch_millis + 1_000,
            "case {operation}: expected an instant no later than now, got {at}"
        );
        // Every later read reports the same instant: a read records no synchronization.
        let again = get_job(&router, job).await;
        assert_eq!(
            again["SourceControlDetails"]["LastSyncTimestamp"].as_str(),
            Some(stated.as_str()),
            "case {operation}: a read must not move the synchronization instant, got {again}"
        );
        recorded.push(at);
    }

    assert!(
        recorded.len() == 2 && recorded[1] >= recorded[0],
        "a further synchronization records an instant no earlier than the last one, got \
         {recorded:?}"
    );
}
