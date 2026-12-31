// SPDX-License-Identifier: CC0-1.0

//! What a `ComposeEnvironments` call LEAVES BEHIND for every version label it
//! names: nothing — no environment, and so no instance running anything its
//! manifest configured.
//!
//! The rule under test: the composition creates no environment for a requested
//! version label whose bundle carries an environment manifest, so whatever that
//! manifest's `OptionSettings` configure for the instances of the environment it
//! describes — the instance type its
//! `aws:autoscaling:launchconfiguration` / `InstanceType` names, or the default
//! the platform version publishes for a manifest that names none — configures no
//! instance at all: the name the manifest asked for is absent from the read path,
//! and `DescribeInstancesHealth` addressed by it is refused as a name this
//! account does not hold rather than reporting instances.
//!
//! What this suite adds to the composition's own coverage: `composed_environments`
//! and `composed_group_creation` pin that a call composes NO environment and takes
//! none of its names, `composed_group_tiers` pins that no tier is composed and
//! `composed_launch_failure` pins that no launch is started whatever the manifest
//! associates. None of them reads INSTANCES, so none of them says that a
//! composition leaves no capacity behind — which is what a client waiting on a
//! composed group would act on.
//!
//! The rows span what a manifest can say about its instances: a declared type, a
//! second declared type under a name the group does not complete, and no
//! declaration at all.
//!
//! The manifest this suite writes states both of the launch-configuration options
//! it varies in ONE block of that namespace, which is why it is written here rather
//! than taken from the `composed_environments` suite's writer: that writer states
//! the instance profile in a block of its own, and a second block of the same
//! namespace would be a repeated mapping key the manifest's own pre-processing
//! refuses. The version upload and the composition call are that suite's; the
//! harness (the router, the form encoder, the XML reader and the polls) is
//! `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version,
};
use crate::harness::{Emulator, SOLUTION_STACK};

/// The namespace that carries the instances' own options and the option in it that
/// names the single instance type an environment runs, as Elastic Beanstalk's
/// published configuration-option reference spells them.
const LAUNCH_CONFIGURATION: &str = "aws:autoscaling:launchconfiguration";
/// See [`LAUNCH_CONFIGURATION`].
const OPTION_INSTANCE_TYPE: &str = "InstanceType";

/// The option in that same namespace that names the IAM instance profile the
/// environment's instances are given, and the profile every manifest here
/// associates — what a composed launch would need to be provisioned at all.
const OPTION_IAM_INSTANCE_PROFILE: &str = "IamInstanceProfile";
/// See [`OPTION_IAM_INSTANCE_PROFILE`].
const INSTANCE_PROFILE: &str = "eb-ec2-role";

/// An environment manifest, as Elastic Beanstalk's environment-manifest reference
/// lays `env.yaml` out: the configuration-template version, the environment's name,
/// the solution stack to use and the option settings by namespace — here the one
/// namespace whose options this suite varies, so the manifest names each mapping
/// key once.
fn manifest(environment_name: &str, stack: &str, instance_type: Option<&str>) -> Vec<u8> {
    let mut text = String::from("AWSConfigurationTemplateVersion: 1.1.0.0\n");
    text.push_str(&format!("EnvironmentName: {environment_name}\n"));
    text.push_str(&format!("SolutionStack: {stack}\n"));
    text.push_str("OptionSettings:\n");
    text.push_str(&format!("  {LAUNCH_CONFIGURATION}:\n"));
    text.push_str(&format!(
        "    {OPTION_IAM_INSTANCE_PROFILE}: '{INSTANCE_PROFILE}'\n"
    ));
    if let Some(instance_type) = instance_type {
        text.push_str(&format!("    {OPTION_INSTANCE_TYPE}: '{instance_type}'\n"));
    }
    text.into_bytes()
}

/// The group the composition names, which would complete every manifest name
/// ending in the group placeholder.
const GROUP_NAME: &str = "ops";

/// One component of the group: the version label whose source bundle carries its
/// manifest, the `EnvironmentName` that manifest declares, the name that
/// declaration asks for once the group has completed it — written out rather than
/// recomputed — and the instance type the manifest's `OptionSettings` declare,
/// where it declares one at all.
struct Row {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    requested_name: &'static str,
    declared_instance_type: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a manifest declaring an instance type, under a name the group completes",
            version_label: "ceic-v-front",
            manifest_name: "ceic-front+",
            requested_name: "ceic-front-ops",
            declared_instance_type: Some("c5.xlarge"),
        },
        Row {
            case: "a manifest declaring another instance type, under a name as written",
            version_label: "ceic-v-batch",
            manifest_name: "ceic-batch",
            requested_name: "ceic-batch",
            declared_instance_type: Some("t3.small"),
        },
        Row {
            // A manifest that declares no instance type would leave the
            // environment running the platform version's published default; it
            // leaves no instance running at all.
            case: "a manifest declaring no instance type",
            version_label: "ceic-v-plain",
            manifest_name: "ceic-plain+",
            requested_name: "ceic-plain-ops",
            declared_instance_type: None,
        },
    ]
}

/// RULE: no manifest-bearing version label a composition names leaves an
/// environment behind, so none of them leaves an instance behind either.
#[tokio::test]
async fn a_composition_leaves_no_instance_behind() {
    let case = "the composed group";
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
                &manifest(row.manifest_name, &stack, row.declared_instance_type),
            )],
        )
        .await;
    }

    // ONE call over every label, so the group is composed as a client composes it.
    let labels: Vec<&str> = rows.iter().map(|row| row.version_label).collect();
    let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
    assert_eq!(
        composed.status, 200,
        "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    assert!(
        composed_environment_names(&composed).is_empty(),
        "case {case:?}: expected no environment to be reported for any version label, got {:?} \
         and body {}",
        composed_environment_names(&composed),
        composed.body
    );

    for row in &rows {
        let case = row.case;
        // The name the manifest asked for is absent from the read path …
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", row.requested_name)],
            )
            .await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
            described.status, described.body
        );
        assert!(
            composed_environment_names(&described).is_empty(),
            "case {case:?}: expected no environment under {:?}, got {:?} and body {}",
            row.requested_name,
            composed_environment_names(&described),
            described.body
        );

        // … so a read of its instances is refused for the environment it named,
        // in the service's shared not-found wording, rather than reporting the
        // capacity a composition would have created.
        let health = emulator
            .call(
                "DescribeInstancesHealth",
                &[
                    ("EnvironmentName", row.requested_name),
                    ("AttributeNames.member.1", OPTION_INSTANCE_TYPE),
                ],
            )
            .await;
        assert_eq!(
            health.status, 400,
            "case {case:?}: expected HTTP 400 from DescribeInstancesHealth, got {} and body {}",
            health.status, health.body
        );
        assert_eq!(
            health.error_code(),
            "InvalidParameterValue",
            "case {case:?}: expected InvalidParameterValue, got body {}",
            health.body
        );
        let expected =
            format!("No Environment found for EnvironmentName = '{}'.", row.requested_name);
        assert_eq!(
            health.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            health.error_message()
        );
        let running = health.values_at("InstanceHealthList/member/InstanceType");
        assert!(
            running.is_empty(),
            "case {case:?}: expected no instance to be reported for {:?}, got {running:?}",
            row.requested_name
        );
    }
}
