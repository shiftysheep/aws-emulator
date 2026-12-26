// SPDX-License-Identifier: CC0-1.0

//! What `StartThreatModelJob` STORES and `BatchGetThreatModelJobs` reads back, end to end
//! over the wire: the lifecycle of a threat model job.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against
//! a handler that answers a canned body: a value must come back out of the shared store
//! through a read before a case counts.
//!
//! The rules this suite owns:
//!
//! * a start mints an opaque identity of the threat model job CLASS and snapshots the
//!   threat model's title and the inputs it analyses onto a record that is running, so the
//!   batch read of that id reports the model's own repositories, documents and scoped
//!   documents and none of the results of an analysis nothing ran;
//! * a started job is owed a TERMINAL status by the clock, so a caller that keeps reading
//!   it sees it reach one, at the instant it fell due, without asking for anything else —
//!   and every later read reports that same settled record;
//! * a job is reachable only through the agent space whose threat model it runs, each
//!   requested id is answered once in the order it was asked for, and an id the store does
//!   not hold is reported in `notFound` rather than as a failure;
//! * a start the service cannot accept is refused with the service's own error and stores
//!   nothing: an id that resolves to no agent space or no threat model of it, an id that
//!   never could, and a threat model already holding its quota of jobs.
//!
//! Each case asserts its rule over a TABLE of inputs: the rows differ along the
//! configuration the threat model was created with, how many ids a read asks for, how many
//! resolve and how often each is repeated, and which member of the start is at fault.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::{
    service_state, JOB_SETTLE_AFTER, JOB_STATUS_COMPLETED, JOB_STATUS_IN_PROGRESS,
    MAX_THREAT_MODEL_JOBS_PER_THREAT_MODEL, THREAT_MODEL_ID_PREFIX, THREAT_MODEL_JOB_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    array, assert_uuid_body, call, documents_with_locations, emulator, emulator_on, member, ok,
    scope_documents_as_reported, strings,
};

/// How long a poll for a status the clock owes keeps looking before it gives up.
///
/// Generous on purpose: the condition it waits for is a stored due instant (the service's
/// own settle span) and not the speed of the host, so the deadline only has to be far above
/// the span, never tight. Nothing here asserts on elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll waits between two reads while the clock has not made the outcome due
/// yet.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role a threat model created in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModel";

/// The members of `ThreatModelJob` that report the RESULTS of the analysis: nothing in this
/// emulator analyses the configured inputs, so a job nothing stopped reports neither of them
/// (`smithy_query(query="shape",shape="ThreatModelJob",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`).
const RESULT_MEMBERS: [&str; 2] = ["systemOverview", "errorInformation"];

/// An empty JSON array, the value a collection of a job that holds no entry carries.
fn empty_list() -> Value {
    Value::Array(Vec::new())
}

/// The asset lists of a threat model that `ThreatModelJob` carries flattened onto the job
/// (compare `smithy_query(query="shape",shape="ThreatModelJob,Assets")`).
const SNAPSHOT_ASSET_MEMBERS: [&str; 3] = ["documents", "sourceCode", "integratedRepositories"];

/// A threat model configured with every input a job snapshots, so a job started from it has
/// something of the model's own to carry.
fn threat_model_request(agent_space_id: &str, title: &str) -> Value {
    json!({
        "agentSpaceId": agent_space_id,
        "title": title,
        "serviceRole": LISTED_ROLE,
        "assets": {
            "documents": [{"s3Location": "s3://sec-agent/design.pdf"}],
            "sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}],
            "integratedRepositories": [{
                "integrationId": "int-1",
                "providerResourceId": "repo-7",
                "branch": "main",
            }],
        },
        "scopeDocs": [{"s3Location": "s3://sec-agent/scope.md"}],
        "reportDestination": {"integrationId": "int-1", "containerId": "space-1"},
    })
}

