// SPDX-License-Identifier: CC0-1.0

//! WHICH Amazon EC2 placement group a cluster's primary nodes really join, end to end over
//! the wire.
//!
//! THE RULE: the strategy a `PlacementGroupConfigs` entry states for an instance role is the
//! strategy that role is really placed under, and a described cluster reports the placement
//! groups it HAS under that strategy. An entry that states NO strategy takes the one Amazon
//! EMR applies to its role — "starting with Amazon EMR release 5.23.0, the only supported
//! placement strategy is `SPREAD` for the `MASTER` instance role"
//! (`PlacementGroupConfig$PlacementStrategy` doc) — so the cluster is described with that
//! strategy rather than with a missing member. An entry that states the `NONE` strategy of
//! `com.amazonaws.emr#PlacementGroupStrategy` asks for no placement group at all: no group is
//! created for its role, the role's instances join none, and the cluster reports none —
//! whatever placement Amazon EMR would otherwise have applied to that role on its own.
//!
//! Amazon EC2 and IAM are mounted BESIDE Amazon EMR on one engine, through the harness
//! `tests/all/launch_reference_validation.rs` owns, and WHERE each primary node ended up is
//! read with Amazon EC2's own `DescribeInstances` — never through anything this suite handed
//! Amazon EMR — so a cluster that claims a placement it never made cannot pass.
//!
//! The rows differ along what the rule generalises over: the strategy the entry states
//! (`SPREAD`, `NONE`), an entry that states none at all, and a launch that configures no
//! placement group whatsoever.

use serde_json::{json, Value};

use crate::launch_reference_validation::{
    cluster_in, describe, emr, harness, identities, launch, multi_primary, subnet, Harness,
    READY_STATES, SERVICE_ROLE,
};

/// How many primary nodes a multi-primary cluster runs, which is the topology a placement
/// group of the primaries is offered on.
const PRIMARY_NODES: usize = 3;

/// One row: the `PlacementGroupConfigs` the launch carries, what `DescribeCluster` must then
/// report for `Cluster$PlacementGroups`, and whether the primaries are placed in a group at
/// all.
struct Row {
    case: &'static str,
    /// The member as the launch carries it, or `None` for a launch that omits it.
    configs: Option<Value>,
    /// `(InstanceRole, PlacementStrategy)` per group the cluster must report, or `None` for a
    /// row whose reported configuration is not this rule's subject (a launch that configured
    /// nothing has no entry to report the strategy of).
    reported: Option<Vec<(&'static str, &'static str)>>,
    /// Whether every primary node must be in ONE Amazon EC2 placement group.
    placed: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an entry that states no strategy",
            configs: Some(json!([{ "InstanceRole": "MASTER" }])),
            reported: Some(vec![("MASTER", "SPREAD")]),
            placed: true,
        },
        Row {
            case: "an entry that states SPREAD",
            configs: Some(json!([{ "InstanceRole": "MASTER", "PlacementStrategy": "SPREAD" }])),
            reported: Some(vec![("MASTER", "SPREAD")]),
            placed: true,
        },
        Row {
            case: "an entry that states NONE",
            configs: Some(json!([{ "InstanceRole": "MASTER", "PlacementStrategy": "NONE" }])),
            reported: Some(vec![]),
            placed: false,
        },
        Row {
            case: "a launch carrying no placement group configuration",
            configs: None,
            reported: None,
            placed: true,
        },
    ]
}

/// The Amazon EC2 instance ids `ListInstances` reports for the PRIMARY nodes of `cluster_id`,
/// looked for until there are as many as the cluster's topology runs.
async fn primary_instance_ids(harness: &Harness, case: &str, cluster_id: &str) -> Vec<String> {
    let listed = emr(
        &harness.router,
        "ListInstances",
        json!({ "ClusterId": cluster_id, "InstanceGroupTypes": ["MASTER"] }),
    )
    .await;
    let ids: Vec<String> = listed["Instances"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|instance| instance["Ec2InstanceId"].as_str().map(str::to_string))
        .collect();
    assert_eq!(
        ids.len(),
        PRIMARY_NODES,
        "case {case:?}: the cluster must report one Amazon EC2 instance per primary node, \
         got {listed}"
    );
    ids
}

