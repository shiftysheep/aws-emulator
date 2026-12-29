// SPDX-License-Identifier: CC0-1.0

//! The three lifecycle lines this service resolves a `connectorId` at, and how they are
//! ORDERED against one another — asserted in one place, over every modelled
//! `ConnectorState`.
//!
//! The rule under test: a request that acts THROUGH a connector's connection to its
//! appliance resolves the handle at the strictest of the three lines — a record whose
//! teardown this service has accepted resolves to nothing for it — while BOTH other forms
//! stand one state later, on the one predicate for a record this store is finished with:
//! the type a connector occupies is not free for a new connector until that record is
//! gone, and the records a connector tracked are still reported and removed through it
//! until then. The two later forms are therefore the SAME line, never opposite sides of
//! the acting one. Where it comes from:
//!
//! * `ConnectorState` declares `DELETING` beside `DELETED`
//!   (`smithy_query(query="shape", shape="ConnectorState")`), so "it may have a `state` of
//!   `DELETED`" (`ResourceNotFoundException` doc) names the LAST of the two as the state a
//!   handle resolves to nothing in.
//! * "Creates a Windows Server License entitlement for virtual machines in an Amazon EVS
//!   environment using the provided vCenter Server connector" (`CreateEntitlement` doc) —
//!   the create acts through the connection, so it needs one that is still usable.
//! * "Returns existing entitlements for virtual machines associated with the specified
//!   environment and connector" (`ListVmEntitlements` doc) — a read SELECTS by the handle
//!   and acts through no connection, so a record this service still reports resolves it.
//! * "You can create only one connector of each type per environment"
//!   (`CreateEnvironmentConnector` doc) — the type stays occupied while the record that
//!   holds it is still held.
//!
//! What the rows span is the `ConnectorState` the addressed record is in, the whole
//! modelled catalog, which is what the rule generalises over. Each row is asserted at both
//! levels: the three resolution helpers `crate::state` single-homes the lines in, and the
//! operation each line gates, end to end over awsJson1_0. Nothing here sleeps: a state is
//! reached by writing it into the store and dropping the change the clock owed the record,
//! so no case depends on how fast the host it runs on reaches the next call.
//!
//! The harness (`emulator`, `call`, `error_type`) is the one `environment_lifecycle`
//! already owns, so every test drives the service the way a client does: `POST /` with
//! `X-Amz-Target: AmazonElasticVMwareService.<Operation>`.

use serde_json::{json, Value};
use service_com_amazonaws_evs_amazonelasticvmwareservice as evs;

use crate::entitlement_connector::environment_with_vcenter_connector;
use crate::environment_lifecycle::{call, emulator, error_type, Emulator};
use crate::list_vm_entitlements_connector::force_connector_state;

/// The type of connector an entitlement is created through, and the type whose occupancy
/// the third line answers.
const VCENTER: &str = "VCENTER";

/// The only `EntitlementType` the model declares
/// (`smithy_query(query="shape", shape="EntitlementType")`).
const WINDOWS_SERVER: &str = "WINDOWS_SERVER";

/// A credential secret the account holds, named by the second connector create.
const SECRET_NAME: &str = "evs/vcf-appliance-credentials";

/// The appliance the second create for the same type names: another appliance than the
/// one the fixture connector carries, so a served second create cannot be the idempotent
/// repeat of that record.
const OTHER_APPLIANCE_FQDN: &str = "vcenter-2.evs.example.com";

/// Every `ConnectorState` the model declares
/// (`smithy_query(query="shape", shape="ConnectorState")`), paired with the side of each
/// of the two lines a record in that state falls on:
///
/// * `acts_through`: whether a request that acts THROUGH the connection resolves it — the
///   teardown of the connection has not started;
/// * `still_held`: whether this store still holds the record — it has not reached the
///   terminal state of the enum.
const CONNECTOR_STATE_GATES: &[(&str, bool, bool)] = &[
    // The connection is being established, reconfigured, up, or concluded without one.
    ("CREATING", true, true),
    ("ACTIVE", true, true),
    ("UPDATING", true, true),
    ("CREATE_FAILED", true, true),
    ("UPDATE_FAILED", true, true),
    // The teardown has been accepted but the record is still held.
    ("DELETING", false, true),
    // Gone.
    ("DELETED", false, false),
];

