// SPDX-License-Identifier: CC0-1.0

//! Tests what a START of a metadata sync PERSISTS on the hypervisor's record.
//!
//! The rule under test: a call that starts a clock-carried transition persists only the
//! instant it was requested at, never the progress a read derives from that instant — so
//! every field a reader derives (`LatestMetadataSyncStatus` and its message) is left exactly
//! as it stood, and the record never carries a second, shadowed copy of a value no reader
//! can read back.
//!
//! The two persisted fields are the channel for a sync outcome NO operation of this API
//! writes — a `FAILED` or `PARTIALLY_FAILED` sync the hypervisor reached out of band — and
//! each case here pins both halves of the rule on one record: with no sync in flight the
//! persisted outcome is what `GetHypervisor` reports, and once a sync has been started the
//! status and message a read reports are a function of the requested instant and the clock
//! while the persisted pair stays untouched, a restart included.
//!
//! The table spans the class rather than one request: every value the modelled
//! `SyncMetadataStatus` enum declares is seeded as the persisted outcome, with and without a
//! message beside it, plus a record carrying no outcome at all, beside hypervisors differing
//! in name length and in host form (IPv4, FQDN, the 3-character minimum). Each row's derived
//! reports are read AT the instants the status turns on and one millisecond either side of
//! each, through the very readers `GetHypervisor` calls with the clock, so nothing here
//! depends on how long a call takes; each row is also started and read back over the WIRE.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{
    service_state, METADATA_SYNC_CREATED_MESSAGE, METADATA_SYNC_RUNNING_AFTER,
    METADATA_SYNC_RUNNING_MESSAGE, METADATA_SYNC_SUCCEEDED_MESSAGE, METADATA_SYNC_SUCCEEDS_AFTER,
    SYNC_METADATA_CREATED, SYNC_METADATA_RUNNING, SYNC_METADATA_SUCCEEDED,
};

use crate::gateway_lifecycle::{build_engine, build_router, call, Reply};
use crate::metadata_sync_over_the_wire::{start_sync, syncable_hypervisor};

/// The step the table takes either side of an instant a status turns on at.
const A_MILLISECOND: Duration = Duration::from_millis(1);

/// How far back a row's requested instant is moved before it is read over the wire, so every
/// instant of the sync's span is in the past by then and what the reply reports cannot depend
/// on how long the call takes.
const SETTLED: Duration = Duration::from_secs(3_600);

/// A sync outcome as PERSISTED on a record: a `SyncMetadataStatus` value and the message
/// beside it, either of which may be absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Outcome {
    status: Option<&'static str>,
    message: Option<&'static str>,
}

/// One hypervisor to build, and the outcome this row persists on it out of band.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// `Name` — len 1..100, pattern `^[a-zA-Z0-9-]*$`
    /// (`smithy_query(query="shape",shape="HypervisorDetails")`).
    name: &'static str,
    /// `Host` — an IP address or an FQDN, len 3..128. Unique per row: one host, one
    /// hypervisor.
    host: &'static str,
    seeded: Outcome,
}

/// The rows of the table: every value the modelled `SyncMetadataStatus` enum declares —
/// `CREATED`, `RUNNING`, `FAILED`, `PARTIALLY_FAILED`, `SUCCEEDED`
/// (`smithy_query(query="shape",shape="SyncMetadataStatus")`) — seeded as the record's
/// persisted outcome, plus a record no outcome has ever been persisted for.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no outcome persisted, as an import leaves the record",
            name: "h",
            host: "192.0.2.80",
            seeded: Outcome {
                status: None,
                message: None,
            },
        },
        Row {
            case: "a FAILED outcome with the message beside it",
            name: "hv-start-failed",
            host: "hv-start-failed.example.com",
            seeded: Outcome {
                status: Some("FAILED"),
                message: Some("The metadata sync failed."),
            },
        },
        Row {
            case: "a PARTIALLY_FAILED outcome with no message",
            name: "hv-start-partially-failed",
            host: "a.b",
            seeded: Outcome {
                status: Some("PARTIALLY_FAILED"),
                message: None,
            },
        },
        Row {
            case: "a SUCCEEDED outcome, a value this service's own clock reports too",
            name: "hv-start-succeeded",
            host: "203.0.113.80",
            seeded: Outcome {
                status: Some(SYNC_METADATA_SUCCEEDED),
                message: Some("An earlier metadata sync succeeded."),
            },
        },
        Row {
            case: "a CREATED outcome, the status a start's own instant stands for",
            name: "hv-start-created",
            host: "192.0.2.81",
            seeded: Outcome {
                status: Some(SYNC_METADATA_CREATED),
                message: Some(METADATA_SYNC_CREATED_MESSAGE),
            },
        },
        Row {
            case: "a RUNNING outcome with a message of its own",
            name: "hv-start-running",
            host: "hv-start-running.example.com",
            seeded: Outcome {
                status: Some(SYNC_METADATA_RUNNING),
                message: Some("An out-of-band metadata sync is running."),
            },
        },
    ]
}

