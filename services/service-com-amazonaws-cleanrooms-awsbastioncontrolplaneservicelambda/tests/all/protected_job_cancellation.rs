// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for cancelling a Clean Rooms protected JOB, and for what a job that
//! settled in a terminal status leaves behind in its membership's listing.
//!
//! The rule under test: an operation that moves a protected job to a target status moves it
//! only while the job is still being processed — such a job takes the request, enters the
//! catalog's transitional status (CANCELLING) and has the target status owed by the clock;
//! a job already in the target status, or already moving to it, is answered with the stored
//! record unchanged, because the model marks the operation idempotent; and a job that settled
//! in any OTHER status is refused as an inconsistent state. Reaching a terminal status does
//! not remove a job from its membership: `ListProtectedJobs` keeps reporting it as a summary
//! of the stored job, unfiltered and under a `status` filter naming that terminal status.
//!
//! The cancellation table varies what the rule generalises over — the status the job is in
//! when the request arrives (still being processed, already being cancelled, already
//! cancelled, settled in another status). The duration table varies HOW the job's processing
//! ended, because a job reports the duration it occupied once that processing has ended
//! however it ended. The listing table varies the status filter over the
//! whole `ProtectedJobStatus` catalog, so the recorded case the issue cited (a listing of a
//! membership whose job had been driven to CANCELLED) is one row among six. The refusal table
//! varies which addressed resource the store does not hold.
//!
//! When a row needs the job in a particular status it MOVES the instant the clock owes the
//! transition rather than racing it: the span is driven, never waited out, and where a
//! transition has to land the test polls for the condition under a generous deadline.
//!
//! Every request goes over the wire through the same `MultiServiceRouter` the production
//! router uses.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_cleanrooms_awsbastioncontrolplaneservicelambda::state as cleanrooms_state;

use super::cleanrooms_collaboration_lifecycle::{account_id, error_code, error_message, Emulator};

/// How long a poll loop waits for a transition the clock owes before giving up. The owed span
/// is `cleanrooms_state::PROTECTED_JOB_SETTLE_DELAY`; this budget is deliberately far larger,
/// so a loaded host cannot fail the test.
const POLL_DEADLINE: Duration = Duration::from_secs(120);
/// How long the poll loop waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(20);
/// How far out a row pushes an owed transition it does not want to fall due yet.
const FAR_FUTURE: Duration = Duration::from_secs(3600);

/// A well-formed `MembershipIdentifier`/`ProtectedJobIdentifier` (model shape `UUID`) that no
/// call ever created, so only state decides the answer.
const ABSENT_UUID: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";

/// Every `ProtectedJobStatus` the model declares
/// (`smithy_query(query="shape",shape="ProtectedJobStatus")`: SUBMITTED | STARTED | CANCELLED |
/// CANCELLING | FAILED | SUCCESS), so a status filter is exercised over the catalog rather
/// than over the one status a row happens to be in.
const ALL_PROTECTED_JOB_STATUSES: [&str; 6] = [
    "SUBMITTED",
    "STARTED",
    "CANCELLED",
    "CANCELLING",
    "FAILED",
    "SUCCESS",
];

