// SPDX-License-Identifier: CC0-1.0

//! What a REFUSED `DeleteApplication` leaves behind, and what the served one takes.
//!
//! RULE: `DeleteApplication` "deletes the specified application along with all
//! associated versions and configurations", and "you cannot delete an application
//! that has a running environment" unless `TerminateEnvByForce` — "when set to true,
//! running environments will be terminated before deleting the application" — asks
//! for it. So the deletion is ALL of one call or NONE of it: a delete the guard
//! refuses performs no part of it, however many times it is repeated, leaving the
//! application described with every application version and every configuration
//! template it held and its environment reporting the status it had; and a delete
//! that is SERVED performs all of it, so the name comes back empty.
//!
//! ## What this suite adds to the guard's coverage
//!
//! The refusal's status, code and sentence are pinned by `state_guard_refusals`, the
//! STATUS an environment blocks in by `delete_application_environment_statuses`,
//! WHOSE environments the guard counts by `delete_application_guard_scope`, and the
//! whole client sequence around it by `application_lifecycle_guard`. Every one of
//! them refuses the delete of an application holding an environment and NOTHING
//! ELSE, so each of them would answer exactly as it does now if the refusal had
//! already purged the application's versions and configuration templates on its way
//! to the guard — a client would read the refusal "destroying nothing" and find the
//! application emptied. What is driven HERE is therefore what the refused call
//! leaves: the versions and the saved configurations, read back through
//! `DescribeApplications`, which reports both for the application it describes.
//!
//! The rows span what the rule generalises over: how much the application holds (no
//! versions and no templates, one of each, several of each), how the refused delete
//! states the force flag (absent, `false`), and how many refusals are made before
//! the forced one (one, two, three) — because "none of it" has to hold for every
//! attempt, not only the first. The served side is driven as its own case, over the
//! same holdings, so the suite pins both halves of the one rule rather than only the
//! half that destroys nothing. Every wait is a poll for the CONDITION under the
//! shared deadline, never a fixed sleep, and nothing asserts on elapsed time.

use crate::application_lifecycle_guard::{
    described_applications, environment_status, wait_until_deleted,
};
use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};
// The ONE statement of the sentence this guard refuses with, read from the suite
// that writes it out, so a change to the handler's wording fails both rather than
// moving past one of them.
use crate::state_guard_refusals::unable_to_delete_application;

/// One row: the application the delete names, what it holds, the environment that
/// blocks the delete, and how each refused attempt states the force flag.
struct Row {
    case: &'static str,
    application: &'static str,
    /// The environment the application holds — `None` for the served case, which
    /// holds none.
    environment: Option<&'static str>,
    /// The application versions created under it, which the refusal must leave.
    versions: &'static [&'static str],
    /// The configuration templates saved under it, which the refusal must leave.
    templates: &'static [&'static str],
    /// `TerminateEnvByForce` as each refused attempt states it, in order.
    attempts: &'static [Option<&'static str>],
}

/// One Elastic Beanstalk call that must be served.
async fn ok(emulator: &Emulator, case: &str, action: &str, params: &[(&str, &str)]) -> Answer {
    let answered = emulator.call(action, params).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answered.status, answered.body
    );
    answered
}

/// Build the row's application: the application itself, the versions created under
/// it, and the configurations saved under it.
async fn given_application(emulator: &Emulator, row: &Row) {
    let case = row.case;
    ok(
        emulator,
        case,
        "CreateApplication",
        &[("ApplicationName", row.application)],
    )
    .await;
    for label in row.versions {
        ok(
            emulator,
            case,
            "CreateApplicationVersion",
            &[
                ("ApplicationName", row.application),
                ("VersionLabel", label),
                ("SourceBundle.S3Bucket", "bundles"),
                ("SourceBundle.S3Key", "app.zip"),
            ],
        )
        .await;
    }
    for template in row.templates {
        ok(
            emulator,
            case,
            "CreateConfigurationTemplate",
            &[
                ("ApplicationName", row.application),
                ("TemplateName", template),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
            ],
        )
        .await;
    }
}

/// The application versions and the configuration templates `DescribeApplications`
/// reports for `application`, each sorted so the comparison is about WHICH records
/// are held rather than the order they are listed in.
async fn held(emulator: &Emulator, case: &str, application: &str) -> (Vec<String>, Vec<String>) {
    let described = ok(
        emulator,
        case,
        "DescribeApplications",
        &[("ApplicationNames.member.1", application)],
    )
    .await;
    let mut versions: Vec<String> = described
        .values_at("Applications/member/Versions/member")
        .into_iter()
        .map(str::to_string)
        .collect();
    versions.sort();
    let mut templates: Vec<String> = described
        .values_at("Applications/member/ConfigurationTemplates/member")
        .into_iter()
        .map(str::to_string)
        .collect();
    templates.sort();
    (versions, templates)
}

/// The row's holdings as the comparison expects them: sorted names.
fn expected(names: &[&str]) -> Vec<String> {
    let mut sorted: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
    sorted.sort();
    sorted
}

/// `DeleteApplication` for `application` with the force flag stated as `spelling`.
fn delete_params<'a>(
    application: &'a str,
    spelling: Option<&'a str>,
) -> Vec<(&'a str, &'a str)> {
    let mut params = vec![("ApplicationName", application)];
    if let Some(spelling) = spelling {
        params.push(("TerminateEnvByForce", spelling));
    }
    params
}

