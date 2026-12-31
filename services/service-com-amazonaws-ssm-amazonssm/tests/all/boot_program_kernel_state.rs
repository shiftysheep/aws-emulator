// SPDX-License-Identifier: CC0-1.0

//! What the BOOT PROGRAM of a machine leaves its kernel holding, read back by a command sent to
//! that machine afterwards — driven end to end with Systems Manager, Amazon EC2 and IAM on one
//! engine.
//!
//! RULE under test: **the kernel a machine's own boot program configured is the kernel every
//! later program of that boot reads** — so an instance whose user data turns IPv4 forwarding on
//! and configures an address on its loopback (the two lines every documented procedure for an
//! instance that forwards opens with) is a machine whose `sysctl` and whose `ip addr show`
//! report exactly that, however the command that reads them arrives. A machine that reports the
//! kernel's own starting values instead leaves every in-guest verification of a forwarding
//! appliance proving nothing: the script armed a machine, and the reader is told it is not armed.
//!
//! The rows differ along the FORM the launch carries that program in: the shell script a
//! `#!`-line names, and the `runcmd` module of a cloud-config document.
//!
//! Every call goes through the front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, with the instance launched over EC2's
//! `ec2Query` wire and its role and instance profile created over IAM's `awsQuery` wire.

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The address each row's boot program configures on the machine's loopback: one of the range
/// reserved for documentation (RFC 5737, TEST-NET-1), so it names no machine of the account.
const VIRTUAL_ADDRESS: &str = "192.0.2.10";

/// The script the READ sends: it reports what the kernel holds as one JSON object, which is how
/// a client that probes a machine through Run Command reads an answer out of it.
const READ: &[&str] = &[
    "set -eu",
    "LO=$(ip -o -4 addr show dev lo | awk '{print $4}' | tr '\\n' ' ')",
    "FORWARD=$(sysctl -n net.ipv4.ip_forward)",
    "PUBLISHED=$(cat /proc/sys/net/ipv4/ip_forward)",
    "echo \"{\\\"lo\\\": \\\"$LO\\\", \\\"forward\\\": \\\"$FORWARD\\\", \\\"published\\\": \
     \\\"$PUBLISHED\\\"}\"",
];

/// Launch an instance carrying `user_data` that becomes a managed node, and answer its id.
async fn node(emulator: &Emulator, case: &str, role: &str, user_data: &str) -> String {
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let instance = emulator
        .launch_with_user_data(case, &image, Some(&profile), Some(user_data))
        .await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );
    instance
}

/// RULE: a command sent to the machine reads the kernel its own boot program configured.
#[tokio::test]
async fn a_command_reads_the_kernel_the_machines_boot_program_configured() {
    let emulator = Emulator::new();

    // (case, the user data the launch carries)
    let rows: &[(&str, String)] = &[
        (
            "a shell script the launch carries",
            format!(
                "#!/bin/bash\nset -euo pipefail\nsysctl -w net.ipv4.ip_forward=1\nip addr add \
                 {VIRTUAL_ADDRESS}/32 dev lo\n"
            ),
        ),
        (
            "the runcmd module of a cloud-config document",
            format!(
                "#cloud-config\nruncmd:\n  - sysctl -w net.ipv4.ip_forward=1\n  - ip addr replace \
                 {VIRTUAL_ADDRESS}/32 dev lo\n"
            ),
        ),
    ];

    for (index, (case, user_data)) in rows.iter().enumerate() {
        let instance = node(&emulator, case, &format!("boot-kernel-role-{index}"), user_data).await;
        let command_id = send(&emulator, case, &instance, READ).await;
        finish_due(&emulator, &command_id);
        let answered = finished(&emulator, case, &command_id, &instance).await;
        assert_eq!(
            answered["Status"].as_str(),
            Some("Success"),
            "case {case:?}: the read must run in the guest, got {answered}"
        );
        let written = answered["StandardOutputContent"]
            .as_str()
            .unwrap_or_default();
        let reported: ::serde_json::Value = written
            .lines()
            .rfind(|line| !line.trim().is_empty())
            .and_then(|line| ::serde_json::from_str(line).ok())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the one object the read prints, got {written:?}")
            });
        assert_eq!(
            reported["forward"].as_str(),
            Some("1"),
            "case {case:?}: expected the forwarding flag the boot program set, got {reported}"
        );
        assert_eq!(
            reported["published"].as_str(),
            Some("1"),
            "case {case:?}: expected the file the kernel publishes it at to hold the same value, \
             got {reported}"
        );
        let held: Vec<&str> = reported["lo"]
            .as_str()
            .unwrap_or_default()
            .split_whitespace()
            .collect();
        assert_eq!(
            held,
            vec!["127.0.0.1/8", &format!("{VIRTUAL_ADDRESS}/32")],
            "case {case:?}: expected the loopback to hold the address the boot program \
             configured, got {reported}"
        );
    }
}
