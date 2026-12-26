// SPDX-License-Identifier: CC0-1.0

//! What a LAUNCH settles in — for every SHAPE of environment a client launches —
//! and the `DeleteApplication` guard that only a settled environment makes
//! reachable.
//!
//! RULE: `CreateEnvironment` "launches an environment for the specified application
//! using the specified configuration" and answers `Launching` ("Environment is in
//! the process of initial deployment"); the clock then owes that environment its
//! settled status, so `DescribeEnvironments` reports `Ready` ("Environment is
//! available to have an action performed on it, such as update or terminate") one
//! status-transition span later — whatever shape the launch has. The shape is the
//! TIER the launch names ("For Standard-mode EC2-based web server application —
//! `WebServer`; for Standard-mode EC2-based backend application with Amazon SQS —
//! `Worker`") and the capacity its configuration asks for
//! (`aws:elasticbeanstalk:environment` / `EnvironmentType`, `SingleInstance` or
//! `LoadBalanced`): neither changes WHAT a launch settles in, only what it
//! provisions on the way, so an environment of each shape reaches `Ready` and a
//! client polling any of them stops polling.
//!
//! And only a settled environment makes the delete guard reachable at all:
//! `DeleteApplication` "deletes the specified application along with all associated
//! versions and configurations", with `TerminateEnvByForce` "when set to true,
//! running environments will be terminated before deleting the application" — so the
//! same call made WITHOUT it, against an application still holding one of those
//! environments, is refused `400` `InvalidParameterValue` with `Unable to delete
//! application <ApplicationName> because it has a version that is deployed to a
//! running environment.` and destroys nothing, and the identical call with the flag
//! set is served, after which the application stops being returned by
//! `DescribeApplications` and its environment settles in `Terminated` ("Environment
//! is not running").
//!
//! ## What this suite adds
//!
//! `application_lifecycle_guard` drives that whole sequence for ONE shape, a
//! single-instance web tier. The rows HERE span the shape itself — a single-instance
//! web tier, a load-balanced web tier and a `Worker`/`SQS/HTTP` tier — because that
//! is what the rule generalises over: a launch of any of them settles, so a client
//! that waits for `Ready` before deleting, deploying or updating is never left
//! waiting. Each row carries its own application, so the guard is driven once per
//! shape, and each is launched on a platform version the service itself publishes
//! for that tier rather than on a name written out here.
//!
//! The caller's own records, the launch's own members and the reads and polls are
//! the ones that suite already states (`caller_network`, `caller_roles`,
//! `create_environment_members`, `environment_status`, `wait_for_environment`,
//! `described_applications`, `wait_until_deleted`), so the two suites cannot drift
//! about what a caller sets up, launches and reads; the deleted-inclusive status
//! poll is the harness's own `wait_for_status`.
//!
//! Every service the sequence spans is mounted beside this one on the SAME engine,
//! as the assembled emulator mounts them: the VPC and its public subnet come from
//! Amazon EC2's own calls, the instance profile and the service role from IAM's own,
//! the environment's capacity is created in Amazon EC2 and Amazon EC2 Auto Scaling,
//! and a worker environment's queues in Amazon SQS.
//!
//! Every wait is a poll for the CONDITION under a generous deadline, never a fixed
//! sleep, and nothing asserts on elapsed time: the rows are launched together, so
//! the spans the clock owes them run side by side.

use crate::application_lifecycle_guard::{
    beanstalk_ok, caller_network, caller_roles, create_environment_members, described_applications,
    environment_status, wait_for_environment, wait_until_deleted, Launch,
};
use crate::harness::{wait_for_status, Emulator};
use crate::state_guard_refusals::unable_to_delete_application;
use crate::worker_tier_queues::{worker_solution_stack, WORKER_TIER};

/// One SHAPE of environment the rule covers: the tier the launch names and the
/// capacity its configuration asks for.
struct Shape {
    case: &'static str,
    application: &'static str,
    environment: &'static str,
    /// `aws:elasticbeanstalk:environment` / `EnvironmentType` — "SingleInstance" or
    /// "LoadBalanced".
    environment_type: &'static str,
    /// The members that name the TIER, empty for the default web tier ("if the
    /// tier is not specified, the default is WebServer"). A shape that names the
    /// worker tier is launched on a platform version published for it.
    tier: &'static [(&'static str, &'static str)],
}

/// The shapes, each with its own application and environment so the delete guard is
/// driven once per shape. The names are inside `EnvironmentName`'s modelled length
/// (4..40).
const SHAPES: &[Shape] = &[
    Shape {
        case: "a single-instance web tier",
        application: "settles-single-app",
        environment: "settles-single-env",
        environment_type: "SingleInstance",
        tier: &[],
    },
    Shape {
        case: "a load-balanced web tier",
        application: "settles-balanced-app",
        environment: "settles-balanced-env",
        environment_type: "LoadBalanced",
        tier: &[],
    },
    Shape {
        case: "a worker tier",
        application: "settles-worker-app",
        environment: "settles-worker-env",
        environment_type: "SingleInstance",
        tier: WORKER_TIER,
    },
];

