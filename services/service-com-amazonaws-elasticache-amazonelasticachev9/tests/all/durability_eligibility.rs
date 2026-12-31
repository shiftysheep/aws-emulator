// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the shape a DURABILITY setting may be asked for on.
//!
//! RULE: `Durability` ("specifies the durability setting for the replication group") is
//! offered on cluster mode enabled replication groups running a node type that carries it —
//! the Graviton general purpose, compute optimized and memory optimized families of
//! `CacheNodeType`'s catalogue, which excludes the burstable ones and the families that are
//! not Graviton. A create that names the member for any other shape is refused and creates
//! nothing: the cluster mode half is the parameter COMBINATION it is
//! (`InvalidParameterCombinationException`, HTTP 400) and the node-type half the bad
//! parameter VALUE (`InvalidParameterValueException`, HTTP 400). The identical create with
//! `Durability` left out is served, so the refusals are that member's rule speaking rather
//! than the shape being refused outright.
//!
//! The rows span what the rule generalises over: every value the modelled `Durability`
//! enumeration accepts, each way a request asks for (or leaves out) cluster mode, and node
//! types from each class of the catalogue — Graviton memory and general purpose, Graviton
//! burstable, and the x86 families of those same classes — at more than one size.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts. The expected sentences are written out here on purpose: a test that built them
//! from the same constant the handler reads would pass whatever that constant said.

use service_com_amazonaws_elasticache_amazonelasticachev9::ops::types::DURABILITY_VALUES;

use crate::harness::{assert_refusal, params, Emulator, Reply};

/// How ElastiCache refuses a durability setting on a group that is not cluster mode
/// enabled: wholly fixed text, with no trailing stop.
const NEEDS_CLUSTER_MODE: &str = "Durability is supported only when cluster mode is enabled";

/// How ElastiCache refuses a durability setting on a node type that does not offer it.
const NODE_TYPE_UNSUPPORTED: &str =
    "Durability is not supported for the node type selected. Please select a supported node type.";

/// What one row expects of the create that names `Durability`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The group is created and reports the setting.
    Served,
    /// 400 `InvalidParameterCombination` carrying [`NEEDS_CLUSTER_MODE`].
    NeedsClusterMode,
    /// 400 `InvalidParameterValue` carrying [`NODE_TYPE_UNSUPPORTED`].
    NodeType,
}

/// One shape row: the case name, the node type the group would run, the members that settle
/// its cluster mode, and what a create naming `Durability` on that shape must answer.
struct ShapeRow {
    case: &'static str,
    node_type: &'static str,
    cluster_mode: &'static [(&'static str, &'static str)],
    expected: Expected,
}

/// The node types each row runs, from `CacheNodeType`'s own catalogue
/// (`smithy_query(query="doc", shape="CreateCacheClusterMessage", member="CacheNodeType")`):
/// the Graviton memory optimized (R7g, R6g) and general purpose (M7g, M6g) families carry
/// durability, the Graviton burstable family (T4g) does not, and neither do the x86 families
/// of the same classes (M5, R5, T3).
const SHAPE_ROWS: &[ShapeRow] = &[
    ShapeRow {
        case: "a Graviton general purpose node with cluster mode enabled",
        node_type: "cache.m7g.large",
        cluster_mode: &[("ClusterMode", "enabled"), ("NumNodeGroups", "1")],
        expected: Expected::Served,
    },
    ShapeRow {
        case: "a larger Graviton general purpose node, cluster mode from the shard count",
        node_type: "cache.m6g.2xlarge",
        cluster_mode: &[("NumNodeGroups", "2"), ("ReplicasPerNodeGroup", "0")],
        expected: Expected::Served,
    },
    ShapeRow {
        case: "a Graviton memory optimized node with cluster mode enabled",
        node_type: "cache.r7g.xlarge",
        cluster_mode: &[("ClusterMode", "enabled"), ("NumNodeGroups", "1")],
        expected: Expected::Served,
    },
    ShapeRow {
        case: "a Graviton memory optimized node of an older generation",
        node_type: "cache.r6g.large",
        cluster_mode: &[("ClusterMode", "enabled"), ("NumNodeGroups", "1")],
        expected: Expected::Served,
    },
    ShapeRow {
        case: "a supported node with nothing asking for cluster mode",
        node_type: "cache.m7g.large",
        cluster_mode: &[("NumCacheClusters", "2")],
        expected: Expected::NeedsClusterMode,
    },
    ShapeRow {
        case: "a supported node with cluster mode named disabled",
        node_type: "cache.r7g.large",
        cluster_mode: &[("ClusterMode", "disabled"), ("NumCacheClusters", "1")],
        expected: Expected::NeedsClusterMode,
    },
    ShapeRow {
        case: "a supported node part-way through the cluster mode migration",
        node_type: "cache.m7g.large",
        cluster_mode: &[("ClusterMode", "compatible"), ("NumCacheClusters", "1")],
        expected: Expected::NeedsClusterMode,
    },
    ShapeRow {
        case: "an unsupported node with nothing asking for cluster mode",
        node_type: "cache.t4g.micro",
        cluster_mode: &[("NumCacheClusters", "1")],
        expected: Expected::NeedsClusterMode,
    },
    ShapeRow {
        case: "a Graviton burstable node with cluster mode enabled",
        node_type: "cache.t4g.micro",
        cluster_mode: &[
            ("ClusterMode", "enabled"),
            ("NumNodeGroups", "1"),
            ("ReplicasPerNodeGroup", "1"),
        ],
        expected: Expected::NodeType,
    },
    ShapeRow {
        case: "a larger Graviton burstable node with cluster mode enabled",
        node_type: "cache.t4g.medium",
        cluster_mode: &[("ClusterMode", "enabled"), ("NumNodeGroups", "1")],
        expected: Expected::NodeType,
    },
    ShapeRow {
        case: "a burstable node that is not Graviton",
        node_type: "cache.t3.small",
        cluster_mode: &[("ClusterMode", "enabled"), ("NumNodeGroups", "1")],
        expected: Expected::NodeType,
    },
    ShapeRow {
        case: "a general purpose node that is not Graviton",
        node_type: "cache.m5.large",
        cluster_mode: &[("ClusterMode", "enabled"), ("NumNodeGroups", "1")],
        expected: Expected::NodeType,
    },
    ShapeRow {
        case: "a memory optimized node that is not Graviton",
        node_type: "cache.r5.2xlarge",
        cluster_mode: &[("ClusterMode", "enabled"), ("NumNodeGroups", "1")],
        expected: Expected::NodeType,
    },
];

