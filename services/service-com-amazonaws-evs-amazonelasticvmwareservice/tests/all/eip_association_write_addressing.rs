// SPDX-License-Identifier: CC0-1.0

//! The record an accepted `AssociateEipToVlan` WRITES the association into is the one the
//! service's addressing rule resolves — and a request that addresses no record writes
//! nothing anywhere.
//!
//! The rule under test: a request that acts on an Amazon EVS environment resolves — for
//! its pre-checks AND for the write it then applies — only a record this service holds at
//! the endpoint of the Region the request was signed for whose `EnvironmentState` has not
//! reached `DELETED` ("The resource might not be specified correctly, or it may have a
//! `state` of `DELETED`", `ResourceNotFoundException` doc,
//! `smithy_query(query="shape",shape="ResourceNotFoundException")`). Every other record is
//! addressed by no request: the call answers its refusal and NOTHING is written — not to
//! the environment, not to its public HCX VLAN, and not to the Elastic IP allocation of
//! the account's own Amazon EC2 store, which an accepted association consumes.
//!
//! `tests/all/environment_addressing_rule.rs` pins the refusal every operation under this
//! rule answers; this suite pins the other half of it for the Elastic IP write path — that
//! the stored record is left exactly as it stood, and that an accepted call really does
//! land on the record the rule resolved.
//!
//! What it does NOT do, stated so a later reader does not assume otherwise: it cannot tell the
//! handler's two lookups apart. The store's guard is held without interruption between the
//! pre-check that resolves the environment and the lookup the association is written through,
//! so a record this rule excludes is already refused by the first of them and no row here can
//! fail on the second alone. The rows pin the RULE, over the whole state and Region axis it is
//! stated over; that both lookups reach it is read from the handler.
//!
//! The rows span the whole axis the rule is stated over: every value of
//! `EnvironmentState` (`smithy_query(query="shape",shape="EnvironmentState")`) the stored
//! record can be in, and the Region the request is signed for. `DELETING` is addressable
//! under this rule and refused by a rule of its own — an environment whose deletion has
//! been accepted has no VLAN subnet left to associate an address into — so it is a row
//! that is refused with its own error class and still writes nothing.

use serde_json::{json, Value};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_com_amazonaws_evs_amazonelasticvmwareservice as evs;

use crate::environment_addressing_rule::error_code;
use crate::environment_lifecycle::{call_in_region, emulator, error_type, Emulator, REGION};
use crate::hcx_eip_associations::{create_public_hcx, register_elastic_ip};
use crate::list_while_initializing::force_state;

/// A Region other than [`REGION`], so a request signed for it reaches another endpoint of
/// this service and resolves no record this one holds.
const OTHER_REGION: &str = "eu-central-1";

/// The `EnvironmentState` value the model declares that this crate keeps no constant for
/// (`smithy_query(query="shape",shape="EnvironmentState")`).
const STATE_CREATE_FAILED: &str = "CREATE_FAILED";

/// Every value of `EnvironmentState`
/// (`smithy_query(query="shape",shape="EnvironmentState")`), so the state axis of the
/// table below spans the modelled enum rather than the states one lifecycle happens to
/// pass through.
const ENVIRONMENT_STATES: &[&str] = &[
    evs::state::STATE_CREATING,
    evs::state::STATE_CREATED,
    evs::state::STATE_DELETING,
    evs::state::STATE_DELETED,
    STATE_CREATE_FAILED,
];

/// What one row expects of the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The association is accepted and written to the addressed record.
    Served,
    /// The request addresses no record, so it is refused as not found and writes nothing.
    NotFound,
    /// The record is addressable but its deletion has been accepted, so the request is
    /// refused with the operation's `ValidationException` and writes nothing.
    RefusedWhileDeleting,
}

/// One row: the case, the state the stored record is forced into, the Region the request
/// is signed for, and what the call answers.
struct Row {
    case: String,
    state: &'static str,
    signed_for: &'static str,
    expected: Expected,
}

