// SPDX-License-Identifier: CC0-1.0

//! A launch settles for a client that polls ONE read — whichever read that is.
//!
//! RULE: a status change this service owes an environment becomes due a fixed span
//! after the call that started it, and EVERY read that reports that part of the
//! environment's state answers from the change once it is due. So
//! `CreateEnvironment` "launches an environment for the specified application using
//! the specified configuration" and answers `Launching` ("Environment is in the
//! process of initial deployment"), and a client that then polls any ONE Elastic
//! Beanstalk read — and nothing else — is shown the settled environment by that read
//! alone: `Ready` ("Environment is available to have an action performed on it, such
//! as update or terminate"), `Green` ("Indicates the environment is healthy and fully
//! functional") over instances "passing health checks" (`Ok`), and the launch's own
//! completion event. Only then is the guard a client relies on reachable:
//! `DeleteApplication` "deletes the specified application along with all associated
//! versions and configurations" and "you cannot delete an application that has a
//! running environment" unless `TerminateEnvByForce` — "when set to true, running
//! environments will be terminated before deleting the application" — says so, so the
//! unforced call is refused `400` `InvalidParameterValue` with `Unable to delete
//! application <ApplicationName> because it has a version that is deployed to a
//! running environment.` and destroys nothing, while the identical call with the flag
//! set is served.
//!
//! ## What this suite adds
//!
//! The sequence is pinned for one shape by `application_lifecycle_guard`, for every
//! tier shape by `launched_environment_settles_by_tier`, over a busy store by
//! `lifecycle_settles_in_a_filled_store`, over the names the refusal carries by
//! `delete_application_refusal_names`, and over repetition by
//! `reentrant_application_lifecycle`. Every one of them polls the launch through
//! `DescribeEnvironments`, so each would answer exactly as it does now if that one
//! read were the ONLY call that answered from a change the clock had made due — and a
//! client whose orchestration polls the environment's health, its instances' health
//! or its event stream instead would wait for ever, which is the failure this rule is
//! about.
//!
//! The rows therefore span WHICH read the client polls: `DescribeEnvironments`
//! ("returns descriptions for existing environments"), `DescribeEnvironmentHealth`
//! ("returns information about the overall health of the specified environment"),
//! `DescribeInstancesHealth` ("retrieves detailed information about the health of
//! instances in your AWS Elastic Beanstalk") and `DescribeEvents` ("returns list of
//! event descriptions matching criteria up to the last 6 weeks"). Each row launches
//! its own environment and then sends NOTHING but that one read until the read itself
//! reports the launch as settled, so the row really does drive the settling through
//! the read under test rather than through a neighbour's poll. A read the launch's own
//! first phase WITHHOLDS — the per-instance health report, which needs the health agent
//! the environment's instances run (`instances_health_during_initial_launch`) — is
//! refused for the environment's state until the clock completes that launch, which is
//! that read not having settled yet rather than that read being broken.
//!
//! The caller's own records, the launch's members and the reads around the guard are
//! the ones `application_lifecycle_guard` states (`caller_network`, `caller_roles`,
//! `create_environment_members`, `described_applications`, `environment_status`,
//! `wait_until_deleted`), and the refusal's sentence the one `state_guard_refusals`
//! writes out, so this suite keeps no second copy of either. Every wait is a poll for
//! the CONDITION under a generous deadline, never a fixed sleep, and nothing asserts
//! on elapsed time.

use crate::application_lifecycle_guard::{
    beanstalk_ok, caller_network, caller_roles, create_environment_members, described_applications,
    environment_status, wait_until_deleted, Launch,
};
use crate::harness::{xml_decoded, Answer, Emulator, POLL_INTERVAL, STATUS_DEADLINE};
use crate::state_guard_refusals::unable_to_delete_application;

/// The attribute selection a health report is asked for every member it can carry
/// with: "specify the response elements you wish to receive. To retrieve all
/// attributes, set to `All`."
const ALL_ATTRIBUTES: &str = "All";

/// WHICH read the row's client polls, and nothing else.
#[derive(Clone, Copy, Debug)]
enum Read {
    Environments,
    EnvironmentHealth,
    InstancesHealth,
    Events,
}

impl Read {
    /// Send this read, in the form a client that knows the environment sends it.
    async fn send(self, emulator: &Emulator, row: &Row) -> Answer {
        match self {
            Self::Environments => {
                emulator
                    .call(
                        "DescribeEnvironments",
                        &[
                            ("ApplicationName", row.application),
                            ("EnvironmentNames.member.1", row.environment),
                            ("IncludeDeleted", "false"),
                        ],
                    )
                    .await
            }
            Self::EnvironmentHealth => {
                emulator
                    .call(
                        "DescribeEnvironmentHealth",
                        &[
                            ("EnvironmentName", row.environment),
                            ("AttributeNames.member.1", ALL_ATTRIBUTES),
                        ],
                    )
                    .await
            }
            Self::InstancesHealth => {
                emulator
                    .call(
                        "DescribeInstancesHealth",
                        &[
                            ("EnvironmentName", row.environment),
                            ("AttributeNames.member.1", ALL_ATTRIBUTES),
                        ],
                    )
                    .await
            }
            Self::Events => {
                emulator
                    .call("DescribeEvents", &[("EnvironmentName", row.environment)])
                    .await
            }
        }
    }

