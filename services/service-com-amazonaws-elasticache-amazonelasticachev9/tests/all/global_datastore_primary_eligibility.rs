// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the primary a GLOBAL DATASTORE may be founded on.
//!
//! RULE: `CreateGlobalReplicationGroup` builds a datastore around an existing replication
//! group and replicates that group's whole configuration across Regions, so two facts of the
//! primary decide whether it can be founded at all: a datastore is not offered on the
//! burstable node families, whose capacity is shared rather than the node's own, and it needs
//! an engine version at or above the documented floor (Redis OSS 5.0.6, which every Valkey
//! line is past). A primary outside either is refused 400 `InvalidParameterValue` — the
//! node-type sentence is wholly fixed text, the version sentence carries the floor — and no
//! datastore is created: the primary goes on reporting no `GlobalReplicationGroupInfo`. The
//! identical call on the same primary, once it has been scaled to a supported node type or
//! upgraded past the floor, is served.
//!
//! The rows span what the rule generalises over: node types from the burstable families
//! (Graviton and not, at more than one size) beside the general purpose and memory optimized
//! families that carry a datastore, and engine versions below, at and above the floor, on
//! both engines that replicate.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts. Nothing sleeps for a span: a group is waited for by LOOKING AGAIN at its status.
//! The expected sentences are written out here on purpose: a test that built them from the
//! same constant the handler reads would pass whatever that constant said.

use crate::harness::{assert_refusal, params, poll_replication_group_available, Emulator, Reply};

/// How ElastiCache refuses a datastore whose primary runs a node type it is not offered on.
const NODE_TYPE_UNSUPPORTED: &str = "Global replication group is not supported for the node type.";

/// How ElastiCache refuses a datastore whose primary runs an engine version below the floor.
const BELOW_THE_FLOOR: &str = "Global Replication Group requires minimum 5.0.6 version. Please \
                               upgrade to 5.0.6 or higher before retrying.";

/// One primary row: the case, the node type and engine version the primary runs, and the
/// sentence `CreateGlobalReplicationGroup` must refuse it with — `None` when the primary is
/// one a datastore may be founded on.
struct PrimaryRow {
    case: &'static str,
    engine: &'static str,
    engine_version: &'static str,
    node_type: &'static str,
    refused_with: Option<&'static str>,
}

/// The node types are `CacheNodeType`'s own catalogue and the versions
/// `DescribeCacheEngineVersions`'s, so each row names a primary this service can really
/// create.
const PRIMARY_ROWS: &[PrimaryRow] = &[
    PrimaryRow {
        case: "a Graviton burstable primary",
        engine: "redis",
        engine_version: "7.1",
        node_type: "cache.t4g.micro",
        refused_with: Some(NODE_TYPE_UNSUPPORTED),
    },
    PrimaryRow {
        case: "a larger burstable primary that is not Graviton",
        engine: "redis",
        engine_version: "7.1",
        node_type: "cache.t3.medium",
        refused_with: Some(NODE_TYPE_UNSUPPORTED),
    },
    PrimaryRow {
        case: "a burstable primary of the oldest burstable family",
        engine: "valkey",
        engine_version: "8.0",
        node_type: "cache.t2.small",
        refused_with: Some(NODE_TYPE_UNSUPPORTED),
    },
    PrimaryRow {
        case: "a primary below the engine version floor",
        engine: "redis",
        engine_version: "4.0.10",
        node_type: "cache.m5.large",
        refused_with: Some(BELOW_THE_FLOOR),
    },
    PrimaryRow {
        case: "a primary AT the engine version floor",
        engine: "redis",
        engine_version: "5.0.6",
        node_type: "cache.m5.large",
        refused_with: None,
    },
    PrimaryRow {
        case: "a general purpose primary above the floor",
        engine: "redis",
        engine_version: "7.1",
        node_type: "cache.m5.large",
        refused_with: None,
    },
    PrimaryRow {
        case: "a memory optimized Graviton primary",
        engine: "valkey",
        engine_version: "8.0",
        node_type: "cache.r6g.large",
        refused_with: None,
    },
    PrimaryRow {
        case: "a memory optimized primary of the newest generation",
        engine: "valkey",
        engine_version: "9.0",
        node_type: "cache.r7g.large",
        refused_with: None,
    },
];

/// Create the replication group `id` and wait for it to settle at `available` — a datastore
/// is founded on a group that is ready.
async fn settled_primary(
    emulator: &Emulator,
    case: &str,
    id: &str,
    extra: &[(&str, &str)],
) -> Reply {
    let mut pairs = params(&[
        ("ReplicationGroupId", id),
        ("ReplicationGroupDescription", "a datastore primary"),
        ("NumCacheClusters", "1"),
    ]);
    pairs.extend(params(extra));
    let created = emulator.call("CreateReplicationGroup", &pairs).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the primary must be created, got {} {}",
        created.status, created.body
    );
    poll_replication_group_available(emulator, case, id).await
}