/// Everything about one stored environment an accepted association changes, read straight
/// out of this service's own store — which is the only way to see a record that has
/// reached `DELETED`, since no reader of this service reports one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    /// The `EnvironmentState` the record stands in.
    state: String,
    /// The environment's own stamp, which a change to one of its children re-stamps.
    modified_at_ms: i64,
    /// The public HCX VLAN's stamp, which an added association re-stamps.
    vlan_modified_at_ms: i64,
    /// Every association the VLAN carries, as `(allocationId, associationId)`.
    associations: Vec<(Option<String>, Option<String>)>,
}

/// How far back [`backdate_stamps`] pulls a record's stamps: far enough that a re-stamp the
/// call makes is strictly later whatever the clock's millisecond resolution rounds to.
const BACKDATE_MS: i64 = 5_000;

/// Pull `environment_id`'s own stamp and its VLANs' back by [`BACKDATE_MS`], so a row that is
/// SERVED can assert the change re-stamped the records rather than only that it did not pull
/// them backwards.
fn backdate_stamps(router: &Emulator, environment_id: &str) {
    let store = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let mut store = store.lock();
    let environment = store
        .environments
        .get_mut(environment_id)
        .unwrap_or_else(|| panic!("the store holds environment {environment_id}"));
    let backdated = evs::state::now_ms() - BACKDATE_MS;
    environment.modified_at_ms = backdated;
    for vlan in &mut environment.vlans {
        vlan.modified_at_ms = backdated;
    }
}

/// Read [`Record`] for `environment_id`.
fn record(router: &Emulator, environment_id: &str) -> Record {
    let store = evs::state::service_state(&*router.engine)
        .expect("the in-memory engine carries this service's store");
    let store = store.lock();
    let environment = store
        .environments
        .get(environment_id)
        .unwrap_or_else(|| panic!("the store holds environment {environment_id}"));
    let vlan = environment
        .vlans
        .iter()
        .find(|vlan| vlan.function_name == evs::state::HCX_FUNCTION)
        .unwrap_or_else(|| {
            panic!(
                "environment {environment_id} has a {} VLAN",
                evs::state::HCX_FUNCTION
            )
        });
    Record {
        state: environment.state.clone(),
        modified_at_ms: environment.modified_at_ms,
        vlan_modified_at_ms: vlan.modified_at_ms,
        associations: vlan
            .eip_associations
            .iter()
            .map(|association| {
                (
                    association.allocation_id.clone(),
                    association.association_id.clone(),
                )
            })
            .collect(),
    }
}

/// What the account's own Amazon EC2 store holds for `allocation_id`: whether it holds the
/// allocation at all, and the association its `Address` record carries — what an accepted
/// association consumes.
fn ec2_allocation(router: &Emulator, allocation_id: &str) -> (bool, Option<String>) {
    let store = ec2::state::service_state(&*router.engine)
        .expect("the in-memory engine carries the account's EC2 store");
    let store = store.lock();
    match store.addresses.get(allocation_id) {
        Some(address) => (true, address.association_id.clone()),
        None => (false, None),
    }
}

