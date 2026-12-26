// SPDX-License-Identifier: CC0-1.0

//! WHICH environments count as RUNNING: every one of them that has not reached
//! `Terminated`.
//!
//! RULE: a guard this service keys on a running environment holds for as long as the
//! environment has not reached `Terminated` ("Terminated: Environment is not
//! running"), WHATEVER status it reports until then, and releases once it has — and
//! the clock is what moves it there, one status-transition span after the call that
//! started the move, so a client that polls sees the guard release. Both guards the
//! service answers on that predicate are driven here:
//!
//! * `DeleteApplication` — "you cannot delete an application that has a running
//!   environment" — refuses a delete made without `TerminateEnvByForce` ("when set to
//!   true, running environments will be terminated before deleting the application")
//!   with `400` `InvalidParameterValue` and `Unable to delete application
//!   <ApplicationName> because it has a version that is deployed to a running
//!   environment.`, destroying nothing;
//! * the account's own environment quota, whose `TooManyEnvironmentsException` is "the
//!   specified account has reached its limit of environments" — the count
//!   `DescribeAccountAttributes` publishes as `EnvironmentQuota` — refuses a launch
//!   while that many environments are running, and admits one once a termination the
//!   clock has completed has freed a place.
//!
//! What this suite adds to the coverage those two guards already have
//! (`state_guard_refusals` drives the refusal's wording, the force flag's spellings and
//! how many environments the application holds; `application_lifecycle_guard` drives
//! the whole client sequence across the services an environment's configuration names;
//! `lifecycle` drives the quota's refusal at the limit): the STATUS dimension. A guard
//! is about an environment the service still runs, not about one that has settled in
//! `Ready`, so the table below spans the statuses an environment reports on its way
//! through its own lifecycle — the launch's `Launching`, the settled `Ready`, the
//! `Updating` of an update in flight and the `Terminating` of a termination in flight,
//! each of which blocks — and the `Terminated` the clock settles that termination in,
//! which releases both guards.
//!
//! Every wait is a poll for the CONDITION, never a fixed sleep, and nothing asserts on
//! elapsed time: a row that needs an environment mid-transition reads the status back
//! before it deletes, so a row whose precondition did not hold fails saying so instead
//! of asserting against a state it never reached.

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};
// The ONE statement of the sentence this guard refuses with, read from the suite that
// writes it out, so a change to the handler's wording fails both rather than moving
// past one of them.
use crate::state_guard_refusals::unable_to_delete_application;

/// The namespace and option one row changes to put an update in flight — an Auto
/// Scaling group size, which `DescribeConfigurationOptions` publishes for every
/// environment of this service.
const ASG_NAMESPACE: &str = "aws:autoscaling:asg";
const ASG_MIN_SIZE: &str = "MinSize";

/// One row: the status the environment reports when the delete is made, and how the
/// row gets it there.
struct StatusRow {
    case: &'static str,
    application: &'static str,
    environment: &'static str,
    /// The status `DescribeEnvironments` must report just before the delete.
    status: &'static str,
    /// Whether the launch is polled to `Ready` before the row's own call.
    settle_first: bool,
    /// The call that puts the environment in `status`, with the members it carries
    /// beyond the environment's name. `None` for a row that deletes the launch as it
    /// stands.
    transition: Option<(&'static str, &'static [(&'static str, &'static str)])>,
}

/// Create the application `name`.
async fn application(emulator: &Emulator, case: &str, name: &str) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", name)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
}

/// Launch `environment` under `application`, on a platform this service publishes.
async fn launch(emulator: &Emulator, case: &str, application: &str, environment: &str) {
    let launched = emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", application),
                ("EnvironmentName", environment),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
            ],
        )
        .await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
        launched.status, launched.body
    );
}

/// The status `DescribeEnvironments` reports for `environment`, with deleted records
/// included so an environment the clock has terminated is still read.
async fn status_of(emulator: &Emulator, case: &str, environment: &str) -> String {
    let described = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("EnvironmentNames.member.1", environment),
                ("IncludeDeleted", "true"),
            ],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
        described.status, described.body
    );
    described
        .value("Environments/member/Status")
        .unwrap_or_default()
        .to_string()
}

