// SPDX-License-Identifier: CC0-1.0

//! The `EnvironmentLinks` a manifest declares wire NOTHING together, because the
//! composition that would read them creates no environment to carry them.
//!
//! The rule under test: a link is "defined in the environment's manifest"
//! (`EnvironmentLink`) and is carried by the environment that manifest describes
//! — and a `ComposeEnvironments` call describes none, so a manifest set whose
//! members link to each other is answered `200` with no `EnvironmentDescription`
//! and leaves no environment reporting a link, under the linked names or under
//! any other.
//!
//! The rows span how the manifests can name each other: a link to a name a
//! `GroupName` completes, a link to a plain name, a manifest that declares
//! several links, and one that declares none.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, described_environments, given_application, given_version,
    manifest,
};
use crate::harness::{Emulator, SOLUTION_STACK};

/// The group the composition names, which completes every link target that ends
/// in the placeholder.
const GROUP_NAME: &str = "dev";

/// One manifest of the group: the version label whose bundle carries it, the
/// `EnvironmentName` it declares, the links it declares as it writes them and the
/// environment name the group completes its own name to — the name nothing
/// answers to after the call.
struct Row {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    links: &'static [(&'static str, &'static str)],
    composed_name: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a manifest linking to a name the group completes",
            version_label: "cel-v-front",
            manifest_name: "cel-front+",
            links: &[("WORKERQUEUE", "cel-worker+")],
            composed_name: "cel-front-dev",
        },
        Row {
            case: "a manifest linking to a plain name, and to two environments",
            version_label: "cel-v-worker",
            manifest_name: "cel-worker+",
            links: &[("CACHE", "cel-cache"), ("FRONT", "cel-front+")],
            composed_name: "cel-worker-dev",
        },
        Row {
            case: "a manifest declaring no link at all",
            version_label: "cel-v-cache",
            manifest_name: "cel-cache",
            links: &[],
            composed_name: "cel-cache",
        },
    ]
}

/// RULE: a linked manifest set composes no environment, so nothing carries the
/// links it declared.
#[tokio::test]
async fn a_linked_manifest_set_wires_nothing_together() {
    let case = "a linked manifest set";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let rows = rows();
    for row in &rows {
        given_version(
            &emulator,
            row.case,
            row.version_label,
            &[(
                "env.yaml",
                &manifest(row.manifest_name, Some(&stack), None, &[], row.links),
            )],
        )
        .await;
    }

    let labels: Vec<&str> = rows.iter().map(|row| row.version_label).collect();
    let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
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
    assert!(
        reported_links(&composed).is_empty(),
        "case {case:?}: expected no link to be reported, got {:?} and body {}",
        reported_links(&composed),
        composed.body
    );

    // And no read reports one either: nothing was created for any manifest, so
    // there is no environment under a linked name to carry a link.
    let (environments, described) = described_environments(&emulator, case).await;
    assert!(
        environments.is_empty(),
        "case {case:?}: expected the application to hold no environment, got body {}",
        described.body
    );
    for row in &rows {
        let named = emulator
            .call(
                "DescribeEnvironments",
                &[
                    ("EnvironmentNames.member.1", row.composed_name),
                    ("IncludeDeleted", "true"),
                ],
            )
            .await;
        assert!(
            composed_environment_names(&named).is_empty(),
            "case {:?}: expected no environment under {:?}, got {:?} and body {}",
            row.case,
            row.composed_name,
            composed_environment_names(&named),
            named.body
        );
    }
}

/// The `(LinkName, EnvironmentName)` pairs an answer reports, in the order it
/// reported them.
fn reported_links(element: &crate::harness::Answer) -> Vec<(String, String)> {
    element
        .elements_at("EnvironmentLinks/member")
        .iter()
        .map(|link| {
            (
                link.value("LinkName").unwrap_or_default().to_string(),
                link.value("EnvironmentName").unwrap_or_default().to_string(),
            )
        })
        .collect()
}