/// A collaboration this account can run jobs in, joined with a membership whose stored default
/// for a job's results names an Amazon S3 location: the membership's id.
///
/// The default is what gives a job a result configuration, and so the receivers a listing
/// reports for it, without any call having to carry one.
async fn job_membership(emulator: &Emulator, name: &str) -> String {
    let (status, collaboration) = emulator
        .create_collaboration(json!({
            "name": name,
            "creatorDisplayName": "job-owner",
            "creatorMemberAbilities": ["CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
            "members": [],
            "queryLogStatus": "DISABLED",
            "jobLogStatus": "ENABLED",
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: CreateCollaboration answered {collaboration}"
    );
    let collaboration_id = collaboration["collaboration"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no collaboration.id in {collaboration}"))
        .to_string();

    let (status, joined) = emulator
        .create_membership(json!({
            "collaborationIdentifier": collaboration_id,
            "queryLogStatus": "DISABLED",
            "jobLogStatus": "ENABLED",
            "defaultJobResultConfiguration": {
                "outputConfiguration": {
                    "s3": { "resultFormat": "CSV", "bucket": "job-results", "keyPrefix": "runs/" },
                },
                "roleArn": format!("arn:aws:iam::{}:role/clean-rooms-jobs", account_id()),
            },
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: CreateMembership answered {joined}"
    );
    joined["membership"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no membership.id in {joined}"))
        .to_string()
}

/// The PySpark analysis the templates this suite creates hold: it raises at once, so a job
/// whose run falls due settles in the terminal FAILED status — which is the "settled in another
/// status" row below. What a run that succeeds COMPUTES is pinned in the router's own suite
/// (`core/router/tests/all/cleanrooms_protected_job_execution.rs`).
const RAISING_ANALYSIS: &str = "def entrypoint(context):\n    raise ValueError(\"no rows\")\n";

/// Create a PySpark analysis template under `membership_id` and answer its ARN.
///
/// `StartProtectedJob` resolves the analysis its parameters name in the membership's
/// collaboration before it accepts a job, so every job here names a template that really exists.
/// The name is unique per call, because a template's name identifies it within its membership.
async fn given_analysis_template(emulator: &Emulator, membership_id: &str) -> String {
    let (status, created) = emulator
        .call(
            "POST",
            &format!("/memberships/{membership_id}/analysistemplates"),
            Some(json!({
                "name": format!("analysis-{}", cleanrooms_state::new_uuid()),
                "format": "PYSPARK_1_0",
                "source": { "text": RAISING_ANALYSIS },
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: CreateAnalysisTemplate answered {status} with {created}"
    );
    created["analysisTemplate"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("no analysisTemplate.arn in {created}"))
        .to_string()
}

/// `POST /memberships/{membershipIdentifier}/protectedJobs` with the required members, and the
/// id of the job it started.
///
/// The analysis template the parameters name is one this membership really holds, as a start
/// requires; every row here either cancels the job before its run falls due or wants the FAILED
/// outcome that analysis settles in.
async fn started_job_id(emulator: &Emulator, membership_id: &str) -> String {
    let template_arn = given_analysis_template(emulator, membership_id).await;
    let (status, started) = emulator
        .call(
            "POST",
            &format!("/memberships/{membership_id}/protectedJobs"),
            Some(json!({
                "type": "PYSPARK",
                "jobParameters": { "analysisTemplateArn": template_arn },
                "computeConfiguration": { "worker": { "type": "CR.1X", "number": 4 } },
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "StartProtectedJob must succeed to set up the case, got {status} with {started}"
    );
    started["protectedJob"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no protectedJob.id in {started}"))
        .to_string()
}

/// `GET /memberships/{membershipIdentifier}/protectedJobs/{protectedJobIdentifier}`.
async fn get_job(emulator: &Emulator, membership_id: &str, job_id: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/memberships/{membership_id}/protectedJobs/{job_id}"),
            None,
        )
        .await
}

/// `PATCH /memberships/{membershipIdentifier}/protectedJobs/{protectedJobIdentifier}`, asking
/// for `target_status`.
async fn update_job(
    emulator: &Emulator,
    membership_id: &str,
    job_id: &str,
    target_status: &str,
) -> (u16, Value) {
    emulator
        .call(
            "PATCH",
            &format!("/memberships/{membership_id}/protectedJobs/{job_id}"),
            Some(json!({ "targetStatus": target_status })),
        )
        .await
}

/// `GET /memberships/{membershipIdentifier}/protectedJobs`, filtered to `status` when it names
/// one.
async fn list_jobs(emulator: &Emulator, membership_id: &str, status: Option<&str>) -> (u16, Value) {
    let mut path = format!("/memberships/{membership_id}/protectedJobs");
    if let Some(status) = status {
        path.push_str(&format!("?status={status}"));
    }
    emulator.call("GET", &path, None).await
}

/// Move the instant the clock owes this job's terminal status to `due`, so a row decides when
/// that transition falls due instead of racing it. A job that is owed nothing is left alone.
fn reschedule_owed_transition(
    emulator: &Emulator,
    membership_id: &str,
    job_id: &str,
    due: SystemTime,
) {
    let store = emulator.store();
    let mut store = store.lock();
    let record = store
        .protected_job_mut(membership_id, job_id)
        .unwrap_or_else(|| panic!("the store holds no protected job {job_id}"));
    if record.terminal_due.is_some() {
        record.terminal_due = Some(due);
    }
}

/// Push an owed transition out of the way of the next call.
fn defer_owed_transition(emulator: &Emulator, membership_id: &str, job_id: &str) {
    reschedule_owed_transition(
        emulator,
        membership_id,
        job_id,
        SystemTime::now() + FAR_FUTURE,
    );
}

/// Make an owed transition due now, so the next read materializes it.
fn owe_transition_now(emulator: &Emulator, membership_id: &str, job_id: &str) {
    reschedule_owed_transition(emulator, membership_id, job_id, SystemTime::now());
}

/// The instant the clock owes this job's terminal status, as the store holds it.
fn owed_instant(emulator: &Emulator, membership_id: &str, job_id: &str) -> Option<SystemTime> {
    let store = emulator.store();
    let store = store.lock();
    store
        .protected_job(membership_id, job_id)
        .unwrap_or_else(|| panic!("the store holds no protected job {job_id}"))
        .terminal_due
}

/// Read the job until it reports `wanted`, or fail once the deadline has passed. Waits for the
/// CONDITION, never for a fixed time.
async fn poll_until_status(
    case: &str,
    emulator: &Emulator,
    membership_id: &str,
    job_id: &str,
    wanted: &str,
) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = get_job(emulator, membership_id, job_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetProtectedJob 200 while waiting for {wanted}, got {body}"
        );
        let job = body["protectedJob"].clone();
        if job["status"].as_str() == Some(wanted) {
            return job;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job never reached {wanted}, last read {job}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The protected job without the members the clock moves, so a round-trip comparison is not a
/// race against the owed transition.
fn without_clock_moved_members(job: &Value) -> Value {
    let mut held = job.clone();
    if let Some(members) = held.as_object_mut() {
        for member in ["status", "statistics", "result", "error"] {
            members.remove(member);
        }
    }
    held
}

/// The status a row leaves the job in before it asks for the target status.
#[derive(Debug, Clone, Copy)]
enum Prior {
    /// Freshly started: the clock owes it the outcome of a run.
    StillProcessing,
    /// A cancellation is already under way.
    BeingCancelled,
    /// The cancellation has settled.
    Cancelled,
    /// Settled in another status: the run the clock owed it has fallen due, and the analysis
    /// its template holds raises, so the run failed.
    SettledOtherwise,
}

/// One row of the "which status the job is in when the request arrives" table.
struct UpdateCase {
    label: &'static str,
    prior: Prior,
    /// The HTTP status the update answers with.
    expected_status: u16,
    /// The `ProtectedJobStatus` the update reports, when it succeeds.
    expected_job_status: Option<&'static str>,
}

fn update_cases() -> Vec<UpdateCase> {
    vec![
        UpdateCase {
            label: "a job that is still being processed enters CANCELLING",
            prior: Prior::StillProcessing,
            expected_status: 200,
            expected_job_status: Some(cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLING),
        },
        UpdateCase {
            label: "a job already being cancelled reports the same CANCELLING record",
            prior: Prior::BeingCancelled,
            expected_status: 200,
            expected_job_status: Some(cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLING),
        },
        UpdateCase {
            label: "a job already CANCELLED reports the settled record",
            prior: Prior::Cancelled,
            expected_status: 200,
            expected_job_status: Some(cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED),
        },
        UpdateCase {
            label: "a job settled in another status is an inconsistent state",
            prior: Prior::SettledOtherwise,
            expected_status: 409,
            expected_job_status: None,
        },
    ]
}

/// Start a job and leave it in `prior`, then return its id.
async fn job_in(label: &str, emulator: &Emulator, membership_id: &str, prior: Prior) -> String {
    let job_id = started_job_id(emulator, membership_id).await;
    // Nothing in a row's setup races the clock: the owed transition is parked until the row
    // wants it.
    defer_owed_transition(emulator, membership_id, &job_id);
    match prior {
        Prior::StillProcessing => {}
        Prior::BeingCancelled | Prior::Cancelled => {
            let (status, body) = update_job(
                emulator,
                membership_id,
                &job_id,
                cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label:?}: the first cancel must succeed to set up the row, got {body}"
            );
            match prior {
                Prior::Cancelled => {
                    owe_transition_now(emulator, membership_id, &job_id);
                    poll_until_status(
                        label,
                        emulator,
                        membership_id,
                        &job_id,
                        cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
                    )
                    .await;
                }
                _ => defer_owed_transition(emulator, membership_id, &job_id),
            }
        }
        Prior::SettledOtherwise => {
            owe_transition_now(emulator, membership_id, &job_id);
            poll_until_status(
                label,
                emulator,
                membership_id,
                &job_id,
                cleanrooms_state::PROTECTED_JOB_STATUS_FAILED,
            )
            .await;
        }
    }
    job_id
}

#[tokio::test]
async fn update_protected_job_moves_only_a_job_that_is_still_being_processed() {
    let emulator = Emulator::new();
    let membership_id = job_membership(&emulator, "job-cancel-table").await;

    for case in update_cases() {
        let label = case.label;
        let job_id = job_in(label, &emulator, &membership_id, case.prior).await;
        let (_, before_body) = get_job(&emulator, &membership_id, &job_id).await;
        let before = before_body["protectedJob"].clone();

        let (status, body) = update_job(
            &emulator,
            &membership_id,
            &job_id,
            cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
        )
        .await;
        assert_eq!(
            status, case.expected_status,
            "case {label:?}: expected HTTP {}, got {status} with {body}",
            case.expected_status
        );

        match case.expected_job_status {
            Some(expected) => {
                let updated = body["protectedJob"].clone();
                assert_eq!(
                    updated["status"].as_str(),
                    Some(expected),
                    "case {label:?}: expected status {expected}, got {updated}"
                );
                // A cancellation is not a failure and ran nothing, so the job carries neither
                // an error nor a result — but its processing has ENDED, so it does report how
                // long it occupied (pinned over the ways a job can end in
                // `a_job_reports_the_duration_it_occupied_once_its_processing_ended`).
                for absent in ["error", "result"] {
                    assert!(
                        updated.get(absent).is_none(),
                        "case {label:?}: a cancelled job reports no {absent}, got {updated}"
                    );
                }
                assert!(
                    updated["statistics"]["totalDurationInMillis"]
                        .as_i64()
                        .is_some_and(|millis| millis > 0),
                    "case {label:?}: a cancelled job reports the duration it occupied, got \
                     {updated}"
                );
                // Only the status moves: everything the start call recorded is untouched.
                assert_eq!(
                    without_clock_moved_members(&updated),
                    without_clock_moved_members(&before),
                    "case {label:?}: the update moves only the status, got {updated}"
                );
                // The response came out of the store, so the read agrees with it while the
                // owed transition is still parked.
                defer_owed_transition(&emulator, &membership_id, &job_id);
                let (read_status, read_body) = get_job(&emulator, &membership_id, &job_id).await;
                assert_eq!(
                    read_status, 200,
                    "case {label:?}: expected GetProtectedJob 200, got {read_body}"
                );
                assert_eq!(
                    read_body["protectedJob"], updated,
                    "case {label:?}: the read reports the updated job, got {read_body}"
                );
                // Whatever status the request found, the job ends up CANCELLED once the
                // transition the clock owes falls due, and carries no error there.
                owe_transition_now(&emulator, &membership_id, &job_id);
                let settled = poll_until_status(
                    label,
                    &emulator,
                    &membership_id,
                    &job_id,
                    cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
                )
                .await;
                assert!(
                    settled.get("error").is_none(),
                    "case {label:?}: a CANCELLED job carries no error, got {settled}"
                );
            }
            None => {
                assert_eq!(
                    error_code(&body),
                    "ConflictException",
                    "case {label:?}: expected a ConflictException, got {body}"
                );
                assert_eq!(
                    body["reason"].as_str(),
                    Some(cleanrooms_state::CONFLICT_REASON_INVALID_STATE),
                    "case {label:?}: the refusal reports the INVALID_STATE reason, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    cleanrooms_state::protected_job_not_updatable_message(
                        &job_id,
                        before["status"].as_str().expect("the stored status"),
                        cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
                    ),
                    "case {label:?}: unexpected refusal message, got {body}"
                );
                // A refusal changes nothing a later caller sees.
                let (_, read_body) = get_job(&emulator, &membership_id, &job_id).await;
                assert_eq!(
                    read_body["protectedJob"], before,
                    "case {label:?}: the refused update left the job alone, got {read_body}"
                );
            }
        }
    }
}

/// How a protected job's processing came to an END — what the duration rule generalises over.
#[derive(Debug, Clone, Copy)]
enum Ending {
    /// A caller cancelled the job, abandoning the analysis it was waiting on.
    Cancelled,
    /// The job's own analysis ran — and raised, which is what the template this suite creates
    /// holds.
    Ran,
}

/// One row of the "how the processing ended" table.
struct DurationCase {
    label: &'static str,
    ending: Ending,
    /// The `ProtectedJobStatus` the job settles in once that ending has landed.
    settles_in: &'static str,
}

/// How far back a row pushes a job's creation instant, so the duration the service reports is
/// checked against a creation time the test KNOWS rather than against a bare "more than zero".
const AGED_BY: Duration = Duration::from_secs(60);

/// [`AGED_BY`] in milliseconds, the unit `ProtectedJobStatistics$totalDurationInMillis` reports.
const AGED_BY_MILLIS: i64 = 60_000;

/// Move this job's creation instant [`AGED_BY`] into the past, so the duration measured from it
/// is a value no run of this test can produce by accident.
fn age_job(emulator: &Emulator, membership_id: &str, job_id: &str) {
    let store = emulator.store();
    let mut store = store.lock();
    let record = store
        .protected_job_mut(membership_id, job_id)
        .unwrap_or_else(|| panic!("the store holds no protected job {job_id}"));
    record.job.create_time = cleanrooms_state::to_timestamp(SystemTime::now() - AGED_BY);
}

/// The duration a reported job carries, in milliseconds.
fn reported_duration_millis(case: &str, job: &Value) -> i64 {
    job["statistics"]["totalDurationInMillis"]
        .as_i64()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected statistics.totalDurationInMillis, got {job}")
        })
}

/// RULE: a protected job reports `statistics.totalDurationInMillis` — the milliseconds from its
/// creation until its processing ended — on every read once that processing has ended, however
/// it ended, and reports no statistics at all while it is still being processed. The value is
/// measured once, so every later read of the same job reports the same duration.
///
/// The rows vary what the rule generalises over: HOW the processing ended — a caller cancelled
/// the job before its analysis ran, or that analysis ran and ended in a failure — and so which
/// status the job settles in.
#[tokio::test]
async fn a_job_reports_the_duration_it_occupied_once_its_processing_ended() {
    let emulator = Emulator::new();
    let membership_id = job_membership(&emulator, "job-duration-table").await;

    let cases = [
        DurationCase {
            label: "cancelled before its analysis ran",
            ending: Ending::Cancelled,
            settles_in: cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
        },
        DurationCase {
            label: "its analysis ran and raised",
            ending: Ending::Ran,
            settles_in: cleanrooms_state::PROTECTED_JOB_STATUS_FAILED,
        },
    ];

    for case in cases {
        let label = case.label;
        let job_id = started_job_id(&emulator, &membership_id).await;
        // Nothing here races the clock: the transition the job is owed is parked until the row
        // asks for it, and the creation instant is pushed back so the duration is checked
        // against a span this test chose.
        defer_owed_transition(&emulator, &membership_id, &job_id);
        age_job(&emulator, &membership_id, &job_id);

        let (status, queued) = get_job(&emulator, &membership_id, &job_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetProtectedJob 200, got {status} with {queued}"
        );
        assert!(
            queued["protectedJob"].get("statistics").is_none(),
            "case {label:?}: a job the service is still processing has no duration to report, \
             got {queued}"
        );

        // The ending itself: a cancellation ends the processing as it is accepted, so the
        // response that accepts it already carries the duration.
        let ended_with = match case.ending {
            Ending::Cancelled => {
                let (status, body) = update_job(
                    &emulator,
                    &membership_id,
                    &job_id,
                    cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: expected the cancel to succeed, got {status} with {body}"
                );
                let accepted = body["protectedJob"].clone();
                assert_eq!(
                    accepted["status"].as_str(),
                    Some(cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLING),
                    "case {label:?}: expected the cancelling status, got {accepted}"
                );
                Some(reported_duration_millis(label, &accepted))
            }
            Ending::Ran => None,
        };

        owe_transition_now(&emulator, &membership_id, &job_id);
        let settled =
            poll_until_status(label, &emulator, &membership_id, &job_id, case.settles_in).await;
        let reported = reported_duration_millis(label, &settled);
        assert!(
            reported >= AGED_BY_MILLIS,
            "case {label:?}: expected a duration measured from the job's creation, so at least \
             {AGED_BY_MILLIS} ms, got {reported} in {settled}"
        );
        if let Some(ended_with) = ended_with {
            assert_eq!(
                reported, ended_with,
                "case {label:?}: the duration is measured once, so the read must report the \
                 same {ended_with} ms, got {settled}"
            );
        }

        // And it stays put: reading the settled job again reports the same duration.
        let (status, read_again) = get_job(&emulator, &membership_id, &job_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetProtectedJob 200, got {status} with {read_again}"
        );
        assert_eq!(
            reported_duration_millis(label, &read_again["protectedJob"]),
            reported,
            "case {label:?}: a read must not move the duration, got {read_again}"
        );
    }
}

#[tokio::test]
async fn repeating_the_cancel_does_not_postpone_the_transition_the_clock_owes() {
    let emulator = Emulator::new();
    let membership_id = job_membership(&emulator, "job-cancel-idempotence").await;
    let job_id = started_job_id(&emulator, &membership_id).await;
    defer_owed_transition(&emulator, &membership_id, &job_id);

    let (status, first) = update_job(
        &emulator,
        &membership_id,
        &job_id,
        cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
    )
    .await;
    assert_eq!(status, 200, "expected the cancel to succeed, got {first}");
    let owed_after_first = owed_instant(&emulator, &membership_id, &job_id);
    assert!(
        owed_after_first.is_some(),
        "a CANCELLING job is owed its terminal status, got {owed_after_first:?}"
    );

    let (status, second) = update_job(
        &emulator,
        &membership_id,
        &job_id,
        cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
    )
    .await;
    assert_eq!(status, 200, "expected the repeat to succeed, got {second}");
    assert_eq!(
        second["protectedJob"], first["protectedJob"],
        "the repeat reports the same record, got {second}"
    );
    assert_eq!(
        owed_instant(&emulator, &membership_id, &job_id),
        owed_after_first,
        "the repeat left the owed instant where it was, got {second}"
    );
}

#[tokio::test]
async fn a_job_that_settled_cancelled_is_still_listed_under_its_membership() {
    let case = "a job driven to its terminal CANCELLED status";
    let emulator = Emulator::new();
    let membership_id = job_membership(&emulator, "job-cancel-listing").await;
    let job_id = started_job_id(&emulator, &membership_id).await;

    let (status, cancelled) = update_job(
        &emulator,
        &membership_id,
        &job_id,
        cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
    )
    .await;
    assert_eq!(status, 200, "expected the cancel to succeed, got {cancelled}");
    owe_transition_now(&emulator, &membership_id, &job_id);
    let settled = poll_until_status(
        case,
        &emulator,
        &membership_id,
        &job_id,
        cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
    )
    .await;

    // The listing reports the settled job as a summary of the stored job: its own identity and
    // creation time, the membership it was started under, the status it settled in, who pays
    // for its compute and who receives its results.
    let (status, listed) = list_jobs(&emulator, &membership_id, None).await;
    assert_eq!(status, 200, "expected ListProtectedJobs 200, got {listed}");
    let rows = listed["protectedJobs"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: protectedJobs is a list, got {listed}"));
    assert_eq!(
        rows.len(),
        1,
        "case {case:?}: the cancelled job is the membership's one job, got {listed}"
    );
    let summary = rows[0].clone();
    assert_eq!(
        summary,
        json!({
            "id": job_id,
            "membershipId": membership_id,
            "membershipArn": settled["membershipArn"],
            "createTime": settled["createTime"],
            "status": cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
            "jobComputePayerAccountId": settled["jobComputePayerAccountId"],
            // The results of a job written to the membership's own Amazon S3 location are
            // received by the account that holds that membership.
            "receiverConfigurations": [{
                "analysisType": "DIRECT_ANALYSIS",
                "configurationDetails": {
                    "directAnalysisConfigurationDetails": {
                        "receiverAccountIds": [account_id()],
                    },
                },
            }],
        }),
        "case {case:?}: unexpected summary, got {summary}"
    );

    // And the filter over the whole status catalog reports it under exactly the status it
    // settled in.
    for status_filter in ALL_PROTECTED_JOB_STATUSES {
        let (status, filtered) = list_jobs(&emulator, &membership_id, Some(status_filter)).await;
        assert_eq!(
            status, 200,
            "case {status_filter:?}: expected ListProtectedJobs 200, got {filtered}"
        );
        let expected: Vec<Value> = if status_filter == cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED {
            vec![summary.clone()]
        } else {
            Vec::new()
        };
        assert_eq!(
            filtered["protectedJobs"].as_array(),
            Some(&expected),
            "case {status_filter:?}: expected {expected:?}, got {filtered}"
        );
    }
}

#[tokio::test]
async fn update_protected_job_refuses_a_resource_the_store_does_not_hold() {
    let emulator = Emulator::new();
    let membership_id = job_membership(&emulator, "job-cancel-not-found").await;
    let job_id = started_job_id(&emulator, &membership_id).await;
    defer_owed_transition(&emulator, &membership_id, &job_id);

    // A second membership, to hold the job the first membership must not be able to move: a
    // job is addressed under the membership that started it.
    let other_membership_id = job_membership(&emulator, "job-cancel-not-found-other").await;
    let other_job_id = started_job_id(&emulator, &other_membership_id).await;
    defer_owed_transition(&emulator, &other_membership_id, &other_job_id);

    let cases: Vec<(&str, String, String, String)> = vec![
        (
            "a membership the store does not hold",
            ABSENT_UUID.to_string(),
            job_id.clone(),
            cleanrooms_state::membership_not_found_message(
                ABSENT_UUID,
                cleanrooms_state::caller_account_id(),
            ),
        ),
        (
            "a protected job the store does not hold",
            membership_id.clone(),
            ABSENT_UUID.to_string(),
            cleanrooms_state::protected_job_not_found_message(ABSENT_UUID),
        ),
        (
            "a protected job another membership started",
            membership_id.clone(),
            other_job_id.clone(),
            cleanrooms_state::protected_job_not_found_message(&other_job_id),
        ),
    ];

    for (label, addressed_membership, addressed_job, expected_message) in cases {
        let (status, body) = update_job(
            &emulator,
            &addressed_membership,
            &addressed_job,
            cleanrooms_state::PROTECTED_JOB_STATUS_CANCELLED,
        )
        .await;
        assert_eq!(
            status, 404,
            "case {label:?}: expected HTTP 404, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {label:?}: expected a ResourceNotFoundException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected_message,
            "case {label:?}: unexpected refusal message, got {body}"
        );
    }

    // The job the refused calls addressed is untouched: a refusal moves nothing.
    let (status, read_body) = get_job(&emulator, &other_membership_id, &other_job_id).await;
    assert_eq!(status, 200, "expected GetProtectedJob 200, got {read_body}");
    assert_eq!(
        read_body["protectedJob"]["status"].as_str(),
        Some(cleanrooms_state::PROTECTED_JOB_STATUS_SUBMITTED),
        "a refused update left the other membership's job alone, got {read_body}"
    );
}
