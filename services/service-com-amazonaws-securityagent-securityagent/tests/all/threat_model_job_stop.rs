// SPDX-License-Identifier: CC0-1.0

//! What `StopThreatModelJob` does to the stored job, and what the read of that job reports
//! afterwards.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against a
//! handler that answers a canned body: a value must come back out of the shared store
//! through a read before a case counts.
//!
//! The rules this suite owns:
//!
//! * a stop moves the running job to the transient status first and is owed `STOPPED` by the
//!   clock, so a job the caller stopped never reports the terminal status of a job that ran
//!   to the end of its own work;
//! * a stopped job reports WHY it ended: the error information of a user stop;
//! * a stop acts on exactly the one job its ids name, so no other job of that threat model,
//!   of that agent space, or of any other is moved off the outcome its own start owed it;
//! * a stop of a job a stop has ALREADY taken effect on is accepted with the operation's
//!   member-less body and leaves the job on the outcome the first stop owes it, however many
//!   times it is repeated;
//! * a stop a job's current status has nothing to do with conflicts with that status, and a
//!   stop that resolves no agent space or no job of it is refused as a missing resource —
//!   either way the stored job is left exactly as it was.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::{
    JOB_STATUS_COMPLETED, JOB_STATUS_IN_PROGRESS, JOB_STATUS_STOPPED, JOB_STATUS_STOPPING,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, call, member, ok};

/// How long a poll for a status the clock owes keeps looking before it gives up.
///
/// Generous on purpose: the condition it waits for is a stored due instant (the service's own
/// settle span) and not the speed of the host, so the deadline only has to be far above the
/// span, never tight. Nothing here asserts on elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll waits between two reads while the clock has not made the outcome due
/// yet.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The IAM role the agent spaces of this suite associate with themselves.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModelStop";

/// The `ErrorCode` the error information of a job the CALLER stopped carries; source: the
/// `ErrorCode` enum, whose `STOPPED_BY_USER` is documented as the job having been stopped by
/// the user (`smithy_query(query="shape",shape="ErrorCode",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`).
const STOPPED_BY_USER: &str = "STOPPED_BY_USER";

/// The sentence that error information states — fixed text for the class, carrying nothing
/// the caller sent, as the recorded read of a stopped job states it.
const STOPPED_MESSAGE: &str = "The job has been stopped";

/// An agent space listing [`LISTED_ROLE`], as the id of the record it minted.
async fn create_agent_space(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({"name": name, "awsResources": {"iamRoles": [LISTED_ROLE]}}),
        "seed",
    )
    .await;
    member(&created, "agentSpaceId").expect("CreateAgentSpace returned an agentSpaceId")
}

/// A threat model of `agent_space_id`, as the id of the record it minted.
async fn create_threat_model(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    title: &str,
) -> String {
    let created = ok(
        router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": agent_space_id,
            "title": title,
            "serviceRole": LISTED_ROLE,
            "scopeDocs": [{
                "purpose": "architecture overview",
                "location": {"bucket": "sec-agent", "key": "design/overview.md"},
            }],
        }),
        "seed",
    )
    .await;
    member(&created, "threatModelId").expect("CreateThreatModel returned a threatModelId")
}

/// A job of `threat_model_id`, as the id the start minted.
async fn start_job(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_id: &str,
) -> String {
    let started = ok(
        router,
        "StartThreatModelJob",
        &json!({"agentSpaceId": agent_space_id, "threatModelId": threat_model_id}),
        "seed",
    )
    .await;
    member(&started, "threatModelJobId").expect("the start returned a threatModelJobId")
}

/// The one job `threat_model_job_id` names, as `BatchGetThreatModelJobs` reports it.
async fn read_job(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_job_id: &str,
    case: &str,
) -> Value {
    let payload = ok(
        router,
        "BatchGetThreatModelJobs",
        &json!({
            "agentSpaceId": agent_space_id,
            "threatModelJobIds": [threat_model_job_id],
        }),
        case,
    )
    .await;
    array(&payload, "threatModelJobs", case)
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the job {threat_model_job_id} must read back"))
}

/// Read the job until its status is `status`, or give up after [`SETTLE_DEADLINE`].
///
/// Waits for the CONDITION rather than for a span: the outcome is due at an instant the store
/// holds, so this looks again until the store reports it.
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