/// The placement group Amazon EC2 itself reports the instance `instance_id` in, as the empty
/// string for an instance that is in none (`Placement$GroupName`).
async fn placement_group_of(harness: &Harness, case: &str, instance_id: &str) -> String {
    let answer = harness
        .ec2
        .describe_instances()
        .instance_ids(instance_id)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must describe {instance_id}: {error:?}")
        });
    let reservations = answer.reservations();
    let instance = reservations
        .iter()
        .flat_map(::aws_sdk_ec2::types::Reservation::instances)
        .find(|instance| instance.instance_id() == Some(instance_id))
        .unwrap_or_else(|| {
            panic!("case {case:?}: EC2 must hold the instance {instance_id}, got {answer:?}")
        });
    instance
        .placement()
        .and_then(::aws_sdk_ec2::types::Placement::group_name)
        .unwrap_or_default()
        .to_string()
}

/// `(InstanceRole, PlacementStrategy)` per placement group a described cluster reports.
fn reported_groups(cluster: &Value) -> Vec<(String, String)> {
    cluster["PlacementGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|group| {
            (
                group["InstanceRole"].as_str().unwrap_or_default().to_string(),
                group["PlacementStrategy"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// THE RULE over the whole table.
#[tokio::test]
async fn the_strategy_an_entry_states_is_the_placement_its_role_really_gets() {
    let harness = harness();
    identities(&harness).await;
    let subnet_id = subnet(&harness).await;

    for row in rows() {
        let case = row.case;
        let cluster_id = launch(
            &harness,
            case,
            &subnet_id,
            SERVICE_ROLE,
            multi_primary(),
            row.configs.clone(),
        )
        .await;
        // The cluster has to be UP before its capacity can be read: the nodes are launched in
        // Amazon EC2 while it comes up.
        cluster_in(&harness, case, &cluster_id, &READY_STATES).await;

        if let Some(expected) = row.reported {
            let cluster = describe(&harness, &cluster_id).await;
            let reported = reported_groups(&cluster);
            let expected: Vec<(String, String)> = expected
                .iter()
                .map(|(role, strategy)| ((*role).to_string(), (*strategy).to_string()))
                .collect();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected PlacementGroups {expected:?}, got {cluster}"
            );
        }

        // WHERE the primaries really are, read in the service that owns instances.
        let mut names: Vec<String> = Vec::new();
        for instance_id in primary_instance_ids(&harness, case, &cluster_id).await {
            names.push(placement_group_of(&harness, case, &instance_id).await);
        }
        if row.placed {
            let first = names.first().cloned().unwrap_or_default();
            assert!(
                !first.is_empty(),
                "case {case:?}: every primary must be in a placement group, got {names:?}"
            );
            assert!(
                names.iter().all(|name| *name == first),
                "case {case:?}: the primaries share ONE placement group, got {names:?}"
            );
            // The group Amazon EC2 holds under that name is a spread group, which is what
            // places the primaries on distinct hardware.
            let held = harness
                .ec2
                .describe_placement_groups()
                .group_names(&first)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: EC2 must describe the group {first}: {error:?}")
                });
            let strategy = held
                .placement_groups()
                .iter()
                .find(|group| group.group_name() == Some(first.as_str()))
                .and_then(|group| group.strategy())
                .map(|strategy| strategy.as_str().to_string())
                .unwrap_or_default();
            assert_eq!(
                strategy, "spread",
                "case {case:?}: the primaries' group is a spread group, got {strategy:?}"
            );
        } else {
            assert!(
                names.iter().all(String::is_empty),
                "case {case:?}: no primary may be in a placement group, got {names:?}"
            );
        }
    }
}
