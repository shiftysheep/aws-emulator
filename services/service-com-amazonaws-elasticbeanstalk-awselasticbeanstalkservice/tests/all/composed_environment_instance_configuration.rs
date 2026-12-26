// SPDX-License-Identifier: CC0-1.0

//! What a `ComposeEnvironments` call LEAVES BEHIND for every version label it
//! names: a real environment, running the instances its own manifest configured.
//!
//! The rule under test: "create or update a group of environments that each run a
//! separate component of a single application … the name of each environment and
//! other required information must be included in the source bundles in an
//! environment manifest named `env.yaml`" — so each requested version label whose
//! bundle carries such a manifest composes ONE environment, which the call reports
//! in `Launching` ("Environment is in the process of initial deployment"), which
//! `DescribeEnvironments` reports from the moment the call answers, and which then
//! settles in `Ready` RUNNING the configuration its manifest declared. The
//! configuration is the whole of what the manifest says about that environment, so
//! the instance type its `OptionSettings` name
//! (`aws:autoscaling:launchconfiguration` / `InstanceType`, the single-valued form
//! of the type an environment's instances run) is the type those instances report,
//! and a manifest that names none leaves them running the type the platform
//! version publishes as that option's default.
//!
//! What this suite adds to the composition's own coverage: `composed_environments`
//! and `composed_group_creation` pin WHICH environments a call composes and under
//! which names, `composed_group_tiers` pins the tier each of them runs and
//! `composed_launch_failure` pins the launch a manifest leaves unprovisionable.
//! None of them reads a composed environment's INSTANCES, so none of them says that
//! a composed environment reaches `Ready` configured as its manifest asked — which
//! is what a client waiting on a composed group then acts on.
//!
//! The rows span what a manifest can say about its instances — a declared type, a
//! second declared type under a name the group does not complete, and no
//! declaration at all — and are read back through `DescribeInstancesHealth`, which
//! reports the type per instance. The default is read off the service's own
//! published catalogue (`DescribeConfigurationOptions`), never written out here.
//!
//! The manifest this suite writes states both of the launch-configuration options
//! it varies in ONE block of that namespace, which is why it is written here rather
//! than taken from the `composed_environments` suite's writer: that writer states
//! the instance profile in a block of its own, and a second block of the same
//! namespace would be a repeated mapping key the manifest's own pre-processing
//! refuses. The version upload and the composition call are that suite's; the
//! option reader is `configuration_options`'s and the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version,
};
use crate::configuration_options::reported_options;
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The namespace that carries the instances' own options and the option in it that
/// names the single instance type an environment runs, as Elastic Beanstalk's
/// published configuration-option reference spells them.
const LAUNCH_CONFIGURATION: &str = "aws:autoscaling:launchconfiguration";
/// See [`LAUNCH_CONFIGURATION`].
const OPTION_INSTANCE_TYPE: &str = "InstanceType";

/// The option in that same namespace that names the IAM instance profile the
/// environment's instances are given, and the profile every manifest here
/// associates — what a composed launch needs to be provisioned at all.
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

/// The group the composition names, which completes every manifest name ending in
/// the group placeholder.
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
            // A manifest that declares no instance type leaves the environment
            // running the type every launch stating none runs: the one the
            // platform version publishes as that option's default.
            case: "a manifest declaring no instance type",
            version_label: "ceic-v-plain",
            manifest_name: "ceic-plain+",
            requested_name: "ceic-plain-ops",
            declared_instance_type: None,
        },
    ]
}

/// The instance type the platform version `stack` publishes as the default of
/// `aws:autoscaling:launchconfiguration` / `InstanceType` — the catalogue's own
/// value, which is what an environment whose configuration names none runs.
async fn published_default_instance_type(emulator: &Emulator, case: &str, stack: &str) -> String {
    let answer = emulator
        .call(
            "DescribeConfigurationOptions",
            &[("SolutionStackName", stack)],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from DescribeConfigurationOptions, got {} and body {}",
        answer.status, answer.body
    );
    reported_options(&answer)
        .into_iter()
        .find(|option| {
            option.namespace == LAUNCH_CONFIGURATION && option.name == OPTION_INSTANCE_TYPE
        })
        .and_then(|option| option.default_value)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the instance type must be published with its default, got body {}",
                answer.body
            )
        })
}

/// RULE: every manifest-bearing version label a composition names leaves behind one
/// environment that is described at once, settles in `Ready` and runs the instance
/// type its own manifest declared.
#[tokio::test]
async fn a_composed_environment_runs_the_instances_its_manifest_configured() {
    let case = "the composed group";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let default_instance_type = published_default_instance_type(&emulator, case, &stack).await;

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
    let expected: Vec<String> = rows
        .iter()
        .map(|row| row.requested_name.to_string())
        .collect();
    assert_eq!(
        composed_environment_names(&composed),
        expected,
        "case {case:?}: expected one environment per manifest-bearing version label, got {:?} and \
         body {}",
        composed_environment_names(&composed),
        composed.body
    );
    // The call reports the launch it STARTED, for every environment it composed.
    let reported: Vec<&str> = composed.values_at("Environments/member/Status");
    assert_eq!(
        reported,
        vec![eb::state::STATUS_LAUNCHING; rows.len()],
        "case {case:?}: expected every composed environment to be reported as {:?}, got {reported:?} \
         and body {}",
        eb::state::STATUS_LAUNCHING,
        composed.body
    );

    // Every composed environment is in the read path from the moment the call
    // answered, before the clock has settled any of their launches.
    let mut by_name: Vec<(String, String)> = Vec::new();
    for row in &rows {
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", row.requested_name)],
            )
            .await;
        assert_eq!(
            described.status, 200,
            "case {:?}: expected 200 from DescribeEnvironments, got {} and body {}",
            row.case, described.status, described.body
        );
        assert_eq!(
            composed_environment_names(&described),
            vec![row.requested_name.to_string()],
            "case {:?}: expected the composed environment under {:?} to be described at once, got \
             {:?} and body {}",
            row.case,
            row.requested_name,
            composed_environment_names(&described),
            described.body
        );
        by_name.push((
            row.requested_name.to_string(),
            row.declared_instance_type
                .map(str::to_string)
                .unwrap_or_else(|| default_instance_type.clone()),
        ));
    }

    for ((name, instance_type), row) in by_name.iter().zip(&rows) {
        let case = row.case;
        // The CONDITION a client waits on: the launch the composition started is
        // settled by the clock, never by a wait of this suite's own.
        wait_for_status(&emulator, case, name, eb::state::STATUS_READY).await;
        let health = emulator
            .call(
                "DescribeInstancesHealth",
                &[
                    ("EnvironmentName", name),
                    ("AttributeNames.member.1", OPTION_INSTANCE_TYPE),
                ],
            )
            .await;
        assert_eq!(
            health.status, 200,
            "case {case:?}: expected 200 from DescribeInstancesHealth, got {} and body {}",
            health.status, health.body
        );
        let running = health.values_at("InstanceHealthList/member/InstanceType");
        assert!(
            !running.is_empty(),
            "case {case:?}: expected the composed environment {name:?} to have instances, got body \
             {}",
            health.body
        );
        for reported in running {
            assert_eq!(
                reported, instance_type,
                "case {case:?}: expected the instances of {name:?} to run {instance_type:?}, got \
                 {reported:?} and body {}",
                health.body
            );
        }
    }
}
