// SPDX-License-Identifier: CC0-1.0

//! `ComposeEnvironments` CREATES OR UPDATES NOTHING: a composition naming an
//! environment this account already holds leaves that environment exactly as it
//! stands.
//!
//! The rule under test: the composition performs no part of "create or update a
//! group of environments" — it launches no environment for a manifest name
//! nothing holds, and it deploys neither the version its manifest came out of nor
//! the configuration that manifest declares to an environment already carrying
//! that name. So an environment a client created itself goes on running the
//! version it was launched on, in the status it was in, and the account holds
//! exactly the environments that client created.
//!
//! The rows span what the manifest can ask for: a plain environment name and one
//! the request's `GroupName` completes.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, described_environments, given_application, given_version,
    manifest, APPLICATION,
};
use crate::harness::{wait_for_described_environment, wait_for_status, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The group the compositions name.
const GROUP_NAME: &str = "stage";

/// One row: the version label the client's own launch runs, a second label whose
/// manifest declares the SAME environment name, the name that manifest asks for
/// once the group has completed it, and whether the request names a group at all.
struct Row {
    case: &'static str,
    launched_label: &'static str,
    composed_label: &'static str,
    manifest_name: &'static str,
    composed_name: &'static str,
    group_name: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a plain manifest name",
            launched_label: "cgu-v-plain-1",
            composed_label: "cgu-v-plain-2",
            manifest_name: "cgu-plain",
            composed_name: "cgu-plain",
            group_name: None,
        },
        Row {
            case: "a manifest name the group completes",
            launched_label: "cgu-v-group-1",
            composed_label: "cgu-v-group-2",
            manifest_name: "cgu-group+",
            composed_name: "cgu-group-stage",
            group_name: Some(GROUP_NAME),
        },
    ]
}

/// RULE: a composition naming a standing environment deploys nothing to it.
#[tokio::test]
async fn a_composition_updates_no_standing_environment() {
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "setup").await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let rows = rows();
    for row in &rows {
        for version_label in [row.launched_label, row.composed_label] {
            given_version(
                &emulator,
                row.case,
                version_label,
                &[(
                    "env.yaml",
                    &manifest(row.manifest_name, Some(&stack), None, &[], &[]),
                )],
            )
            .await;
        }
    }

    for row in &rows {
        let case = row.case;
        // The environment under that name is the CLIENT's own: it created it
        // through the launch path, on the version it chose.
        let launched = emulator
            .call(
                "CreateEnvironment",
                &[
                    ("ApplicationName", APPLICATION),
                    ("EnvironmentName", row.composed_name),
                    ("SolutionStackName", stack.as_str()),
                    ("VersionLabel", row.launched_label),
                ],
            )
            .await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
            launched.status, launched.body
        );
        let launched_id = launched
            .value("EnvironmentId")
            .unwrap_or_default()
            .to_string();
        // The composition below acts on an environment available for an action,
        // waited FOR rather than waited out.
        wait_for_status(&emulator, case, row.composed_name, eb::state::STATUS_READY).await;

        // A composition naming ANOTHER version whose manifest declares that very
        // environment name deploys nothing to it.
        let composed = compose(&emulator, row.group_name, &[row.composed_label]).await;
        assert_eq!(
            composed.status, 200,
            "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
            composed.status, composed.body
        );
        assert!(
            composed_environment_names(&composed).is_empty(),
            "case {case:?}: expected no environment to be reported, got {:?} and body {}",
            composed_environment_names(&composed),
            composed.body
        );

        // The STORED record is the proof: the client's environment still carries
        // its own id, still runs the version it was launched on, and is still
        // available for an action rather than taking a deployment.
        let stored = wait_for_described_environment(&emulator, case, row.composed_name).await;
        assert_eq!(
            (
                stored.value("EnvironmentId"),
                stored.value("VersionLabel"),
                stored.value("Status"),
            ),
            (
                Some(launched_id.as_str()),
                Some(row.launched_label),
                Some(eb::state::STATUS_READY),
            ),
            "case {case:?}: expected the standing environment to be untouched, got body {}",
            stored.body
        );
    }

    // One environment per row, every one of them the client's own launch.
    let (environments, described) =
        described_environments(&emulator, "the application's environments").await;
    assert_eq!(
        environments.len(),
        rows.len(),
        "case \"the application's environments\": expected only the launched environments, got \
         {:?} and body {}",
        composed_environment_names(&described),
        described.body
    );
}

/// RULE, within ONE call: two version labels whose manifests declare the SAME
/// environment name ask for one environment, and the composition creates neither
/// that one nor two.
#[tokio::test]
async fn two_components_naming_one_environment_compose_no_environment() {
    let case = "two manifests declaring one environment name";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let labels = ["cgu-v-twin-a", "cgu-v-twin-b"];
    for version_label in labels {
        given_version(
            &emulator,
            case,
            version_label,
            &[(
                "env.yaml",
                &manifest("cgu-twin", Some(&stack), None, &[], &[]),
            )],
        )
        .await;
    }

    let composed = compose(&emulator, None, &labels).await;
    assert_eq!(
        composed.status, 200,
        "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    let ids: Vec<&str> = composed.values_at("Environments/member/EnvironmentId");
    assert!(
        ids.is_empty(),
        "case {case:?}: expected no environment to be reported for either label, got {ids:?} and \
         body {}",
        composed.body
    );

    // And the account holds no environment under that name.
    let (environments, described) = described_environments(&emulator, case).await;
    assert!(
        environments.is_empty(),
        "case {case:?}: expected no environment under the shared name, got {:?} and body {}",
        composed_environment_names(&described),
        described.body
    );
}
