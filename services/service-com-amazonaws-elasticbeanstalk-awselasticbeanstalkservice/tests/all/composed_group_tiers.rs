// SPDX-License-Identifier: CC0-1.0

//! What a `ComposeEnvironments` call composes for manifests declaring DIFFERENT
//! tiers: nothing, in any of them.
//!
//! The rule under test: the tier a manifest's `EnvironmentTier` declares makes no
//! difference to what the call does, because the call composes no environment at
//! all — a web-server component, a worker component and a manifest declaring no
//! tier are each answered `200` with no `EnvironmentDescription`, and none of
//! them leaves an environment behind in any tier.
//!
//! The rows span the tier declarations a manifest can carry, by the service's own
//! tier constants: `WebServer`/`Standard`, `Worker`/`SQS/HTTP`, and no declaration
//! at all.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, described_environments, given_application, given_version,
    manifest, WORKER_TIER_TYPE,
};
use crate::harness::{Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// One component of the call: the version label whose bundle carries its
/// manifest, the tier that manifest declares and the environment name it asks for
/// once the group has completed it — the name nothing answers to afterwards.
struct Row {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    tier: Option<(&'static str, &'static str)>,
    requested_name: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a web server component",
            version_label: "cgt-v-front",
            manifest_name: "cgt-front+",
            tier: Some((eb::state::TIER_NAME_WEB_SERVER, eb::state::TIER_TYPE_STANDARD)),
            requested_name: "cgt-front-dev",
        },
        Row {
            case: "a worker component",
            version_label: "cgt-v-worker",
            manifest_name: "cgt-worker+",
            tier: Some((eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE)),
            requested_name: "cgt-worker-dev",
        },
        Row {
            // A manifest that declares no tier would take the tier every launch
            // stating none takes; this call takes none for it either.
            case: "a component whose manifest declares no tier",
            version_label: "cgt-v-plain",
            manifest_name: "cgt-plain+",
            tier: None,
            requested_name: "cgt-plain-dev",
        },
    ]
}

/// RULE: a manifest set spanning several tiers composes an environment in none of
/// them.
#[tokio::test]
async fn a_multi_tier_manifest_set_composes_no_environment_in_any_tier() {
    let case = "a group spanning two tiers";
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
                &manifest(row.manifest_name, Some(&stack), row.tier, &[], &[]),
            )],
        )
        .await;
    }

    let labels: Vec<&str> = rows.iter().map(|row| row.version_label).collect();
    let composed = compose(&emulator, Some("dev"), &labels).await;
    assert_eq!(
        composed.status, 200,
        "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    assert!(
        composed_environment_names(&composed).is_empty(),
        "case {case:?}: expected no environment to be reported for any component, got {:?} and \
         body {}",
        composed_environment_names(&composed),
        composed.body
    );

    // Nothing exists under the name any component's manifest asked for, in any
    // tier.
    for row in &rows {
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[
                    ("EnvironmentNames.member.1", row.requested_name),
                    ("IncludeDeleted", "true"),
                ],
            )
            .await;
        assert_eq!(
            described.status, 200,
            "case {:?}: expected 200 from DescribeEnvironments, got {} and body {}",
            row.case, described.status, described.body
        );
        assert!(
            composed_environment_names(&described).is_empty(),
            "case {:?}: expected no environment under {:?}, got {:?} and body {}",
            row.case,
            row.requested_name,
            composed_environment_names(&described),
            described.body
        );
    }
    let (environments, described) = described_environments(&emulator, case).await;
    assert!(
        environments.is_empty(),
        "case {case:?}: expected the application to hold no environment, got body {}",
        described.body
    );
}