/// A threat model configured with the least the service accepts — one scoped document and
/// nothing else to analyse — so a case has a row whose job carries no asset at all.
fn bare_threat_model_request(agent_space_id: &str, title: &str) -> Value {
    json!({
        "agentSpaceId": agent_space_id,
        "title": title,
        "serviceRole": LISTED_ROLE,
        "assets": {},
        "scopeDocs": [{"s3Location": "s3://sec-agent/bare-scope.md"}],
    })
}

/// `CreateAgentSpace` listing [`LISTED_ROLE`], as the id of the record it minted.
async fn create_agent_space(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({"name": name, "awsResources": {"iamRoles": [LISTED_ROLE]}}),
        case,
    )
    .await;
    member(&created, "agentSpaceId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateAgentSpace returned no agentSpaceId"))
}

/// `CreateThreatModel` with `request`, as the id of the record it minted.
async fn create_threat_model(router: &MultiServiceRouter, request: &Value, case: &str) -> String {
    let created = ok(router, "CreateThreatModel", request, case).await;
    member(&created, "threatModelId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateThreatModel returned no threatModelId"))
}

/// The whole 200 payload of a `StartThreatModelJob`.
async fn start_job(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_id: &str,
    case: &str,
) -> Value {
    ok(
        router,
        "StartThreatModelJob",
        &json!({"agentSpaceId": agent_space_id, "threatModelId": threat_model_id}),
        case,
    )
    .await
}

/// The id a start minted, which every read of that job is addressed by.
async fn started_job_id(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_id: &str,
    case: &str,
) -> String {
    member(
        &start_job(router, agent_space_id, threat_model_id, case).await,
        "threatModelJobId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: the start returned no threatModelJobId"))
}

/// The whole 200 payload of a `BatchGetThreatModelJobs` over `ids` in `agent_space_id`.
async fn batch_get(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    ids: &[String],
    case: &str,
) -> Value {
    ok(
        router,
        "BatchGetThreatModelJobs",
        &json!({"agentSpaceId": agent_space_id, "threatModelJobIds": ids}),
        case,
    )
    .await
}

/// The one stored job `threat_model_job_id` names, as `BatchGetThreatModelJobs` reports it.
async fn read_job(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_job_id: &str,
    case: &str,
) -> Value {
    let payload = batch_get(
        router,
        agent_space_id,
        &[threat_model_job_id.to_string()],
        case,
    )
    .await;
    payload
        .get("threatModelJobs")
        .and_then(Value::as_array)
        .and_then(|jobs| jobs.first())
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the job {threat_model_job_id} must read back: {payload}")
        })
}

/// Read the job until its status is `status`, or give up after [`SETTLE_DEADLINE`].
///
/// Waits for the CONDITION rather than for a span: the outcome is due at an instant the
/// store holds, so this looks again until the store reports it.
async fn poll_until_status(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_job_id: &str,
    status: &str,
    case: &str,
) -> Value {
    let give_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let job = read_job(router, agent_space_id, threat_model_job_id, case).await;
        if member(&job, "status").as_deref() == Some(status) {
            return job;
        }
        assert!(
            Instant::now() < give_up_at,
            "case {case:?}: expected the job to reach {status}, it is still {job}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a `@timestampFormat("date-time")` member is an RFC 3339 instant STRING — a JSON
/// epoch number is the restJson1 default for a timestamp carrying no format — so a job's
/// instants have to come back as strings a client can parse.
fn date_time(payload: &Value, name: &str, case: &str) -> DateTime {
    let value = payload
        .get(name)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {name} member, got {payload}"));
    let text = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: expected {name} as an RFC 3339 date-time string, got {value}")
    });
    DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {name} {text:?} is not an RFC 3339 date-time: {error}")
    })
}

