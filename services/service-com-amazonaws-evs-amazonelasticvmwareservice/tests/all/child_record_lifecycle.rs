// SPDX-License-Identifier: CC0-1.0

//! The lifecycle of a CHILD RECORD of an environment — one rule over every record kind that
//! carries it, driven through an operation of each kind.
//!
//! THE RULE, stated once over the (state, stamp, owed change, terminal values) tuple a child
//! record of an environment is (`evs::state::ChildRecord` and the three steps written over
//! it — `evs::state::child_record_is_live`,
//! `evs::state::materialise_due_child_transition` and `evs::state::start_child_teardown`):
//! starting the teardown of such a record is one state change made of three inseparable
//! moves — the record goes to the `DELETING` value of its OWN status enum, its `modifiedAt`
//! is dated through the guard every change a handler APPLIES to a record of its own goes
//! through (`evs::state::applied_change_at_ms`, so the stamp is strictly later than whatever
//! the record carried), and the clock is owed the terminal `DELETED` the teardown ends at —
//! a record whose teardown has already started is left exactly as it stands, and the owed
//! terminal value is what the record reaches once the clock has reached the instant it was
//! owed at. The record kind supplies its two terminal values and the type of the owed
//! change, and nothing else.
//!
//! What the rule generalises over, and so what the table below spans: the record KINDS the
//! rule holds for — a connector, torn down by `DeleteEnvironmentConnector`, and a host,
//! removed by `DeleteEnvironmentHost`, which were the two call sites that each used to carry
//! their own copy of the three steps — crossed with the stamp the record already carries,
//! which is what the middle move decides: a stamp a long while behind the change, one inside
//! the very millisecond the change is applied in, and one standing ahead of the wall clock.
//!
//! Every response member is the one it always was: this suite reads the records a client
//! reads, through the operations a client calls. `tests/all/teardown_step.rs` drives the
//! same step through the environment-deletion cascade, and
//! `tests/all/host_teardown_line.rs` and `tests/all/connector_deletion.rs` span the status
//! catalogs on either side of the line.

use serde_json::{json, Value};
use service_com_amazonaws_evs_amazonelasticvmwareservice as evs;

use crate::connector_deletion::create_connector;
use crate::environment_health_checks::add_host;
use crate::environment_lifecycle::{
    call, create_settled, emulator, error_type, settle, Emulator, CREDENTIAL_SECRETS,
};

/// The `ConnectorType` the connectors here are created with — one is enough, the rule being
/// about a child record's lifecycle and not about which appliance it connects to
/// (`tests/all/connector_deletion.rs` spans the modelled catalog).
const VCENTER: &str = "VCENTER";

/// The instance type the hosts here are built on, one the service offers
/// (`tests/all/host_instance_type_catalogue.rs` spans that catalog).
const HOST_INSTANCE_TYPE: &str = "i4i.metal";

/// The value of a child record's own status enum for a record whose teardown has STARTED.
///
/// `ConnectorState` and `HostState` each declare it under this name (source:
/// `smithy_query(query="shape", shape="ConnectorState,HostState")`), which is why one rule
/// can move either kind.
const DELETING: &str = "DELETING";

/// The terminal value of that same enum: the state a teardown ENDS at.
const DELETED: &str = "DELETED";

/// Where the stamp a record already carries stands against the instant the teardown is
/// applied, as a millisecond offset from the wall clock the delete reads: the three
/// positions the middle move of the step has to date correctly.
const STAMP_POSITIONS: &[(&str, i64)] = &[
    ("a stamp a long while behind the change", -86_400_000),
    ("a stamp inside the millisecond the change is applied in", 0),
    ("a stamp standing ahead of the wall clock", 2_000),
];

/// The child record kinds the one rule holds for: the two that each used to carry their own
/// copy of the three steps.
#[derive(Debug, Clone, Copy)]
enum ChildKind {
    /// A connector of an environment, torn down by `DeleteEnvironmentConnector`.
    Connector,
    /// An ESX host of an environment, removed by `DeleteEnvironmentHost`.
    Host,
}

