// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the WINDOW an accepted service software update rests in before
//! the service applies it.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness, the baseline `CreateDomain` body, the readiness wait and the three
//! call wrappers come from [`super::domain_lifecycle`],
//! [`super::service_software_update`], [`super::service_software_rollback`] and
//! [`super::domain_configuration_rules`]; this suite adds no second copy of them.
//!
//! The rule under test: `StartServiceSoftwareUpdate` SCHEDULES an update rather than
//! applying it — "`NOW` … immediately SCHEDULES the update to happen in the current hour
//! if there's capacity available"
//! (`smithy_query(query="shape",shape="ScheduleAt")`) — so whatever schedule a request
//! names, an accepted update rests REQUESTED-and-not-begun (`DeploymentStatus`'s
//! `PENDING_UPDATE`, the one state `ServiceSoftwareOptions$Cancellable` is true in) until
//! the clock reaches the instant it is to start at, and the calls a client makes inside
//! that window — `CancelServiceSoftwareUpdate` ("you can only perform this operation
//! before the `AutomatedUpdateDate` and when the domain's `UpdateStatus` is
//! `PENDING_UPDATE`") and `RollbackServiceSoftwareUpdate` — are SERVED rather than
//! refused for work in flight. The deployment itself is begun and landed by the clock,
//! not by the call.
//!
//! The rows span what the rule generalises over: every form a request can take for a
//! start that is already due — no `ScheduleAt` at all ("Default: `NOW` if you don't
//! specify a value for `DesiredStartTime`"), `NOW` itself, and a `TIMESTAMP` whose
//! instant has already passed, at two ages — crossed with the two operations that act on
//! an update inside the window, and with three release pairs. Which release a domain has
//! available is the catalog's answer, so each row writes the release PAIR it is about into
//! the store (through [`super::domain_lifecycle::Emulator::store`], as the sibling
//! service-software suites do) rather than depending on which build the catalog publishes.
//!
//! Each clock-owed wait polls the CONDITION rather than sleeping for a span, so every
//! case passes on a fast host and on a loaded one.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use super::domain_configuration_rules::cancel;
use super::domain_lifecycle::{create_baseline, poll_until, settled_domain, Emulator};
use super::service_software_rollback::rollback;
use super::service_software_update::{seed, start, with_update_available};

/// The forms a request takes for an update whose start is ALREADY DUE: the schedule
/// members it sends, and how a failure names it.
///
/// `ScheduleAt` admits exactly `NOW`, `TIMESTAMP` and `OFF_PEAK_WINDOW`; the last two name
/// an instant of their own, so the rows below are the ways a request can ask for a start
/// that has already come — the case the issue is about. A schedule still AHEAD is
/// [`super::service_software_update`]'s.
fn due_schedules() -> Vec<(&'static str, Value)> {
    let now = SystemTime::now();
    vec![
        ("no schedule member at all", json!({})),
        ("ScheduleAt=NOW", json!({ "ScheduleAt": "NOW" })),
        (
            "ScheduleAt=TIMESTAMP a minute behind",
            json!({
                "ScheduleAt": "TIMESTAMP",
                "DesiredStartTime": epoch_millis(now - Duration::from_secs(60)),
            }),
        ),
        (
            "ScheduleAt=TIMESTAMP a year behind",
            json!({
                "ScheduleAt": "TIMESTAMP",
                "DesiredStartTime": epoch_millis(now - Duration::from_secs(365 * 86_400)),
            }),
        ),
    ]
}

/// The release pairs the rows run on: a plain label, a patched one, and an older pair —
/// what the rule generalises over on the release axis.
const RELEASE_PAIRS: [(&str, &str); 3] = [
    ("R20250101", "R20250601"),
    ("R20240101", "R20250101-P2"),
    ("R20231201", "R20240101"),
];

