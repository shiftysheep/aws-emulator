// SPDX-License-Identifier: CC0-1.0

//! The ORDER a `DeleteApplication` that must first tear down environments
//! completes in.
//!
//! RULE: an application whose delete has environments to take down stops being
//! described only once every one of those environments has reached its terminal
//! status; an application with none to take down is removed as soon as its own
//! removal is due. `TerminateEnvByForce` is "when set to true, running
//! environments will be terminated BEFORE deleting the application", so the
//! terminations are the stage the delete performs first and the application's
//! own removal is the stage after them — a client that polls
//! `DescribeApplications` and `DescribeEnvironments` reads them in that order and
//! never sees the application it asked to delete gone while an environment it
//! held is still going away.
//!
//! The rows span what the rule generalises over: HOW MANY environments the
//! application holds when the delete arrives (none, one, two) and WHAT STATUS
//! they are in (settled, still launching, already terminated) — the two things
//! that decide whether the delete has a stage to perform first at all. Every wait
//! is a poll for the CONDITION under a generous deadline, never a fixed sleep,
//! and nothing asserts on elapsed time.

use crate::harness::{Emulator, POLL_INTERVAL, SOLUTION_STACK, STATUS_DEADLINE};

/// The terminal status of an environment that has been taken down: "Terminated:
/// Environment is not running."
const TERMINATED: &str = "Terminated";

/// One environment the application holds when the delete arrives.
struct Held {
    /// Its `EnvironmentName`, which every read below filters on.
    name: &'static str,
    /// Whether the launch is waited into `Ready` before the delete, so the rows
    /// cover both a settled environment and one still in its initial deployment.
    settled: bool,
    /// Whether it is terminated BEFORE the delete, which leaves the delete
    /// nothing to take down for it.
    terminated_first: bool,
}

/// One row of [`a_held_environment_goes_before_the_application_that_held_it`].
struct Row {
    case: &'static str,
    application: &'static str,
    held: &'static [Held],
    /// Whether the delete states `TerminateEnvByForce`, which it must to be
    /// served at all while the application still holds a live environment.
    force: bool,
}

/// Create the application `name`.
async fn create_application(emulator: &Emulator, case: &str, name: &str) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", name)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
}

/// Launch the environment `environment` of `application`, on a platform the
/// service itself publishes.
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

/// Whether `DescribeApplications` still reports `application` — the filtered form
/// a client polling one application's existence sends.
async fn is_described(emulator: &Emulator, case: &str, application: &str) -> bool {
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
        .contains(&application)
}

/// The status `DescribeEnvironments` reports for `environment`, with deleted
/// records included so the end of a lifecycle is readable, and `None` when no
/// environment is reported under that name at all.
async fn status_of(emulator: &Emulator, case: &str, environment: &str) -> Option<String> {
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
        .map(str::to_string)
}

/// Terminate `environment` and wait for it to report its terminal status.
async fn terminate(emulator: &Emulator, case: &str, environment: &str) {
    let terminated = emulator
        .call("TerminateEnvironment", &[("EnvironmentName", environment)])
        .await;
    assert_eq!(
        terminated.status, 200,
        "case {case:?}: expected 200 from TerminateEnvironment, got {} and body {}",
        terminated.status, terminated.body
    );
    crate::harness::wait_for_status(emulator, case, environment, TERMINATED).await;
}

/// RULE: the environments a delete takes down reach their terminal status before
/// the application that held them stops being described.
#[tokio::test]
async fn a_held_environment_goes_before_the_application_that_held_it() {
    let rows: &[Row] = &[
        Row {
            case: "no environment at all",
            application: "order-none",
            held: &[],
            force: false,
        },
        Row {
            case: "one settled environment",
            application: "order-one",
            held: &[Held {
                name: "order-one-env",
                settled: true,
                terminated_first: false,
            }],
            force: true,
        },
        Row {
            case: "one environment still launching",
            application: "order-launching",
            held: &[Held {
                name: "order-launching-env",
                settled: false,
                terminated_first: false,
            }],
            force: true,
        },
        Row {
            case: "two environments, one settled and one still launching",
            application: "order-two",
            held: &[
                Held {
                    name: "order-two-env-a",
                    settled: true,
                    terminated_first: false,
                },
                Held {
                    name: "order-two-env-b",
                    settled: false,
                    terminated_first: false,
                },
            ],
            force: true,
        },
        Row {
            case: "one environment terminated before the delete",
            application: "order-gone",
            held: &[Held {
                name: "order-gone-env",
                settled: true,
                terminated_first: true,
            }],
            force: false,
        },
    ];

    for row in rows {
        let case = row.case;
        // Each row drives its own emulator, so what one row's store holds cannot
        // decide what another row reads.
        let emulator = Emulator::new();
        create_application(&emulator, case, row.application).await;
        for held in row.held {
            launch(&emulator, case, row.application, held.name).await;
        }
        for held in row.held {
            if held.settled || held.terminated_first {
                crate::harness::wait_for_status(&emulator, case, held.name, "Ready").await;
            }
            if held.terminated_first {
                terminate(&emulator, case, held.name).await;
            }
        }

        let mut members = vec![("ApplicationName", row.application)];
        if row.force {
            members.push(("TerminateEnvByForce", "true"));
        }
        let deleted = emulator.call("DeleteApplication", &members).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteApplication, got {} and body {}",
            deleted.status, deleted.body
        );

        // Look again until the application has gone, checking the ORDER on every
        // observation: the application is read FIRST, so an environment read
        // after it has been seen gone can only have moved further along — and it
        // must already be terminated.
        let started = std::time::Instant::now();
        loop {
            let described = is_described(&emulator, case, row.application).await;
            if !described {
                for held in row.held {
                    let status = status_of(&emulator, case, held.name).await;
                    assert_eq!(
                        status.as_deref(),
                        Some(TERMINATED),
                        "case {case:?}: the application stopped being described while \
                         environment {:?} reported {status:?}",
                        held.name
                    );
                }
                break;
            }
            assert!(
                started.elapsed() < STATUS_DEADLINE,
                "case {case:?}: the deleted application {:?} is still described",
                row.application
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}