/// The `(allocationId, associationId)` pairs a response's `vlan` reports, in reported
/// order.
fn reported_associations(body: &Value) -> Vec<(Option<String>, Option<String>)> {
    body["vlan"]["eipAssociations"]
        .as_array()
        .map(|associations| {
            associations
                .iter()
                .map(|association| {
                    (
                        association["allocationId"].as_str().map(str::to_string),
                        association["associationId"].as_str().map(str::to_string),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn an_association_is_written_only_to_the_record_the_request_addresses() {
    let router = emulator();

    // Every state the record is addressable in is a row that is SERVED, so the rows differ
    // along the whole modelled state axis and not only along the one value that refuses.
    let mut rows: Vec<Row> = ENVIRONMENT_STATES
        .iter()
        .map(|&state| Row {
            case: format!("state {state}"),
            state,
            signed_for: REGION,
            expected: if state == evs::state::STATE_DELETED {
                Expected::NotFound
            } else if state == evs::state::STATE_DELETING {
                Expected::RefusedWhileDeleting
            } else {
                Expected::Served
            },
        })
        .collect();
    // The other half of the rule: a record held at the endpoint of ANOTHER Region is
    // addressed by this request no more than a finished one is, whatever state it stands
    // in.
    rows.push(Row {
        case: format!(
            "state {} at another Region's endpoint",
            evs::state::STATE_CREATED
        ),
        state: evs::state::STATE_CREATED,
        signed_for: OTHER_REGION,
        expected: Expected::NotFound,
    });

    for (index, row) in rows.iter().enumerate() {
        let Row {
            case,
            state,
            signed_for,
            expected,
        } = row;
        // One environment per row, each with an allocation its VLAN already carries and a
        // free one for this row's associate: one Elastic IP address carries one
        // association at a time, so no two rows may name the same allocation.
        let environment = create_public_hcx(&router, &format!("eip-write-{index}")).await;
        let held = format!("eipalloc-{index:02}held");
        let free = format!("eipalloc-{index:02}free");
        register_elastic_ip(&router.engine, &held, Some("198.51.100.10"));
        register_elastic_ip(&router.engine, &free, Some("198.51.100.11"));
        let (status, body) = call_in_region(
            &router,
            REGION,
            "AssociateEipToVlan",
            &json!({
                "environmentId": environment,
                "vlanName": "hcx",
                "allocationId": held,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the fixture association expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );

        force_state(&router, &environment, state);
        backdate_stamps(&router, &environment);
        let before = record(&router, &environment);
        let ec2_free_before = ec2_allocation(&router, &free);
        let ec2_held_before = ec2_allocation(&router, &held);

        let (status, body) = call_in_region(
            &router,
            signed_for,
            "AssociateEipToVlan",
            &json!({
                "environmentId": environment,
                "vlanName": "hcx",
                "allocationId": free,
            }),
        )
        .await;
        let after = record(&router, &environment);

        match expected {
            Expected::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: an addressable record expected HTTP 200, got {status} ({}) \
                     {body}",
                    error_type(&body)
                );
                // The write landed on the record the rule resolved: the association is on
                // that record's stored VLAN, not only in the response.
                let stored: Vec<Option<String>> = after
                    .associations
                    .iter()
                    .map(|(allocation, _)| allocation.clone())
                    .collect();
                assert_eq!(
                    stored,
                    vec![Some(held.clone()), Some(free.clone())],
                    "case {case:?}: expected the stored VLAN to carry both allocations, got \
                     {stored:?}"
                );
                assert_eq!(
                    reported_associations(&body),
                    after.associations,
                    "case {case:?}: expected the response to report the stored associations, \
                     got {body}"
                );
                assert!(
                    after.vlan_modified_at_ms > before.vlan_modified_at_ms
                        && after.modified_at_ms > before.modified_at_ms,
                    "case {case:?}: expected the change to re-stamp the records, got vlan {} \
                     and environment {}",
                    after.vlan_modified_at_ms,
                    after.modified_at_ms
                );
                // And it consumed the account's allocation, which is what an `eipassoc-`
                // id names.
                let (held_by_account, association) = ec2_allocation(&router, &free);
                assert!(
                    held_by_account && association.is_some(),
                    "case {case:?}: expected the accepted association on the account's \
                     allocation, got held={held_by_account} association={association:?}"
                );
            }
            Expected::NotFound | Expected::RefusedWhileDeleting => {
                // Every modelled CLIENT error of this awsJson1_0 service goes on the wire
                // as a 400 (`tests/all/error_wire_status.rs` owns that rule).
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} {body}"
                );
                let wanted = match expected {
                    Expected::NotFound => "ResourceNotFoundException",
                    _ => "ValidationException",
                };
                assert_eq!(
                    error_code(&body),
                    wanted,
                    "case {case:?}: expected a {wanted}, got {} in {body}",
                    error_type(&body)
                );
                // NOTHING was written: the stored record stands exactly as it did, down to
                // its stamps and the associations its VLAN carries.
                assert_eq!(
                    after, before,
                    "case {case:?}: a refused associate must leave the stored record as it \
                     stood, got {after:?}"
                );
                assert_eq!(
                    ec2_allocation(&router, &free),
                    ec2_free_before,
                    "case {case:?}: a refused associate must leave the account's allocation \
                     unconsumed, got {:?}",
                    ec2_allocation(&router, &free)
                );
                assert_eq!(
                    ec2_allocation(&router, &held),
                    ec2_held_before,
                    "case {case:?}: a refused associate must leave the allocation the VLAN \
                     already carries as it was, got {:?}",
                    ec2_allocation(&router, &held)
                );
            }
        }
    }
}