/// RULE: a stop takes the running job through the transient status to `STOPPED`, and the
/// stopped job reports the error information of a user stop — not the terminal status, and
/// not the silence, of a job that ran to the end of its own work.
#[tokio::test]
async fn a_stopped_job_lands_in_stopped_and_says_why() {
    let router = crate::support::emulator();
    let agent_space_id = create_agent_space(&router, "threat-model-job-stop").await;
    let one_model = create_threat_model(&router, &agent_space_id, "stoppable").await;
    let other_model = create_threat_model(&router, &agent_space_id, "also-stoppable").await;

    // The rows differ along the threat model the stopped job runs and how many jobs of it
    // are running: the outcome of a stop is the same either way.
    let rows: Vec<(&str, &String)> = vec![
        ("the only job of a threat model", &one_model),
        ("a second job of that same threat model", &one_model),
        ("a job of another threat model", &other_model),
    ];

    for (case, threat_model_id) in rows {
        let job_id = start_job(&router, &agent_space_id, threat_model_id).await;
        // Before the stop the job is running and has no reason to report for having ended.
        let running = read_job(&router, &agent_space_id, &job_id, case).await;
        assert_eq!(
            member(&running, "status").as_deref(),
            Some(JOB_STATUS_IN_PROGRESS),
            "case {case:?}: expected the job to be running before the stop, got {running}"
        );
        assert!(
            running.get("errorInformation").is_none(),
            "case {case:?}: expected no errorInformation on a job nothing ended, got {running}"
        );

        let stopped = call(
            &router,
            "StopThreatModelJob",
            &json!({"agentSpaceId": agent_space_id, "threatModelJobId": job_id}),
        )
        .await;
        assert_eq!(
            stopped.status, 200,
            "case {case:?}: expected 200 from StopThreatModelJob, got {} ({}) with {}",
            stopped.status, stopped.error_code, stopped.body
        );

        // The transition is never immediate: the caller sees the job being torn down first.
        let stopping = read_job(&router, &agent_space_id, &job_id, case).await;
        assert_eq!(
            member(&stopping, "status").as_deref(),
            Some(JOB_STATUS_STOPPING),
            "case {case:?}: expected the stopped job to report the transient status first, \
             got {stopping}"
        );

        let settled =
            poll_until_status(&router, &agent_space_id, &job_id, JOB_STATUS_STOPPED, case).await;
        let error_information = settled.get("errorInformation").unwrap_or_else(|| {
            panic!("case {case:?}: expected a stopped job to report why it ended, got {settled}")
        });
        assert_eq!(
            member(error_information, "code").as_deref(),
            Some(STOPPED_BY_USER),
            "case {case:?}: expected the user-stop error code, got {settled}"
        );
        assert_eq!(
            member(error_information, "message").as_deref(),
            Some(STOPPED_MESSAGE),
            "case {case:?}: expected the user-stop message, got {settled}"
        );
        // A run that has ended has an end, and it is the instant the terminal status fell
        // due, not the instant some later read reported it.
        assert_eq!(
            settled.get("executionEndTime"),
            settled.get("updatedAt"),
            "case {case:?}: expected the run to end when STOPPED fell due, got {settled}"
        );
        // And the settled record is the one every later read reports.
        let again = read_job(&router, &agent_space_id, &job_id, case).await;
        assert_eq!(
            again, settled,
            "case {case:?}: expected a stopped job to read back unchanged, got {again}"
        );
    }
}