    /// Whether THIS read's own answer reports the launch as settled — read the way a
    /// client reads it, out of the members this read carries.
    fn settled(self, answered: &Answer, environment: &str) -> bool {
        match self {
            // "Status: the current operational status of the environment."
            Self::Environments => answered.value("Environments/member/Status") == Some("Ready"),
            // The environment's operational status, the health colour beside it and
            // "the health status of the environment. For example, Ok."
            Self::EnvironmentHealth => {
                answered.value("Status") == Some("Ready")
                    && answered.value("Color") == Some("Green")
                    && answered.value("HealthStatus") == Some("Ok")
            }
            // "Detailed health information about each instance": every instance of a
            // settled environment is one "passing health checks".
            Self::InstancesHealth => {
                let statuses = answered.values_at("InstanceHealthList/member/HealthStatus");
                !statuses.is_empty() && statuses.iter().all(|status| *status == "Ok")
            }
            // The event the completed launch records, under the environment it
            // launched.
            Self::Events => answered
                .values_at("Events/member/Message")
                .into_iter()
                .any(|message| {
                    xml_decoded(message)
                        == format!("Successfully launched environment: {environment}")
                }),
        }
    }
}

/// One row: the read its client polls, and the application and environment it
/// launches to poll.
struct Row {
    case: &'static str,
    application: &'static str,
    /// Inside `EnvironmentName`'s modelled length (4..40).
    environment: &'static str,
    read: Read,
}

/// The rows, one per read a client's orchestration may poll a launch through. Each
/// carries its own application, so each drives the launch and the guard once.
const ROWS: &[Row] = &[
    Row {
        case: "a client polling DescribeEnvironments",
        application: "polled-environments-app",
        environment: "polled-environments-env",
        read: Read::Environments,
    },
    Row {
        case: "a client polling DescribeEnvironmentHealth",
        application: "polled-health-app",
        environment: "polled-health-env",
        read: Read::EnvironmentHealth,
    },
    Row {
        case: "a client polling DescribeInstancesHealth",
        application: "polled-instances-app",
        environment: "polled-instances-env",
        read: Read::InstancesHealth,
    },
    Row {
        case: "a client polling DescribeEvents",
        application: "polled-events-app",
        environment: "polled-events-env",
        read: Read::Events,
    },
];

/// Look again through the row's OWN read until it reports the launch as settled,
/// under [`STATUS_DEADLINE`] — the condition, never a fixed wait for the clock.
async fn wait_until_that_read_settles(emulator: &Emulator, row: &Row) {
    let case = row.case;
    let started = std::time::Instant::now();
    loop {
        let answered = row.read.send(emulator, row).await;
        // A read the launch's own phase withholds — the per-instance health
        // report, which needs the health agent the environment's instances run —
        // is a read that has not settled yet, not a read that is broken: it is
        // refused for the state the environment is in and becomes available from
        // the moment the clock completes the launch.
        let withheld = answered.status == 400
            && answered.error_code() == "InvalidParameterValue"
            && answered.error_message().ends_with("Must be Ready.");
        assert!(
            answered.status == 200 || withheld,
            "case {case:?}: the polled read must be served, got {} and body {}",
            answered.status,
            answered.body
        );
        if answered.status == 200 && row.read.settled(&answered, row.environment) {
            return;
        }
        assert!(
            started.elapsed() < STATUS_DEADLINE,
            "case {case:?}: expected {:?} alone to report environment {:?} as settled, its last \
             answer is {}",
            row.read,
            row.environment,
            answered.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a launch settles for a client polling any one read, and the delete guard is
/// reachable from there.
#[tokio::test]
async fn a_launch_settles_for_a_client_polling_only_one_read() {
    // Every service the launch's configuration names, mounted beside this one on the
    // SAME engine, as the assembled emulator mounts them.
    let emulator = Emulator::with_every_service();
    let (vpc, subnet) = caller_network(&emulator, "the caller's own network").await;
    let service_role = caller_roles(&emulator, "the caller's own roles").await;
    // The platform version the service itself publishes, never a name written out
    // here.
    let stacks = beanstalk_ok(&emulator, "the catalog", "ListAvailableSolutionStacks", &[]).await;
    let solution_stack = stacks
        .expect("SolutionStacks/member", "the catalog")
        .to_string();

    // The rows are driven one after another, each launching its environment only
    // when its own turn comes: between a row's launch and its poll, the row's read is
    // the only call this client makes, so nothing but that read can answer from the
    // change the clock made due.
    for row in ROWS {
        let case = row.case;
        beanstalk_ok(
            &emulator,
            case,
            "CreateApplication",
            &[("ApplicationName", row.application)],
        )
        .await;
        let members = create_environment_members(&Launch {
            application: row.application,
            environment: row.environment,
            solution_stack: &solution_stack,
            environment_type: "SingleInstance",
            tier: &[],
            vpc: &vpc,
            subnet: &subnet,
            service_role: &service_role,
        });
        let members: Vec<(&str, &str)> = members
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let launched = beanstalk_ok(&emulator, case, "CreateEnvironment", &members).await;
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

        // The settling, observed through the row's read alone.
        wait_until_that_read_settles(&emulator, row).await;

        // What that settled environment makes reachable: the unforced delete is
        // refused, naming the application the request named, and destroys nothing.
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
            "case {case:?}: the refused delete must leave exactly that application described, got \
             {held:?}"
        );
        let status = environment_status(&emulator, case, row.application, row.environment).await;
        assert_eq!(
            status.as_deref(),
            Some("Ready"),
            "case {case:?}: the refused delete must leave the environment as it was, it reports \
             {status:?}"
        );

        // And the identical call with the flag set is served: the application stops
        // being described, which leaves the next row's name free of this one.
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
    }
}