/// RULE: a start answers from the record it persisted — the id it minted is of the threat
/// model job CLASS, the job runs the THREAT MODEL's title and the inputs it analyses, it is
/// reported running, and it reports no result of work nothing ran.
#[tokio::test]
async fn a_started_job_runs_the_threat_models_configuration() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-model-jobs", "seed").await;
    let configured = threat_model_request(&agent_space_id, "nightly-threat-model");
    let configured_id = create_threat_model(&router, &configured, "seed").await;
    let bare = bare_threat_model_request(&agent_space_id, "bare-threat-model");
    let bare_id = create_threat_model(&router, &bare, "seed").await;

    // The rows differ along the configuration the job runs: everything a job snapshots, and
    // the least the service accepts.
    let rows: Vec<(&str, &Value, &String)> = vec![
        (
            "a job of a fully configured threat model",
            &configured,
            &configured_id,
        ),
        (
            "a second job of that same threat model",
            &configured,
            &configured_id,
        ),
        (
            "a job of a threat model configured with nothing optional",
            &bare,
            &bare_id,
        ),
    ];

    let mut minted: Vec<String> = Vec::new();
    for (case, model, model_id) in rows {
        let started = start_job(&router, &agent_space_id, model_id, case).await;

        // The id is the service's to choose: the job class's prefix over an opaque uuid
        // body, carrying nothing of the request.
        let job_id = member(&started, "threatModelJobId")
            .unwrap_or_else(|| panic!("case {case:?}: the start returned no threatModelJobId"));
        let body = job_id
            .strip_prefix(THREAT_MODEL_JOB_ID_PREFIX)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a threatModelJobId of the job class \
                     ({THREAT_MODEL_JOB_ID_PREFIX}<uuid>), got {job_id:?}"
                )
            });
        assert_uuid_body(body, case, "threatModelJobId");
        assert!(
            !minted.contains(&job_id),
            "case {case:?}: expected a fresh id per start, got {job_id:?} again"
        );
        minted.push(job_id.clone());

        assert_eq!(
            member(&started, "status").as_deref(),
            Some(JOB_STATUS_IN_PROGRESS),
            "case {case:?}: expected a started job to be running, got {started}"
        );
        assert_eq!(
            member(&started, "threatModelId").as_deref(),
            Some(model_id.as_str()),
            "case {case:?}: expected the start to report the threat model it runs, got \
             {started}"
        );
        assert_eq!(
            member(&started, "agentSpaceId").as_deref(),
            Some(agent_space_id.as_str()),
            "case {case:?}: expected the start to report the owning agent space, got \
             {started}"
        );
        assert_eq!(
            member(&started, "title").as_deref(),
            member(model, "title").as_deref(),
            "case {case:?}: expected the job to run under the threat model's title, got \
             {started}"
        );
        for instant in ["createdAt", "updatedAt"] {
            date_time(&started, instant, case);
        }

        // The read of that id answers the stored record: the threat model's inputs,
        // flattened onto the job the way the model lays the shape out.
        let job = read_job(&router, &agent_space_id, &job_id, case).await;
        assert_eq!(
            member(&job, "threatModelJobId").as_deref(),
            Some(job_id.as_str()),
            "case {case:?}: expected the read to answer the job that was asked for, got {job}"
        );
        assert_eq!(
            member(&job, "threatModelId").as_deref(),
            Some(model_id.as_str()),
            "case {case:?}: expected the read to report the threat model the job runs, got \
             {job}"
        );
        assert_eq!(
            member(&job, "agentSpaceId").as_deref(),
            Some(agent_space_id.as_str()),
            "case {case:?}: expected the read to report the owning agent space, got {job}"
        );
        assert_eq!(
            member(&job, "title").as_deref(),
            member(model, "title").as_deref(),
            "case {case:?}: expected the read to report the threat model's title, got {job}"
        );
        assert_eq!(
            job.get("createdAt"),
            started.get("createdAt"),
            "case {case:?}: expected the read to report the created instant the start \
             answered, got {job}"
        );
        // The run began with the call that started it, and has not ended while the job is
        // still running.
        assert_eq!(
            job.get("executionStartTime"),
            started.get("createdAt"),
            "case {case:?}: expected the run to begin with the start, got {job}"
        );
        assert!(
            job.get("executionEndTime").is_none(),
            "case {case:?}: expected no end of a run that is still going, got {job}"
        );

        // The threat model's assets, each under the member of `ThreatModelJob` that carries
        // it, plus the scoped documents and the report destination. An asset list the threat
        // model does not configure is reported as an EMPTY array rather than left absent, so
        // a client iterates every one of them unconditionally, and a document list is
        // reported RESOLVED: each entry carries the location of the S3 object it names.
        let assets = model
            .get("assets")
            .unwrap_or_else(|| panic!("case {case:?}: the threat model carries assets"));
        for member_name in SNAPSHOT_ASSET_MEMBERS {
            let configured = assets.get(member_name).cloned().unwrap_or_else(empty_list);
            let configured = match member_name {
                "documents" => documents_with_locations(&configured),
                _ => configured,
            };
            assert_eq!(
                job.get(member_name),
                Some(&configured),
                "case {case:?}: expected the job to carry the threat model's {member_name}, \
                 got {job}"
            );
        }
        assert_eq!(
            job.get("reportDestination"),
            model.get("reportDestination"),
            "case {case:?}: expected the job to carry the threat model's reportDestination, \
             got {job}"
        );
        let scope_docs = scope_documents_as_reported(
            &model.get("scopeDocs").cloned().unwrap_or_else(empty_list),
        );
        assert_eq!(
            job.get("scopeDocs"),
            Some(&scope_docs),
            "case {case:?}: expected the job to carry the threat model's scopeDocs, got {job}"
        );
        // Nothing analysed the configured inputs, so no result of that analysis is
        // reported.
        for member_name in RESULT_MEMBERS {
            assert!(
                job.get(member_name).is_none(),
                "case {case:?}: expected no {member_name} on a job nothing analysed, got {job}"
            );
        }
    }
}