/// Everything the record under `arn` PERSISTS about a metadata sync: the instant a start
/// requested one at, and the outcome stored beside it.
#[derive(Debug)]
struct Persisted {
    started: Option<SystemTime>,
    outcome: (Option<String>, Option<String>),
}

fn persisted(engine: &Arc<engine::InMemoryEngine>, arn: &str) -> Persisted {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let store = state.lock();
    let record = store
        .hypervisor(arn)
        .unwrap_or_else(|| panic!("no hypervisor stored under {arn}"));
    Persisted {
        started: record.metadata_sync_started,
        outcome: (
            record.latest_metadata_sync_status.clone(),
            record.latest_metadata_sync_status_message.clone(),
        ),
    }
}

/// Persist `outcome` on the record under `arn` — the one kind of write this suite makes
/// straight into the store, because a sync that ended this way is one NO operation of this
/// API carries out.
fn seed_outcome(engine: &Arc<engine::InMemoryEngine>, arn: &str, outcome: Outcome) {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let mut store = state.lock();
    let record = store
        .hypervisor_mut(arn)
        .unwrap_or_else(|| panic!("no hypervisor stored under {arn}"));
    record.latest_metadata_sync_status = outcome.status.map(str::to_string);
    record.latest_metadata_sync_status_message = outcome.message.map(str::to_string);
}

/// Move the instant the sync in flight on `arn` was requested at back by `by`, and hand back
/// the instant it now stands at: the sync is carried by the clock alone, so moving its
/// instant back is the same observation as waiting for it.
fn rewind_sync(engine: &Arc<engine::InMemoryEngine>, arn: &str, by: Duration) -> SystemTime {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let mut store = state.lock();
    let record = store
        .hypervisor_mut(arn)
        .unwrap_or_else(|| panic!("no hypervisor stored under {arn}"));
    let started = record
        .metadata_sync_started
        .unwrap_or_else(|| panic!("no sync in flight on {arn}"))
        - by;
    record.metadata_sync_started = Some(started);
    started
}

/// The `LatestMetadataSyncStatus` and its message the record under `arn` reports AT `at`,
/// through the readers the `GetHypervisor` handler calls with the current instant.
fn reported_at(
    engine: &Arc<engine::InMemoryEngine>,
    arn: &str,
    at: SystemTime,
) -> (Option<String>, Option<String>) {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let store = state.lock();
    let record = store
        .hypervisor(arn)
        .unwrap_or_else(|| panic!("no hypervisor stored under {arn}"));
    (
        record.latest_metadata_sync_status_as_of(at),
        record.latest_metadata_sync_status_message_as_of(at),
    )
}

/// The instants a sync requested at `started` is read at, with the status and message a read
/// must report at each: every instant the status turns on and one millisecond before it.
fn progress_instants(
    started: SystemTime,
) -> Vec<(&'static str, SystemTime, &'static str, &'static str)> {
    vec![
        (
            "the instant the sync was requested at",
            started,
            SYNC_METADATA_CREATED,
            METADATA_SYNC_CREATED_MESSAGE,
        ),
        (
            "a millisecond before the sync turns RUNNING",
            started + METADATA_SYNC_RUNNING_AFTER - A_MILLISECOND,
            SYNC_METADATA_CREATED,
            METADATA_SYNC_CREATED_MESSAGE,
        ),
        (
            "the instant the sync turns RUNNING",
            started + METADATA_SYNC_RUNNING_AFTER,
            SYNC_METADATA_RUNNING,
            METADATA_SYNC_RUNNING_MESSAGE,
        ),
        (
            "a millisecond before the sync falls due",
            started + METADATA_SYNC_SUCCEEDS_AFTER - A_MILLISECOND,
            SYNC_METADATA_RUNNING,
            METADATA_SYNC_RUNNING_MESSAGE,
        ),
        (
            "the instant the sync falls due",
            started + METADATA_SYNC_SUCCEEDS_AFTER,
            SYNC_METADATA_SUCCEEDED,
            METADATA_SYNC_SUCCEEDED_MESSAGE,
        ),
        (
            "an hour after the sync fell due",
            started + METADATA_SYNC_SUCCEEDS_AFTER + SETTLED,
            SYNC_METADATA_SUCCEEDED,
            METADATA_SYNC_SUCCEEDED_MESSAGE,
        ),
    ]
}

async fn get_hypervisor(router: &MultiServiceRouter, arn: &str) -> Reply {
    call(router, "GetHypervisor", &json!({ "HypervisorArn": arn })).await
}

/// The status and message a `GetHypervisor` reply reports, beside its status code.
fn reported_sync(reply: &Reply) -> (u16, Option<&str>, Option<&str>) {
    (
        reply.status,
        reply.str_at("/Hypervisor/LatestMetadataSyncStatus"),
        reply.str_at("/Hypervisor/LatestMetadataSyncStatusMessage"),
    )
}