/// The applications `DescribeApplications` reports under the name `application`.
async fn described_applications(emulator: &Emulator, case: &str, application: &str) -> Vec<String> {
    let described = emulator
        .call(
            "DescribeApplications",
            &[("ApplicationNames.member.1", application)],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeApplications, got {} and body {}",
        described.status, described.body
    );
    described
        .values_at("Applications/member/ApplicationName")
        .into_iter()
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn an_environment_that_is_not_terminated_blocks_its_applications_delete_in_every_status() {
    let rows = [
        StatusRow {
            case: "the launch still coming up",
            application: "status-launching-app",
            environment: "status-launching-env",
            status: "Launching",
            settle_first: false,
            transition: None,
        },
        StatusRow {
            case: "the launch settled",
            application: "status-ready-app",
            environment: "status-ready-env",
            status: "Ready",
            settle_first: true,
            transition: None,
        },
        StatusRow {
            case: "an update in flight",
            application: "status-updating-app",
            environment: "status-updating-env",
            status: "Updating",
            settle_first: true,
            transition: Some((
                "UpdateEnvironment",
                &[
                    ("OptionSettings.member.1.Namespace", ASG_NAMESPACE),
                    ("OptionSettings.member.1.OptionName", ASG_MIN_SIZE),
                    ("OptionSettings.member.1.Value", "3"),
                ],
            )),
        },
        StatusRow {
            case: "a termination in flight",
            application: "status-terminating-app",
            environment: "status-terminating-env",
            status: "Terminating",
            settle_first: true,
            transition: Some(("TerminateEnvironment", &[])),
        },
    ];

    for row in &rows {
        let case = row.case;
        // A fresh emulator per row, so what one row's application holds says nothing
        // about the next row's.
        let emulator = Emulator::new();
        application(&emulator, case, row.application).await;
        launch(&emulator, case, row.application, row.environment).await;
        if row.settle_first {
            wait_for_status(&emulator, case, row.environment, "Ready").await;
        }
        if let Some((action, members)) = row.transition {
            let mut params: Vec<(&str, &str)> = vec![("EnvironmentName", row.environment)];
            params.extend_from_slice(members);
            let answered = emulator.call(action, &params).await;
            assert_eq!(
                answered.status, 200,
                "case {case:?}: expected 200 from {action}, got {} and body {}",
                answered.status, answered.body
            );
        }
        // The row's own precondition, read where a client reads it.
        let reported = status_of(&emulator, case, row.environment).await;
        assert_eq!(
            reported, row.status,
            "case {case:?}: expected the environment to report {:?} before the delete, got \
             {reported:?}",
            row.status
        );

        let refused = emulator
            .call("DeleteApplication", &[("ApplicationName", row.application)])
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 while the environment reports {:?}, got {} and \
             body {}",
            row.status, refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidParameterValue",
            "case {case:?}: expected InvalidParameterValue, got body {}",
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            unable_to_delete_application(row.application),
            "case {case:?}: expected the delete-blocked sentence for {:?}, got {:?}",
            row.application,
            refused.error_message()
        );

        // The refusal destroyed nothing: the application is still described, and so is
        // the environment that blocked it.
        let held = described_applications(&emulator, case, row.application).await;
        assert_eq!(
            held,
            vec![row.application.to_string()],
            "case {case:?}: the refused delete must leave exactly that application described, \
             got {held:?}"
        );
        let after = status_of(&emulator, case, row.environment).await;
        assert!(
            !after.is_empty(),
            "case {case:?}: the refused delete must leave the environment described, got no \
             status at all"
        );
    }
}

