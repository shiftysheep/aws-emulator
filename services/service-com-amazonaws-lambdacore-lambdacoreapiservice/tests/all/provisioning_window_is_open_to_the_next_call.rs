// SPDX-License-Identifier: CC0-1.0

//! The PROVISIONING WINDOW of a new network connector, as a client that acts on the connector
//! it has just created meets it, over the same router the emulator serves from (the shared
//! `network_connector_lifecycle` harness).
//!
//! RULE under test: `CreateNetworkConnector` is asynchronous — the connector "starts in
//! `PENDING` state while ENIs are provisioned in your VPC" and a client is told to "use
//! `GetNetworkConnector` to poll the connector state until it reaches `ACTIVE`" — so `PENDING`
//! is a state the RECORD carries rather than only a value in the create's own `202`, and every
//! operation is answered from that record for as long as it carries it. Two things follow, and
//! both have to hold at once:
//!
//! 1. `GetNetworkConnector` reports `PENDING` while the record still owes the provisioning, and
//!    the two refusals the model states over a connector that is not `ACTIVE` are reachable
//!    there: `UpdateNetworkConnector` ("the connector must be in `ACTIVE` state to accept
//!    updates") and `DeleteNetworkConnector` ("you can delete connectors in `ACTIVE` or
//!    `FAILED` states") each answer the modelled `ResourceConflictException` (HTTP 409), and
//!    neither refusal changes the stored record.
//! 2. The provisioning is a transition and not a halt: once it has fallen due, with no
//!    call of any kind bringing it forward, the documented poll converges on `ACTIVE`, after
//!    which the very same update and the very same delete are served.
//!
//! The rows differ along which identifier form the mutation addresses the connector in — the
//! `Name`, the service-assigned `Id` and the `Arn` are all `Identifier` forms — since the
//! refusal is the resource's and not the reference's, and along the `Name` the connector was
//! created under. The refused update's own payload is a configuration the connector does not
//! hold, so a refusal that silently applied it would be caught by the read that follows.
//!
//! THAT THE RECORD CARRIES THE TRANSIENT AT ALL is read off the RECORD the create wrote rather
//! than raced: the create stores `PENDING` and leaves the provisioning owed until an instant a
//! span past the call itself (`state::PROVISIONING_COMPLETES_AFTER`), so a client's next request
//! still meets the connector provisioning. The calls of half 1 have to meet a connector whose
//! provisioning the clock still owes, so each row holds that provisioning open by moving the due
//! instant the record carries (`lifecycle_convergence::reschedule`) and reaches that instant
//! before half 2: whether the record still owes the provisioning is what the due instant says,
//! never how long the host took between two calls. Nothing here waits for a span: every wait is
//! the harness's poll for the CONDITION.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::json;
use service_com_amazonaws_lambdacore_lambdacoreapiservice::state::{
    service_state, PROVISIONING_COMPLETES_AFTER,
};

use crate::lifecycle_convergence::{reschedule, ALREADY_DUE, NOT_YET_DUE};
use crate::network_connector_lifecycle::{
    assert_conflict, assert_untouched, asked_configuration, at, create, delete,
    emulator_with_engine, get, minimal_configuration, provisioned, text, update, update_settled,
    OPERATOR_ROLE,
};

/// The two instants the create left in the store for the connector `name`: the instant the
/// record was written at, and the instant the provisioning that create started falls due.
///
/// Both are the service's OWN, so comparing them states the length of the window without
/// reading the wall clock from the test at all.
fn created_and_due(engine: &Arc<engine::InMemoryEngine>, name: &str) -> (SystemTime, SystemTime) {
    let store = service_state(&**engine).expect("the shared engine holds this service's store");
    let store = store.lock();
    let connector = store
        .connectors
        .get(name)
        .unwrap_or_else(|| panic!("the service stored a connector named {name:?}"));
    let pending = connector.pending.as_ref().unwrap_or_else(|| {
        panic!("the create of {name:?} must leave the clock a provisioning to owe")
    });
    (connector.last_modified, pending.due)
}

/// Assert the create of `name` left the provisioning OWED on the record for a window that
/// OUTLIVES the create: the transient is the state it stored, not only the value its own answer
/// carried, so the request a client sends next still meets the connector provisioning and the
/// refusals the model states over that state are reachable.
///
/// Read off the two instants the service itself recorded, so the length asserted is the
/// arithmetic the service did rather than anything this test measured.
fn assert_provisioning_outlives_the_create(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
) {
    let (recorded_at, due) = created_and_due(engine, name);
    let window = due.duration_since(recorded_at).unwrap_or_default();
    assert!(
        window >= PROVISIONING_COMPLETES_AFTER,
        "case {case:?}: the provisioning must stay owed for {PROVISIONING_COMPLETES_AFTER:?} \
         past the instant the create recorded for itself ({recorded_at:?}), but it falls due at \
         {due:?}, {window:?} later"
    );
}

