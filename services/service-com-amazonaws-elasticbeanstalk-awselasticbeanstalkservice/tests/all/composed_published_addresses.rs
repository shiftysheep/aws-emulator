// SPDX-License-Identifier: CC0-1.0

//! A `ComposeEnvironments` call PUBLISHES no address and TAKES no CNAME prefix,
//! not even one a manifest declares.
//!
//! The rule under test: an `EnvironmentDescription` publishes its `CNAME` ("the
//! URL to the CNAME for this environment") and its `EndpointURL` for an
//! environment whose initial deployment has finished — and the composition
//! creates no environment, so there is nothing to publish either member for. The
//! prefix a manifest declares in `CName` stays FREE: `CheckDNSAvailability`
//! reports it available after the call, and a later `CreateEnvironment` stating
//! it as its own `CNAMEPrefix` is served rather than refused for an environment
//! holding the name it forms.
//!
//! `published_address_hosts.rs` holds the published-address rule over
//! `CreateEnvironment`, the launch this service performs; what this suite adds is
//! that a composition publishes nothing. The rows span what a manifest can
//! declare: a prefix as written and one a `GroupName` completes.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version, manifest, APPLICATION,
};
use crate::harness::{Emulator, SOLUTION_STACK};

/// The group the composition names, which would complete every declared prefix
/// that ends in the placeholder.
const GROUP_NAME: &str = "ops";

/// One component of the group: the version label whose bundle carries its
/// manifest, the `EnvironmentName` and the `CName` that manifest declares as it
/// writes them, the environment name and the prefix those declarations ask for
/// once the group has completed them — written out rather than recomputed.
struct Row {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    declared_cname: &'static str,
    composed_name: &'static str,
    requested_prefix: &'static str,
    /// The environment name a later launch tries the prefix with, which has to be
    /// one no manifest of this suite named.
    launched_name: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a prefix as written",
            version_label: "cpa-v-declared",
            manifest_name: "cpa-declared",
            declared_cname: "cpa-declared-live",
            composed_name: "cpa-declared",
            requested_prefix: "cpa-declared-live",
            launched_name: "cpa-taker-one",
        },
        Row {
            case: "a prefix the group completes",
            version_label: "cpa-v-group",
            manifest_name: "cpa-group+",
            declared_cname: "cpa-group-live+",
            composed_name: "cpa-group-ops",
            requested_prefix: "cpa-group-live-ops",
            launched_name: "cpa-taker-two",
        },
    ]
}

/// An environment manifest declaring `CName` beside everything the shared writer
/// puts in one: `CName` is a member of Elastic Beanstalk's environment-manifest
/// reference, documented beside `EnvironmentName`, so it is written as a
/// top-level mapping key like those.
fn manifest_with_cname(environment_name: &str, declared_cname: &str, stack: &str) -> Vec<u8> {
    let mut text = manifest(environment_name, Some(stack), None, &[], &[]);
    text.extend_from_slice(format!("CName: {declared_cname}\n").as_bytes());
    text
}

/// RULE: the composition publishes no address and leaves every prefix its
/// manifests declared free for whoever asks for it next.
#[tokio::test]
async fn a_composition_publishes_nothing_and_holds_no_declared_prefix() {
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
                &manifest_with_cname(row.manifest_name, row.declared_cname, &stack),
            )],
        )
        .await;
        // Nothing holds the prefix the manifest declares before the call.
        let before = emulator
            .call("CheckDNSAvailability", &[("CNAMEPrefix", row.requested_prefix)])
            .await;
        assert_eq!(
            before.value("Available"),
            Some("true"),
            "case {:?}: the declared prefix must be free before the call, got body {}",
            row.case,
            before.body
        );
    }

    let labels: Vec<&str> = rows.iter().map(|row| row.version_label).collect();
    let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
    assert_eq!(
        composed.status, 200,
        "case \"the group\": expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    assert!(
        composed_environment_names(&composed).is_empty(),
        "case \"the group\": expected no environment to be reported, got {:?} and body {}",
        composed_environment_names(&composed),
        composed.body
    );

    for row in &rows {
        let case = row.case;
        // Nothing answers to the environment name, so nothing publishes an
        // address under the prefix its manifest declared.
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[
                    ("EnvironmentNames.member.1", row.composed_name),
                    ("IncludeDeleted", "true"),
                ],
            )
            .await;
        assert!(
            composed_environment_names(&described).is_empty(),
            "case {case:?}: expected no environment under {:?}, got body {}",
            row.composed_name,
            described.body
        );

        // The prefix is still available …
        let after = emulator
            .call("CheckDNSAvailability", &[("CNAMEPrefix", row.requested_prefix)])
            .await;
        assert_eq!(
            after.value("Available"),
            Some("true"),
            "case {case:?}: the prefix {:?} the composition did not take must still be free, got \
             body {}",
            row.requested_prefix,
            after.body
        );
        // … which a launch stating it as its own prefix is the proof of: a prefix
        // another environment held would be refused.
        let launched = emulator
            .call(
                "CreateEnvironment",
                &[
                    ("ApplicationName", APPLICATION),
                    ("EnvironmentName", row.launched_name),
                    ("SolutionStackName", stack.as_str()),
                    ("CNAMEPrefix", row.requested_prefix),
                ],
            )
            .await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: expected the launch to be given the free prefix {:?}, got {} and \
             body {}",
            row.requested_prefix,
            launched.status,
            launched.body
        );
    }
}
