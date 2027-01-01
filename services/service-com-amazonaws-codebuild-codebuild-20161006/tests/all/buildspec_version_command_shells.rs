// SPDX-License-Identifier: CC0-1.0

//! Whether the commands of ONE phase share a shell, driven over the wire the router serves:
//! `POST /` with `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! RULE: the buildspec VERSION decides it. Under version 0.2 every command of a phase runs in
//! the same shell, so a variable one command exported and a directory it entered are in force
//! for the commands after it; under version 0.1 each command runs in a separate instance of
//! the build environment's shell, so neither of those reaches the next command — while the
//! FILES a command wrote are in the working tree under either version, because the tree
//! belongs to the environment rather than to one of its shells.
//!
//! The rows span what the rule generalises over: the version the specification declares (0.2,
//! 0.1, the same written as a quoted string, and none at all), and what one command leaves
//! behind for the next (an exported variable, a changed directory, a file it wrote).

use serde_json::json;

use super::project_build_lifecycle::{create_project, emulator, phase_of, settled_build};

/// One row: the case, the `version` line the buildspec declares, the build phase's commands
/// and the status the build must come to.
struct Row {
    case: &'static str,
    /// The version as the buildspec writes it — `None` for a specification that declares
    /// none.
    version: Option<&'static str>,
    commands: Vec<&'static str>,
    status: &'static str,
}

/// The commands that EXPORT a variable and then read it back: they succeed where the phase
/// shares one shell and fail where each command has its own.
fn carried_variable() -> Vec<&'static str> {
    vec![
        "export CARRIED_MARK=present",
        "test \"${CARRIED_MARK:-}\" = present",
    ]
}

/// The commands that ENTER a directory and then read where they are, under the same rule.
fn carried_directory() -> Vec<&'static str> {
    vec!["cd /tmp", "test \"$(pwd)\" = /tmp"]
}

/// The commands that WRITE a file and then read it back: the tree is the environment's, so
/// they succeed under either version.
fn written_file() -> Vec<&'static str> {
    vec![
        "printf kept > held.txt",
        "test \"$(cat held.txt)\" = kept",
    ]
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "0.2 carries an exported variable into the next command",
            version: Some("0.2"),
            commands: carried_variable(),
            status: "SUCCEEDED",
        },
        Row {
            case: "0.1 carries no exported variable",
            version: Some("0.1"),
            commands: carried_variable(),
            status: "FAILED",
        },
        Row {
            case: "0.1 written as a quoted string carries none either",
            version: Some("\"0.1\""),
            commands: carried_variable(),
            status: "FAILED",
        },
        Row {
            case: "a specification declaring no version runs its phase in one shell",
            version: None,
            commands: carried_variable(),
            status: "SUCCEEDED",
        },
        Row {
            case: "0.2 carries a changed directory into the next command",
            version: Some("0.2"),
            commands: carried_directory(),
            status: "SUCCEEDED",
        },
        Row {
            case: "0.1 carries no changed directory",
            version: Some("0.1"),
            commands: carried_directory(),
            status: "FAILED",
        },
        Row {
            case: "a file one command wrote is in the tree under 0.2",
            version: Some("0.2"),
            commands: written_file(),
            status: "SUCCEEDED",
        },
        Row {
            case: "a file one command wrote is in the tree under 0.1 as well",
            version: Some("0.1"),
            commands: written_file(),
            status: "SUCCEEDED",
        },
    ]
}

/// RULE: a phase's commands share one shell under version 0.2 and get one each under version
/// 0.1, so what carries from one command to the next is what the version says it is.
#[tokio::test]
async fn the_buildspec_version_decides_whether_a_phases_commands_share_a_shell() {
    for (index, row) in rows().into_iter().enumerate() {
        let router = emulator();
        let project = format!("command-shells-{index}");
        let buildspec = format!(
            "{}phases:\n  build:\n    commands:\n{}",
            row.version
                .map(|version| format!("version: {version}\n"))
                .unwrap_or_default(),
            row.commands
                .iter()
                .map(|command| format!("      - '{command}'\n"))
                .collect::<String>()
        );
        create_project(
            &router,
            &project,
            json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec}}),
        )
        .await;

        let build = settled_build(&router, &project, json!({})).await;
        assert_eq!(
            (
                build["buildStatus"].clone(),
                phase_of(&build, "BUILD").unwrap_or_default()["phaseStatus"].clone(),
            ),
            (json!(row.status), json!(row.status)),
            "case {:?}: expected the build and its BUILD phase to be {}, got {build}",
            row.case,
            row.status
        );
    }
}