#[tokio::test]
async fn an_application_whose_environment_has_terminated_is_deleted_without_the_force_flag() {
    let case = "the termination the clock completed";
    const APPLICATION: &str = "status-terminated-app";
    const ENVIRONMENT: &str = "status-terminated-env";
    let emulator = Emulator::new();
    application(&emulator, case, APPLICATION).await;
    launch(&emulator, case, APPLICATION, ENVIRONMENT).await;
    wait_for_status(&emulator, case, ENVIRONMENT, "Ready").await;
    let terminating = emulator
        .call("TerminateEnvironment", &[("EnvironmentName", ENVIRONMENT)])
        .await;
    assert_eq!(
        terminating.status, 200,
        "case {case:?}: expected 200 from TerminateEnvironment, got {} and body {}",
        terminating.status, terminating.body
    );
    // The CONDITION the guard turns on, polled for rather than waited out.
    wait_for_status(&emulator, case, ENVIRONMENT, "Terminated").await;

    let deleted = emulator
        .call("DeleteApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: expected 200 once every environment reads Terminated, got {} and body {}",
        deleted.status, deleted.body
    );
    assert_eq!(
        deleted.error_code(),
        "",
        "case {case:?}: expected a success envelope, got {}",
        deleted.body
    );
    // And the delete the call started settles: the application stops being described.
    let started = std::time::Instant::now();
    loop {
        let held = described_applications(&emulator, case, APPLICATION).await;
        if held.is_empty() {
            break;
        }
        assert!(
            started.elapsed() < crate::harness::STATUS_DEADLINE,
            "case {case:?}: the deleted application is still described as {held:?}"
        );
        tokio::time::sleep(crate::harness::POLL_INTERVAL).await;
    }
}

/// Launch `environment` and answer what the launch was answered with, for the quota
/// rows, which drive a launch that is REFUSED as well as ones that are served.
async fn launch_answered(
    emulator: &Emulator,
    application: &str,
    environment: &str,
) -> crate::harness::Answer {
    emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", application),
                ("EnvironmentName", environment),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
            ],
        )
        .await
}

#[tokio::test]
async fn a_terminated_environment_frees_its_place_against_the_account_quota() {
    // The SAME predicate as the delete guard, on the other guard this service keys on
    // a running environment: the account's own environment quota counts the
    // environments that have not reached `Terminated`, so a termination the clock has
    // completed admits a launch the full account refused.
    let case = "the account's environment quota";
    const APPLICATION: &str = "quota-release-app";
    let emulator = Emulator::new();
    application(&emulator, case, APPLICATION).await;
    // The account's published count, read from the service rather than written out
    // here: `DescribeAccountAttributes` reports it as `EnvironmentQuota`.
    let quota = eb::state::MAX_ENVIRONMENTS;
    for index in 0..quota {
        let name = format!("quota-env-{index:04}");
        let launched = launch_answered(&emulator, APPLICATION, &name).await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: expected 200 for launch {index} of {quota}, got {} and body {}",
            launched.status, launched.body
        );
    }

    // At the limit, the next launch is refused with the modelled exception.
    let refused = launch_answered(&emulator, APPLICATION, "quota-env-over").await;
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected HTTP 400 at the limit, got {} and body {}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_code(),
        "TooManyEnvironmentsException",
        "case {case:?}: expected the modelled quota exception, got body {}",
        refused.body
    );

    // A termination that has STARTED frees nothing: the environment is still running
    // until the clock has taken it down.
    let settling = "quota-env-0000";
    wait_for_status(&emulator, case, settling, "Ready").await;
    let terminating = emulator
        .call("TerminateEnvironment", &[("EnvironmentName", settling)])
        .await;
    assert_eq!(
        terminating.status, 200,
        "case {case:?}: expected 200 from TerminateEnvironment, got {} and body {}",
        terminating.status, terminating.body
    );
    let reported = status_of(&emulator, case, settling).await;
    assert_eq!(
        reported, "Terminating",
        "case {case:?}: expected the termination to report Terminating, got {reported:?}"
    );
    let still_refused = launch_answered(&emulator, APPLICATION, "quota-env-while-terminating").await;
    assert_eq!(
        still_refused.error_code(),
        "TooManyEnvironmentsException",
        "case {case:?}: an environment that is still terminating must hold its place, got body {}",
        still_refused.body
    );

    // Once the clock has completed it, the place is free and the identical launch is
    // served.
    wait_for_status(&emulator, case, settling, "Terminated").await;
    let served = launch_answered(&emulator, APPLICATION, "quota-env-after").await;
    assert_eq!(
        served.status, 200,
        "case {case:?}: expected 200 once a terminated environment freed its place, got {} and \
         body {}",
        served.status, served.body
    );
    assert_eq!(
        served.value("Status"),
        Some("Launching"),
        "case {case:?}: expected the admitted launch to answer Launching, got {}",
        served.body
    );
}
