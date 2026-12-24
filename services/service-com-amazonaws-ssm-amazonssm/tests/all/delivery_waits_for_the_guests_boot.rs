// SPDX-License-Identifier: CC0-1.0

//! The DELIVERY a send leaves owed to a node whose guest has not come up, and WHEN the agent in
//! that guest takes it.
//!
//! RULE under test: a command addressed to a node whose operating system has not come up yet is
//! taken by the agent in that guest WHEN THAT GUEST COMES UP — at the instant the service that
//! owns the machine owes its boot, however long after the send that is, and whatever span the
//! invocation's own move off `Pending` is owed in — so a client that watches only where the
//! output is delivered reads what the script wrote without calling Systems Manager again. "The
//! command hasn't been sent to the managed node" (`CommandInvocation$StatusDetails`) is the
//! status such a send answers with, and the agent asks for the command once it is running, so
//! the guest's own boot is what the delivery waits for.
//!
//! The rows differ along what the rule generalises over: HOW LONG the guest takes to come up,
//! relative to the span the invocation's move off `Pending` is owed in — well inside it, about
//! it, and several times past it. The span is not a bound on the delivery, so a guest that comes
//! up long after it still has the command taken.
//!
//! Nothing here waits a fixed time: the guest's boot is a STORED due instant of the service that
//! owns the machine (`Emulator::guest_not_up_for`), and each row LOOKS AGAIN at the log group
//! until the output is there or [`DEADLINE`] passes. No assertion is made about elapsed time.
//!
//! From the send on, the only calls a row makes are reads of CloudWatch Logs: nothing of Systems
//! Manager is called, so a delivery a read of the command might have settled cannot be what puts
//! the output there.

use std::time::{Duration, Instant};

use serde_json::json;

use service_com_amazonaws_ssm_amazonssm::state::commands::INVOCATION_COMPLETES_AFTER;

use super::ec2_instance_managed_nodes::{
    Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_cloud_watch_output::{events, stream_name};

/// The document a Linux node runs a shell script with.
const RUN_SHELL_SCRIPT: &str = "AWS-RunShellScript";

/// How long a row is given for the output to reach the log group. Generous on purpose: the
/// guest's boot and the invocation's own move are stored due instants and nothing sleeps for
/// them, so all this bound is for is that a delivery that never happens fails instead of
/// hanging.
const DEADLINE: Duration = Duration::from_secs(120);

/// How often a row looks again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// What the script writes, which is what the log stream has to hold.
const WROTE: &str = "delivered-when-the-guest-came-up";

/// One row: how long the node's guest stays down after the send reaches it.
struct Row {
    case: &'static str,
    /// The span the guest's first boot is owed at, as a multiple of the span the invocation's
    /// own move off `Pending` is owed in — which is the axis the rule generalises over.
    guest_comes_up_in: Duration,
    /// The log group this row's send streams its output into.
    group: &'static str,
    /// The role its node runs as.
    role: &'static str,
}

/// RULE: the agent takes a command when its guest comes up, whenever that is — so the output of
/// a script sent to a node whose machine is still coming up reaches the log group the send named
/// for a guest that comes up well inside the invocation's own span, about it, and several times
/// past it alike.
#[tokio::test]
async fn a_command_is_taken_when_the_guests_own_boot_comes_due() {
    let span = INVOCATION_COMPLETES_AFTER;
    let rows = [
        Row {
            case: "a guest that comes up well inside the invocation's own span",
            guest_comes_up_in: span / 4,
            group: "delivery-inside-the-span",
            role: "delivery-inside-role",
        },
        Row {
            case: "a guest that comes up about when that span is out",
            guest_comes_up_in: span,
            group: "delivery-at-the-span",
            role: "delivery-at-role",
        },
        Row {
            case: "a guest that comes up three times that span later",
            guest_comes_up_in: span * 3,
            group: "delivery-past-the-span",
            role: "delivery-past-role",
        },
        Row {
            case: "a guest that comes up six times that span later",
            guest_comes_up_in: span * 6,
            group: "delivery-well-past-the-span",
            role: "delivery-well-past-role",
        },
    ];

    for row in rows {
        let Row {
            case,
            guest_comes_up_in,
            group,
            role,
        } = row;
        let emulator = Emulator::new();
        let image = emulator.image(case, AL2023_NAME_PATTERN).await;
        let profile = emulator
            .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
            .await;
        let instance = emulator.launch(case, &image, Some(&profile)).await;
        // The machine is up for Systems Manager — a node is reported from its launch, because
        // the agent is part of the machine — while its operating system is still coming up on
        // the owning service's own clock, which is the position a client that sends as soon as
        // the node is reported is in.
        emulator.guest_not_up_for(&instance, guest_comes_up_in);
        let reported = emulator.nodes(case, REGION).await;
        assert!(
            reported.contains_key(&instance),
            "case {case:?}: the launched instance must be reported as a managed node at once, \
             got {:?}",
            reported.keys().collect::<Vec<_>>()
        );

        let (status, answered) = emulator
            .ssm(
                REGION,
                "SendCommand",
                &json!({
                    "DocumentName": RUN_SHELL_SCRIPT,
                    "InstanceIds": [instance],
                    "Parameters": {"commands": [format!("echo {WROTE}")]},
                    "CloudWatchOutputConfig": {
                        "CloudWatchOutputEnabled": true,
                        "CloudWatchLogGroupName": group,
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the send must be served, got {status}: {answered}"
        );
        // "Pending: The command hasn't been sent to the managed node" is what such a send
        // answers with: the delivery is owed, and nothing has run.
        assert_eq!(
            answered["Command"]["Status"].as_str(),
            Some("Pending"),
            "case {case:?}: a send to a node whose guest is still coming up answers Pending, got \
             {answered}"
        );
        let command_id = answered["Command"]["CommandId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the send must mint a command id: {answered}"))
            .to_string();

        let stream = stream_name(&command_id, &instance, "stdout");
        let held = output_when_delivered(&emulator, group, &stream, case).await;
        assert_eq!(
            held,
            vec![WROTE.to_string()],
            "case {case:?}: expected the guest's own output in {stream:?} of {group:?}, got \
             {held:?}"
        );
    }
}

/// Look again at `stream` of `group` until it holds what the guest wrote, and answer it.
///
/// The ONLY calls this makes are reads of CloudWatch Logs: a row's delivery is the clock's to
/// make, so nothing of Systems Manager is asked in between.
async fn output_when_delivered(
    emulator: &Emulator,
    group: &str,
    stream: &str,
    case: &str,
) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let held = events(emulator, group, stream).await;
        if !held.is_empty() {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stream:?} of {group:?} to hold what the guest wrote, it \
             holds nothing"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
