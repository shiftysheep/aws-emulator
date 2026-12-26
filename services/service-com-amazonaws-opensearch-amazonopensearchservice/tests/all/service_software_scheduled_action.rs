// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `SERVICE_SOFTWARE_UPDATE` entry of a domain's
//! scheduled-action listing.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness, the baseline `CreateDomain` body, the readiness wait and the call
//! wrappers come from [`super::domain_lifecycle`], [`super::service_software_update`] and
//! [`super::domain_configuration_rules`]; this suite adds no second copy of them.
//!
//! The rule under test: `ListScheduledActions` "retrieves a list of configuration changes
//! that are scheduled for a domain[; t]hese changes can be service software updates or
//! blue/green Auto-Tune enhancements"
//! (`smithy_query(query="operation",operation="ListScheduledActions")`), and a domain's
//! service software update is the ONE record every descriptor of it reports as
//! `ServiceSoftwareOptions` — so the two reads of one domain are a single answer: the
//! listing carries a `SERVICE_SOFTWARE_UPDATE` action exactly while that record has a
//! release to move the domain onto (`ServiceSoftwareOptions$NewVersion`), it is addressed
//! by that release, and its `Status` is the record's own `UpdateStatus`.
//!
//! The rows span what the rule generalises over: every state that record can be in — a
//! release available and nobody asked (`ELIGIBLE`), an update a caller asked for and the
//! service has not begun (`PENDING_UPDATE`), a deployment being applied (`IN_PROGRESS`)
//! and a domain settled on the release it runs (`COMPLETED`) — each reached the way a
//! client reaches it, and each checked against what `DescribeDomain` says about the same
//! domain at the same time. The listing of a domain's stored Auto-Tune changes is
//! [`super::scheduled_actions`]'.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::ops::types::{
    ACTION_SEVERITY_VALUES, ACTION_STATUS_VALUES, ACTION_TYPE_VALUES, SCHEDULED_BY_VALUES,
};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    ServiceSoftware, SoftwareDeployment,
};

use super::domain_configuration_rules::cancel;
use super::domain_lifecycle::{
    create_baseline, poll_until, settled_domain, Answer, Emulator, PREFIX,
};
use super::scheduled_action_updates::{body, update};
use super::service_software_update::{seed, start, with_update_available};

/// `ActionType`'s value for a service software update, as the model's own catalog
/// (`ACTION_TYPE_VALUES`) carries it — asserted below rather than taken on trust.
const SERVICE_SOFTWARE_UPDATE: &str = "SERVICE_SOFTWARE_UPDATE";

/// The release pair every case runs on: what the domain runs, and what it can move onto.
const RUNNING: &str = "R20250101";

/// The release the domain is offered, which is the id the action carries.
const AVAILABLE: &str = "R20250601";

/// `GET /2021-01-01/opensearch/domain/{name}/scheduledActions`.
async fn list(emulator: &Emulator, name: &str) -> Answer {
    emulator
        .call(
            "GET",
            &format!("{PREFIX}/opensearch/domain/{name}/scheduledActions"),
            None,
        )
        .await
}

/// The `SERVICE_SOFTWARE_UPDATE` entries of `name`'s listing, asserting it was accepted.
async fn software_actions(emulator: &Emulator, name: &str, case: &str) -> Vec<Value> {
    let answer = list(emulator, name).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected ListScheduledActions({name:?}) to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["ScheduledActions"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected a ScheduledActions list, got {:?}",
                answer.body
            )
        })
        .iter()
        .filter(|action| action["Type"].as_str() == Some(SERVICE_SOFTWARE_UPDATE))
        .cloned()
        .collect()
}

/// The `ServiceSoftwareOptions` `DescribeDomain` reports for `name`.
async fn reported_software(emulator: &Emulator, name: &str, case: &str) -> Value {
    let answer = emulator.describe(name).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected DescribeDomain({name:?}) to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainStatus"]["ServiceSoftwareOptions"].clone()
}

/// A created, settled domain whose record offers [`AVAILABLE`] over [`RUNNING`].
async fn domain_with_an_update(emulator: &Emulator, name: &str) {
    create_baseline(emulator, name).await;
    settled_domain(emulator, name).await;
    seed(emulator, name, with_update_available(RUNNING, AVAILABLE));
}