/// An instant as the epoch-millisecond count a `Long` timestamp member carries.
fn epoch_millis(at: SystemTime) -> i64 {
    i64::try_from(
        at.duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .expect("an instant of this clock fits a Long")
}

/// A created, settled domain whose record offers `available` over `current`.
async fn domain_with_an_update(emulator: &Emulator, name: &str, pair: (&str, &str)) {
    create_baseline(emulator, name).await;
    settled_domain(emulator, name).await;
    seed(emulator, name, with_update_available(pair.0, pair.1));
}

/// The `DomainStatus` `DescribeDomain` reports for `name`.
async fn reported_status(emulator: &Emulator, name: &str, case: &str) -> Value {
    let answer = emulator.describe(name).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected DescribeDomain({name:?}) to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainStatus"].clone()
}

/// The members every assertion below reads off a `ServiceSoftwareOptions`.
fn summary(options: &Value) -> (Option<&str>, Option<&str>, Option<&str>, Option<bool>) {
    (
        options["CurrentVersion"].as_str(),
        options["NewVersion"].as_str(),
        options["UpdateStatus"].as_str(),
        options["Cancellable"].as_bool(),
    )
}

/// A domain name inside `DomainName`'s `@length(min: 3, max: 28)` and its
/// `^[a-z][a-z0-9\-]+$` pattern, naming the row it belongs to.
fn domain_name(prefix: &str, index: usize) -> String {
    format!("{prefix}-{index}")
}

/// RULE: a start whose instant is already due leaves the update SCHEDULED, not applied —
/// the record the call answers with, and the one a later read reports, is
/// `PENDING_UPDATE` and cancellable, on a domain that is applying nothing.
#[tokio::test]
async fn a_start_that_is_already_due_leaves_the_update_pending() {
    let emulator = Emulator::new();

    for (index, (case, schedule)) in due_schedules().into_iter().enumerate() {
        let pair = RELEASE_PAIRS[index % RELEASE_PAIRS.len()];
        let name = domain_name("pending-start", index);
        domain_with_an_update(&emulator, &name, pair).await;

        let answer = start(&emulator, &name, schedule).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected the start accepted, got {} with {:?}",
            answer.status, answer.body
        );
        let options = answer.body["ServiceSoftwareOptions"].clone();
        assert_eq!(
            summary(&options),
            (
                Some(pair.0),
                Some(pair.1),
                Some("PENDING_UPDATE"),
                Some(true)
            ),
            "case {case}: expected the update scheduled onto {:?} and still callable off, got \
             {options:?}",
            pair.1
        );

        let status = reported_status(&emulator, &name, case).await;
        assert_eq!(
            status["ServiceSoftwareOptions"], options,
            "case {case}: expected the descriptor to report the record the start answered with, \
             got {:?}",
            status["ServiceSoftwareOptions"]
        );
        assert_eq!(
            (
                status["Processing"].as_bool(),
                status["DomainProcessingStatus"].as_str(),
            ),
            (Some(false), Some("Active")),
            "case {case}: a domain whose update has not begun is applying nothing, got {status:?}"
        );
    }
}

/// RULE, on the first operation the window exists for: an update accepted a moment ago is
/// one `CancelServiceSoftwareUpdate` CALLS OFF — 200, with the release it was going to
/// take available again — rather than one the service says it has no pending update for.
#[tokio::test]
async fn an_update_accepted_a_moment_ago_can_be_cancelled() {
    let emulator = Emulator::new();

    for (index, (case, schedule)) in due_schedules().into_iter().enumerate() {
        let pair = RELEASE_PAIRS[index % RELEASE_PAIRS.len()];
        let name = domain_name("cancel-start", index);
        domain_with_an_update(&emulator, &name, pair).await;

        let started = start(&emulator, &name, schedule).await;
        assert_eq!(
            started.status, 200,
            "case {case}: expected the start accepted, got {} with {:?}",
            started.status, started.body
        );

        let answer = cancel(&emulator, &name).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected the cancel served, got {} with {:?}",
            answer.status, answer.body
        );
        let options = answer.body["ServiceSoftwareOptions"].clone();
        assert_eq!(
            summary(&options),
            (Some(pair.0), Some(pair.1), Some("ELIGIBLE"), Some(false)),
            "case {case}: expected the called-off release available again, got {options:?}"
        );

        // The answer is the STORED record: the domain stays on the release it runs and
        // nothing is scheduled on it any more, however long the caller waits.
        let status = reported_status(&emulator, &name, case).await;
        assert_eq!(
            status["ServiceSoftwareOptions"], options,
            "case {case}: expected the descriptor to report the cancelled record, got {:?}",
            status["ServiceSoftwareOptions"]
        );
    }
}

