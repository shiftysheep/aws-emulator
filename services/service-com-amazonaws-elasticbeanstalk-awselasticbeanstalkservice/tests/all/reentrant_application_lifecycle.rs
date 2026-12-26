// SPDX-License-Identifier: CC0-1.0

//! The application/environment lifecycle SETTLES, every time it is driven — so the
//! `DeleteApplication` guard a client relies on is reachable on the second pass as
//! well as on the first.
//!
//! RULE: every change this service owes an application or an environment becomes DUE
//! a fixed span after the call that starts it and is materialised by the next call
//! that observes it as due, so a client that polls converges instead of waiting for
//! ever. Three consequences, all driven here over ONE application name:
//!
//! * `DeleteApplication` "deletes the specified application along with all associated
//!   versions and configurations" asynchronously — the call answers `200` and the
//!   name stops being returned by `DescribeApplications` once the removal is due;
//! * `CreateEnvironment` "launches an environment for the specified application using
//!   the specified configuration" and answers `Launching` ("Environment is in the
//!   process of initial deployment"), and `DescribeEnvironments` then reports `Ready`
//!   ("Environment is available to have an action performed on it, such as update or
//!   terminate");
//! * "You cannot delete an application that has a running environment" unless
//!   `TerminateEnvByForce` — "when set to true, running environments will be
//!   terminated before deleting the application" — says so: the unforced call is
//!   refused `400` `InvalidParameterValue` with `Unable to delete application
//!   <ApplicationName> because it has a version that is deployed to a running
//!   environment.` and destroys nothing.
//!
//! ## What this suite adds to the coverage those three already have
//!
//! The refusal's status, code and sentence are pinned by `state_guard_refusals`, the
//! statuses an environment blocks in by `delete_application_environment_statuses`,
//! the guard's scope across applications by `delete_application_guard_scope`, the
//! whole client sequence across the services an environment's configuration names by
//! `application_lifecycle_guard`, and the shapes a launch settles in by
//! `launched_environment_settles_by_tier` — every one of them driving the sequence
//! ONCE, over a name no earlier call had used.
//!
//! What is driven HERE is the REPETITION: the same name taken, given up and taken
//! again, which is what a client re-running its own deploy does and what no suite
//! above covers. A removal the clock owed and a record created after it are two
//! different things, so a lifecycle that settled once has to settle again under the
//! same name — and the record the second pass creates has to survive the instant the
//! first pass's removal was due, which the launch it then waits for carries it past
//! without this suite waiting on the clock itself.
//!
//! The rows span what the rule generalises over: whether the round's application
//! holds an environment at all (none, then one each round), how the round's delete
//! states the force flag (absent, then set), and the round's place in the sequence
//! (first, second, third) — a name reused twice, so a pass that only worked for the
//! first reuse is caught too.
//!
//! The caller's reads and polls are the ones `application_lifecycle_guard` states
//! (`beanstalk_ok`, `described_applications`, `environment_status`,
//! `wait_for_environment`, `wait_until_deleted`) and the refusal's sentence the one
//! `state_guard_refusals` writes out, so this suite keeps no second copy of either.
//! Every wait is a poll for the CONDITION under a generous deadline, never a fixed
//! sleep, and nothing asserts on elapsed time.

use crate::application_lifecycle_guard::{
    beanstalk_ok, described_applications, environment_status, wait_for_environment,
    wait_until_deleted,
};
use crate::harness::{Emulator, SOLUTION_STACK};
use crate::state_guard_refusals::unable_to_delete_application;

/// The ONE application name every round takes, gives up and takes again.
const APPLICATION: &str = "reentrant-lifecycle-app";

/// One pass of the lifecycle over that name.
struct Round {
    case: &'static str,
    /// The environment this round launches under it, or `None` for a round whose
    /// application holds none — the pass whose delete needs no force flag at all.
    /// The names are inside `EnvironmentName`'s modelled length (4..40).
    environment: Option<&'static str>,
    /// Whether this round's delete states `TerminateEnvByForce`, which a round
    /// holding a running environment has to.
    force: bool,
}

