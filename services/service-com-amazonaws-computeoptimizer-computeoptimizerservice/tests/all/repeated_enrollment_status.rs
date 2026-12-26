// SPDX-License-Identifier: CC0-1.0

//! What an `UpdateEnrollmentStatus` call does to the enrollment record it writes — including
//! one that re-states the status that record already holds — end to end over the wire.
//!
//! `lastUpdatedTimestamp` is "The Unix epoch timestamp, in seconds, of when the account
//! enrollment status was last updated" (`GetEnrollmentStatusResponse$lastUpdatedTimestamp`, and
//! `AccountEnrollmentStatus$lastUpdatedTimestamp` words it identically), with nothing
//! qualifying it by the status VALUE having changed, so the rule asserted here is: every
//! accepted enrollment write records the instant of that write on the record it writes, and a
//! record nothing has been written for reports no instant at all.
//!
//! What a write does NOT necessarily restart is the analysis an enrollment STARTS — Compute
//! Optimizer "begins analyzing the configuration and utilization metrics of your Amazon Web
//! Services resources after you opt in" (`UpdateEnrollmentStatusRequest$status`) — so that
//! analysis is clocked from the instant the status itself changed: whether it can be read at
//! all (`state::Enrollment::analysis_visible`) and the one instant every reader of it reports
//! as its `lastRefreshTimestamp` (`state::Enrollment::last_analysis_refresh`, pinned across the
//! readers by `crate::timestamp_probe`). A repeated opt-in — which the model admits, and which
//! is how a client makes opting in idempotent — may therefore neither hide an analysis a client
//! could already read nor move the instant it was generated at, while still being recorded as
//! an update of the enrollment record.
//!
//! The rows below span the statuses a client may ask for, the sequences of calls over them,
//! the readers that serve the analysis, and the enrollment records the API writes: the
//! account's own and each organization member account's.

use std::sync::Arc;
use std::time::Duration;

use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    enrollment_status_reason, service_state, MemberAccountEnrollment, STATUS_ACTIVE,
    STATUS_INACTIVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, emulator_with_engine, make_analysis_due, opt_in, record_organization};

/// The `Status` an enrollment record holds before anything is written for it
/// (`state::Enrollment::default`), which is what makes an opt-out over an untouched record a
/// call that changes no status.
const INITIAL_STATUS: &str = STATUS_INACTIVE;

/// The statuses a client may ask for — "The `Pending` and `Failed` options cannot be used to
/// update the enrollment status of an account" (`UpdateEnrollmentStatusRequest$status`).
const SETTABLE_STATUSES: [&str; 2] = [STATUS_ACTIVE, STATUS_INACTIVE];

/// The `lastUpdatedTimestamp` an enrollment record is backdated to below, in epoch seconds: an
/// instant well before this test runs, so a record an accepted call has written reports an
/// instant unmistakably later than it however fast or loaded the host is.
const RECORDED_AT_SECONDS: i64 = 1_761_000_000;

/// How often a wait below looks again at the condition it is waiting for.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long such a wait keeps looking before it fails the test. Generous next to the analysis
/// span it waits out (`state::ANALYSIS_DELAY`), so a slow or loaded host still reaches the
/// condition well inside it.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// Backdate the instant the account's own enrollment record holds to [`RECORDED_AT_SECONDS`],
/// so what the next accepted write records is unmistakably later than what was held — the gap
/// is the backdating, not however long a call took, so no case depends on how fast the host
/// runs.
fn backdate_account_record(engine: &Arc<engine::InMemoryEngine>) {
    let state = service_state(&**engine).expect("the engine bears this service's state");
    state.lock().enrollment.last_updated_timestamp =
        Some(DateTime::from_secs(RECORDED_AT_SECONDS));
}

/// The same for every member account of the organization this API has written an enrollment
/// for.
fn backdate_member_records(engine: &Arc<engine::InMemoryEngine>) {
    let state = service_state(&**engine).expect("the engine bears this service's state");
    let mut guard = state.lock();
    let backdated: Vec<MemberAccountEnrollment> = guard
        .organization_members
        .iter_in_order()
        .map(|member| {
            let mut member = member.clone();
            member.last_updated_timestamp = Some(DateTime::from_secs(RECORDED_AT_SECONDS));
            member
        })
        .collect();
    for member in backdated {
        guard.organization_members.insert(member);
    }
}