/// RULE: a started job is owed a TERMINAL status by the clock, so a caller that keeps
/// reading it sees the job reach one with nothing else asked for, and every later read
/// reports that same settled record.
#[tokio::test]
async fn a_started_job_reaches_a_terminal_status() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-model-job-settles", "seed").await;
    let configured_id = create_threat_model(
        &router,
        &threat_model_request(&agent_space_id, "settling-threat-model"),
        "seed",
    )
    .await;
    let bare_id = create_threat_model(
        &router,
        &bare_threat_model_request(&agent_space_id, "bare-settling-threat-model"),
        "seed",
    )
    .await;

    // The rows differ along the threat model the job runs: the status a job is owed is the
    // same either way.
    let rows: Vec<(&str, &String)> = vec![
        ("a job of a fully configured threat model", &configured_id),
        ("a second job of that threat model", &configured_id),
        ("a job of a bare threat model", &bare_id),
    ];

    for (case, model_id) in rows {
        let started = start_job(&router, &agent_space_id, model_id, case).await;
        let job_id = member(&started, "threatModelJobId")
            .unwrap_or_else(|| panic!("case {case:?}: the start returned no threatModelJobId"));
        // The transition is never immediate: the caller sees the job running first.
        assert_eq!(
            member(&started, "status").as_deref(),
            Some(JOB_STATUS_IN_PROGRESS),
            "case {case:?}: expected a started job to be running, got {started}"
        );

        let settled =
            poll_until_status(&router, &agent_space_id, &job_id, JOB_STATUS_COMPLETED, case).await;

        // The record changed when the outcome fell DUE, not when some later read happened
        // to report it, so the settled record's own instants say so.
        let created = date_time(&settled, "createdAt", case);
        let updated = date_time(&settled, "updatedAt", case);
        assert!(
            updated.as_secs_f64() > created.as_secs_f64(),
            "case {case:?}: expected the settled job's updatedAt to be after its createdAt, \
             got {settled}"
        );
        // A run that has ended has an end, and it is the instant the terminal status fell
        // due.
        assert_eq!(
            settled.get("executionEndTime"),
            settled.get("updatedAt"),
            "case {case:?}: expected the run to end when the terminal status fell due, got \
             {settled}"
        );

        // And the settled record is the one every later read reports: reading a terminal
        // job neither moves it on nor touches it again.
        let again = read_job(&router, &agent_space_id, &job_id, case).await;
        assert_eq!(
            again, settled,
            "case {case:?}: expected a terminal job to read back unchanged, got {again}"
        );
    }
}