const CHILD_KINDS: &[ChildKind] = &[ChildKind::Connector, ChildKind::Host];

impl ChildKind {
    /// The operation that starts the teardown of a record of this kind.
    fn delete_operation(self) -> &'static str {
        match self {
            Self::Connector => "DeleteEnvironmentConnector",
            Self::Host => "DeleteEnvironmentHost",
        }
    }

    /// The output member the record is reported as.
    fn reported_as(self) -> &'static str {
        match self {
            Self::Connector => "connector",
            Self::Host => "host",
        }
    }

    /// The member of that record which reports the state the rule moves.
    fn reported_state_member(self) -> &'static str {
        match self {
            Self::Connector => "state",
            Self::Host => "hostState",
        }
    }

    /// The request that addresses the record `key` of `environment`.
    fn delete_request(self, environment: &str, key: &str) -> Value {
        match self {
            Self::Connector => json!({ "environmentId": environment, "connectorId": key }),
            Self::Host => json!({ "environmentId": environment, "hostName": key }),
        }
    }
}

/// What the three moves of the rule left on one stored record: the state it is in, the
/// instant it is dated at, and the terminal state the clock is owed for it — read out of
/// this service's own store, through the member each kind's own pending type spells the
/// owed state as.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Lifecycle {
    state: String,
    modified_at_ms: i64,
    owed: Option<String>,
}

/// The stored record of either kind, read the way a reporting operation reads it.
fn stored_lifecycle(router: &Emulator, kind: ChildKind, environment: &str, key: &str) -> Lifecycle {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let store = state.lock();
    let held = store
        .environments
        .get(environment)
        .unwrap_or_else(|| panic!("the store holds the environment {environment}"));
    match kind {
        ChildKind::Connector => {
            let stored = held
                .connectors
                .get(key)
                .unwrap_or_else(|| panic!("the environment holds the connector {key}"));
            Lifecycle {
                state: stored.state.clone(),
                modified_at_ms: stored.modified_at_ms,
                owed: stored.pending.as_ref().map(|owed| owed.state.to_string()),
            }
        }
        ChildKind::Host => {
            let stored = held
                .hosts
                .get(key)
                .unwrap_or_else(|| panic!("the environment holds the host {key}"));
            Lifecycle {
                state: stored.state.clone(),
                modified_at_ms: stored.modified_at_ms,
                owed: stored.pending.as_ref().map(|owed| owed.status.to_string()),
            }
        }
    }
}

/// Date the stored record `offset_ms` from the wall clock, owing nothing, and answer the
/// stamp it now carries — the stamp the middle move has to date the change past.
fn seed_stamp(
    router: &Emulator,
    kind: ChildKind,
    environment: &str,
    key: &str,
    offset_ms: i64,
) -> i64 {
    let state = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let mut store = state.lock();
    let held = store
        .environments
        .get_mut(environment)
        .unwrap_or_else(|| panic!("the store holds the environment {environment}"));
    let seeded_ms = evs::state::now_ms() + offset_ms;
    match kind {
        ChildKind::Connector => {
            let stored = held
                .connectors
                .get_mut(key)
                .unwrap_or_else(|| panic!("the environment holds the connector {key}"));
            stored.modified_at_ms = seeded_ms;
            stored.pending = None;
        }
        ChildKind::Host => {
            let stored = held
                .hosts
                .get_mut(key)
                .unwrap_or_else(|| panic!("the environment holds the host {key}"));
            stored.modified_at_ms = seeded_ms;
            stored.pending = None;
        }
    }
    seeded_ms
}

