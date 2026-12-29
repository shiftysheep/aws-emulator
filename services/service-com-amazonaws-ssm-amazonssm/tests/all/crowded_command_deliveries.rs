// SPDX-License-Identifier: CC0-1.0

//! A command DELIVERED while the endpoint holds many invocations nothing can deliver.
//!
//! RULE under test: **a command accepted for a node whose guest is up is delivered and reaches a
//! terminal status however many invocations this endpoint holds that nothing can deliver — the
//! ceiling on what ONE read performs is spent on the deliveries it CAN perform, never on a
//! prefix of the ones waiting for a guest that is not up.** An agent takes its command once the
//! guest it is in is up, so an invocation whose node has no guest to run in is waiting for that
//! guest and for nothing a read could do; one whose node HAS a guest is waiting only for the
//! read.
//!
//! Why it matters beyond one command: an endpoint lives for as long as the process does and
//! keeps a command's history for thirty days, so the invocations waiting for a guest only
//! accumulate. An emulator that spends each read's ceiling on them leaves every command sent
//! afterwards `Pending` for ever — the status a client cannot tell from a node that never
//! answered.
//!
//! Every case goes through the front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, with the one instance launched over EC2's
//! `ec2Query` wire. The nodes that can take nothing are seeded through the engine
//! ([`crate::custom_inventory::register`]) because no call of this service registers one, and
//! this emulator holds no machine for them — which is exactly what makes their deliveries
//! undeliverable.
//!
//! The one thing else reached through the engine is the count of delivery tasks this process
//! already has parked: a send arms a task for the delivery it leaves owed, and this suite is
//! about the OTHER half — the read — so the places those tasks take are filled first, which is
//! the state a long-lived process reaches on its own.
//!
//! Nothing here waits for a span: the invocation is read AGAIN until it reports a terminal
//! status or the shared deadline passes.

use serde_json::json;

use service_com_amazonaws_ssm_amazonssm::state::command_deliveries::MAX_ARMED_DELIVERY_TASKS;

use crate::custom_inventory::register;
use crate::ec2_instance_managed_nodes::{Emulator, REGION};
use crate::run_command_in_the_guest::{finished, node, send};

/// How many nodes this endpoint holds that no machine answers for. Well past the ceiling one
/// read performs
/// (`service_com_amazonaws_ssm_amazonssm::state::commands::MAX_GUEST_DELIVERIES_PER_SEND`), so a
/// read that spent its ceiling on a prefix of them would reach the node below not at all.
const UNDELIVERABLE_NODES: usize = 500;

/// Fill every place this process gives a parked delivery task, so the send below arms none and
/// the invocation is left to the READ — the half this suite is about.
fn park_every_delivery_task(emulator: &Emulator) {
    let state = emulator.ssm_state();
    let mut store = state.lock();
    store.armed_delivery_tasks = MAX_ARMED_DELIVERY_TASKS;
}

/// RULE: the command sent to the node whose guest is up runs, whatever the endpoint holds
/// beside it.
#[tokio::test]
async fn a_delivery_is_performed_however_many_undeliverable_ones_are_held() {
    let case = "an endpoint holding many invocations nothing can deliver";
    let emulator = Emulator::new();
    // The one node with a machine behind it: launched, so its guest comes up on the owning
    // service's own clock.
    let instance = node(&emulator, case, "crowded-delivery-role").await;

    // ... and the nodes this endpoint holds that no machine answers for. A send to each leaves
    // an invocation waiting for a guest that will never come up.
    for ordinal in 0..UNDELIVERABLE_NODES {
        let waiting = format!("i-{ordinal:017x}");
        register(emulator.engine(), REGION, &waiting);
        let (status, answered) = emulator
            .ssm(
                REGION,
                "SendCommand",
                &json!({
                    "DocumentName": "AWS-RunShellScript",
                    "InstanceIds": [waiting],
                    "Parameters": {"commands": ["echo waiting"]},
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the send to {waiting} must be served, got {status}: {answered}"
        );
    }

    park_every_delivery_task(&emulator);

    let command = send(&emulator, case, &instance, &["echo delivered"]).await;
    let invocation = finished(&emulator, case, &command, &instance).await;
    assert_eq!(
        invocation["Status"].as_str(),
        Some("Success"),
        "case {case:?}: expected the invocation to have run, got {invocation}"
    );
    assert_eq!(
        invocation["StandardOutputContent"].as_str(),
        Some("delivered\n"),
        "case {case:?}: expected what the script wrote, got {invocation}"
    );

    // ... and the invocations nothing can deliver are still waiting for their guests: nothing
    // was invented for them.
    let (status, waiting) = emulator
        .ssm(
            REGION,
            "GetCommandInvocation",
            &json!({"CommandId": command, "InstanceId": format!("i-{:017x}", 0)}),
        )
        .await;
    assert_eq!(
        (status, waiting["__type"].as_str()),
        (400, Some("InvocationDoesNotExist")),
        "case {case:?}: the pair names no invocation of this command, got {status}: {waiting}"
    );
    let state = emulator.ssm_state();
    let held = state.lock();
    let still_waiting = held
        .commands
        .values()
        .filter(|command| {
            command
                .invocations
                .values()
                .any(|invocation| invocation.awaiting.is_some())
        })
        .count();
    assert_eq!(
        still_waiting, UNDELIVERABLE_NODES,
        "case {case:?}: expected every undeliverable invocation to be waiting still, got \
         {still_waiting}"
    );
}