/// RULE: a stop acts on exactly the ONE job its two ids name — every other job keeps the
/// outcome its own start owed it, whether it runs the same threat model, another threat model
/// of that agent space, or a threat model of another agent space.
#[tokio::test]
async fn a_stop_moves_only_the_job_it_names() {
    let router = crate::support::emulator();
    let here = create_agent_space(&router, "threat-model-job-stop-scope").await;
    let elsewhere = create_agent_space(&router, "threat-model-job-stop-scope-elsewhere").await;
    let one_model = create_threat_model(&router, &here, "scoped-stop").await;
    let other_model = create_threat_model(&router, &here, "scoped-stop-sibling").await;
    let far_model = create_threat_model(&router, &elsewhere, "scoped-stop-far").await;

    // One row per job this case starts, and whether the stop names it. The rows differ along
    // the threat model and the agent space the job belongs to, and along where in the set the
    // stopped job sits — none of which is what a stop is scoped by.
    let fleet: Vec<(&str, &String, &String, bool)> = vec![
        (
            "a job of the stopped job's threat model started before it",
            &here,
            &one_model,
            false,
        ),
        ("the job the stop names", &here, &one_model, true),
        (
            "a job of the stopped job's threat model started after it",
            &here,
            &one_model,
            false,
        ),
        (
            "a job of another threat model of the same agent space",
            &here,
            &other_model,
            false,
        ),
        (
            "a job of a threat model of another agent space",
            &elsewhere,
            &far_model,
            false,
        ),
    ];

    // The stop is asked for straight after the start of the job it names, so the job is still
    // running when it is asked for whatever else the set does around it.
    let mut started: Vec<(&str, String, String, bool)> = Vec::new();
    for (case, agent_space_id, threat_model_id, stop_it) in fleet {
        let job_id = start_job(&router, agent_space_id, threat_model_id).await;
        if stop_it {
            let answer = call(
                &router,
                "StopThreatModelJob",
                &json!({"agentSpaceId": agent_space_id, "threatModelJobId": job_id}),
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected 200 from StopThreatModelJob, got {} ({}) with {}",
                answer.status, answer.error_code, answer.body
            );
            // `StopThreatModelJobOutput` declares no members
            // (`smithy_query(query="operation",operation="StopThreatModelJob")`), so the
            // answer carries nothing beyond the success: what the stop did is read back off
            // the stored job.
            let empty = answer.body.is_null()
                || answer
                    .body
                    .as_object()
                    .is_some_and(serde_json::Map::is_empty);
            assert!(
                empty,
                "case {case:?}: expected a member-less body from StopThreatModelJob, got {}",
                answer.body
            );
        }
        started.push((case, agent_space_id.clone(), job_id, stop_it));
    }

    for (case, agent_space_id, job_id, stopped) in &started {
        // The stop replaces the terminal status the start owed ONE job; every other job is
        // still owed the status its own run ends in.
        let expected_status = if *stopped {
            JOB_STATUS_STOPPED
        } else {
            JOB_STATUS_COMPLETED
        };
        let settled = poll_until_status(&router, agent_space_id, job_id, expected_status, case)
            .await;
        // And only a job something ended for a reason reports one: a run that reached the end
        // of its own work ended for no reason to report.
        let reason = settled.get("errorInformation");
        assert_eq!(
            reason.is_some(),
            *stopped,
            "case {case:?}: expected errorInformation to be reported only on the stopped job, \
             got {settled}"
        );
        if let Some(reason) = reason {
            assert_eq!(
                member(reason, "code").as_deref(),
                Some(STOPPED_BY_USER),
                "case {case:?}: expected the user-stop error code, got {settled}"
            );
            assert_eq!(
                member(reason, "message").as_deref(),
                Some(STOPPED_MESSAGE),
                "case {case:?}: expected the user-stop message, got {settled}"
            );
        }
    }
}

/// RULE: a stop of a job a stop has ALREADY taken effect on is IDEMPOTENT — the service
/// accepts it with the operation's member-less body and writes nothing, so the job stays on
/// the course the FIRST stop set it on however often the stop is repeated and whenever in
/// that course the repeat falls.
#[tokio::test]
async fn a_repeated_stop_is_accepted_and_changes_nothing() {
    let router = crate::support::emulator();
    let agent_space_id = create_agent_space(&router, "threat-model-job-stop-repeat").await;
    let one_model = create_threat_model(&router, &agent_space_id, "repeated-stops").await;
    let other_model = create_threat_model(&router, &agent_space_id, "repeated-stops-sibling").await;

    // The rows differ along WHERE in the stop's own course the repeat falls — while the
    // teardown is still in flight, and once the job has settled in the status the stop ends it
    // in — along how many times it is repeated, and along the threat model the job runs.
    let rows: Vec<(&str, &String, bool, usize)> = vec![
        (
            "one repeat while the teardown is still in flight",
            &one_model,
            false,
            1,
        ),
        (
            "one repeat of a job that already settled in the stopped status",
            &one_model,
            true,
            1,
        ),
        (
            "a stop retried until the job reads terminal",
            &other_model,
            true,
            4,
        ),
    ];

    for (case, threat_model_id, settle_first, repeats) in rows {
        let job_id = start_job(&router, &agent_space_id, threat_model_id).await;
        let request = json!({"agentSpaceId": agent_space_id, "threatModelJobId": job_id});
        ok(&router, "StopThreatModelJob", &request, case).await;
        if settle_first {
            poll_until_status(&router, &agent_space_id, &job_id, JOB_STATUS_STOPPED, case).await;
        }

        let before = read_job(&router, &agent_space_id, &job_id, case).await;
        for repeat in 1..=repeats {
            let answer = call(&router, "StopThreatModelJob", &request).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected repeat {repeat} of the stop to answer 200, got {} \
                 ({}) with {}",
                answer.status, answer.error_code, answer.body
            );
            assert!(
                answer.error_code.is_empty(),
                "case {case:?}: expected repeat {repeat} of the stop to carry no error code, \
                 got {:?} with {}",
                answer.error_code,
                answer.body
            );
            // `StopThreatModelJobOutput` declares no members
            // (`smithy_query(query="operation",operation="StopThreatModelJob")`), so an
            // accepted repeat carries nothing beyond the success.
            let empty = answer.body.is_null()
                || answer
                    .body
                    .as_object()
                    .is_some_and(serde_json::Map::is_empty);
            assert!(
                empty,
                "case {case:?}: expected repeat {repeat} of the stop to answer a member-less \
                 body, got {}",
                answer.body
            );
        }

        let after = read_job(&router, &agent_space_id, &job_id, case).await;
        if settle_first {
            // A job already on its settled outcome has nothing left to move, so the whole
            // record reads back exactly as it did before the repeats.
            assert_eq!(
                after, before,
                "case {case:?}: expected a repeated stop to leave the stored job unchanged, \
                 got {after}"
            );
        } else {
            // A job whose teardown is in flight is the clock's to move, so only the course
            // itself is compared: the repeat never put the job back to running and never
            // let it reach the terminal status of a job that ran to the end of its own work.
            let status = member(&after, "status").unwrap_or_default();
            assert!(
                status == JOB_STATUS_STOPPING || status == JOB_STATUS_STOPPED,
                "case {case:?}: expected the job to stay on the course the first stop set, \
                 got {after}"
            );
            for name in ["threatModelJobId", "threatModelId", "title", "createdAt"] {
                assert_eq!(
                    after.get(name),
                    before.get(name),
                    "case {case:?}: expected a repeated stop to leave the stored job's {name} \
                     as it was, got {after}"
                );
            }
        }

        // And the outcome the FIRST stop owes the job is still the one it reaches: the status
        // a user stop ends a job in, with the reason that stop reports.
        let settled =
            poll_until_status(&router, &agent_space_id, &job_id, JOB_STATUS_STOPPED, case).await;
        let reason = settled.get("errorInformation").unwrap_or_else(|| {
            panic!("case {case:?}: expected the stopped job to report why it ended, got {settled}")
        });
        assert_eq!(
            member(reason, "code").as_deref(),
            Some(STOPPED_BY_USER),
            "case {case:?}: expected the user-stop error code, got {settled}"
        );
        assert_eq!(
            member(reason, "message").as_deref(),
            Some(STOPPED_MESSAGE),
            "case {case:?}: expected the user-stop message, got {settled}"
        );
    }
}