/// `CreateReplicationGroup` for `id` on `node_type`, with `extra` beside the members every
/// such create needs.
async fn create_group(
    emulator: &Emulator,
    id: &str,
    node_type: &str,
    extra: &[(&str, &str)],
) -> Reply {
    let mut pairs = params(&[
        ("ReplicationGroupId", id),
        ("ReplicationGroupDescription", "a durability row"),
        ("CacheNodeType", node_type),
        ("Engine", "valkey"),
    ]);
    pairs.extend(params(extra));
    emulator.call("CreateReplicationGroup", &pairs).await
}

/// Assert the account holds no replication group under `id`: a refused create must store
/// nothing at all.
async fn assert_no_group(emulator: &Emulator, case: &str, id: &str) {
    let read = emulator
        .call(
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", id)]),
        )
        .await;
    assert_eq!(
        read.error_code(),
        "ReplicationGroupNotFoundFault",
        "case {case:?}: a refused create must store no group under {id}, got {}",
        read.body
    );
}

#[tokio::test]
async fn durability_is_offered_only_on_a_cluster_mode_group_whose_node_type_carries_it() {
    let emulator = Emulator::new();

    for (row_index, row) in SHAPE_ROWS.iter().enumerate() {
        // Every value the modelled enumeration accepts asks for the feature, so each row is
        // judged for each of them.
        for (value_index, durability) in DURABILITY_VALUES.iter().enumerate() {
            let case = format!("{} with Durability={durability}", row.case);
            let id = format!("dur-{row_index}-{value_index}");
            let mut extra = vec![("Durability", *durability)];
            extra.extend_from_slice(row.cluster_mode);
            let answered = create_group(&emulator, &id, row.node_type, &extra).await;

            match row.expected {
                Expected::Served => {
                    assert_eq!(
                        answered.status, 200,
                        "case {case:?}: a supported shape must be served, got {} {}",
                        answered.status, answered.body
                    );
                    assert_eq!(
                        answered.text("Durability"),
                        Some(*durability),
                        "case {case:?}: the group must report the setting it was given, got {}",
                        answered.body
                    );
                }
                Expected::NeedsClusterMode => {
                    assert_refusal(
                        &case,
                        &answered,
                        400,
                        "InvalidParameterCombination",
                        NEEDS_CLUSTER_MODE,
                    );
                    assert_no_group(&emulator, &case, &id).await;
                }
                Expected::NodeType => {
                    assert_refusal(
                        &case,
                        &answered,
                        400,
                        "InvalidParameterValue",
                        NODE_TYPE_UNSUPPORTED,
                    );
                    assert_no_group(&emulator, &case, &id).await;
                }
            }
        }
    }
}

#[tokio::test]
async fn the_same_shape_without_the_member_is_served() {
    // The control for every refused row: the rule is the MEMBER's, so the identical create
    // with `Durability` left out is served on each of those shapes and the group it makes
    // reports no durability setting at all.
    let emulator = Emulator::new();

    for (index, row) in SHAPE_ROWS
        .iter()
        .filter(|row| row.expected != Expected::Served)
        .enumerate()
    {
        let case = format!("{} without Durability", row.case);
        let id = format!("dur-control-{index}");
        let answered = create_group(&emulator, &id, row.node_type, row.cluster_mode).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the same create without the member must be served, got {} {}",
            answered.status, answered.body
        );
        assert_eq!(
            answered.text("Durability"),
            None,
            "case {case:?}: a group created with no durability setting reports none, got {}",
            answered.body
        );
    }
}

#[tokio::test]
async fn the_cluster_mode_rule_is_answered_before_any_resource_is_resolved() {
    // A create whose shape the rule refuses names a user group that does not exist: the
    // refusal a client sees is the one about its own members, because nothing of the
    // account is resolved until the request's shape holds together.
    let emulator = Emulator::new();
    let refused = create_group(
        &emulator,
        "dur-ordering",
        "cache.m7g.large",
        &[
            ("Durability", "async"),
            ("ClusterMode", "disabled"),
            ("NumCacheClusters", "2"),
            ("TransitEncryptionEnabled", "true"),
            ("UserGroupIds.member.1", "no-such-user-group"),
        ],
    )
    .await;
    assert_refusal(
        "a shape the durability rule refuses that also names an absent user group",
        &refused,
        400,
        "InvalidParameterCombination",
        NEEDS_CLUSTER_MODE,
    );
    assert_no_group(
        &emulator,
        "a shape the durability rule refuses that also names an absent user group",
        "dur-ordering",
    )
    .await;
}
