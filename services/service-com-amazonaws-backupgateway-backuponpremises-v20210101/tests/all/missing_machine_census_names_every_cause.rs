// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about the `## Errors` census of every operation that can answer the
//! missing-virtual-machine refusal.
//!
//! The rule under test: a census entry is the operation's own contract for the shape it
//! names, so the conditions it enumerates have to be the conditions THAT handler really
//! decides. Where a handler resolves the resource through a lookup the CLOCK gates, the
//! refusal is a fact of the store AND the clock: it is answered for a record the store DOES
//! hold whose publication has not fallen due yet, exactly as it is for an ARN the store holds
//! nothing under. An entry that enumerates only the store-holds-nothing causes tells a reader
//! that a stored record — one a listing or a sibling read could hand out — implies a success
//! here, which is the very case the service refuses.
//!
//! In this service the clock-gated lookup is the virtual-machine one
//! (`state::virtual_machine_as_of`), reached by the read of a single machine and by the
//! tagging operations' one ARN member, so the class the rule spans is every operation whose
//! handler can answer `VirtualMachineNotFound`. That set is derived from the crate's own
//! sources rather than listed by hand, so an operation that starts resolving a machine fails
//! here until its own census states the cause.
//!
//! The first test holds each of those censuses against the clock-gated cause. The second
//! drives EVERY cause of the refusal over the wire, through each of those operations: an ARN
//! no inventory ever reported a machine under, a machine whose hypervisor is gone, and a
//! machine the store still holds whose discovering metadata sync has not fallen due — against
//! the control of a machine the sync has reported, which the same operations answer 200 for.
//! So the census is held against what the handler answers, and not only against what it says.
//!
//! Every wire case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`
//! — the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour. Nothing
//! here waits for a clock: the instant a machine is reported from is the one the store was
//! handed when the machine was recorded, so no case depends on how fast the host runs.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{service_state, MissingResource, VIRTUAL_MACHINE_NOT_FOUND};

use crate::census_names_the_code_each_answer_carries::{handler_code, kinds_the_handler_can_miss};
use crate::error_census_states_what_the_handler_answers::{census_entry_for, operation_sources};
use crate::gateway_lifecycle::{build_engine, build_router, call, Reply, REGION};
use crate::hypervisor_property_mappings::import;
use crate::taggable_resolution_is_one_path::record_machine;

/// Far enough ahead that a machine dated by it is reported by nothing this test does,
/// however long the test takes.
const AN_HOUR: Duration = Duration::from_secs(3600);

/// The shape every cause below is refused with.
const SHAPE: &str = "ResourceNotFoundException";

/// What a census entry has to state for the clock-gated cause: the predicate the lookup is
/// gated by, named as the crate names it, and the condition in words — the crate's own
/// phrasing for a record whose publication the clock has not reached
/// (`src/state.rs`, [`backup_gateway::state::StoredVirtualMachine::discovered_as_of`]).
const STATES_THE_CLOCK_GATE: &[&str] = &["discovered_as_of", "not fallen due"];

/// The operation a handler serves, read off the handler's own `NAME` rather than guessed
/// from its file name.
fn operation_name(code: &str, source: &str) -> String {
    code.split("const NAME: &'static str = \"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| {
            panic!("case {source:?}: the handler must name the operation it serves")
        })
        .to_string()
}

/// Every operation of this service whose handler can answer the missing-VIRTUAL-MACHINE
/// refusal, as its own source says: the one that names the kind outright and the ones whose
/// single ARN member accepts any kind this service holds. Each row is the operation as
/// `X-Amz-Target` names it, beside the file its census lives in.
fn operations_that_can_miss_a_machine() -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for source in operation_sources() {
        let code = handler_code(&source);
        if kinds_the_handler_can_miss(&code).contains(&VIRTUAL_MACHINE_NOT_FOUND) {
            rows.push((operation_name(&code, &source), source));
        }
    }
    assert!(
        rows.len() > 1,
        "case the operations directory: several operations of this service resolve a virtual \
         machine, derived {rows:?}"
    );
    rows
}

/// The request that names `arn` to `operation`, every other member inside its modelled
/// constraints so the handler — and not the boundary validator — is what answers.
fn request_naming(operation: &str, arn: &str) -> Value {
    match operation {
        "GetVirtualMachine" | "ListTagsForResource" => json!({ "ResourceArn": arn }),
        "TagResource" => json!({
            "ResourceARN": arn,
            "Tags": [{ "Key": "env", "Value": "census" }],
        }),
        "UntagResource" => json!({ "ResourceARN": arn, "TagKeys": ["env"] }),
        other => panic!(
            "case {other:?}: this suite must know how to name a virtual machine to every \
             operation that can miss one"
        ),
    }
}

async fn call_naming(router: &MultiServiceRouter, operation: &str, arn: &str) -> Reply {
    call(router, operation, &request_naming(operation, arn)).await
}

/// Whether the STORE holds a record under `arn` at all, whatever the clock has reached.
fn store_holds(engine: &Arc<engine::InMemoryEngine>, arn: &str) -> bool {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let store = state.lock();
    store.virtual_machine(arn).is_some()
}

