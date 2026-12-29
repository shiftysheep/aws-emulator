// SPDX-License-Identifier: CC0-1.0

//! A LONG script line delivered to a node's guest, end to end.
//!
//! RULE under test: **a command this endpoint ACCEPTED is delivered to its node and reaches a
//! terminal status. The ceilings this emulator puts on the script it builds bound the WORK one
//! request can make it do, and never leave an accepted command with no script at all: a
//! parameter value longer than one line of an ordinary script is still the script the agent
//! runs, up to the budget the whole script is built against — the same budget the guest that
//! performs it admits. A send whose script the service could not build would leave its
//! invocation `Pending` until the command's own delivery timeout, with no exit code and no
//! output a client could ever read.**
//!
//! Why it matters beyond the status: Run Command is how a client gets a script onto a node, and
//! a generated script — a rendered template, an embedded configuration file, a base64 payload —
//! is routinely one long line. An invocation of such a send that never leaves `Pending` is
//! indistinguishable, to the caller, from a node that never answered.
//!
//! Every case goes through the front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, with the instance launched over EC2's
//! `ec2Query` wire and its role and instance profile created over IAM's `awsQuery` wire. The
//! node is the managed node the launched instance became
//! (`tests/all/ec2_instance_managed_nodes.rs`), and the document is the published
//! `AWS-RunShellScript`, whose `commands` parameter is where a caller's script travels.
//!
//! The rows differ along what the rule generalises over: HOW LONG the one line is — a short
//! line, a line about as long as an ordinary one, and lines several and many times that — and
//! whether the long value travels as the whole script or beside another line.
//!
//! Nothing here waits for a span: each row looks AGAIN at the invocation until it reports a
//! terminal status or the shared deadline passes, and nothing asserts on elapsed time.

use crate::ec2_instance_managed_nodes::Emulator;
use crate::run_command_in_the_guest::{finished, node, send};

/// The modelled maximum of `GetCommandInvocationResult$StandardOutputContent`: its target is
/// `StandardOutputContent`, `@length(min: 0, max: 24000)`
/// (`smithy_query(query="shape",shape="StandardOutputContent")`), documented as "the first
/// 24,000 characters written by the plugin to `stdout`".
const MAX_STANDARD_OUTPUT_CHARACTERS: usize = 24_000;

/// One row: the lengths of the lines the send carries.
struct Row {
    case: &'static str,
    /// How many bytes of payload the long line carries beyond the command that writes it.
    payload: usize,
    /// Whether a second, ordinary line follows it.
    second_line: bool,
}

/// RULE: however long one line of the script is, the invocation runs and reports what the
/// guest answered.
#[tokio::test]
async fn a_long_script_line_is_still_delivered_and_run() {
    let emulator = Emulator::new();
    let instance = node(&emulator, "the long-line table", "long-line-role").await;

    let rows = [
        Row {
            case: "a short line",
            payload: 16,
            second_line: false,
        },
        Row {
            case: "a line of about four kilobytes",
            payload: 4 * 1024,
            second_line: false,
        },
        Row {
            case: "a line of about nine kilobytes",
            payload: 9 * 1024,
            second_line: false,
        },
        Row {
            case: "a line of about sixty-four kilobytes",
            payload: 64 * 1024,
            second_line: false,
        },
        Row {
            case: "a long line beside an ordinary one",
            payload: 32 * 1024,
            second_line: true,
        },
    ];

    for row in rows {
        let Row {
            case,
            payload,
            second_line,
        } = row;
        // The script WRITES the payload out, so what the invocation reports is the payload
        // itself: a script the service built short would answer short output.
        let payload: String = "x".repeat(payload);
        let first = format!("echo {payload}");
        let mut commands: Vec<&str> = vec![first.as_str()];
        if second_line {
            commands.push("echo tail");
        }
        let command = send(&emulator, case, &instance, &commands).await;
        let invocation = finished(&emulator, case, &command, &instance).await;
        assert_eq!(
            invocation["Status"].as_str(),
            Some("Success"),
            "case {case:?}: expected the invocation to have run, got {invocation}"
        );
        assert_eq!(
            invocation["ResponseCode"].as_i64(),
            Some(0),
            "case {case:?}: expected the exit code the script ended on, got {invocation}"
        );
        let mut expected = format!("{payload}\n");
        if second_line {
            expected.push_str("tail\n");
        }
        // "The first 24,000 characters written by the plugin to `stdout`"
        // (`GetCommandInvocationResult$StandardOutputContent`, whose target is
        // `@length(min: 0, max: 24000)`): a longer run is reported by its first characters, so
        // that is what a row writing more than that compares against —
        // `all/run_command_output_bytes.rs` pins the truncation itself.
        let reported: String = expected.chars().take(MAX_STANDARD_OUTPUT_CHARACTERS).collect();
        let written = invocation["StandardOutputContent"]
            .as_str()
            .unwrap_or_default();
        assert_eq!(
            written.len(),
            reported.len(),
            "case {case:?}: expected the first characters of what the script wrote, got {} \
             byte(s)",
            written.len()
        );
        assert_eq!(
            written, reported,
            "case {case:?}: expected the output the script wrote"
        );
    }
}
