// SPDX-License-Identifier: CC0-1.0

//! The ORDER an environment's owed changes land in, and so what a connector's stamp is a
//! function of, over awsJson1_0.
//!
//! The rule under test: `modifiedAt` is "The date and time that the connector was
//! modified"
//! (`smithy_query(query="doc",shape="Connector",member="modifiedAt",model_path="services/service-com-amazonaws-evs-amazonelasticvmwareservice/smithy-model/com-amazonaws-evs-amazonelasticvmwareservice.json")`),
//! so it is a function of the changes this service made to the record and of nothing else.
//! A change the clock owes a record happened at the instant it was OWED, whether or not
//! anybody called in between, so the owed changes of an environment and of the resources it
//! holds land in the order the clock made them DUE: a connector whose own teardown came due
//! BEFORE the deletion of its environment is `DELETED` as of its own due instant, and the
//! environment's deletion coming due settles only what the clock did not already owe an
//! earlier change of (`ConnectorState`, `smithy_query(query="shape",shape="ConnectorState")`
//! — `DELETING` is the state the teardown runs in and `DELETED` its terminal value). One
//! sequence of writes therefore reports ONE `modifiedAt` for that connector, however late
//! and however often anybody reads.
//!
//! What the rule generalises over, and so what the table spans: where the connector's own
//! due instant stands relative to the environment's (a while before it, one millisecond
//! before it, the same instant, one millisecond after it, a while after it) crossed with the
//! READ SCHEDULE — a read at each due instant, a read only once both have passed, and a read
//! before anything was due followed by one after both. The stamp a case expects is the
//! instant of whichever change the clock owed FIRST, and every schedule of one row must
//! report it.
//!
//! `tests/all/environment_deletion_cascade_stamp.rs` owns the stamp the START of the
//! cascade writes (the move to `DELETING` an accepted deletion applies) and
//! `tests/all/environment_deletion_cascade.rs` WHAT the deletion takes with it; this suite
//! owns the instant the terminal half settles a connector at.
//!
//! Nothing here sleeps for an instant: a stored due instant is a value, so a case hands the
//! materialisation the instant it is reading "at", and the end-to-end pair moves the stored
//! due instants instead of waiting for them.

use std::time::{Duration, Instant};

use serde_json::json;
use service_com_amazonaws_evs_amazonelasticvmwareservice as evs;

use crate::connector_create_in_deleting_environment::get_environment;
use crate::entitlement_connector::connector_in;
use crate::environment_lifecycle::{call, create_settled, emulator, error_type, settle, Emulator};
use crate::held_until_finished::hold_transitions;

/// The connector type every case tears down one of: one value of the modelled
/// `ConnectorType` (`smithy_query(query="shape",shape="ConnectorType")`).
const VCENTER: &str = "VCENTER";

/// The state and the stamp one stored connector carries.
type Record = (String, i64);

/// One row of the table: where the connector's own due instant stands relative to the
/// environment's.
struct Row {
    case: &'static str,
    /// Milliseconds from the environment's due instant to the connector's own — negative
    /// where the connector's teardown came due first.
    offset_ms: i64,
}

