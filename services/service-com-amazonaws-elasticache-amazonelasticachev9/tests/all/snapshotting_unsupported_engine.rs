// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the refusal a cache cluster call earns when it carries a
//! SNAPSHOTTING parameter while the engine the cluster runs takes no snapshots.
//!
//! The rule under test: **a node-based cache cluster call that names a
//! snapshotting parameter for an engine without snapshot support is refused
//! `InvalidParameterCombination` (HTTP 400) with ElastiCache's capability
//! sentence — `Engine does not support snapshotting.` followed by `<the
//! parameter> parameter should not be specified.` — and the same parameter is
//! accepted on an engine that does snapshot**. The gate is keyed to the engine's
//! CAPABILITY, so it states one sentence whichever of those parameters was sent
//! and whichever call sent it, and it says nothing about the value.
//!
//! The rows differ along what the rule generalises over: which snapshotting
//! parameter the request names, which call names it (the create and the modify),
//! and which engine the cluster runs — the one with no snapshots, and the two
//! that have them, where the very same parameter is served.
//!
//! The expected sentences are written out here rather than read from the service,
//! so a change to the wording this service answers with fails these tests. Every
//! assertion goes over the wire through the same router the production emulator
//! mounts, and the rows that modify a cluster LOOK AGAIN until it reports settled
//! rather than waiting a fixed time.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::create_available_cluster;
use crate::harness::{assert_refusal, cluster_create_params, params, snapshot, Emulator};

/// The engine a cache cluster runs that takes no snapshots at all, and one that
/// does: both are entries of the engines a cluster may run
/// (`state::ENGINES`), so no row names an engine this service would refuse on
/// another ground.
const ENGINE_WITHOUT_SNAPSHOTS: &str = "memcached";
const ENGINE_WITH_SNAPSHOTS: &str = state::DEFAULT_ENGINE;

/// AWS's refusal sentence for such a call: the capability sentence, then the
/// parameter it should not have carried, spelled as prose.
fn unsupported_sentence(parameter: &str) -> String {
    format!("Engine does not support snapshotting. {parameter} parameter should not be specified.")
}

/// The modelled error and status such a call is refused with
/// (`InvalidParameterCombinationException`, `awsQueryError`
/// `InvalidParameterCombination`, httpError 400 — `smithy_query(query="operation",
/// operation="CreateCacheCluster")`).
const REFUSED_STATUS: u16 = 400;
const REFUSED_CODE: &str = "InvalidParameterCombination";

/// Every snapshotting parameter `CreateCacheCluster` takes, the value a row sends
/// for it, and the prose the sentence names it by.
///
/// Source: the note each of these members carries in this service's own model —
/// "This parameter is only valid if the `Engine` parameter is `redis`"
/// (`smithy_query(query="doc", shape="CreateCacheClusterMessage",
/// member="SnapshotRetentionLimit")`, and the same note on `SnapshotName` and
/// `SnapshotWindow`) — so the catalogue is the service's rather than this suite's.
const SNAPSHOTTING_MEMBERS: &[(&str, &str, &str)] = &[
    ("SnapshotRetentionLimit", "5", "Snapshot retention limit"),
    ("SnapshotWindow", "05:00-09:00", "Snapshot window"),
    ("SnapshotName", "a-stored-snapshot", "Snapshot name"),
];

/// Those of them `ModifyCacheCluster` takes as well: a modify restores from no
/// snapshot, so `SnapshotName` is not one of its members.
const MODIFIABLE_SNAPSHOTTING_MEMBERS: &[(&str, &str, &str)] = &[
    ("SnapshotRetentionLimit", "5", "Snapshot retention limit"),
    ("SnapshotWindow", "05:00-09:00", "Snapshot window"),
];

#[tokio::test]
async fn a_create_naming_a_snapshotting_parameter_for_an_engine_without_snapshots_is_refused() {
    let emulator = Emulator::new();

    for (member, value, parameter) in SNAPSHOTTING_MEMBERS {
        let case = format!("CreateCacheCluster carrying {member} on {ENGINE_WITHOUT_SNAPSHOTS}");
        let reply = emulator
            .call(
                "CreateCacheCluster",
                &cluster_create_params(
                    &format!("no-snapshots-{}", member.to_ascii_lowercase()),
                    &[("Engine", ENGINE_WITHOUT_SNAPSHOTS), (member, value)],
                ),
            )
            .await;
        assert_refusal(
            &case,
            &reply,
            REFUSED_STATUS,
            REFUSED_CODE,
            &unsupported_sentence(parameter),
        );
    }
}

#[tokio::test]
async fn a_modify_naming_a_snapshotting_parameter_for_an_engine_without_snapshots_is_refused() {
    let emulator = Emulator::new();
    let cluster = "no-snapshots-modified";
    create_available_cluster(&emulator, cluster, &[("Engine", ENGINE_WITHOUT_SNAPSHOTS)]).await;

    for (member, value, parameter) in MODIFIABLE_SNAPSHOTTING_MEMBERS {
        let case = format!("ModifyCacheCluster carrying {member} on {ENGINE_WITHOUT_SNAPSHOTS}");
        let reply = emulator
            .call(
                "ModifyCacheCluster",
                &params(&[
                    ("CacheClusterId", cluster),
                    ("ApplyImmediately", "true"),
                    (member, value),
                ]),
            )
            .await;
        assert_refusal(
            &case,
            &reply,
            REFUSED_STATUS,
            REFUSED_CODE,
            &unsupported_sentence(parameter),
        );
    }
}

#[tokio::test]
async fn the_same_parameters_are_served_on_an_engine_that_does_snapshot() {
    let emulator = Emulator::new();

    // The create takes each of them, and the cluster reports what it was asked
    // for: the gate is the engine's capability, not the parameter's name.
    for (member, value, _) in MODIFIABLE_SNAPSHOTTING_MEMBERS {
        let case = format!("CreateCacheCluster carrying {member} on {ENGINE_WITH_SNAPSHOTS}");
        let reply = emulator
            .call(
                "CreateCacheCluster",
                &cluster_create_params(
                    &format!("snapshots-{}", member.to_ascii_lowercase()),
                    &[("Engine", ENGINE_WITH_SNAPSHOTS), (member, value)],
                ),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected the create to be served, got {} {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.text(&format!("CacheCluster/{member}")),
            Some(*value),
            "case {case:?}: expected {member} {value:?} to be stored, got {:?}",
            reply.text(&format!("CacheCluster/{member}"))
        );
    }

    // And so does a create that RESTORES from a snapshot this account holds,
    // which is what `SnapshotName` asks for.
    let case = "CreateCacheCluster restoring a snapshot";
    let source = "snapshots-source";
    create_available_cluster(&emulator, source, &[("Engine", ENGINE_WITH_SNAPSHOTS)]).await;
    snapshot(&emulator, "a-stored-snapshot", source).await;
    let restored = emulator
        .call(
            "CreateCacheCluster",
            &cluster_create_params(
                "snapshots-restored",
                &[
                    ("Engine", ENGINE_WITH_SNAPSHOTS),
                    ("SnapshotName", "a-stored-snapshot"),
                ],
            ),
        )
        .await;
    assert_eq!(
        restored.status, 200,
        "case {case:?}: expected the restore to be served, got {} {}",
        restored.status, restored.body
    );
}