/// `CreateGlobalReplicationGroup` over the primary `id`, with `suffix` as the datastore's.
async fn found_datastore(emulator: &Emulator, suffix: &str, id: &str) -> Reply {
    emulator
        .call(
            "CreateGlobalReplicationGroup",
            &params(&[
                ("GlobalReplicationGroupIdSuffix", suffix),
                ("PrimaryReplicationGroupId", id),
            ]),
        )
        .await
}

/// The datastore the replication group `id` belongs to, as the group itself reports it.
async fn reported_membership(emulator: &Emulator, id: &str) -> Option<String> {
    let read = emulator
        .call(
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", id)]),
        )
        .await;
    read.text("GlobalReplicationGroupInfo/GlobalReplicationGroupId")
        .map(str::to_string)
}

#[tokio::test]
async fn a_datastore_is_founded_only_on_a_primary_whose_shape_carries_one() {
    let emulator = Emulator::new();

    for (index, row) in PRIMARY_ROWS.iter().enumerate() {
        let id = format!("ds-primary-{index}");
        settled_primary(
            &emulator,
            row.case,
            &id,
            &[
                ("Engine", row.engine),
                ("EngineVersion", row.engine_version),
                ("CacheNodeType", row.node_type),
            ],
        )
        .await;

        let suffix = format!("ds-{index}");
        let answered = found_datastore(&emulator, &suffix, &id).await;
        match row.refused_with {
            Some(message) => {
                assert_refusal(row.case, &answered, 400, "InvalidParameterValue", message);
                // Nothing was created: the primary goes on belonging to no datastore.
                assert_eq!(
                    reported_membership(&emulator, &id).await,
                    None,
                    "case {:?}: a refused call must leave the primary in no datastore",
                    row.case
                );
            }
            None => {
                assert_eq!(
                    answered.status, 200,
                    "case {:?}: an eligible primary must be served, got {} {}",
                    row.case, answered.status, answered.body
                );
                let founded = answered
                    .text("GlobalReplicationGroupId")
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    founded.ends_with(&suffix),
                    "case {:?}: the datastore must carry the suffix it was given, got {}",
                    row.case,
                    answered.body
                );
                assert_eq!(
                    reported_membership(&emulator, &id).await,
                    Some(founded),
                    "case {:?}: the primary must report the datastore it now belongs to",
                    row.case
                );
            }
        }
    }
}

#[tokio::test]
async fn the_same_primary_is_accepted_once_it_is_scaled_onto_a_supported_node() {
    let emulator = Emulator::new();
    let case = "a burstable primary, scaled";
    settled_primary(
        &emulator,
        case,
        "ds-scaled",
        &[
            ("Engine", "redis"),
            ("EngineVersion", "7.1"),
            ("CacheNodeType", "cache.t4g.micro"),
        ],
    )
    .await;
    assert_refusal(
        case,
        &found_datastore(&emulator, "ds-scaled-suffix", "ds-scaled").await,
        400,
        "InvalidParameterValue",
        NODE_TYPE_UNSUPPORTED,
    );

    let scaled = emulator
        .call(
            "ModifyReplicationGroup",
            &params(&[
                ("ReplicationGroupId", "ds-scaled"),
                ("CacheNodeType", "cache.m5.large"),
                ("ApplyImmediately", "true"),
            ]),
        )
        .await;
    assert_eq!(
        scaled.status, 200,
        "case {case:?}: the scaling must be accepted, got {} {}",
        scaled.status, scaled.body
    );
    poll_replication_group_available(&emulator, case, "ds-scaled").await;

    let served = found_datastore(&emulator, "ds-scaled-suffix", "ds-scaled").await;
    assert_eq!(
        served.status, 200,
        "case {case:?}: the identical call must be served once the primary is scaled, got {} {}",
        served.status, served.body
    );
}

#[tokio::test]
async fn the_same_primary_is_accepted_once_it_is_upgraded_past_the_floor() {
    let emulator = Emulator::new();
    let case = "a primary below the floor, upgraded";
    settled_primary(
        &emulator,
        case,
        "ds-upgraded",
        &[
            ("Engine", "redis"),
            ("EngineVersion", "4.0.10"),
            ("CacheNodeType", "cache.m5.large"),
        ],
    )
    .await;
    assert_refusal(
        case,
        &found_datastore(&emulator, "ds-upgraded-suffix", "ds-upgraded").await,
        400,
        "InvalidParameterValue",
        BELOW_THE_FLOOR,
    );

    let upgraded = emulator
        .call(
            "ModifyReplicationGroup",
            &params(&[
                ("ReplicationGroupId", "ds-upgraded"),
                ("EngineVersion", "5.0.6"),
                ("ApplyImmediately", "true"),
            ]),
        )
        .await;
    assert_eq!(
        upgraded.status, 200,
        "case {case:?}: the upgrade must be accepted, got {} {}",
        upgraded.status, upgraded.body
    );
    poll_replication_group_available(&emulator, case, "ds-upgraded").await;

    let served = found_datastore(&emulator, "ds-upgraded-suffix", "ds-upgraded").await;
    assert_eq!(
        served.status, 200,
        "case {case:?}: the identical call must be served once the primary is upgraded, got {} {}",
        served.status, served.body
    );
}
