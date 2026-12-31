// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the node family DATA TIERING may be asked for on.
//!
//! RULE: `DataTieringEnabled` is the setting of a node family rather than of a group —
//! "data tiering is only supported for replication groups using the r6gd node type. This
//! parameter must be set to true when using r6gd nodes" — so a create is refused whenever
//! the setting and the node type disagree, as the parameter COMBINATION it is
//! (`InvalidParameterCombinationException`, HTTP 400), and each direction of the
//! disagreement has its own sentence naming the node type the request asked for. A create
//! whose setting and node type agree is served and the group reports the tiering it got.
//!
//! The rows span what the rule generalises over: node types from the data-tiering family and
//! from the families outside it (Graviton and not, burstable and not, memory and general
//! purpose), at more than one size, with the setting asked for each way the member can be
//! written — true, false and left out.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts. The expected sentences are written out here on purpose: a test that built them
//! from the same constant the handler reads would pass whatever that constant said.

use crate::harness::{assert_refusal, params, Emulator, Reply};

/// The data-tiering node family, as `DataTieringEnabled` names it.
const SSD_FAMILY: &str = "cache.r6gd";

/// What one row expects of its create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The group is created, reporting data tiering in this state (`DataTiering` is
    /// `enabled | disabled`).
    Served(&'static str),
    /// 400 `InvalidParameterCombination`: the node type does not store on SSD.
    NotSupported,
    /// 400 `InvalidParameterCombination`: the node type does, and the setting is off.
    MustBeEnabled,
}

/// One row: the node type the group would run, the value the request writes for
/// `DataTieringEnabled` (`None` when it writes none) and what the create must answer.
struct TieringRow {
    node_type: &'static str,
    requested: Option<&'static str>,
    expected: Expected,
}

/// The node types below are `CacheNodeType`'s own catalogue
/// (`smithy_query(query="doc", shape="CreateCacheClusterMessage", member="CacheNodeType")`)
/// plus the data-tiering family the model publishes through `DataTieringEnabled` itself:
/// `cache.r6gd.<size>`, whose sizes start at `xlarge`.
const TIERING_ROWS: &[TieringRow] = &[
    TieringRow {
        node_type: "cache.r6gd.xlarge",
        requested: Some("true"),
        expected: Expected::Served("enabled"),
    },
    TieringRow {
        node_type: "cache.r6gd.4xlarge",
        requested: Some("true"),
        expected: Expected::Served("enabled"),
    },
    TieringRow {
        // "This parameter must be set to true when using r6gd nodes": a create that writes
        // nothing for it on that family asks for the tiering the family carries.
        node_type: "cache.r6gd.2xlarge",
        requested: None,
        expected: Expected::Served("enabled"),
    },
    TieringRow {
        node_type: "cache.r6gd.xlarge",
        requested: Some("false"),
        expected: Expected::MustBeEnabled,
    },
    TieringRow {
        node_type: "cache.r6gd.16xlarge",
        requested: Some("false"),
        expected: Expected::MustBeEnabled,
    },
    TieringRow {
        node_type: "cache.t4g.micro",
        requested: Some("true"),
        expected: Expected::NotSupported,
    },
    TieringRow {
        node_type: "cache.m7g.large",
        requested: Some("true"),
        expected: Expected::NotSupported,
    },
    TieringRow {
        // The family whose name EXTENDS the data-tiering one is not that family.
        node_type: "cache.r6g.large",
        requested: Some("true"),
        expected: Expected::NotSupported,
    },
    TieringRow {
        node_type: "cache.m5.4xlarge",
        requested: Some("true"),
        expected: Expected::NotSupported,
    },
    TieringRow {
        node_type: "cache.t3.medium",
        requested: Some("true"),
        expected: Expected::NotSupported,
    },
    TieringRow {
        node_type: "cache.t4g.micro",
        requested: Some("false"),
        expected: Expected::Served("disabled"),
    },
    TieringRow {
        node_type: "cache.r7g.large",
        requested: None,
        expected: Expected::Served("disabled"),
    },
];