/// RULE: a launch of ANY shape answers `Launching` and settles in `Ready`; the
/// unforced delete of the application holding it is then refused, destroying
/// nothing; and the forced delete is served, after which the application stops being
/// described and the environment settles in `Terminated`.
#[tokio::test]
async fn a_launch_of_every_shape_settles_and_then_guards_its_applications_delete() {
    // Every service the sequence spans, mounted beside this one on the SAME engine.
    let emulator = Emulator::with_every_service();
    let (vpc, subnet) = caller_network(&emulator, "the caller's own network").await;
    let service_role = caller_roles(&emulator, "the caller's own roles").await;
    // The platform versions the service itself publishes, never a name written out
    // here: the first its catalog offers for a web tier, and one its own catalog
    // says supports the worker tier.
    let stacks = beanstalk_ok(&emulator, "the catalog", "ListAvailableSolutionStacks", &[]).await;
    let web_stack = stacks
        .expect("SolutionStacks/member", "the catalog")
        .to_string();
    let worker_stack = worker_solution_stack(&emulator);

    // Every shape is LAUNCHED before any of them is waited for, so the spans the
    // clock owes them run side by side rather than one after another.
    for shape in SHAPES {
        beanstalk_ok(
            &emulator,
            shape.case,
            "CreateApplication",
            &[("ApplicationName", shape.application)],
        )
        .await;
        let solution_stack = match shape.tier.is_empty() {
            true => web_stack.as_str(),
            false => worker_stack.as_str(),
        };
        let members = create_environment_members(&Launch {
            application: shape.application,
            environment: shape.environment,
            solution_stack,
            environment_type: shape.environment_type,
            tier: shape.tier,
            vpc: &vpc,
            subnet: &subnet,
            service_role: &service_role,
        });
        let members: Vec<(&str, &str)> = members
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let launched = beanstalk_ok(&emulator, shape.case, "CreateEnvironment", &members).await;
        assert_eq!(
            launched.value("Status"),
            Some("Launching"),
            "case {:?}: expected the launch to answer Launching, got {}",
            shape.case,
            launched.body
        );
    }

    // What the clock owes each of them: the settled status a client polls for.
    for shape in SHAPES {
        wait_for_environment(
            &emulator,
            shape.case,
            shape.application,
            shape.environment,
            "Ready",
        )
        .await;
    }

    // Every statement of the force flag that is not `true` leaves the guard in
    // place, and the refusal destroys nothing.
    for shape in SHAPES {
        for spelling in [None, Some("false")] {
            let row = format!("{}, TerminateEnvByForce={spelling:?}", shape.case);
            let mut members = vec![("ApplicationName", shape.application)];
            if let Some(spelling) = spelling {
                members.push(("TerminateEnvByForce", spelling));
            }
            let refused = emulator.call("DeleteApplication", &members).await;
            assert_eq!(
                refused.status, 400,
                "case {row:?}: expected HTTP 400, got {} and body {}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                "InvalidParameterValue",
                "case {row:?}: unexpected error code in {}",
                refused.body
            );
            let expected = unable_to_delete_application(shape.application);
            assert_eq!(
                refused.error_message(),
                expected,
                "case {row:?}: expected {expected:?}, got {}",
                refused.body
            );
            let held = described_applications(&emulator, &row, shape.application).await;
            assert_eq!(
                held,
                vec![shape.application.to_string()],
                "case {row:?}: the refused delete must leave exactly that application \
                 described, got {held:?}"
            );
            let status = environment_status(&emulator, &row, shape.application, shape.environment)
                .await;
            assert_eq!(
                status.as_deref(),
                Some("Ready"),
                "case {row:?}: the refused delete must leave the environment as it was, it \
                 reports {status:?}"
            );
        }
    }

    // And the identical call with the flag set is served, for every shape: the
    // environment is taken down with the application.
    for shape in SHAPES {
        beanstalk_ok(
            &emulator,
            shape.case,
            "DeleteApplication",
            &[
                ("ApplicationName", shape.application),
                ("TerminateEnvByForce", "true"),
            ],
        )
        .await;
    }
    for shape in SHAPES {
        wait_until_deleted(&emulator, shape.case, shape.application).await;
        // The end of the lifecycle is read with deleted records INCLUDED: a
        // terminated environment is no longer reported by the filtered read above.
        wait_for_status(&emulator, shape.case, shape.environment, "Terminated").await;
    }
}