/// RULE: every attempt the guard refuses performs NONE of the deletion — the
/// application is still described, every version and every saved configuration it
/// held is still reported, and its environment still reports `Ready`.
#[tokio::test]
async fn a_refused_delete_leaves_every_version_and_configuration_it_held() {
    let rows = [
        Row {
            case: "an application holding nothing but its environment",
            application: "refused-bare-app",
            environment: Some("refused-bare-env"),
            versions: &[],
            templates: &[],
            attempts: &[None],
        },
        Row {
            case: "one version and one saved configuration",
            application: "refused-one-app",
            environment: Some("refused-one-env"),
            versions: &["refused-one-v1"],
            templates: &["refused-one-template"],
            attempts: &[None, Some("false")],
        },
        Row {
            case: "three versions and two saved configurations",
            application: "refused-many-app",
            environment: Some("refused-many-env"),
            versions: &["refused-many-v1", "refused-many-v2", "refused-many-v3"],
            templates: &["refused-many-template-a", "refused-many-template-b"],
            attempts: &[None, Some("false"), None],
        },
    ];

    for row in &rows {
        let case = row.case;
        let emulator = Emulator::new();
        given_application(&emulator, row).await;
        let environment = row
            .environment
            .expect("every row of this table holds an environment");
        let launched = ok(
            &emulator,
            case,
            "CreateEnvironment",
            &[
                ("ApplicationName", row.application),
                ("EnvironmentName", environment),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
            ],
        )
        .await;
        assert_eq!(
            launched.value("Status"),
            Some("Launching"),
            "case {case:?}: expected the launch to answer Launching, got {}",
            launched.body
        );
        // The guard is about a RUNNING environment, so the row meets one that has
        // settled rather than one still coming up.
        wait_for_status(&emulator, case, environment, "Ready").await;

        for (attempt, spelling) in row.attempts.iter().enumerate() {
            let at = format!("{case} — attempt {} of {spelling:?}", attempt + 1);
            let refused = emulator
                .call("DeleteApplication", &delete_params(row.application, *spelling))
                .await;
            assert_eq!(
                refused.status, 400,
                "case {at:?}: expected HTTP 400 while it holds a running environment, got {} \
                 and body {}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                "InvalidParameterValue",
                "case {at:?}: expected InvalidParameterValue, got body {}",
                refused.body
            );
            let sentence = unable_to_delete_application(row.application);
            assert_eq!(
                refused.error_message(),
                sentence,
                "case {at:?}: expected {sentence:?}, got {:?}",
                refused.error_message()
            );

            // NONE of the deletion happened: the application, its versions, its
            // saved configurations and its environment are all as they were.
            let still_described = described_applications(&emulator, &at, row.application).await;
            assert_eq!(
                still_described,
                vec![row.application.to_string()],
                "case {at:?}: the refused delete must leave exactly that application described, \
                 got {still_described:?}"
            );
            let (versions, templates) = held(&emulator, &at, row.application).await;
            assert_eq!(
                versions,
                expected(row.versions),
                "case {at:?}: the refused delete must leave every application version, got \
                 {versions:?}"
            );
            assert_eq!(
                templates,
                expected(row.templates),
                "case {at:?}: the refused delete must leave every saved configuration, got \
                 {templates:?}"
            );
            let status = environment_status(&emulator, &at, row.application, environment).await;
            assert_eq!(
                status.as_deref(),
                Some("Ready"),
                "case {at:?}: the refused delete must leave the environment as it was, it \
                 reports {status:?}"
            );
        }

        // And the identical call that ASKS for the environments to be terminated is
        // served, so the row ends with the application gone rather than with a
        // store the next row inherits nothing from.
        ok(
            &emulator,
            case,
            "DeleteApplication",
            &delete_params(row.application, Some("true")),
        )
        .await;
        wait_for_status(&emulator, case, environment, "Terminated").await;
        wait_until_deleted(&emulator, case, row.application).await;
    }
}

/// RULE: the OTHER half — a delete that is served performs all of it, "along with
/// all associated versions and configurations", so an application created again
/// under the same name holds none of what the deleted one held.
#[tokio::test]
async fn a_served_delete_takes_the_versions_and_configurations_with_it() {
    let rows = [
        Row {
            case: "an application holding one version and one saved configuration",
            application: "served-one-app",
            environment: None,
            versions: &["served-one-v1"],
            templates: &["served-one-template"],
            attempts: &[],
        },
        Row {
            case: "an application holding three versions and two saved configurations",
            application: "served-many-app",
            environment: None,
            versions: &["served-many-v1", "served-many-v2", "served-many-v3"],
            templates: &["served-many-template-a", "served-many-template-b"],
            attempts: &[],
        },
    ];

    for row in &rows {
        let case = row.case;
        let emulator = Emulator::new();
        given_application(&emulator, row).await;
        // The precondition the served delete is measured against: everything the
        // row created is held before the delete.
        let (versions, templates) = held(&emulator, case, row.application).await;
        assert_eq!(
            versions,
            expected(row.versions),
            "case {case:?}: expected the versions to be held before the delete, got {versions:?}"
        );
        assert_eq!(
            templates,
            expected(row.templates),
            "case {case:?}: expected the configurations to be held before the delete, got \
             {templates:?}"
        );

        // An application holding no environment is deleted without the force flag.
        ok(
            &emulator,
            case,
            "DeleteApplication",
            &delete_params(row.application, None),
        )
        .await;
        wait_until_deleted(&emulator, case, row.application).await;

        // The name is free again, and what it comes back holding is nothing: the
        // served delete took the versions and the saved configurations with it.
        ok(
            &emulator,
            case,
            "CreateApplication",
            &[("ApplicationName", row.application)],
        )
        .await;
        let (versions, templates) = held(&emulator, case, row.application).await;
        assert!(
            versions.is_empty(),
            "case {case:?}: the served delete must take every application version, the name \
             comes back holding {versions:?}"
        );
        assert!(
            templates.is_empty(),
            "case {case:?}: the served delete must take every saved configuration, the name \
             comes back holding {templates:?}"
        );
    }
}