/// A `CreateEntitlement` request: the operation that acts THROUGH the connector.
fn create_entitlement_request(environment_id: &str, connector_id: &str, vm_id: &str) -> Value {
    json!({
        "environmentId": environment_id,
        "connectorId": connector_id,
        "entitlementType": WINDOWS_SERVER,
        "vmIds": [vm_id],
    })
}

/// A `ListVmEntitlements` request: the operation that only REPORTS what the connector
/// tracked.
fn list_request(environment_id: &str, connector_id: &str) -> Value {
    json!({
        "environmentId": environment_id,
        "connectorId": connector_id,
        "entitlementType": WINDOWS_SERVER,
    })
}

/// A `CreateEnvironmentConnector` request for another vCenter appliance: the operation
/// that asks whether the TYPE is still occupied.
fn second_connector_request(environment_id: &str) -> Value {
    json!({
        "environmentId": environment_id,
        "type": VCENTER,
        "applianceFqdn": OTHER_APPLIANCE_FQDN,
        "secretIdentifier": SECRET_NAME,
    })
}

/// How each of the three helpers resolves the connector under test, read straight from
/// this service's own store: the acting line ([`evs::state::live_connector`]), the type
/// occupancy line ([`evs::state::live_connector_of_type`]) and the reporting line
/// ([`evs::state::reportable_connector`]).
fn resolution(router: &Emulator, environment_id: &str, connector_id: &str) -> (bool, bool, bool) {
    let store = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let store = store.lock();
    let environment = store
        .environments
        .get(environment_id)
        .unwrap_or_else(|| panic!("the store holds the environment {environment_id}"));
    (
        evs::state::live_connector(environment, connector_id).is_some(),
        evs::state::live_connector_of_type(environment, VCENTER)
            .is_some_and(|found| found.connector_id == connector_id),
        evs::state::reportable_connector(environment, connector_id).is_some(),
    )
}

/// Assert that a response is this service's `ResourceNotFoundException` for the connector
/// handle the request named.
fn assert_connector_not_found(case: &str, connector_id: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {body}"
    );
    assert_eq!(
        error_type(body).rsplit(['#', '/']).next().unwrap_or(""),
        "ResourceNotFoundException",
        "case {case:?}: expected a ResourceNotFoundException, got {}",
        error_type(body)
    );
    assert_eq!(
        body["resourceId"],
        json!(connector_id),
        "case {case:?}: resourceId must echo the requested connector id, got {body}"
    );
    assert_eq!(
        body["resourceType"],
        json!("connector"),
        "case {case:?}: unexpected resourceType, got {body}"
    );
}