/// `CreateReplicationGroup` for `id` on `node_type`, writing `requested` for
/// `DataTieringEnabled` where the row names one, with `extra` beside them.
async fn create_group(
    emulator: &Emulator,
    id: &str,
    node_type: &str,
    requested: Option<&str>,
    extra: &[(&str, &str)],
) -> Reply {
    let mut pairs = params(&[
        ("ReplicationGroupId", id),
        ("ReplicationGroupDescription", "a data tiering row"),
        ("CacheNodeType", node_type),
        ("Engine", "valkey"),
        ("NumCacheClusters", "1"),
    ]);
    if let Some(requested) = requested {
        pairs.extend(params(&[("DataTieringEnabled", requested)]));
    }
    pairs.extend(params(extra));
    emulator.call("CreateReplicationGroup", &pairs).await
}

/// Assert the account holds no replication group under `id`.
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
async fn data_tiering_holds_only_on_the_node_family_that_stores_on_disk() {
    let emulator = Emulator::new();

    for (index, row) in TIERING_ROWS.iter().enumerate() {
        let case = format!(
            "{} with DataTieringEnabled={}",
            row.node_type,
            row.requested.unwrap_or("unset")
        );
        let id = format!("tiering-{index}");
        let answered = create_group(&emulator, &id, row.node_type, row.requested, &[]).await;

        match row.expected {
            Expected::Served(reported) => {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: a setting the node type agrees with must be served, got {} {}",
                    answered.status, answered.body
                );
                assert_eq!(
                    answered.text("DataTiering"),
                    Some(reported),
                    "case {case:?}: the group must report DataTiering {reported}, got {}",
                    answered.body
                );
                // The node family is the group's for the rest of its life, so the stored
                // group reports the same thing.
                let read = emulator
                    .call(
                        "DescribeReplicationGroups",
                        &params(&[("ReplicationGroupId", id.as_str())]),
                    )
                    .await;
                assert_eq!(
                    read.text("DataTiering"),
                    Some(reported),
                    "case {case:?}: the stored group must report DataTiering {reported}, got {}",
                    read.body
                );
            }
            Expected::NotSupported => {
                assert!(
                    !row.node_type.starts_with(SSD_FAMILY),
                    "case {case:?}: this row is about a node type outside the data-tiering family"
                );
                assert_refusal(
                    &case,
                    &answered,
                    400,
                    "InvalidParameterCombination",
                    &format!(
                        "Data tiering is not supported for the node type {}.",
                        row.node_type
                    ),
                );
                assert_no_group(&emulator, &case, &id).await;
            }
            Expected::MustBeEnabled => {
                assert_refusal(
                    &case,
                    &answered,
                    400,
                    "InvalidParameterCombination",
                    &format!(
                        "When using the {} node type, you must enable data tiering.",
                        row.node_type
                    ),
                );
                assert_no_group(&emulator, &case, &id).await;
            }
        }
    }
}

#[tokio::test]
async fn the_tiering_rule_is_answered_before_any_resource_is_resolved() {
    // A create the rule refuses names a user group that does not exist: the refusal a client
    // sees is the one about its own members, because nothing of the account is resolved
    // until the request's shape holds together.
    let emulator = Emulator::new();
    let case = "data tiering on a node type outside the family, naming an absent user group";
    let refused = create_group(
        &emulator,
        "tiering-ordering",
        "cache.t4g.micro",
        Some("true"),
        &[
            ("TransitEncryptionEnabled", "true"),
            ("UserGroupIds.member.1", "no-such-user-group"),
        ],
    )
    .await;
    assert_refusal(
        case,
        &refused,
        400,
        "InvalidParameterCombination",
        "Data tiering is not supported for the node type cache.t4g.micro.",
    );
    assert_no_group(&emulator, case, "tiering-ordering").await;
}