/// RULE, on the second: a rollback asked for while an update is merely scheduled is
/// SERVED — the domain has no landed deployment to undo, so it is told so with
/// `RollbackAvailable` false and the release it runs unchanged, not refused for a change
/// in progress.
#[tokio::test]
async fn a_rollback_asked_for_while_an_update_waits_is_served() {
    let emulator = Emulator::new();

    for (index, (case, schedule)) in due_schedules().into_iter().enumerate() {
        let pair = RELEASE_PAIRS[index % RELEASE_PAIRS.len()];
        let name = domain_name("rollback-start", index);
        domain_with_an_update(&emulator, &name, pair).await;

        let started = start(&emulator, &name, schedule).await;
        assert_eq!(
            started.status, 200,
            "case {case}: expected the start accepted, got {} with {:?}",
            started.status, started.body
        );
        let answer = rollback(&emulator, &name).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected the rollback served, got {} with {:?}",
            answer.status, answer.body
        );
        let options = answer.body["RollbackServiceSoftwareOptions"].clone();
        assert_eq!(
            (
                options["RollbackAvailable"].as_bool(),
                options["CurrentVersion"].as_str(),
            ),
            (Some(false), Some(pair.0)),
            "case {case}: expected the release the domain runs reported unchanged, got {options:?}"
        );

        // A declined rollback deploys nothing: the update the client scheduled is still
        // waiting, and still callable off.
        let software = reported_status(&emulator, &name, case).await["ServiceSoftwareOptions"]
            .clone();
        assert_eq!(
            summary(&software),
            (
                Some(pair.0),
                Some(pair.1),
                Some("PENDING_UPDATE"),
                Some(true)
            ),
            "case {case}: expected the scheduled update left as it was, got {software:?}"
        );
    }
}

/// RULE, on the far side of the window: the CLOCK, not the call, picks the update up and
/// lands the deployment it becomes — a client that leaves the update alone finds the
/// domain running the release it was moving onto, with nothing further available and
/// nothing in flight.
#[tokio::test]
async fn the_clock_picks_the_scheduled_update_up_and_lands_it() {
    let emulator = Emulator::new();

    for (index, (case, schedule)) in due_schedules().into_iter().enumerate() {
        let pair = RELEASE_PAIRS[index % RELEASE_PAIRS.len()];
        let name = domain_name("landed-start", index);
        domain_with_an_update(&emulator, &name, pair).await;

        let started = start(&emulator, &name, schedule).await;
        assert_eq!(
            started.status, 200,
            "case {case}: expected the start accepted, got {} with {:?}",
            started.status, started.body
        );

        poll_until(case, || async {
            reported_status(&emulator, &name, case).await["ServiceSoftwareOptions"]
                ["UpdateStatus"]
                .as_str()
                == Some("COMPLETED")
        })
        .await;
        let status = reported_status(&emulator, &name, case).await;
        let landed = status["ServiceSoftwareOptions"].clone();
        assert_eq!(
            summary(&landed),
            (Some(pair.1), Some(""), Some("COMPLETED"), Some(false)),
            "case {case}: expected the domain on the release it was moving onto, got {landed:?}"
        );
        assert_eq!(
            (
                status["Processing"].as_bool(),
                status["DomainProcessingStatus"].as_str(),
            ),
            (Some(false), Some("Active")),
            "case {case}: expected nothing left in flight once the update landed, got {status:?}"
        );
    }
}