/// Ask for `status`, optionally including the organization's member accounts, asserting the
/// call was accepted.
async fn update_enrollment(
    router: &MultiServiceRouter,
    case: &str,
    status: &str,
    include_members: bool,
) -> Value {
    let (http_status, body) = call(
        router,
        "UpdateEnrollmentStatus",
        json!({"status": status, "includeMemberAccounts": include_members}),
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: asking for {status} (includeMemberAccounts={include_members}): got \
         {http_status}: {body}"
    );
    body
}

/// The account's own enrollment, as `GetEnrollmentStatus` reports it.
async fn get_enrollment(router: &MultiServiceRouter, case: &str) -> Value {
    let (status, body) = call(router, "GetEnrollmentStatus", json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading the enrollment back: got {status}: {body}"
    );
    body
}

/// The instant the account's enrollment record reports its status was last updated at, as a
/// client reads it — `None` while nothing has been written for it.
async fn reported_instant(router: &MultiServiceRouter, case: &str) -> Option<f64> {
    get_enrollment(router, case).await["lastUpdatedTimestamp"].as_f64()
}

/// One row of [`every_accepted_enrollment_write_records_its_instant`]: the statuses asked for,
/// in the order they are asked for.
struct Sequence {
    case: &'static str,
    calls: &'static [&'static str],
}

/// Every accepted `UpdateEnrollmentStatus` call records `lastUpdatedTimestamp` on the account's
/// enrollment record — the call that changes the status it holds and the call that re-states it
/// alike — while a record nothing has been written for reports no instant at all.
#[tokio::test]
async fn every_accepted_enrollment_write_records_its_instant() {
    // The rows differ in the status asked for, in whether a call re-states the status the
    // record already holds or changes it, in how many such calls follow one another, and in
    // where in the sequence each kind falls.
    let sequences = [
        Sequence {
            case: "an opt-in repeated once",
            calls: &["Active", "Active"],
        },
        Sequence {
            case: "an opt-in repeated three times over",
            calls: &["Active", "Active", "Active", "Active"],
        },
        Sequence {
            case: "an opt-out over the status an untouched record holds",
            calls: &["Inactive", "Inactive"],
        },
        Sequence {
            case: "an opt-out repeated after a change",
            calls: &["Active", "Inactive", "Inactive"],
        },
        Sequence {
            case: "a status changed on every call",
            calls: &["Active", "Inactive", "Active", "Inactive"],
        },
        Sequence {
            case: "a repeat on each side of a change",
            calls: &["Active", "Active", "Inactive", "Inactive", "Active"],
        },
    ];

    for Sequence { case, calls } in sequences {
        let (router, engine) = emulator_with_engine();
        // The record starts at the status an untouched enrollment holds, with no instant at
        // all: nothing has been written for it yet.
        let mut held = INITIAL_STATUS.to_string();
        assert_eq!(
            reported_instant(&router, case).await,
            None,
            "case {case:?}: an untouched record has no lastUpdatedTimestamp"
        );

        for (nth, asked) in calls.iter().enumerate() {
            let case = format!("{case} / call {} asking for {asked}", nth + 1);
            // Backdate the stored instant before each call, so what the call records is
            // unmistakably later than what the record held, whatever the host's clock
            // resolution and however fast the previous call returned.
            let had_an_instant = reported_instant(&router, &case).await.is_some();
            if had_an_instant {
                backdate_account_record(&engine);
                assert_eq!(
                    reported_instant(&router, &case).await,
                    Some(RECORDED_AT_SECONDS as f64),
                    "case {case:?}: the record reports the instant it was backdated to"
                );
            }

            let answered = update_enrollment(&router, &case, asked, false).await;
            assert_eq!(
                answered["status"],
                json!(asked),
                "case {case:?}: the call answers the status it asked for, got {answered}"
            );
            assert_eq!(
                answered["statusReason"],
                json!(enrollment_status_reason(asked)),
                "case {case:?}: and the reason that status carries, got {answered}"
            );
            if *asked != held {
                held = (*asked).to_string();
            }

            let written = reported_instant(&router, &case).await;
            assert!(
                written.is_some_and(|at| at > RECORDED_AT_SECONDS as f64),
                "case {case:?}: this call wrote the enrollment record, so it records an instant \
                 later than {RECORDED_AT_SECONDS}, got {written:?}"
            );

            let read = get_enrollment(&router, &case).await;
            assert_eq!(
                read["status"],
                json!(asked),
                "case {case:?}: the record holds the status the last accepted call asked for, \
                 got {read}"
            );
        }
    }
}