/// RULE: the terminal status is materialised at the instant it fell DUE — the first read
/// after that instant reports it, whichever read that is, and it is stamped with the due
/// instant rather than with the instant of the read.
///
/// The due instant is what the rule is about, so the rows move the stored one rather than
/// waiting for the clock: a job whose settle fell due that long ago is exactly what a
/// backdated record is.
#[tokio::test]
async fn the_terminal_status_is_due_at_the_stored_instant() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    let agent_space_id = create_agent_space(&router, "threat-model-job-due", "seed").await;
    let threat_model_id = create_threat_model(
        &router,
        &threat_model_request(&agent_space_id, "due-threat-model"),
        "seed",
    )
    .await;

    // The rows differ along how far the stored due instant is from now: one settle span
    // ahead of it, exactly at it, and well behind it. A negative offset is an instant that
    // has already passed.
    let rows: [(&str, i64, bool); 3] = [
        (
            "one settle span before it falls due",
            JOB_SETTLE_AFTER.as_secs() as i64,
            false,
        ),
        ("at the instant it falls due", 0, true),
        (
            "well after it fell due",
            -10 * JOB_SETTLE_AFTER.as_secs() as i64,
            true,
        ),
    ];

    for (case, offset_seconds, settled) in rows {
        let job_id = started_job_id(&router, &agent_space_id, &threat_model_id, case).await;
        let offset = Duration::from_secs(offset_seconds.unsigned_abs());
        let due = if offset_seconds < 0 {
            SystemTime::now() - offset
        } else {
            SystemTime::now() + offset
        };
        {
            let state = service_state(&*engine).expect("the service store is reachable");
            let mut state = state.lock();
            let job = state
                .threat_model_jobs
                .get_mut(&job_id)
                .unwrap_or_else(|| panic!("case {case:?}: the job is in the store"));
            job.settles_at = Some(due);
        }

        let job = read_job(&router, &agent_space_id, &job_id, case).await;
        let expected = if settled {
            JOB_STATUS_COMPLETED
        } else {
            JOB_STATUS_IN_PROGRESS
        };
        assert_eq!(
            member(&job, "status").as_deref(),
            Some(expected),
            "case {case:?}: expected the read to report {expected}, got {job}"
        );
        if settled {
            let due_text = DateTime::from(due).fmt(Format::DateTime).ok();
            assert_eq!(
                member(&job, "updatedAt"),
                due_text,
                "case {case:?}: expected the settled job to be stamped with the instant the \
                 outcome fell due, got {job}"
            );
            assert_eq!(
                member(&job, "executionEndTime"),
                due_text,
                "case {case:?}: expected the run to end at the instant the outcome fell due, \
                 got {job}"
            );
        }
    }
}

/// One row of the batch-read case: the case name, the agent space the read names, the ids it
/// asks for, the ids that must come back as jobs, and the ids that must come back in
/// `notFound`.
type ReadRow<'a> = (&'a str, &'a str, Vec<String>, Vec<String>, Vec<String>);