/// RULE: a stop the service cannot act on is refused with the service's own error and leaves
/// the stored job exactly as it was — a job whose status no stop of it produced conflicts
/// with that status, and an id that resolves to no agent space or no job of it is a missing
/// resource.
#[tokio::test]
async fn a_stop_the_job_has_no_room_for_is_refused() {
    let router = crate::support::emulator();
    let here = create_agent_space(&router, "threat-model-job-stop-refusals").await;
    let elsewhere = create_agent_space(&router, "threat-model-job-stop-elsewhere").await;
    let threat_model_id = create_threat_model(&router, &here, "refused-stops").await;

    // A job that ran to the end of its own work: a status no stop of it produced.
    let completed = start_job(&router, &here, &threat_model_id).await;
    poll_until_status(&router, &here, &completed, JOB_STATUS_COMPLETED, "seed").await;
    let running = start_job(&router, &here, &threat_model_id).await;

    // The rows differ along which member is at fault and how: a status no stop produced, an
    // id nothing started, an id of another agent space, and an id that names nothing at all.
    let rows: Vec<(&str, Value, u16, &str)> = vec![
        (
            "a job that already finished its own work",
            json!({"agentSpaceId": here, "threatModelJobId": completed}),
            409,
            "ConflictException",
        ),
        (
            "a job nothing started",
            json!({
                "agentSpaceId": here,
                "threatModelJobId": "tj-00000000-0000-4000-8000-000000000000",
            }),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a running job read through another agent space",
            json!({"agentSpaceId": elsewhere, "threatModelJobId": running}),
            404,
            "ResourceNotFoundException",
        ),
        (
            "an agent space nothing created",
            json!({
                "agentSpaceId": "as-00000000-0000-4000-8000-000000000000",
                "threatModelJobId": running,
            }),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a stop that names no job at all",
            json!({"agentSpaceId": here}),
            400,
            "ValidationException",
        ),
        (
            "a stop whose job id is empty",
            json!({"agentSpaceId": here, "threatModelJobId": ""}),
            400,
            "ValidationException",
        ),
        (
            "a stop whose agent space id is empty",
            json!({"agentSpaceId": "", "threatModelJobId": running}),
            400,
            "ValidationException",
        ),
    ];

    let before = read_job(&router, &here, &running, "before the refusals").await;
    for (case, request, status, code) in rows {
        let answer = call(&router, "StopThreatModelJob", &request).await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected {status} from StopThreatModelJob, got {} ({}) with {}",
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
        // The running job the refusals name is untouched: its identity, the configuration it
        // runs and the reason it has not ended are as they were. Its status is the clock's
        // to move, so it is not what this compares.
        let still = read_job(&router, &here, &running, case).await;
        for name in ["threatModelJobId", "threatModelId", "title", "createdAt"] {
            assert_eq!(
                still.get(name),
                before.get(name),
                "case {case:?}: expected a refused stop to leave the stored job's {name} as \
                 it was, got {still}"
            );
        }
    }
}