/// Accept the deletion of one connector, failing the case if it is refused.
async fn remove_connector(router: &Emulator, case: &str, environment_id: &str, connector_id: &str) {
    let (status, body) = call(
        router,
        "DeleteEnvironmentConnector",
        &json!({ "environmentId": environment_id, "connectorId": connector_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the connector delete expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
}

/// Accept the deletion of one environment, failing the case if it is refused.
async fn remove_environment(router: &Emulator, case: &str, environment_id: &str) {
    let (status, body) = call(
        router,
        "DeleteEnvironment",
        &json!({ "environmentId": environment_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the environment delete expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
}

/// The writes every case is about, made through the API the way a client makes them: an
/// environment with one settled connector, that connector's OWN teardown accepted, and then
/// the whole environment's deletion accepted — so the cascade finds a connector that is
/// already `DELETING` and owes a transition of its own.
///
/// Both owed changes are held open throughout ([`hold_transitions`]), so the records are
/// left exactly as the two calls left them however loaded the host is; the instants they
/// are owed at are what each case then places.
async fn accepted_writes(router: &Emulator, case: &str) -> (String, String) {
    let environment_id = create_settled(router, None).await;
    let connector_id = connector_in(router, case, &environment_id, VCENTER).await;
    settle(router);
    remove_connector(router, case, &environment_id, &connector_id).await;
    hold_transitions(router);
    remove_environment(router, case, &environment_id).await;
    hold_transitions(router);
    (environment_id, connector_id)
}

/// The stored environment `environment_id` names, taken out of this service's own store.
fn stored_environment(router: &Emulator, environment_id: &str) -> evs::state::StoredEnvironment {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let store = state.lock();
    store
        .environments
        .get(environment_id)
        .unwrap_or_else(|| panic!("the store holds the environment {environment_id}"))
        .clone()
}

/// The state and the stamp this service's store holds for one connector.
fn stored_connector(router: &Emulator, environment_id: &str, connector_id: &str) -> Record {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let store = state.lock();
    let connector = store
        .environments
        .get(environment_id)
        .unwrap_or_else(|| panic!("the store holds the environment {environment_id}"))
        .connectors
        .get(connector_id)
        .unwrap_or_else(|| panic!("the environment holds the connector {connector_id}"));
    (connector.state.clone(), connector.modified_at_ms)
}

/// `instant` moved by `offset_ms`, forwards or backwards.
fn shifted(instant: Instant, offset_ms: i64) -> Instant {
    if offset_ms < 0 {
        instant - Duration::from_millis(offset_ms.unsigned_abs())
    } else {
        instant + Duration::from_millis(offset_ms as u64)
    }
}

/// Place the two owed changes of `environment` at the instants a row is about: the
/// environment's deletion at `environment_due` / `environment_due_ms`, and the connector's
/// own teardown `offset_ms` from it.
///
/// Only the instants move. Which change each record owes, and the state it owes, are the
/// ones the accepted calls stored.
fn place_due_instants(
    environment: &mut evs::state::StoredEnvironment,
    case: &str,
    connector_id: &str,
    environment_due: Instant,
    environment_due_ms: i64,
    offset_ms: i64,
) {
    let pending = environment
        .pending
        .as_mut()
        .unwrap_or_else(|| panic!("case {case:?}: the accepted deletion owes the environment one"));
    pending.due_at = environment_due;
    pending.due_at_ms = environment_due_ms;
    let connector = environment
        .connectors
        .get_mut(connector_id)
        .unwrap_or_else(|| panic!("case {case:?}: the environment holds {connector_id}"));
    let pending = connector.pending.as_mut().unwrap_or_else(|| {
        panic!("case {case:?}: the connector's own delete owes it a change of its own")
    });
    pending.due_at = shifted(environment_due, offset_ms);
    pending.due_at_ms = environment_due_ms + offset_ms;
}

#[tokio::test]
async fn a_connector_is_settled_at_the_instant_its_change_was_owed_whatever_the_read_schedule() {
    let router = emulator();
    let case = "the writes every row is driven from";
    let (environment_id, connector_id) = accepted_writes(&router, case).await;
    let stored = stored_environment(&router, &environment_id);
    assert_eq!(
        stored.state,
        evs::state::STATE_DELETING,
        "case {case:?}: the accepted deletion leaves the environment on its way out, got {}",
        stored.state
    );
    assert_eq!(
        stored
            .connectors
            .get(&connector_id)
            .map(|connector| connector.state.as_str()),
        Some(evs::state::CONNECTOR_DELETING),
        "case {case:?}: the connector's own delete leaves it being torn down, got {:?}",
        stored.connectors.get(&connector_id).map(|c| c.state.clone())
    );

    let rows: [Row; 5] = [
        Row {
            case: "a connector whose teardown came due a while before the environment's",
            offset_ms: -500,
        },
        Row {
            case: "a connector whose teardown came due one millisecond before it",
            offset_ms: -1,
        },
        Row {
            case: "a connector whose teardown came due in the very same instant",
            offset_ms: 0,
        },
        Row {
            case: "a connector whose teardown comes due one millisecond after it",
            offset_ms: 1,
        },
        Row {
            case: "a connector whose teardown comes due a while after it",
            offset_ms: 500,
        },
    ];

    // The instants a case reads "at" are handed to the materialisation, so nothing here
    // waits for one. The base is far enough out that every due instant a row places lies
    // ahead of the instant the clone was taken at.
    let base = Instant::now() + Duration::from_secs(60);
    let base_ms = evs::state::now_ms() + 60_000;

    for row in rows {
        let case = row.case;
        let environment_due = base + Duration::from_secs(1);
        let environment_due_ms = base_ms + 1_000;
        let connector_due = shifted(environment_due, row.offset_ms);
        let connector_due_ms = environment_due_ms + row.offset_ms;
        // Whichever change the clock owed FIRST is the one that settled the connector, so
        // its stamp is that change's due instant.
        let expected = if row.offset_ms <= 0 {
            (evs::state::CONNECTOR_DELETED.to_string(), connector_due_ms)
        } else {
            (
                evs::state::CONNECTOR_DELETED.to_string(),
                environment_due_ms,
            )
        };
        let settled = base + Duration::from_secs(10);

        // (what the schedule is, the instants it reads at, in order)
        let schedules: [(&str, Vec<Instant>); 3] = [
            (
                "a read at each due instant",
                vec![
                    connector_due.min(environment_due),
                    connector_due.max(environment_due),
                    settled,
                ],
            ),
            ("a read only once both passed", vec![settled]),
            (
                "a read before anything was due, then one after both",
                vec![base, settled],
            ),
        ];

        let mut reported: Vec<(&str, Record)> = Vec::new();
        for (schedule, reads) in &schedules {
            let mut environment = stored.clone();
            place_due_instants(
                &mut environment,
                case,
                &connector_id,
                environment_due,
                environment_due_ms,
                row.offset_ms,
            );
            for read_at in reads {
                environment.materialise_due_transition(*read_at);
            }
            let connector = environment
                .connectors
                .get(&connector_id)
                .unwrap_or_else(|| panic!("case {case:?}: the environment keeps {connector_id}"));
            let record = (connector.state.clone(), connector.modified_at_ms);
            assert_eq!(
                record, expected,
                "case {case:?}, {schedule}: the connector is settled at the instant its change \
                 was owed, expected {expected:?}, got {record:?}"
            );
            assert_eq!(
                connector.pending.as_ref().map(|pending| pending.state),
                None,
                "case {case:?}, {schedule}: a settled connector owes nothing more, got {:?}",
                connector.pending
            );
            reported.push((schedule, record));
        }
        let (first_schedule, first) = &reported[0];
        for (schedule, record) in &reported[1..] {
            assert_eq!(
                record, first,
                "case {case:?}: {schedule} must report what {first_schedule} reports \
                 ({first:?}), got {record:?}"
            );
        }
    }
}

/// How far ahead of the environment's deletion the connector's own teardown is owed: the
/// span between the two accepted calls, PLACED by the run rather than left to how fast the
/// host got from one call to the next — two calls inside one millisecond would owe their
/// changes at the same instant and the run would be about nothing.
const CONNECTOR_AHEAD_MS: i64 = 100;

/// The instant, in epoch milliseconds, the accepted deletion of `environment_id` is owed at
/// — read without making it due.
fn environment_due_ms(router: &Emulator, case: &str, environment_id: &str) -> i64 {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let store = state.lock();
    store
        .environments
        .get(environment_id)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds {environment_id}"))
        .pending
        .as_ref()
        .unwrap_or_else(|| panic!("case {case:?}: the environment owes its deletion"))
        .due_at_ms
}

/// Let the change the clock owes one connector come due as of now, owed
/// [`CONNECTOR_AHEAD_MS`] before the environment's deletion, and answer the instant it is
/// owed at — the stamp settling it must leave.
///
/// Only the stored due instants are placed, never a state or a stamp, and the due INSTANT is
/// pulled back from the hold rather than waited for, so the run costs no wall-clock time;
/// the store is told to look again through `note_transition_due`, as the call that stored
/// the change did.
fn connector_change_due_now(
    router: &Emulator,
    case: &str,
    environment_id: &str,
    connector_id: &str,
    environment_due_ms: i64,
) -> i64 {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let mut store = state.lock();
    let due_at = Instant::now();
    let pending = store
        .environments
        .get_mut(environment_id)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds {environment_id}"))
        .connectors
        .get_mut(connector_id)
        .unwrap_or_else(|| panic!("case {case:?}: the environment holds {connector_id}"))
        .pending
        .as_mut()
        .unwrap_or_else(|| panic!("case {case:?}: the connector owes its own teardown"));
    pending.due_at = due_at;
    pending.due_at_ms = environment_due_ms - CONNECTOR_AHEAD_MS;
    let due_at_ms = pending.due_at_ms;
    store.note_transition_due(due_at);
    due_at_ms
}

/// Let the environment's own deletion come due as of now, and answer the instant it is owed
/// at — unchanged, the one the accepted call stored.
fn environment_deletion_due_now(router: &Emulator, case: &str, environment_id: &str) -> i64 {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let mut store = state.lock();
    let due_at = Instant::now();
    let pending = store
        .environments
        .get_mut(environment_id)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds {environment_id}"))
        .pending
        .as_mut()
        .unwrap_or_else(|| panic!("case {case:?}: the environment owes its deletion"));
    pending.due_at = due_at;
    let due_at_ms = pending.due_at_ms;
    store.note_transition_due(due_at);
    due_at_ms
}

#[tokio::test]
async fn the_read_schedule_does_not_change_the_cascaded_stamp_end_to_end() {
    // The same rule over the API: the identical sequence of writes is made twice, read on
    // two different schedules, and both report the connector's own due instant.
    let router = emulator();

    // (what the run is, whether a read lands between the two due instants)
    let runs: [(&str, bool); 2] = [
        ("a read between the two due instants", true),
        ("no read until both have passed", false),
    ];

    for (case, read_in_between) in runs {
        let (environment_id, connector_id) = accepted_writes(&router, case).await;
        // The connector's teardown was accepted before the environment's deletion and each
        // owes its change the same span later, so the connector's is owed first.
        let environment_due_ms = environment_due_ms(&router, case, &environment_id);
        let connector_due_ms = connector_change_due_now(
            &router,
            case,
            &environment_id,
            &connector_id,
            environment_due_ms,
        );
        let settled = (evs::state::CONNECTOR_DELETED.to_string(), connector_due_ms);

        if read_in_between {
            // A read inside the window between the two due instants: the environment is
            // still on its way out, and the connector's own change has come due.
            let environment = get_environment(&router, case, &environment_id).await;
            assert_eq!(
                environment["environmentState"],
                json!("DELETING"),
                "case {case:?}: the environment's own deletion is not due yet, got {environment}"
            );
            let record = stored_connector(&router, &environment_id, &connector_id);
            assert_eq!(
                record, settled,
                "case {case:?}: a read in that window reports the connector's own due instant \
                 {connector_due_ms}, got {record:?}"
            );
        }

        let settled_at_ms = environment_deletion_due_now(&router, case, &environment_id);
        assert_eq!(
            (connector_due_ms, settled_at_ms),
            (environment_due_ms - CONNECTOR_AHEAD_MS, environment_due_ms),
            "case {case:?}: the connector's teardown is owed {CONNECTOR_AHEAD_MS}ms before the \
             environment's deletion at {environment_due_ms}"
        );

        // Past the environment's own due instant, on either schedule.
        let environment = get_environment(&router, case, &environment_id).await;
        assert_eq!(
            environment["environmentState"],
            json!("DELETED"),
            "case {case:?}: the environment's deletion has come due, got {environment}"
        );
        let record = stored_connector(&router, &environment_id, &connector_id);
        assert_eq!(
            record, settled,
            "case {case:?}: the connector is dated at the instant its own teardown was owed \
             ({connector_due_ms}) and never at the environment's ({environment_due_ms}), got \
             {record:?}"
        );
    }
}