/// RULE: the call a client takes while the create's provisioning is still owed finds the
/// connector `PENDING`, so both state refusals are reachable and neither changes the record —
/// and the documented poll then converges, after which the same two calls are served.
#[tokio::test]
async fn the_call_after_a_create_meets_the_provisioning_window() {
    // (the row, the Name the create uses, how the mutations address the connector)
    let rows: [(&str, &str, &str); 3] = [
        ("addressed by name", "window_by_name", "name"),
        ("addressed by id", "window_by_id", "id"),
        ("addressed by arn", "window_by_arn", "arn"),
    ];

    for (row, name, form) in rows {
        let (router, engine) = emulator_with_engine();
        let created = create(
            &router,
            json!({
                "Name": name,
                "Configuration": minimal_configuration(),
                "OperatorRole": OPERATOR_ROLE,
            }),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "case {row:?}: creating {name:?} must succeed, got {} with {:?}",
            created.status, created.body
        );
        assert_eq!(
            text(&created.body, "/State"),
            "PENDING",
            "case {row:?}: the create carries the transient state itself, got {:?}",
            at(&created.body, "/State")
        );
        let id = text(&created.body, "/Id");
        let arn = text(&created.body, "/Arn");
        let identifier = match form {
            "name" => name.to_string(),
            "id" => id.clone(),
            _ => arn.clone(),
        };

        // The create left the provisioning owed on the record for a window that outlives it.
        assert_provisioning_outlives_the_create(&engine, row, name);

        // Half 1, with the provisioning the clock owes held open for exactly these calls.
        reschedule(&engine, name, row, SystemTime::now() + NOT_YET_DUE);

        // The read a client takes while the provisioning is still owed: the window is open
        // to it.
        let immediately = get(&router, &identifier).await;
        assert_eq!(
            text(&immediately.body, "/State"),
            "PENDING",
            "case {row:?}: the read taken while the create's provisioning is still owed \
             reports it, got {:?}",
            at(&immediately.body, "/State")
        );

        // The update refusal names the connector by the Id the SERVICE assigned it,
        // whichever form the request addressed, and the state spelled as a word.
        let refused_update = update(
            &router,
            &identifier,
            json!({ "Configuration": asked_configuration() }),
        )
        .await;
        assert_conflict(
            row,
            &refused_update,
            &format!(
                "Network connector {id} is in state Pending and cannot be updated. Only ACTIVE \
                 connectors can be updated."
            ),
        );
        assert_untouched(&router, row, &identifier).await;

        // The delete refusal names the state in its wire spelling and nothing else.
        let refused_delete = delete(&router, &identifier).await;
        assert_conflict(
            row,
            &refused_delete,
            "Network connector is in PENDING state and cannot be deleted",
        );
        assert_untouched(&router, row, &identifier).await;

        // Half 2 of the rule, from the instant the provisioning falls due: the window closes
        // on its own, so the documented poll converges — looking for the CONDITION, so it
        // holds whether the instant is reached at its first look or a later one — and the very
        // same calls are served.
        reschedule(&engine, name, row, SystemTime::now() - ALREADY_DUE);
        provisioned(&router, &identifier).await;
        let accepted_update = update(
            &router,
            &identifier,
            json!({ "Configuration": asked_configuration() }),
        )
        .await;
        assert_eq!(
            accepted_update.status, 202,
            "case {row:?}: the settled connector accepts the update it refused, got {} with {:?}",
            accepted_update.status, accepted_update.body
        );
        let settled = update_settled(&router, &identifier).await;
        assert_eq!(
            at(
                &settled.body,
                "/Configuration/VpcEgressConfiguration/SubnetIds"
            ),
            json!(["subnet-0fedcba9876543210"]),
            "case {row:?}: the accepted update is what the settled connector reports, got {:?}",
            at(
                &settled.body,
                "/Configuration/VpcEgressConfiguration/SubnetIds"
            )
        );
        let accepted_delete = delete(&router, &identifier).await;
        assert_eq!(
            accepted_delete.status, 202,
            "case {row:?}: the settled connector accepts the delete it refused, got {} with {:?}",
            accepted_delete.status, accepted_delete.body
        );
        assert_eq!(
            text(&accepted_delete.body, "/State"),
            "DELETING",
            "case {row:?}: the accepted delete carries the transient state itself, got {:?}",
            at(&accepted_delete.body, "/State")
        );
    }
}
