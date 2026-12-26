// SPDX-License-Identifier: CC0-1.0

//! The launch settles and the delete guard holds WHATEVER THE STORE ALREADY HOLDS.
//!
//! RULE: an accepted `CreateEnvironment` answers `Launching` ("Environment is in the
//! process of initial deployment") with the health a new environment starts in
//! ("Grey: Default health for a new environment") and settles in `Ready`
//! ("Environment is available to have an action performed on it, such as update or
//! terminate") reporting `Green` ("Indicates the environment is healthy and fully
//! functional") — in the one status-transition span the clock owes that launch,
//! which is a property of the launch alone and not of how many environments the
//! account already runs beside it. While the application still holds an environment
//! that has not reached `Terminated`, a `DeleteApplication` without
//! `TerminateEnvByForce` is refused `400` `InvalidParameterValue` with `Unable to
//! delete application <ApplicationName> because it has a version that is deployed to
//! a running environment.`, destroying nothing; the identical call with the flag set
//! is served and the application stops being described.
//!
//! ## What this suite adds
//!
//! The sequence itself is pinned for one shape by `application_lifecycle_guard` and
//! for every tier shape by `launched_environment_settles_by_tier`, both over a store
//! that holds the environments of that one sequence and nothing else. What is driven
//! HERE is the dimension neither of them varies: HOW MUCH the account already runs
//! when the launch happens. A settling that depended on the store — a span recounted
//! per record, a completion only some records reach, a guard that stopped finding the
//! environment it is about among many — would answer both of those suites exactly as
//! it does now and still leave a client that launches into a busy account waiting for
//! `Ready` for ever, which is the failure this rule is about.
//!
//! The rows span that count: a store holding no other environment, one holding a
//! handful, and one holding three times as many, every one of them launched into the
//! SAME long-lived emulator so each row's store really is the one the rows before it
//! left behind. The caller's own records, the launch's members and the reads are the
//! ones `application_lifecycle_guard` states (`caller_network`, `caller_roles`,
//! `create_environment_members`, `environment_status`, `wait_for_environment`,
//! `described_applications`, `wait_until_deleted`), so no second statement of what a
//! caller sets up, launches and reads can drift from it, and the refusal's sentence is
//! read from `state_guard_refusals`, which writes it out.
//!
//! Every wait is a poll for the CONDITION under a generous deadline, never a fixed
//! sleep, and nothing asserts on elapsed time: the environments of one step are
//! launched together, so the spans the clock owes them run side by side.

use crate::application_lifecycle_guard::{
    beanstalk_ok, caller_network, caller_roles, create_environment_members, described_applications,
    environment_status, wait_for_environment, wait_until_deleted, Launch,
};
use crate::harness::{wait_for_status, Emulator};
use crate::state_guard_refusals::unable_to_delete_application;

/// One row: how many OTHER running environments the store holds when the launch
/// under test is accepted, and the application and environment that launch creates.
struct Row {
    case: &'static str,
    /// The number of environments of OTHER applications the store is holding,
    /// every one of them already settled in `Ready`.
    already_running: usize,
    application: &'static str,
    /// Inside `EnvironmentName`'s modelled length (4..40).
    environment: &'static str,
}

/// The rows, in the order they are driven: the store only grows, so each row's
/// launch meets the records of every row before it as well as its own fillers.
const ROWS: &[Row] = &[
    Row {
        case: "a store holding no other environment",
        already_running: 0,
        application: "filled-store-app-none",
        environment: "filled-env-none",
    },
    Row {
        case: "a store already holding five running environments",
        already_running: 5,
        application: "filled-store-app-five",
        environment: "filled-env-five",
    },
    Row {
        case: "a store already holding fifteen running environments",
        already_running: 15,
        application: "filled-store-app-fifteen",
        environment: "filled-env-fifteen",
    },
];

/// The health members `DescribeEnvironments` reports for an environment: its colour
/// and, where it reports one, the per-instance status behind it.
async fn environment_health(
    emulator: &Emulator,
    case: &str,
    application: &str,
    environment: &str,
) -> (Option<String>, Option<String>) {
    let described = beanstalk_ok(
        emulator,
        case,
        "DescribeEnvironments",
        &[
            ("ApplicationName", application),
            ("EnvironmentNames.member.1", environment),
            ("IncludeDeleted", "false"),
        ],
    )
    .await;
    (
        described
            .value("Environments/member/Health")
            .map(str::to_string),
        described
            .value("Environments/member/HealthStatus")
            .map(str::to_string),
    )
}

/// What every launch of this suite is given: the platform version the service
/// publishes and the caller's own network and service role, resolved once.
struct Fixture {
    solution_stack: String,
    vpc: String,
    subnet: String,
    service_role: String,
}

/// Launch `environment` under `application` with the configuration a client sends
/// for a public single-instance web tier, and answer the accepting call.
async fn launch(
    emulator: &Emulator,
    case: &str,
    application: &str,
    environment: &str,
    fixture: &Fixture,
) -> crate::harness::Answer {
    beanstalk_ok(
        emulator,
        case,
        "CreateApplication",
        &[("ApplicationName", application)],
    )
    .await;
    let members = create_environment_members(&Launch {
        application,
        environment,
        solution_stack: &fixture.solution_stack,
        environment_type: "SingleInstance",
        tier: &[],
        vpc: &fixture.vpc,
        subnet: &fixture.subnet,
        service_role: &fixture.service_role,
    });
    let members: Vec<(&str, &str)> = members
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    beanstalk_ok(emulator, case, "CreateEnvironment", &members).await
}

