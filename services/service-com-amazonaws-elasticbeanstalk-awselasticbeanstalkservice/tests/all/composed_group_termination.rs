// SPDX-License-Identifier: CC0-1.0

//! After a `ComposeEnvironments` call there is NOTHING to tear down.
//!
//! The rule under test: the composition creates no environment for any version
//! label it resolves, so the teardown a client runs after it finds nothing —
//! `TerminateEnvironment` and `RestartAppServer` addressed by the name a
//! manifest asked for are refused with the service's shared not-found statement,
//! exactly as they are for a name nothing ever created.
//!
//! The rows span how such a teardown addresses what a compose would have
//! created: a plain environment name a manifest declared, and a name the
//! request's `GroupName` completed.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version, manifest,
};
use crate::harness::{Emulator, SOLUTION_STACK};

/// The group the composition names.
const GROUP_NAME: &str = "ops";

/// The manifests the composition names, and the environment each one asks for
/// once the group has completed its name — written out rather than recomputed.
const MANIFESTS: [(&str, &str, &str); 2] = [
    ("cgx-v-front", "cgx-front", "cgx-front"),
    ("cgx-v-worker", "cgx-worker+", "cgx-worker-ops"),
];

/// RULE: the group the manifests describe does not exist, so every call that
/// would tear one of them down is refused for the environment it named — and the
/// name it carried is one a client never created.
#[tokio::test]
async fn the_composed_group_is_not_there_to_tear_down() {
    let case = "the composed group's teardown";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    for (version_label, manifest_name, _) in MANIFESTS {
        given_version(
            &emulator,
            case,
            version_label,
            &[(
                "env.yaml",
                &manifest(manifest_name, Some(&stack), None, &[], &[]),
            )],
        )
        .await;
    }

    let labels: Vec<&str> = MANIFESTS.iter().map(|(label, _, _)| *label).collect();
    let composed = compose(&emulator, Some(GROUP_NAME), &labels).await;
    assert_eq!(
        composed.status, 200,
        "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    // The teardown below has nothing to find: the composition answered no
    // environment for either manifest.
    assert!(
        composed_environment_names(&composed).is_empty(),
        "case {case:?}: expected no composed environment to be reported, got {:?} and body {}",
        composed_environment_names(&composed),
        composed.body
    );

    for (_, _, requested_name) in MANIFESTS {
        // Both calls a client reaches for after a compose find the name ABSENT,
        // worded in the service's shared not-found template. The sentence is
        // written out here rather than imported, so a change to the handlers'
        // wording fails this suite instead of moving with it.
        let expected = format!("No Environment found for EnvironmentName = '{requested_name}'.");
        for action in ["TerminateEnvironment", "RestartAppServer"] {
            let row = format!("{action} for {requested_name:?} after the compose");
            let refused = emulator
                .call(action, &[("EnvironmentName", requested_name)])
                .await;
            assert_eq!(
                refused.status, 400,
                "case {row:?}: expected HTTP 400, got {} and body {}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                "InvalidParameterValue",
                "case {row:?}: expected InvalidParameterValue, got body {}",
                refused.body
            );
            assert_eq!(
                refused.error_message(),
                expected,
                "case {row:?}: expected {expected:?}, got {:?}",
                refused.error_message()
            );
        }
    }
}
