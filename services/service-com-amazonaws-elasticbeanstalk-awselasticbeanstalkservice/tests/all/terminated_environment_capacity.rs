// SPDX-License-Identifier: CC0-1.0

//! What happens to an environment's CAPACITY when the environment stops running,
//! asserted where that capacity lives.
//!
//! RULE: an environment that is taken down has the Amazon Web Services resources
//! Elastic Beanstalk created for it deleted where they live — the Amazon EC2 Auto
//! Scaling group that launches its instances goes, which shuts those instances
//! down, and the Amazon EC2 launch template goes with it — whichever call takes it
//! down: `TerminateEnvironment` ("terminates the specified environment") and the
//! `DeleteApplication` whose `TerminateEnvByForce` means "running environments
//! will be terminated before deleting the application" reach the same
//! post-condition, for every environment the application holds. The other side of
//! the same rule: a delete the running-environment guard REFUSES terminates
//! nothing, so the group goes on running and so do its instances.
//!
//! Why it matters beyond this service: the instances occupy a place in the
//! caller's subnet, which Amazon EC2 holds the record of, so an environment this
//! service reports as gone while its instances are still running leaves the
//! caller unable to delete the network it launched them into.
//!
//! Amazon EC2 and Amazon EC2 Auto Scaling are mounted beside Elastic Beanstalk on
//! the one shared engine, as the assembled emulator mounts them, and every
//! assertion below is read out of THEIR stores rather than out of Elastic
//! Beanstalk's. The rows span what the rule generalises over — which call takes
//! the environment down, how many environments the application holds, and whether
//! the delete was forced at all — and every wait is a poll for the CONDITION under
//! a generous deadline, never a fixed sleep.
//!
//! The harness is the one `lifecycle.rs` owns.

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01::state as autoscaling;
use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::harness::{wait_for_status, Emulator, SOLUTION_STACK};

/// The application the environments of one row are launched under.
const APPLICATION: &str = "capacity-release-app";

/// How a row takes the environment down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TakenDownBy {
    /// `TerminateEnvironment`, the call whose whole purpose it is.
    TerminateEnvironment,
    /// `DeleteApplication` with `TerminateEnvByForce` set, which "will terminate
    /// running environments before deleting the application".
    ForcedDeleteApplication,
    /// `DeleteApplication` WITHOUT it, which the running-environment guard
    /// refuses: nothing is taken down at all.
    RefusedDeleteApplication,
}

/// One row of the table: how the environment is taken down and how many
/// environments the application holds when it happens.
struct Row {
    case: &'static str,
    taken_down_by: TakenDownBy,
    environments: usize,
}

/// One environment's inventory, as Elastic Beanstalk reports it: the group that
/// launches it and the instances that group launched.
struct Inventory {
    group_name: String,
    instances: Vec<String>,
}

/// Launch `environment` under [`APPLICATION`], wait for the launch to settle, and
/// report the inventory Elastic Beanstalk holds for it.
async fn launched(emulator: &Emulator, case: &str, environment: &str) -> Inventory {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert!(
        created.status == 200 || created.error_code() == "InvalidParameterValue",
        "case {case:?}: expected the application to exist, got {} and body {}",
        created.status,
        created.body
    );
    let launched = emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", environment),
                ("SolutionStackName", SOLUTION_STACK.as_str()),
                (
                    "OptionSettings.member.1.Namespace",
                    "aws:elasticbeanstalk:environment",
                ),
                ("OptionSettings.member.1.OptionName", "EnvironmentType"),
                ("OptionSettings.member.1.Value", "SingleInstance"),
            ],
        )
        .await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
        launched.status, launched.body
    );
    let described = emulator
        .call(
            "DescribeEnvironmentResources",
            &[("EnvironmentName", environment)],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironmentResources, got {} and body {}",
        described.status, described.body
    );
    let group_name = described
        .values_at("EnvironmentResources/AutoScalingGroups/member/Name")
        .first()
        .map(|name| (*name).to_string())
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the environment to name a group, got {}",
                described.body
            )
        });
    let instances: Vec<String> = described
        .values_at("EnvironmentResources/Instances/member/Id")
        .into_iter()
        .map(str::to_string)
        .collect();
    assert!(
        !instances.is_empty(),
        "case {case:?}: expected the environment to report the instances it runs, got {}",
        described.body
    );
    // An environment whose initial launch has not got past its first phase is not
    // one a termination can take down, so this waits for the CONDITION the calls
    // below need rather than for the clock.
    wait_for_status(emulator, case, environment, "Ready").await;
    Inventory {
        group_name,
        instances,
    }
}