/// RULE: a job is reachable only through the agent space whose threat model it runs, every
/// requested id is answered exactly once in the order it was asked for, and an id the store
/// does not hold is reported in `notFound` rather than as a failure.
#[tokio::test]
async fn a_read_answers_each_requested_id_once() {
    let router = emulator();
    let here = create_agent_space(&router, "threat-model-jobs-here", "seed").await;
    let elsewhere = create_agent_space(&router, "threat-model-jobs-elsewhere", "seed").await;
    let threat_model_id = create_threat_model(
        &router,
        &threat_model_request(&here, "read-back-threat-model"),
        "seed",
    )
    .await;
    let first = started_job_id(&router, &here, &threat_model_id, "seed").await;
    let second = started_job_id(&router, &here, &threat_model_id, "seed").await;
    let unknown = format!("{THREAT_MODEL_JOB_ID_PREFIX}00000000-0000-4000-8000-000000000000");

    // The rows differ along how many ids are asked for, how many resolve, how often each is
    // repeated and which agent space the read names.
    let rows: Vec<ReadRow> = vec![
        ("no id at all", here.as_str(), vec![], vec![], vec![]),
        (
            "one stored id",
            here.as_str(),
            vec![first.clone()],
            vec![first.clone()],
            vec![],
        ),
        (
            "both stored ids, second first",
            here.as_str(),
            vec![second.clone(), first.clone()],
            vec![second.clone(), first.clone()],
            vec![],
        ),
        (
            "a stored id repeated three times",
            here.as_str(),
            vec![first.clone(), first.clone(), first.clone()],
            vec![first.clone()],
            vec![],
        ),
        (
            "a stored id beside one nothing started",
            here.as_str(),
            vec![first.clone(), unknown.clone()],
            vec![first.clone()],
            vec![unknown.clone()],
        ),
        (
            "an unknown id repeated",
            here.as_str(),
            vec![unknown.clone(), unknown.clone()],
            vec![],
            vec![unknown.clone()],
        ),
        (
            "both stored ids read through another agent space",
            elsewhere.as_str(),
            vec![first.clone(), second.clone()],
            vec![],
            vec![first.clone(), second.clone()],
        ),
    ];

    for (case, agent_space_id, asked, found, missing) in rows {
        let payload = batch_get(&router, agent_space_id, &asked, case).await;
        let answered: Vec<String> = array(&payload, "threatModelJobs", case)
            .iter()
            .map(|job| {
                member(job, "threatModelJobId")
                    .unwrap_or_else(|| panic!("case {case:?}: a job carries no id: {job}"))
            })
            .collect();
        assert_eq!(
            answered, found,
            "case {case:?}: expected the jobs {found:?} in that order, got {answered:?}"
        );
        assert_eq!(
            strings(&payload, "notFound", case),
            missing,
            "case {case:?}: expected {missing:?} reported not found, got {payload}"
        );
    }
}

/// RULE: a start the service cannot accept is refused with the service's own error and
/// stores NOTHING — no job is minted and the jobs already stored are left as they were.
#[tokio::test]
async fn a_refused_start_stores_nothing() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    let here = create_agent_space(&router, "threat-model-job-refusals-here", "seed").await;
    let elsewhere =
        create_agent_space(&router, "threat-model-job-refusals-elsewhere", "seed").await;
    let threat_model_id = create_threat_model(
        &router,
        &threat_model_request(&here, "refused-starts"),
        "seed",
    )
    .await;
    let running = started_job_id(&router, &here, &threat_model_id, "seed").await;
    let unknown_model = format!("{THREAT_MODEL_ID_PREFIX}00000000-0000-4000-8000-000000000000");

    // The rows differ along which id resolves to nothing, which member is at fault and how.
    let rows: Vec<(&str, Value, u16, &str)> = vec![
        (
            "a threat model nothing created",
            json!({"agentSpaceId": here, "threatModelId": unknown_model}),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a threat model of another agent space",
            json!({"agentSpaceId": elsewhere, "threatModelId": threat_model_id}),
            404,
            "ResourceNotFoundException",
        ),
        (
            "an agent space nothing created",
            json!({
                "agentSpaceId": "as-00000000-0000-4000-8000-000000000000",
                "threatModelId": threat_model_id,
            }),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a start that names no threat model at all",
            json!({"agentSpaceId": here}),
            400,
            "ValidationException",
        ),
        (
            "a start whose threat model id is empty",
            json!({"agentSpaceId": here, "threatModelId": ""}),
            400,
            "ValidationException",
        ),
        (
            "a start that names no agent space",
            json!({"threatModelId": threat_model_id}),
            400,
            "ValidationException",
        ),
        (
            "a start whose agent space id is empty",
            json!({"agentSpaceId": "", "threatModelId": threat_model_id}),
            400,
            "ValidationException",
        ),
    ];

    let before = read_job(&router, &here, &running, "before the refusals").await;
    for (case, request, status, code) in rows {
        let answer = call(&router, "StartThreatModelJob", &request).await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected {status} from StartThreatModelJob, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, code,
            "case {case:?}: expected {code}, got {} with {}",
            answer.error_code, answer.body
        );
        assert!(
            member(&answer.body, "message").is_some_and(|message| !message.trim().is_empty()),
            "case {case:?}: expected the refusal to say what was wrong, got {}",
            answer.body
        );
        // Nothing was minted and nothing already stored moved.
        let stored = {
            let state = service_state(&*engine).expect("the service store is reachable");
            let state = state.lock();
            state.threat_model_jobs.len()
        };
        assert_eq!(
            stored, 1,
            "case {case:?}: expected a refused start to mint no job, the store holds {stored}"
        );
        // The record's own identity and the configuration it runs are untouched; its
        // status is the clock's to move, so it is not what this compares.
        let still = read_job(&router, &here, &running, case).await;
        for member_name in ["threatModelJobId", "threatModelId", "title", "createdAt"] {
            assert_eq!(
                still.get(member_name),
                before.get(member_name),
                "case {case:?}: expected a refused start to leave the stored job's \
                 {member_name} as it was, got {still}"
            );
        }
    }
}

