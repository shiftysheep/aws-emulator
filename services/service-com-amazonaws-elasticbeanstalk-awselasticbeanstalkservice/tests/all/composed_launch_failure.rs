// SPDX-License-Identifier: CC0-1.0

//! What a manifest associates for its instances makes no difference: a
//! composition launches nothing, so there is no launch to fail or to succeed.
//!
//! The rule under test: an environment's instances are given the instance profile
//! its configuration associates with them
//! (`aws:autoscaling:launchconfiguration` / `IamInstanceProfile`, "instance
//! profile that gives the environment's instances the permissions they need"),
//! and the environment manifest would be the whole of what configures an
//! environment a composition creates — but the composition creates none, so a
//! manifest that associates a profile this caller may pass composes exactly as
//! much as one that associates none at all: an answer with no
//! `EnvironmentDescription`, no environment under the manifest's name, and not
//! one event recorded for it.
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
use crate::harness::{Emulator, SOLUTION_STACK};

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

/// One row: the manifest's version label and environment name, and the instance
/// profile it associates.
struct Row {
    case: &'static str,
    version_label: &'static str,
    environment_name: &'static str,
    instance_profile: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a manifest associating no instance profile at all",
            version_label: "clf-v-none",
            environment_name: "clf-none",
            instance_profile: None,
        },
        Row {
            // A setting whose value is only blanks associates no profile either.
            case: "a manifest whose instance profile is blank",
            version_label: "clf-v-blank",
            environment_name: "clf-blank",
            instance_profile: Some("   "),
        },
        Row {
            case: "a manifest associating a profile this caller may pass",
            version_label: "clf-v-profile",
            environment_name: "clf-profile",
            instance_profile: Some("eb-ec2-role"),
        },
    ]
}

/// RULE: whatever the manifest associates, the composition is served and launches
/// nothing — no environment under its name, and no event for one.
#[tokio::test]
async fn a_composition_launches_nothing_whatever_the_manifest_associates() {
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
        assert!(
            composed_environment_names(&composed).is_empty(),
            "case {case:?}: expected no environment to be reported, got {:?} and body {}",
            composed_environment_names(&composed),
            composed.body
        );

        // Nothing answers to the manifest's environment name, so the events of
        // that environment are the events of a name this account never held.
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[
                    ("EnvironmentNames.member.1", row.environment_name),
                    ("IncludeDeleted", "true"),
                ],
            )
            .await;
        assert!(
            composed_environment_names(&described).is_empty(),
            "case {case:?}: expected no environment under {:?}, got body {}",
            row.environment_name,
            described.body
        );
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
        let messages: Vec<&str> = events.values_at("Events/member/Message");
        assert!(
            messages.is_empty(),
            "case {case:?}: expected no event for a launch that never happened, got {messages:?}"
        );
    }
}