/// Whether Auto Scaling still RUNS the group `group_name`: a group it has taken
/// away, and one whose delete has started, both count as released — "delete in
/// progress" is what it reports for a group whose instances it is still ending.
fn group_runs(emulator: &Emulator, group_name: &str) -> bool {
    let groups = autoscaling::service_state(emulator.engine().as_ref())
        .expect("the Auto Scaling store is reachable on this engine");
    let held = groups.lock().groups.get(group_name).map(|group| group.is_deleting());
    matches!(held, Some(false))
}

/// The state Amazon EC2 reports for each of `instances`, in order.
fn instance_states(emulator: &Emulator, instances: &[String]) -> Vec<Option<String>> {
    let ec2_state = ec2::service_state(emulator.engine().as_ref())
        .expect("the Amazon EC2 store is reachable on this engine");
    let store = ec2_state.lock();
    instances
        .iter()
        .map(|instance_id| {
            store
                .instances
                .get(instance_id)
                .map(|instance| instance.state.as_str().to_string())
        })
        .collect()
}

/// Whether Amazon EC2 still RUNS the instance in `state`: one it holds no record
/// of, and one on its way out, are both released.
fn instance_runs(state: Option<&str>) -> bool {
    matches!(state, Some("pending" | "running"))
}

/// RULE: every call that takes an environment down releases the capacity it ran
/// on, and the delete the guard refuses releases none of it.
#[tokio::test]
async fn an_environment_taken_down_releases_its_group_and_instances() {
    let rows = [
        Row {
            case: "TerminateEnvironment",
            taken_down_by: TakenDownBy::TerminateEnvironment,
            environments: 1,
        },
        Row {
            case: "a forced DeleteApplication over one environment",
            taken_down_by: TakenDownBy::ForcedDeleteApplication,
            environments: 1,
        },
        Row {
            case: "a forced DeleteApplication over two environments",
            taken_down_by: TakenDownBy::ForcedDeleteApplication,
            environments: 2,
        },
        Row {
            case: "a DeleteApplication the guard refuses",
            taken_down_by: TakenDownBy::RefusedDeleteApplication,
            environments: 1,
        },
    ];
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::with_compute_services();
        let mut held: Vec<Inventory> = Vec::new();
        for ordinal in 0..row.environments {
            let environment = format!("release-env-{index}-{ordinal}");
            held.push(launched(&emulator, case, &environment).await);
        }
        // Every environment of the row runs its own group and its own instances
        // before anything takes it down, so what the calls below change is
        // visible.
        for inventory in &held {
            assert!(
                group_runs(&emulator, &inventory.group_name),
                "case {case:?}: expected Auto Scaling to run the group {:?} before the take-down",
                inventory.group_name
            );
            let states = instance_states(&emulator, &inventory.instances);
            assert!(
                states.iter().all(|state| instance_runs(state.as_deref())),
                "case {case:?}: expected Amazon EC2 to run the environment's instances before \
                 the take-down, got {states:?}"
            );
        }

        let answered = match row.taken_down_by {
            TakenDownBy::TerminateEnvironment => {
                emulator
                    .call(
                        "TerminateEnvironment",
                        &[("EnvironmentName", &format!("release-env-{index}-0"))],
                    )
                    .await
            }
            TakenDownBy::ForcedDeleteApplication => {
                emulator
                    .call(
                        "DeleteApplication",
                        &[
                            ("ApplicationName", APPLICATION),
                            ("TerminateEnvByForce", "true"),
                        ],
                    )
                    .await
            }
            TakenDownBy::RefusedDeleteApplication => {
                emulator
                    .call("DeleteApplication", &[("ApplicationName", APPLICATION)])
                    .await
            }
        };
        match row.taken_down_by {
            TakenDownBy::RefusedDeleteApplication => assert_eq!(
                answered.status, 400,
                "case {case:?}: expected the guard to refuse the delete, got {} and body {}",
                answered.status, answered.body
            ),
            _ => assert_eq!(
                answered.status, 200,
                "case {case:?}: expected the take-down to be served, got {} and body {}",
                answered.status, answered.body
            ),
        }

        let refused = row.taken_down_by == TakenDownBy::RefusedDeleteApplication;
        for inventory in &held {
            assert_eq!(
                group_runs(&emulator, &inventory.group_name),
                refused,
                "case {case:?}: expected Auto Scaling to {} the group {:?} after the call",
                if refused { "go on running" } else { "release" },
                inventory.group_name
            );
            let states = instance_states(&emulator, &inventory.instances);
            for (instance_id, state) in inventory.instances.iter().zip(states.iter()) {
                assert_eq!(
                    instance_runs(state.as_deref()),
                    refused,
                    "case {case:?}: expected Amazon EC2 to {} the instance {instance_id:?} after \
                     the call, got {state:?}",
                    if refused { "go on running" } else { "shut down" }
                );
            }
        }
    }
}