#[tokio::test]
async fn the_two_later_lines_are_one_line_and_the_acting_line_is_the_strictest() {
    let router = emulator();

    // The table is the modelled catalog, so the rows and the model cannot drift apart.
    assert_eq!(
        CONNECTOR_STATE_GATES.len(),
        evs::ops::types::CONNECTOR_STATE_VALUES.len(),
        "every modelled ConnectorState must have a row, got {:?} against {:?}",
        CONNECTOR_STATE_GATES,
        evs::ops::types::CONNECTOR_STATE_VALUES
    );
    for (state, _, _) in CONNECTOR_STATE_GATES {
        assert!(
            evs::ops::types::CONNECTOR_STATE_VALUES.contains(state),
            "case {state:?}: the row must name a modelled ConnectorState, got {:?}",
            evs::ops::types::CONNECTOR_STATE_VALUES
        );
    }

    // What was OBSERVED, per state, so the ordering of the lines below is read off the
    // emulator's own answers rather than off the table.
    let mut observed: Vec<(&str, bool, bool, bool)> = Vec::new();

    for (state, acts_through, still_held) in CONNECTOR_STATE_GATES {
        let case = *state;
        // One environment per row: the fixture connector is the only vCenter connector of
        // its environment, so the type-occupancy answer is about this record alone.
        let (environment, connector) = environment_with_vcenter_connector(&router, case).await;
        force_connector_state(&router, &environment, &connector, state);

        let (acting, type_taken, reporting) = resolution(&router, &environment, &connector);
        assert_eq!(
            acting, *acts_through,
            "case {case:?}: the acting line expected to resolve {acts_through}, got {acting}"
        );
        assert_eq!(
            reporting, *still_held,
            "case {case:?}: the reporting line expected to resolve {still_held}, got {reporting}"
        );
        // The point of the contrast: the two forms the acting line is set against stand on
        // ONE line, so they can never answer a state differently.
        assert_eq!(
            type_taken, reporting,
            "case {case:?}: the type-occupancy and reporting lines must answer alike, got \
             {type_taken} and {reporting}"
        );
        // And the acting line is never the looser of the two.
        assert!(
            !acting || reporting,
            "case {case:?}: a record the acting line resolves must be one the reporting line \
             resolves too, got {acting} and {reporting}"
        );
        observed.push((case, acting, type_taken, reporting));

        // End to end, each line answers the operation it gates.
        let (status, body) = call(
            &router,
            "CreateEntitlement",
            &create_entitlement_request(&environment, &connector, "vm-1"),
        )
        .await;
        if acting {
            assert_eq!(
                status, 200,
                "case {case:?}: CreateEntitlement expected 200, got {status} {body}"
            );
        } else {
            assert_connector_not_found(
                &format!("{case}: CreateEntitlement"),
                &connector,
                status,
                &body,
            );
        }

        let (status, body) = call(
            &router,
            "ListVmEntitlements",
            &list_request(&environment, &connector),
        )
        .await;
        if reporting {
            assert_eq!(
                status, 200,
                "case {case:?}: ListVmEntitlements expected 200, got {status} {body}"
            );
            assert!(
                body["entitlements"].is_array(),
                "case {case:?}: a served read reports a page, got {body}"
            );
        } else {
            assert_connector_not_found(
                &format!("{case}: ListVmEntitlements"),
                &connector,
                status,
                &body,
            );
        }

        let (status, body) = call(
            &router,
            "CreateEnvironmentConnector",
            &second_connector_request(&environment),
        )
        .await;
        if type_taken {
            assert_eq!(
                status, 400,
                "case {case:?}: a second connector of an occupied type expected HTTP 400, got \
                 {status} {body}"
            );
            assert_eq!(
                error_type(&body).rsplit(['#', '/']).next().unwrap_or(""),
                "ValidationException",
                "case {case:?}: expected a ValidationException, got {}",
                error_type(&body)
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: the type is free again, so the create expected 200, got {status} \
                 {body}"
            );
            assert_eq!(
                body["connector"]["applianceFqdn"],
                json!(OTHER_APPLIANCE_FQDN),
                "case {case:?}: the create must report the appliance it was asked for, got {body}"
            );
        }
    }

    // Read off those answers: the acting line is STRICTLY the stricter one — there is a
    // state the two later lines resolve and it does not, and none the other way round.
    assert!(
        observed
            .iter()
            .any(|(_, acting, type_taken, reporting)| !acting && *type_taken && *reporting),
        "the two later lines must resolve a state the acting line refuses, got {observed:?}"
    );
    assert!(
        observed
            .iter()
            .all(|(_, acting, type_taken, reporting)| (!acting || *reporting)
                && (!acting || *type_taken)),
        "no state may be resolved by the acting line alone, got {observed:?}"
    );
}