/// RULE: one threat model holds a BOUNDED number of jobs — past the quota a start is refused
/// with the service's own error and the store stops growing.
#[tokio::test]
async fn a_start_past_the_job_quota_is_refused() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    let agent_space_id = create_agent_space(&router, "threat-model-job-quota", "seed").await;
    let threat_model_id = create_threat_model(
        &router,
        &bare_threat_model_request(&agent_space_id, "quota-threat-model"),
        "seed",
    )
    .await;
    // A second threat model of the same space, so the bound is shown to be per threat model
    // rather than per account.
    let other_model_id = create_threat_model(
        &router,
        &bare_threat_model_request(&agent_space_id, "other-quota-threat-model"),
        "seed",
    )
    .await;

    for index in 0..MAX_THREAT_MODEL_JOBS_PER_THREAT_MODEL {
        let case = format!("job {index} of the quota");
        started_job_id(&router, &agent_space_id, &threat_model_id, &case).await;
    }

    let case = "one job past the quota";
    let answer = call(
        &router,
        "StartThreatModelJob",
        &json!({"agentSpaceId": agent_space_id, "threatModelId": threat_model_id}),
    )
    .await;
    assert_eq!(
        answer.status, 402,
        "case {case:?}: expected 402 past the job quota, got {} ({}) with {}",
        answer.status, answer.error_code, answer.body
    );
    assert_eq!(
        answer.error_code, "ServiceQuotaExceededException",
        "case {case:?}: expected ServiceQuotaExceededException, got {} with {}",
        answer.error_code, answer.body
    );
    assert!(
        member(&answer.body, "message").is_some_and(|message| {
            message.contains(&MAX_THREAT_MODEL_JOBS_PER_THREAT_MODEL.to_string())
        }),
        "case {case:?}: expected the refusal to name the quota, got {}",
        answer.body
    );

    let stored = {
        let state = service_state(&*engine).expect("the service store is reachable");
        let state = state.lock();
        state.threat_model_jobs.len()
    };
    assert_eq!(
        stored, MAX_THREAT_MODEL_JOBS_PER_THREAT_MODEL,
        "case {case:?}: expected the refused start to mint no job"
    );

    // The quota is the threat model's own: another threat model of the same space still
    // starts.
    started_job_id(
        &router,
        &agent_space_id,
        &other_model_id,
        "a job of another threat model",
    )
    .await;
}