/// Create one environment holding one settled record of `kind`, and answer the environment
/// id and the key the delete addresses that record by.
async fn environment_with_settled_record(
    router: &Emulator,
    case: &str,
    kind: ChildKind,
    index: usize,
) -> (String, String) {
    let environment = create_settled(router, None).await;
    let key = match kind {
        ChildKind::Connector => {
            let created = create_connector(
                router,
                case,
                &environment,
                VCENTER,
                "vcenter.evs.example.com",
                CREDENTIAL_SECRETS[0],
            )
            .await;
            created["connectorId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no connectorId in {created}"))
                .to_string()
        }
        ChildKind::Host => {
            // A DNS hostname is unique across this service's environments, so each case
            // builds its own host.
            let host_name = format!("esx-child-{index}");
            add_host(router, case, &environment, &host_name, HOST_INSTANCE_TYPE).await;
            host_name
        }
    };
    // The work the create started is finished, so the record under test is a settled one
    // owing nothing.
    settle(router);
    (environment, key)
}

/// A timestamp a response reports, in the epoch milliseconds the record stores — so the
/// record a client reads can be compared with the record the store holds.
fn reported_ms(case: &str, record: &Value) -> i64 {
    let seconds = record["modifiedAt"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: no modifiedAt timestamp in {record}"));
    (seconds * 1_000.0).round() as i64
}

#[tokio::test]
async fn the_child_record_lifecycle_is_one_rule_for_every_record_kind() {
    let router = emulator();

    for (index, (kind, (position, offset_ms))) in CHILD_KINDS
        .iter()
        .flat_map(|kind| STAMP_POSITIONS.iter().map(move |stamp| (kind, stamp)))
        .enumerate()
    {
        let kind = *kind;
        let case = format!("{} against {position}", kind.delete_operation());
        let (environment, key) = environment_with_settled_record(&router, &case, kind, index).await;
        let carried_ms = seed_stamp(&router, kind, &environment, &key, *offset_ms);

        let request = kind.delete_request(&environment, &key);
        let (status, body) = call(&router, kind.delete_operation(), &request).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the delete expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );

        // Move one: the record is in the `DELETING` value of its own status enum.
        let applied = stored_lifecycle(&router, kind, &environment, &key);
        assert_eq!(
            applied.state, DELETING,
            "case {case:?}: expected the record to move to {DELETING}, got {}",
            applied.state
        );
        // Move two: the stamp STATES the change, whatever the record carried before it.
        assert!(
            applied.modified_at_ms > carried_ms,
            "case {case:?}: expected a stamp stating the change, later than the {carried_ms} the \
             record carried, got {}",
            applied.modified_at_ms
        );
        // Move three: the clock is owed the terminal state the teardown ends at.
        assert_eq!(
            applied.owed.as_deref(),
            Some(DELETED),
            "case {case:?}: expected the clock to be owed {DELETED}, got {:?}",
            applied.owed
        );

        // And the response reports exactly the record the three moves left.
        let reported = body[kind.reported_as()].clone();
        assert_eq!(
            reported[kind.reported_state_member()],
            json!(DELETING),
            "case {case:?}: the delete reports the state it left, got {reported}"
        );
        assert_eq!(
            reported_ms(&case, &reported),
            applied.modified_at_ms,
            "case {case:?}: the delete reports the stamp it left, got {reported}"
        );

        // A record whose teardown has already started is left exactly as it stands.
        let (status, body) = call(&router, kind.delete_operation(), &request).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the repeated delete expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );
        let repeated = stored_lifecycle(&router, kind, &environment, &key);
        assert_eq!(
            repeated, applied,
            "case {case:?}: a repeat must restart nothing, got {repeated:?} after {applied:?}"
        );

        // The terminal state the step owed the clock is what the record reaches, owing
        // nothing further.
        settle(&router);
        let settled = stored_lifecycle(&router, kind, &environment, &key);
        assert_eq!(
            settled.state, DELETED,
            "case {case:?}: expected the owed {DELETED} to come due, got {}",
            settled.state
        );
        assert_eq!(
            settled.owed, None,
            "case {case:?}: expected nothing further to be owed, got {:?}",
            settled.owed
        );
    }
}