const ROUNDS: &[Round] = &[
    Round {
        case: "the first pass, holding no environment",
        environment: None,
        force: false,
    },
    Round {
        case: "the name taken again, holding a running environment",
        environment: Some("reentrant-lifecycle-env-two"),
        force: true,
    },
    Round {
        case: "the name taken a third time, holding another environment",
        environment: Some("reentrant-lifecycle-env-three"),
        force: true,
    },
];

/// RULE: the lifecycle settles on every pass — the name a settled delete freed is
/// taken by the next `CreateApplication`, the environment launched under it settles
/// in `Ready`, the unforced delete is then refused naming THAT application and
/// destroys nothing, and the forced delete frees the name again.
#[tokio::test]
async fn the_application_lifecycle_settles_every_time_the_same_name_is_driven_through_it() {
    let emulator = Emulator::new();

    for round in ROUNDS {
        let case = round.case;
        // The name is FREE at the start of every round: the round before it waited
        // for its own delete to settle, so nothing here waits on the clock.
        let held = described_applications(&emulator, case, APPLICATION).await;
        assert!(
            held.is_empty(),
            "case {case:?}: the round must start with the name free, it is described as {held:?}"
        );

        let created = beanstalk_ok(
            &emulator,
            case,
            "CreateApplication",
            &[("ApplicationName", APPLICATION)],
        )
        .await;
        assert_eq!(
            created.error_code(),
            "",
            "case {case:?}: expected a success envelope from CreateApplication, got {}",
            created.body
        );
        // The ROUND TRIP: the application the call created is the one a later read
        // reports, exactly once.
        let held = described_applications(&emulator, case, APPLICATION).await;
        assert_eq!(
            held,
            vec![APPLICATION.to_string()],
            "case {case:?}: expected the created application to be described exactly once, got \
             {held:?}"
        );

        if let Some(environment) = round.environment {
            // "Launches an environment for the specified application using the
            // specified configuration", on a platform this service itself publishes.
            let launched = beanstalk_ok(
                &emulator,
                case,
                "CreateEnvironment",
                &[
                    ("ApplicationName", APPLICATION),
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
            // What the clock owes it, polled for rather than waited out. Reaching it
            // also carries the record this round created PAST the instant the round
            // before it had its own removal due, which is why the assertions below
            // say the application is still there.
            wait_for_environment(&emulator, case, APPLICATION, environment, "Ready").await;

            // The guard the running environment arms, reachable again on this pass:
            // the unforced delete is refused, naming the application the request
            // named.
            let refused = emulator
                .call("DeleteApplication", &[("ApplicationName", APPLICATION)])
                .await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected HTTP 400 while it holds a running environment, got {} \
                 and body {}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                "InvalidParameterValue",
                "case {case:?}: expected InvalidParameterValue, got body {}",
                refused.body
            );
            let expected = unable_to_delete_application(APPLICATION);
            assert_eq!(
                refused.error_message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.error_message()
            );
            // And it destroyed nothing: the application is still described and its
            // environment still reports the status it had.
            let held = described_applications(&emulator, case, APPLICATION).await;
            assert_eq!(
                held,
                vec![APPLICATION.to_string()],
                "case {case:?}: the refused delete must leave exactly that application \
                 described, got {held:?}"
            );
            let status = environment_status(&emulator, case, APPLICATION, environment).await;
            assert_eq!(
                status.as_deref(),
                Some("Ready"),
                "case {case:?}: the refused delete must leave the environment as it was, it \
                 reports {status:?}"
            );
        }

        // The delete this round ends with: forced where a running environment holds
        // the application, plain where none does.
        let mut members = vec![("ApplicationName", APPLICATION)];
        if round.force {
            members.push(("TerminateEnvByForce", "true"));
        }
        let deleted = beanstalk_ok(&emulator, case, "DeleteApplication", &members).await;
        assert_eq!(
            deleted.error_code(),
            "",
            "case {case:?}: expected a success envelope from DeleteApplication, got {}",
            deleted.body
        );
        // Which settles: the name stops being described, and is free for the next
        // round to take.
        wait_until_deleted(&emulator, case, APPLICATION).await;
    }
}