/// One row of the table below: how a failure names the case, the service software record
/// the domain is put in that state with, and the `Status`, `ScheduledBy` and `Id` the
/// action must then carry — `None` where the record has no update at all, so the listing
/// must carry none either.
type Row = (&'static str, ServiceSoftware, Option<Listed>);

/// What a listed `SERVICE_SOFTWARE_UPDATE` action must carry: its `Status`, its
/// `ScheduledBy` and the release it is addressed by.
type Listed = (&'static str, &'static str, &'static str);

/// RULE: the presence of a `SERVICE_SOFTWARE_UPDATE` action and what the same domain's
/// `ServiceSoftwareOptions` says about its update are ONE answer, in every state that
/// record can be in — and the action carries that record's own release, status and
/// cancellability.
#[tokio::test]
async fn the_listing_and_the_reported_service_software_are_one_answer() {
    let emulator = Emulator::new();

    // The catalogs these expectations draw on are the model's own enums, as generated
    // into `ops::types`: a value outside one would assert nothing about this service's
    // wire surface.
    assert!(
        ACTION_TYPE_VALUES.contains(&SERVICE_SOFTWARE_UPDATE)
            && ACTION_STATUS_VALUES.contains(&"ELIGIBLE")
            && ACTION_STATUS_VALUES.contains(&"PENDING_UPDATE")
            && ACTION_STATUS_VALUES.contains(&"IN_PROGRESS")
            && ACTION_SEVERITY_VALUES.contains(&"MEDIUM")
            && SCHEDULED_BY_VALUES.contains(&"SYSTEM")
            && SCHEDULED_BY_VALUES.contains(&"CUSTOMER"),
        "the values asserted below must be the ones the model admits"
    );

    // Each row: how the domain's service software record is put into the state the case
    // is about, and the status, scheduler and release the action must then carry — or
    // `None` where the record has no update at all and the listing must carry none.
    let settled = ServiceSoftware {
        available_version: None,
        ..with_update_available(RUNNING, AVAILABLE)
    };
    let deploying = ServiceSoftware {
        available_version: None,
        deployment: Some(SoftwareDeployment {
            target_version: AVAILABLE.to_string(),
            completes_at: SystemTime::now() + Duration::from_secs(600),
            rollback: false,
        }),
        ..with_update_available(RUNNING, AVAILABLE)
    };

    // (case, the record to put on the domain, the expected Status/ScheduledBy/Id)
    let rows: Vec<Row> = vec![
        (
            "a release available and nobody has asked for it",
            with_update_available(RUNNING, AVAILABLE),
            Some(("ELIGIBLE", "SYSTEM", AVAILABLE)),
        ),
        (
            "a deployment being applied",
            deploying,
            Some(("IN_PROGRESS", "SYSTEM", AVAILABLE)),
        ),
        (
            "a domain settled on the release it runs",
            settled,
            None,
        ),
    ];

    for (index, (case, software, expected)) in rows.into_iter().enumerate() {
        let name = format!("ssu-action-{index}");
        create_baseline(&emulator, &name).await;
        settled_domain(&emulator, &name).await;
        seed(&emulator, &name, software);

        let reported = reported_software(&emulator, &name, case).await;
        let listed = software_actions(&emulator, &name, case).await;
        assert_eq!(
            listed.len(),
            usize::from(expected.is_some()),
            "case {case}: expected the listing to agree with NewVersion {:?}, got {listed:?}",
            reported["NewVersion"]
        );
        let Some((status, scheduled_by, release)) = expected else {
            assert_eq!(
                reported["UpdateStatus"].as_str(),
                Some("COMPLETED"),
                "case {case}: expected a settled record beside the empty listing, got {reported:?}"
            );
            continue;
        };
        let action = &listed[0];
        assert_eq!(
            (
                action["Id"].as_str(),
                action["Status"].as_str(),
                action["ScheduledBy"].as_str(),
                action["Cancellable"].as_bool(),
                action["Mandatory"].as_bool(),
                action["Severity"].as_str(),
            ),
            (
                Some(release),
                Some(status),
                Some(scheduled_by),
                reported["Cancellable"].as_bool(),
                Some(false),
                Some("MEDIUM"),
            ),
            "case {case}: expected the action to carry the record's own release and state, got \
             {action:?} beside {reported:?}"
        );
        assert_eq!(
            action["Status"].as_str(),
            reported["UpdateStatus"].as_str(),
            "case {case}: the action's status is the record's own UpdateStatus, got {action:?}"
        );
        assert_eq!(
            action["Id"].as_str(),
            reported["NewVersion"].as_str(),
            "case {case}: the action is addressed by the release it deploys, got {action:?}"
        );
        assert!(
            action["ScheduledTime"].as_i64().is_some_and(|at| at > 0),
            "case {case}: expected the instant the change is scheduled for, got {action:?}"
        );

        // A listing is a report: a second one answers exactly the same, so reading the
        // action moved nothing.
        assert_eq!(
            software_actions(&emulator, &name, case).await,
            listed,
            "case {case}: a read must leave the scheduled update as it was"
        );
    }
}

/// RULE, followed through the calls a client makes: scheduling the update a listing
/// reports moves that same action to `PENDING_UPDATE` under the caller, calling it off
/// puts it back on offer, and once the deployment has landed the domain has nothing
/// scheduled at all.
#[tokio::test]
async fn scheduling_and_calling_off_an_update_move_the_action_it_reports() {
    let emulator = Emulator::new();
    let case = "the scheduled-update lifecycle";
    let name = "ssu-action-flow";
    domain_with_an_update(&emulator, name).await;

    let offered = software_actions(&emulator, name, case).await;
    assert_eq!(
        offered.len(),
        1,
        "case {case}: expected the available release to be listed, got {offered:?}"
    );

    // The action a client discovered is the update `StartServiceSoftwareUpdate`
    // schedules: the SAME id, now waiting under the caller that asked for it.
    let started = start(&emulator, name, json!({})).await;
    assert_eq!(
        started.status, 200,
        "case {case}: expected the start accepted, got {} with {:?}",
        started.status, started.body
    );
    let scheduled = software_actions(&emulator, name, case).await;
    assert_eq!(
        scheduled.len(),
        1,
        "case {case}: expected the scheduled update to be listed, got {scheduled:?}"
    );
    assert_eq!(
        (
            scheduled[0]["Id"].as_str(),
            scheduled[0]["Status"].as_str(),
            scheduled[0]["ScheduledBy"].as_str(),
            scheduled[0]["Cancellable"].as_bool(),
        ),
        (
            Some(AVAILABLE),
            Some("PENDING_UPDATE"),
            Some("CUSTOMER"),
            Some(true)
        ),
        "case {case}: expected the same action waiting under the caller, got {:?}",
        scheduled[0]
    );

    // Calling it off puts the release back on offer, and the listing says so.
    let cancelled = cancel(&emulator, name).await;
    assert_eq!(
        cancelled.status, 200,
        "case {case}: expected the cancel served, got {} with {:?}",
        cancelled.status, cancelled.body
    );
    assert_eq!(
        software_actions(&emulator, name, case).await,
        offered,
        "case {case}: expected the called-off update back on offer in the listing"
    );

    // Taking the update leaves the domain with nothing scheduled once the clock has
    // landed the deployment it became.
    let started = start(&emulator, name, json!({})).await;
    assert_eq!(
        started.status, 200,
        "case {case}: expected the second start accepted, got {} with {:?}",
        started.status, started.body
    );
    poll_until(case, || async {
        reported_software(&emulator, name, case).await["UpdateStatus"].as_str()
            == Some("COMPLETED")
    })
    .await;
    assert!(
        software_actions(&emulator, name, case).await.is_empty(),
        "case {case}: expected nothing scheduled on a domain settled on the release it runs"
    );
}

/// RULE, through the operation the listing exists to feed: the `ActionID` a listing hands
/// out is one `UpdateScheduledAction` re-times — "to retrieve this ID, send a
/// `ListScheduledActions` request" — so a reschedule of the service software update moves
/// the very record `DescribeDomain` reports, to the instant the request named.
#[tokio::test]
async fn the_action_id_a_listing_hands_out_reschedules_the_update() {
    let emulator = Emulator::new();
    let case = "a rescheduled service software update";
    let name = "ssu-action-retime";
    domain_with_an_update(&emulator, name).await;

    let listed = software_actions(&emulator, name, case).await;
    let action_id = listed
        .first()
        .and_then(|action| action["Id"].as_str())
        .unwrap_or_else(|| panic!("case {case}: expected the update to be listed, got {listed:?}"))
        .to_owned();

    let ahead = SystemTime::now() + Duration::from_secs(12 * 60 * 60);
    let desired = i64::try_from(
        ahead
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("the test clock is after the epoch")
            .as_millis(),
    )
    .expect("an instant of this clock fits a Long");
    let answer = update(
        &emulator,
        name,
        body(
            &action_id,
            SERVICE_SOFTWARE_UPDATE,
            "TIMESTAMP",
            Some(desired),
        ),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the reschedule served, got {} with {:?}",
        answer.status, answer.body
    );
    let moved = answer.body["ScheduledAction"].clone();
    assert_eq!(
        (
            moved["Id"].as_str(),
            moved["Type"].as_str(),
            moved["Status"].as_str(),
            moved["ScheduledTime"].as_i64(),
        ),
        (
            Some(action_id.as_str()),
            Some(SERVICE_SOFTWARE_UPDATE),
            Some("PENDING_UPDATE"),
            Some(desired),
        ),
        "case {case}: expected the update waiting for the instant asked for, got {moved:?}"
    );

    // The record it moved is the one every reader of the domain reports: the listing and
    // `ServiceSoftwareOptions` both say the update is now waiting.
    let listed = software_actions(&emulator, name, case).await;
    assert_eq!(
        listed.first().cloned(),
        Some(moved),
        "case {case}: expected the listing to report the rescheduled action, got {listed:?}"
    );
    let reported = reported_software(&emulator, name, case).await;
    assert_eq!(
        (
            reported["UpdateStatus"].as_str(),
            reported["NewVersion"].as_str(),
            reported["Cancellable"].as_bool(),
        ),
        (Some("PENDING_UPDATE"), Some(AVAILABLE), Some(true)),
        "case {case}: expected the domain's own record to carry the rescheduled update, got \
         {reported:?}"
    );
}