/// A start of a metadata sync persists the instant it was requested at and nothing else about
/// the sync's progress: the status and message stored on the record are left exactly as they
/// stood, and what every read reports is derived from that instant and the clock.
#[tokio::test]
async fn a_sync_start_persists_the_requested_instant_and_nothing_else_about_its_progress() {
    let engine = build_engine();
    let router = build_router(&engine);

    for row in rows() {
        let case = row.case;
        let hypervisor = syncable_hypervisor(&router, row.name, row.host).await;
        seed_outcome(&engine, &hypervisor, row.seeded);

        // With no sync in flight the persisted outcome is exactly what a read reports: that
        // is the channel those two fields serve.
        let before = get_hypervisor(&router, &hypervisor).await;
        assert_eq!(
            reported_sync(&before),
            (200, row.seeded.status, row.seeded.message),
            "case {case:?}: with no sync in flight a read must report the persisted outcome, \
             got {} {:?}",
            before.status,
            before.body
        );

        let started = start_sync(&router, &hypervisor).await;
        assert_eq!(
            (started.status, started.str_at("/HypervisorArn")),
            (200, Some(hypervisor.as_str())),
            "case {case:?}: StartVirtualMachinesMetadataSync must answer 200 with the \
             record's own ARN, got {} {:?}",
            started.status,
            started.body
        );

        // The start wrote the instant it was requested at...
        let after_start = persisted(&engine, &hypervisor);
        let requested = after_start
            .started
            .unwrap_or_else(|| panic!("case {case:?}: the start must persist the sync's own instant"));
        // ... and nothing else about the sync's progress: the stored outcome is the one that
        // stood before the call, so the record holds no copy of a status a reader derives.
        assert_eq!(
            (
                after_start.outcome.0.as_deref(),
                after_start.outcome.1.as_deref()
            ),
            (row.seeded.status, row.seeded.message),
            "case {case:?}: a start must leave the persisted outcome where it stood, got \
             {:?}",
            after_start.outcome
        );

        // What a read reports about the sync is a function of that instant and the clock,
        // at every instant the status turns on and one millisecond before each.
        for (when, at, status, message) in progress_instants(requested) {
            let reported = reported_at(&engine, &hypervisor, at);
            assert_eq!(
                (reported.0.as_deref(), reported.1.as_deref()),
                (Some(status), Some(message)),
                "case {case:?}: at {when} the read must report the point of the sync in \
                 flight the clock has reached, got {reported:?}"
            );
        }

        // ... and that is what a client reads over the wire, with the sync's whole span an
        // hour in the past so no reply can land on the far side of a transition.
        let rewound = rewind_sync(&engine, &hypervisor, METADATA_SYNC_SUCCEEDS_AFTER + SETTLED);
        let read = get_hypervisor(&router, &hypervisor).await;
        assert_eq!(
            reported_sync(&read),
            (
                200,
                Some(SYNC_METADATA_SUCCEEDED),
                Some(METADATA_SYNC_SUCCEEDED_MESSAGE)
            ),
            "case {case:?}: a sync that fell due an hour ago must read back as SUCCEEDED, \
             got {} {:?}",
            read.status,
            read.body
        );
        let after_read = persisted(&engine, &hypervisor);
        assert_eq!(
            (
                after_read.started,
                after_read.outcome.0.as_deref(),
                after_read.outcome.1.as_deref()
            ),
            (Some(rewound), row.seeded.status, row.seeded.message),
            "case {case:?}: a read must persist nothing about the sync it reports, got {:?}",
            after_read
        );

        // A restart is the same write once more: it moves the instant on and still leaves
        // the persisted outcome alone, so what a read reports is the new sync's progress.
        let restarted = start_sync(&router, &hypervisor).await;
        assert_eq!(
            (restarted.status, restarted.str_at("/HypervisorArn")),
            (200, Some(hypervisor.as_str())),
            "case {case:?}: a restart must answer 200 with the record's own ARN, got {} {:?}",
            restarted.status,
            restarted.body
        );
        let after_restart = persisted(&engine, &hypervisor);
        let requested_again = after_restart.started.unwrap_or_else(|| {
            panic!("case {case:?}: the restart must persist the sync's own instant")
        });
        assert!(
            requested_again > rewound,
            "case {case:?}: the restart must persist its own, later instant, got \
             {requested_again:?} against {rewound:?}"
        );
        assert_eq!(
            (
                after_restart.outcome.0.as_deref(),
                after_restart.outcome.1.as_deref()
            ),
            (row.seeded.status, row.seeded.message),
            "case {case:?}: a restart must leave the persisted outcome where it stood, got \
             {:?}",
            after_restart.outcome
        );
        let reported = reported_at(&engine, &hypervisor, requested_again);
        assert_eq!(
            (reported.0.as_deref(), reported.1.as_deref()),
            (Some(SYNC_METADATA_CREATED), Some(METADATA_SYNC_CREATED_MESSAGE)),
            "case {case:?}: at its own instant the restart must read as the sync just \
             requested, got {reported:?}"
        );
    }
}