/// The readers that serve the analysis of the store this emulator starts with, and the member
/// of the response carrying it — the same set `crate::timestamp_probe` reads one analysis
/// through, minus the AWS Lambda reader, whose functions are a fixture of their own, plus the
/// roll-up every reader's records are counted into.
const READERS: [(&str, &str); 6] = [
    ("GetEC2InstanceRecommendations", "instanceRecommendations"),
    (
        "GetAutoScalingGroupRecommendations",
        "autoScalingGroupRecommendations",
    ),
    ("GetEBSVolumeRecommendations", "volumeRecommendations"),
    ("GetLicenseRecommendations", "licenseRecommendations"),
    ("GetIdleRecommendations", "idleRecommendations"),
    ("GetRecommendationSummaries", "recommendationSummaries"),
];

/// What one reader answers, asserting it carries the analysis.
async fn read_analysis(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    member: &str,
) -> Value {
    let (status, body) = call(router, operation, json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}/{operation}: expected 200, got {status}: {body}"
    );
    let reported = body[member].as_array().cloned().unwrap_or_default();
    assert!(
        !reported.is_empty(),
        "case {case:?}/{operation}: the analysis is due, so {member} carries it, got {body}"
    );
    body
}

/// The instant the recommendations of an analysis state they were generated at.
fn refresh_instant(case: &str, operation: &str, member: &str, body: &Value) -> f64 {
    body[member]
        .as_array()
        .and_then(|reported| reported.first())
        .and_then(|entry| entry["lastRefreshTimestamp"].as_f64())
        .unwrap_or_else(|| {
            panic!("case {case:?}/{operation}: every recommendation states when it was generated, got {body}")
        })
}