/// RULE: the launch answers `Launching`/`Grey` and settles in `Ready`/`Green`, and
/// the unforced delete of the application holding it is refused and destroys nothing
/// — for a store holding nothing else and for one already running many environments
/// alike.
#[tokio::test]
async fn a_launch_settles_and_guards_its_delete_whatever_the_store_already_holds() {
    // Every service the launch's configuration names, mounted beside this one on the
    // SAME engine, as the assembled emulator mounts them.
    let emulator = Emulator::with_every_service();
    let (vpc, subnet) = caller_network(&emulator, "the caller's own network").await;
    let service_role = caller_roles(&emulator, "the caller's own roles").await;
    // The platform version the service itself publishes, never a name written out
    // here.
    let stacks = beanstalk_ok(&emulator, "the catalog", "ListAvailableSolutionStacks", &[]).await;
    let fixture = Fixture {
        solution_stack: stacks
            .expect("SolutionStacks/member", "the catalog")
            .to_string(),
        vpc,
        subnet,
        service_role,
    };

    // The environments the store is already holding, each under an application of its
    // own, topped up to what the row asks for before that row's own launch.
    let mut filling: Vec<(String, String)> = Vec::new();

    for row in ROWS {
        let case = row.case;
        while filling.len() < row.already_running {
            let at = filling.len();
            let application = format!("filling-app-{at:02}");
            let environment = format!("filling-env-{at:02}");
            launch(&emulator, case, &application, &environment, &fixture).await;
            filling.push((application, environment));
        }
        // Every one of them is RUNNING before the row's own launch: the store the
        // launch meets holds settled environments, not launches still in flight.
        for (application, environment) in &filling {
            wait_for_environment(&emulator, case, application, environment, "Ready").await;
        }

        // The launch under test, into that store.
        let launched = launch(&emulator, case, row.application, row.environment, &fixture).await;
        assert_eq!(
            launched.value("Status"),
            Some("Launching"),
            "case {case:?}: expected the launch to answer Launching, got {}",
            launched.body
        );
        assert_eq!(
            launched.value("Health"),
            Some("Grey"),
            "case {case:?}: expected the launch to answer the health of a new environment, got {}",
            launched.body
        );

        // What the clock owes it, whatever the store holds beside it.
        wait_for_environment(&emulator, case, row.application, row.environment, "Ready").await;
        let (health, health_status) =
            environment_health(&emulator, case, row.application, row.environment).await;
        assert_eq!(
            health.as_deref(),
            Some("Green"),
            "case {case:?}: expected the settled environment to report Green, it reports \
             {health:?}"
        );
        assert_eq!(
            health_status.as_deref(),
            Some("Ok"),
            "case {case:?}: expected the settled environment to report Ok, it reports \
             {health_status:?}"
        );

        // The guard: the unforced delete is refused, naming the application the
        // request named, and nothing of the store is destroyed by it.
        let refused = emulator
            .call("DeleteApplication", &[("ApplicationName", row.application)])
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 while it holds a running environment, got {} and \
             body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidParameterValue",
            "case {case:?}: unexpected error code in {}",
            refused.body
        );
        let expected = unable_to_delete_application(row.application);
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {}",
            refused.body
        );
        let held = described_applications(&emulator, case, row.application).await;
        assert_eq!(
            held,
            vec![row.application.to_string()],
            "case {case:?}: the refused delete must leave exactly that application described, \
             got {held:?}"
        );
        let status = environment_status(&emulator, case, row.application, row.environment).await;
        assert_eq!(
            status.as_deref(),
            Some("Ready"),
            "case {case:?}: the refused delete must leave the environment as it was, it reports \
             {status:?}"
        );
        // Nor is anything the store was already holding touched by the refusal.
        for (application, environment) in &filling {
            let status = environment_status(&emulator, case, application, environment).await;
            assert_eq!(
                status.as_deref(),
                Some("Ready"),
                "case {case:?}: the refused delete must leave {environment:?} running, it \
                 reports {status:?}"
            );
        }

        // And the identical call with the flag set is served: the application stops
        // being described and its environment settles in `Terminated`.
        beanstalk_ok(
            &emulator,
            case,
            "DeleteApplication",
            &[
                ("ApplicationName", row.application),
                ("TerminateEnvByForce", "true"),
            ],
        )
        .await;
        wait_until_deleted(&emulator, case, row.application).await;
        // Read with deleted records INCLUDED: a terminated environment is no longer
        // reported by the filtered read above.
        wait_for_status(&emulator, case, row.environment, "Terminated").await;
        // The forced teardown took that application's own environment and nothing
        // the store was holding for anybody else.
        for (application, environment) in &filling {
            let status = environment_status(&emulator, case, application, environment).await;
            assert_eq!(
                status.as_deref(),
                Some("Ready"),
                "case {case:?}: the forced delete must leave {environment:?} running, it reports \
                 {status:?}"
            );
        }
    }
}
