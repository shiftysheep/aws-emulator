// SPDX-License-Identifier: CC0-1.0

//! What a manifest ASSOCIATES for its instances decides whether the environment
//! a composition launches can be provisioned at all.
//!
//! The rule under test: an environment's instances are given the instance profile
//! its configuration associates with them
//! (`aws:autoscaling:launchconfiguration` / `IamInstanceProfile`, "instance
//! profile that gives the environment's instances the permissions they need"),
//! and the environment manifest is the WHOLE of what configures an environment a
//! composition creates — "the name of each environment and other required
//! information must be included in the source bundles in an environment
//! manifest". So a manifest that associates none leaves that launch with no
//! instance profile, which is a launch nothing could provision: the composition
//! is still SERVED and the environment is still recorded, and the refusal is
//! reported where a client reads the progress of a launch — the environment's
//! own event stream, carrying Elastic Beanstalk's statement that an environment
//! must have an instance profile, and the terminal status the clock takes it to
//! instead of `Ready`. A manifest that associates a profile this caller may pass
//! is provisioned and the environment becomes available.
//!
//! The rows span what a manifest can associate: no `IamInstanceProfile` option at
//! all, one whose value is only blanks (which associates none either), and a
//! profile this caller may pass.
//!
//! The manifest writer this suite varies, the version upload and the composition
//! call are the ones the `composed_environments` suite owns; the harness is
//! `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version,
};
use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The namespace and the option that name the IAM instance profile an
/// environment's instances are given, as Elastic Beanstalk's published
/// configuration-option reference spells them.
const LAUNCH_CONFIGURATION: &str = "aws:autoscaling:launchconfiguration";
/// See [`LAUNCH_CONFIGURATION`].
const IAM_INSTANCE_PROFILE: &str = "IamInstanceProfile";

/// An environment manifest naming `environment_name`, associating the instance
/// profile `instance_profile` where the row declares one at all.
fn manifest(environment_name: &str, stack: &str, instance_profile: Option<&str>) -> Vec<u8> {
    let mut text = String::from("AWSConfigurationTemplateVersion: 1.1.0.0\n");
    text.push_str(&format!("EnvironmentName: {environment_name}\n"));
    text.push_str(&format!("SolutionStack: {stack}\n"));
    if let Some(instance_profile) = instance_profile {
        text.push_str("OptionSettings:\n");
        text.push_str(&format!(
            "  {LAUNCH_CONFIGURATION}:\n    {IAM_INSTANCE_PROFILE}: '{instance_profile}'\n"
        ));
    }
    text.into_bytes()
}

/// One row: the manifest's version label and environment name, the instance
/// profile it associates, and whether the launch it asks for can be provisioned.
struct Row {
    case: &'static str,
    version_label: &'static str,
    environment_name: &'static str,
    instance_profile: Option<&'static str>,
    provisioned: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a manifest associating no instance profile at all",
            version_label: "clf-v-none",
            environment_name: "clf-none",
            instance_profile: None,
            provisioned: false,
        },
        Row {
            // A setting whose value is only blanks associates no profile either.
            case: "a manifest whose instance profile is blank",
            version_label: "clf-v-blank",
            environment_name: "clf-blank",
            instance_profile: Some("   "),
            provisioned: false,
        },
        Row {
            case: "a manifest associating a profile this caller may pass",
            version_label: "clf-v-profile",
            environment_name: "clf-profile",
            instance_profile: Some("eb-ec2-role"),
            provisioned: true,
        },
    ]
}

/// RULE: the composition is served whatever the manifest associates, and the
/// environment it launched reports whether that launch could be provisioned.
#[tokio::test]
async fn a_composed_launch_needs_the_instance_profile_its_manifest_associates() {
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "setup").await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let rows = rows();
    for row in &rows {
        given_version(
            &emulator,
            row.case,
            row.version_label,
            &[(
                "env.yaml",
                &manifest(row.environment_name, &stack, row.instance_profile),
            )],
        )
        .await;
    }

    for row in &rows {
        let case = row.case;
        let composed = compose(&emulator, None, &[row.version_label]).await;
        assert_eq!(
            composed.status, 200,
            "case {case:?}: the composition is served whatever the manifest associates, got {} \
             and body {}",
            composed.status, composed.body
        );
        assert_eq!(
            composed_environment_names(&composed),
            vec![row.environment_name.to_string()],
            "case {case:?}: expected the composed environment to be reported, got {:?} and body \
             {}",
            composed_environment_names(&composed),
            composed.body
        );

        // The environment answers to the manifest's name either way …
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[
                    ("EnvironmentNames.member.1", row.environment_name),
                    ("IncludeDeleted", "true"),
                ],
            )
            .await;
        assert_eq!(
            composed_environment_names(&described),
            vec![row.environment_name.to_string()],
            "case {case:?}: expected an environment under {:?}, got body {}",
            row.environment_name,
            described.body
        );

        // … and what it SETTLES IN is what the manifest's instance profile
        // decided — the CONDITION the read waits on, never a fixed wait.
        let expected_status = if row.provisioned {
            eb::state::STATUS_READY
        } else {
            eb::state::STATUS_TERMINATED
        };
        wait_for_status(&emulator, case, row.environment_name, expected_status).await;

        let events = emulator
            .call(
                "DescribeEvents",
                &[("EnvironmentName", row.environment_name)],
            )
            .await;
        assert_eq!(
            events.status, 200,
            "case {case:?}: expected 200 from DescribeEvents, got {} and body {}",
            events.status, events.body
        );
        let messages: Vec<String> = events
            .values_at("Events/member/Message")
            .into_iter()
            .map(crate::harness::xml_decoded)
            .collect();
        assert!(
            !messages.is_empty(),
            "case {case:?}: expected the launch of {:?} to be recorded, got no event",
            row.environment_name
        );
        let diagnosis = eb::state::missing_instance_profile_diagnosis();
        let carries_diagnosis = messages.contains(&diagnosis);
        assert_eq!(
            carries_diagnosis, !row.provisioned,
            "case {case:?}: expected the no-instance-profile diagnosis to be reported only for a \
             launch with none, the event stream reports {messages:?}"
        );
    }
}