/// A repeat of the enrollment the account already holds is recorded as a write of its record,
/// and leaves every reader of its analysis answering exactly what it answered before — the
/// records and the instant they were generated at alike — while a call that really changes the
/// status starts a new analysis, whose instant is later.
#[tokio::test]
async fn a_repeat_of_the_enrollment_already_held_leaves_the_analysis_a_client_can_read() {
    let (router, engine) = emulator_with_engine();
    opt_in(&router).await;
    // The analysis is due because its stored instant is already past, not because this test
    // waited for the clock to reach it.
    make_analysis_due(&engine);

    let case = "the analysis is due";
    let mut before: Vec<Value> = Vec::new();
    for (operation, member) in READERS {
        before.push(read_analysis(&router, case, operation, member).await);
    }
    let (ec2_operation, ec2_member) = READERS[0];
    let generated_at = refresh_instant(case, ec2_operation, ec2_member, &before[0]);

    // The rows differ in how many times the account re-states the enrollment it already holds:
    // every one of them is recorded as a write of the record, and every one of them leaves that
    // analysis exactly where it was.
    for repeat in 1..=3 {
        let case = format!("re-stating the held enrollment, call {repeat}");
        backdate_account_record(&engine);
        let answered = update_enrollment(&router, &case, STATUS_ACTIVE, false).await;
        assert_eq!(
            answered["status"],
            json!(STATUS_ACTIVE),
            "case {case:?}: the status is unchanged, got {answered}"
        );
        let written = reported_instant(&router, &case).await;
        assert!(
            written.is_some_and(|at| at > RECORDED_AT_SECONDS as f64),
            "case {case:?}: the repeat wrote the record, so it records an instant later than \
             {RECORDED_AT_SECONDS}, got {written:?}"
        );
        for (nth, (operation, member)) in READERS.iter().enumerate() {
            let after = read_analysis(&router, &case, operation, member).await;
            assert_eq!(
                after, before[nth],
                "case {case:?}/{operation}: a call that put the account into no other status \
                 leaves this reader answering what it answered before"
            );
        }
    }

    // And the contrast: a call that does change the status starts the analysis over, so once
    // the new analysis is due its instant is later than the one above. Waited for by looking
    // again until the analysis is served, rather than for a fixed time.
    update_enrollment(&router, "opting out", STATUS_INACTIVE, false).await;
    update_enrollment(&router, "opting back in", STATUS_ACTIVE, false).await;
    let case = "the analysis the change started";
    let polls = POLL_DEADLINE.as_millis() / POLL_INTERVAL.as_millis();
    let mut served = None;
    for _ in 0..polls {
        let (status, body) = call(&router, ec2_operation, json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status}: {body}"
        );
        if !body[ec2_member].as_array().cloned().unwrap_or_default().is_empty() {
            served = Some(body);
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    let body = served.unwrap_or_else(|| {
        panic!("case {case:?}: the analysis the status change started never became readable")
    });
    let regenerated_at = refresh_instant(case, ec2_operation, ec2_member, &body);
    assert!(
        regenerated_at > generated_at,
        "case {case:?}: a status change starts a new analysis, whose instant is later than \
         {generated_at}, got {regenerated_at}"
    );
}

/// The member accounts of the organization, each recorded with its enrollment already settled
/// at the status `statuses` names for it, at [`RECORDED_AT_SECONDS`].
fn organization_of(statuses: &[&str]) -> Vec<MemberAccountEnrollment> {
    statuses
        .iter()
        .enumerate()
        .map(|(index, status)| {
            let account_id = format!("4000000000{:02}", index + 1);
            let mut member = MemberAccountEnrollment::new(&account_id);
            member.status = (*status).to_string();
            member.status_reason = Some(enrollment_status_reason(status));
            member.last_updated_timestamp = Some(::aws_smithy_types::DateTime::from_secs(
                RECORDED_AT_SECONDS,
            ));
            member
        })
        .collect()
}

/// The instant each member account's row reports its status was last updated at, keyed by
/// account id.
async fn member_instants(router: &MultiServiceRouter, case: &str) -> Vec<(String, Option<f64>)> {
    let (status, body) = call(
        router,
        "GetEnrollmentStatusesForOrganization",
        json!({"maxResults": 100}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading the organization: got {status}: {body}"
    );
    body["accountEnrollmentStatuses"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected rows, got {body}"))
        .iter()
        .map(|row| {
            (
                row["accountId"].as_str().unwrap_or_default().to_string(),
                row["lastUpdatedTimestamp"].as_f64(),
            )
        })
        .collect()
}

/// The same rule over the OTHER enrollment record this API writes: an organization-wide
/// enrollment records the instant of the write on every member account it writes — the ones
/// whose status it changes and the ones that already hold the status asked for alike — and a
/// repeat of that call records it again.
#[tokio::test]
async fn an_organization_wide_enrollment_records_the_instant_on_every_member_account() {
    let recorded_at = RECORDED_AT_SECONDS as f64;
    // The rows cross the status asked for with the statuses the organization's member accounts
    // are recorded at — including the two a client cannot ask for, which an accepted call
    // therefore always changes (`crate::ops::types::STATUS_VALUES`) — so each organization
    // carries rows the call changes and rows it re-states.
    let organizations: [&[&str]; 3] = [
        &["Active"],
        &["Active", "Inactive"],
        &["Inactive", "Failed", "Pending"],
    ];
    for asked in SETTABLE_STATUSES {
        for recorded in organizations {
            let case = format!("recorded {recorded:?} / asking for {asked}");
            let (router, engine) = emulator_with_engine();
            let members = organization_of(recorded);
            record_organization(&engine, &members);

            // The same call twice over: each of them writes every member account's enrollment,
            // so each of them records an instant later than the one the rows were backdated to.
            for pass in 1..=2 {
                let case = format!("{case} / call {pass}");
                update_enrollment(&router, &case, asked, true).await;
                let after = member_instants(&router, &case).await;
                assert_eq!(
                    after.len(),
                    members.len(),
                    "case {case:?}: every member account of the organization is reported, got \
                     {after:?}"
                );
                for (member, (account_id, instant)) in members.iter().zip(&after) {
                    assert_eq!(
                        &member.account_id, account_id,
                        "case {case:?}: the rows are the organization's own member accounts"
                    );
                    assert!(
                        instant.is_some_and(|written| written > recorded_at),
                        "case {case:?}: {account_id} held {}, and this call wrote its \
                         enrollment, so it records an instant later than {recorded_at}, got \
                         {instant:?}",
                        member.status
                    );
                }
                // Backdate every row again, so the next pass is measured against the same
                // instant rather than against however long this pass took.
                backdate_member_records(&engine);
                assert!(
                    member_instants(&router, &case)
                        .await
                        .iter()
                        .all(|(_, instant)| *instant == Some(recorded_at)),
                    "case {case:?}: every row reports the instant it was backdated to"
                );
            }
        }
    }
}