/// Whether a read AT `now` resolves `arn` to a machine — the lookup the refused operations
/// ask, asked here at an instant this test chooses.
fn resolves_at(engine: &Arc<engine::InMemoryEngine>, arn: &str, now: SystemTime) -> bool {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let store = state.lock();
    store.virtual_machine_as_of(arn, now).is_some()
}

/// One cause of the refusal: an ARN this service reports no machine under, and whether the
/// store still holds a record under it while the refusal is answered.
#[derive(Debug)]
struct Cause {
    case: &'static str,
    arn: String,
    stored: bool,
}

/// RULE: every operation that can answer the missing-machine refusal states the clock-gated
/// cause in its own census entry for the shape — the predicate the lookup is gated by and the
/// condition it decides — so no reader concludes that a record the store holds is a success.
///
/// The span is derived from the sources: every operation whose handler can miss a virtual
/// machine.
#[test]
fn every_census_states_the_clock_gated_cause_of_the_refusal() {
    for (operation, source) in operations_that_can_miss_a_machine() {
        let entry = census_entry_for(&source, SHAPE);
        for stated in STATES_THE_CLOCK_GATE {
            assert!(
                entry.contains(stated),
                "case {operation} / {source}: this handler refuses a machine the store holds \
                 whose discovering sync has not fallen due, so its {SHAPE} entry must state \
                 that cause ({stated:?}), got {entry:?}"
            );
        }
    }
}

/// RULE, over the wire: every cause the census enumerates is answered the one way this
/// service refuses a machine it reports none under — the same status, shape, `ErrorCode` and
/// sentence — including the cause the store holds a record for, while a machine the
/// discovering sync HAS reported is answered 200 by the same operations.
///
/// The rows span the class the rule generalises over: the ways an ARN comes to name no
/// machine this service reports (never reported, its hypervisor deleted, not yet published),
/// crossed with every operation that resolves a machine.
#[tokio::test]
async fn every_cause_is_refused_alike_and_a_reported_machine_is_not() {
    let engine = build_engine();
    let router = build_router(&engine);
    let operations = operations_that_can_miss_a_machine();

    let hypervisor = import(&router, "hv-machine-census", "192.0.2.50").await;

    // A machine of a hypervisor that is then DELETED: the inventory goes with the record, so
    // the ARN a listing handed out names nothing afterwards.
    let doomed = import(&router, "hv-machine-census-gone", "192.0.2.51").await;
    let orphan = record_machine(&engine, &doomed, "vm-census-orphan", SystemTime::now());
    let deleted = call(
        &router,
        "DeleteHypervisor",
        &json!({ "HypervisorArn": doomed }),
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "the fixture's hypervisor must be deleted, got {} {:?}",
        deleted.status, deleted.body
    );

    // A machine the store HOLDS whose discovering sync has not fallen due.
    let publishes_at = SystemTime::now() + AN_HOUR;
    let pending = record_machine(&engine, &hypervisor, "vm-census-pending", publishes_at);

    // The control: a machine the discovering sync has reported, so every operation resolves
    // it. Nothing waits for that — the instant it is reported from is the one the store was
    // handed.
    let reported = record_machine(&engine, &hypervisor, "vm-census-reported", SystemTime::now());

    let causes = [
        Cause {
            case: "an id no inventory ever reported a machine under",
            arn: format!(
                "arn:aws:backup-gateway:{REGION}:{}:vm/vm-0000000000000777",
                engine::EMULATOR_ACCOUNT_ID
            ),
            stored: false,
        },
        Cause {
            case: "a machine whose hypervisor is gone",
            arn: orphan,
            stored: false,
        },
        Cause {
            case: "a machine the store holds whose discovering sync has not fallen due",
            arn: pending.clone(),
            stored: true,
        },
    ];

    for cause in &causes {
        assert_eq!(
            store_holds(&engine, &cause.arn),
            cause.stored,
            "case {:?}: the store must {} a record under this ARN while it is refused",
            cause.case,
            if cause.stored { "hold" } else { "hold no" }
        );

        for (operation, _) in &operations {
            let reply = call_naming(&router, operation, &cause.arn).await;
            assert_eq!(
                (
                    reply.status,
                    reply.code.as_deref(),
                    reply.str_at("/ErrorCode"),
                    reply.str_at("/Message"),
                ),
                (
                    MissingResource::VirtualMachine.status(),
                    Some(SHAPE),
                    Some(MissingResource::VirtualMachine.error_code()),
                    Some(MissingResource::VirtualMachine.message()),
                ),
                "case {:?} / {operation}: this ARN names no machine this service reports, so \
                 it must take the one missing-machine refusal, got {} {:?}",
                cause.case,
                reply.status,
                reply.body
            );
        }
    }

    // The record the wire refused is the very record a read AT its publication instant
    // resolves: the refusal was the CLOCK's, not a missing record's.
    assert!(
        resolves_at(&engine, &pending, publishes_at),
        "case the pending machine: the store must resolve the refused ARN from the instant \
         its discovering sync reports it"
    );

    for (operation, _) in &operations {
        let reply = call_naming(&router, operation, &reported).await;
        assert_eq!(
            reply.status,
            200,
            "case a machine the discovering sync has reported / {operation}: the same ARN \
             form must be answered, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}
