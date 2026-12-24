// SPDX-License-Identifier: CC0-1.0

//! The ENGINE VERSION a Global datastore reports is the one its primary's own nodes publish.
//!
//! RULE: a resource of this service reports the engine RELEASE it runs — ElastiCache names
//! some engine versions by their version LINE alone (`6.2`, `7.1`, `8.0`), which is the
//! spelling a create has to send and the one `DescribeCacheEngineVersions` publishes, while a
//! cache running that line reports the release behind it — so every read of one resource's
//! engine version, and of a configuration another resource DERIVES from it, answers that same
//! string. `CreateGlobalReplicationGroup` takes no engine or version member at all
//! (`smithy_query(query="operation",operation="CreateGlobalReplicationGroup")`: its input is
//! `GlobalReplicationGroupIdSuffix`, `PrimaryReplicationGroupId`,
//! `GlobalReplicationGroupDescription` and `Tags`), so the datastore's whole configuration is
//! its primary's: `GlobalReplicationGroup$EngineVersion` is the very value
//! `DescribeCacheClusters` publishes for that primary's member cache clusters, and the two
//! reads never disagree.
//!
//! The rows span what the rule generalises over: WHICH engine the primary runs, and whether
//! the version the create named is a version LINE ElastiCache publishes a release behind, a
//! version that already names its patch release, or no version at all (the service's own
//! default).
//!
//! Every assertion goes over the wire — `awsQuery` form-urlencoded requests through the
//! production router — and the version the datastore is held to is read back from the member
//! cluster rather than written down, so this suite cannot drift from the catalog.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, node_endpoint, open_in_vpc, Resp};
use crate::harness::{params, poll_until, settle_pending_changes, Emulator, Reply, REGION};

/// The cache subnet group every primary of this suite sits in, so each member node holds an
/// interface in the account's VPC and publishes an address a client there reaches it at.
const SUBNET_GROUP: &str = "datastore-version-subnets";

/// One row: the primary to stand up, and the Global datastore built around it.
struct Row {
    case: &'static str,
    /// The engine the primary runs.
    engine: &'static str,
    /// `EngineVersion` as the create sends it, or `None` for a create that names none.
    requested: Option<&'static str>,
    /// The RELEASE AWS publishes behind [`Self::requested`], written out so the catalog this
    /// service resolves through is pinned here too — source: the release AWS lists for each
    /// ElastiCache engine line among the engine versions it supports, which
    /// `DescribeCacheEngineVersions` names in each entry's `CacheEngineVersionDescription`.
    /// `None` for the row that names no version, whose release is the one behind this
    /// service's own default.
    release: Option<&'static str>,
    primary: &'static str,
    suffix: &'static str,
}

const ROWS: &[Row] = &[
    // The recorded shape: a version line whose release carries a third component.
    Row {
        case: "a Redis OSS version line",
        engine: "redis",
        requested: Some("7.1"),
        release: Some("7.1.0"),
        primary: "version-primary-redis-seven",
        suffix: "version-redis-seven",
    },
    Row {
        case: "an older Redis OSS version line",
        engine: "redis",
        requested: Some("6.2"),
        release: Some("6.2.6"),
        primary: "version-primary-redis-six",
        suffix: "version-redis-six",
    },
    // A version that already NAMES its patch release, so the resolution leaves it alone.
    Row {
        case: "a Redis OSS version that names its own release",
        engine: "redis",
        requested: Some("5.0.6"),
        release: Some("5.0.6"),
        primary: "version-primary-redis-five",
        suffix: "version-redis-five",
    },
    Row {
        case: "a Valkey version line",
        engine: "valkey",
        requested: Some("8.0"),
        release: Some("8.0.1"),
        primary: "version-primary-valkey",
        suffix: "version-valkey",
    },
    // No version at all: the primary runs the version this service gives a create that names
    // none, and the datastore still reports what that primary's nodes publish.
    Row {
        case: "a create that names no version",
        engine: "redis",
        requested: None,
        release: None,
        primary: "version-primary-default",
        suffix: "version-default",
    },
];

/// Create `row`'s primary and look again until it is `available`, answering the reply that
/// reported it.
async fn available_primary(emulator: &Emulator, row: &Row) -> Reply {
    let mut pairs = params(&[
        ("ReplicationGroupId", row.primary),
        ("ReplicationGroupDescription", "a datastore's primary"),
        ("Engine", row.engine),
        ("CacheNodeType", "cache.m5.large"),
        ("NumCacheClusters", "1"),
        ("AutomaticFailoverEnabled", "false"),
        ("CacheSubnetGroupName", SUBNET_GROUP),
    ]);
    if let Some(version) = row.requested {
        pairs.extend(params(&[("EngineVersion", version)]));
    }
    // The Valkey engine line makes no in-transit encryption choice for the caller, and this
    // suite reads a node's own report over a plaintext session, so every row states the
    // choice rather than letting the engine decide it per row.
    pairs.extend(params(&[("TransitEncryptionEnabled", "false")]));
    let created = emulator.call("CreateReplicationGroup", &pairs).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: the primary must be creatable, got {} {}",
        row.case, created.status, created.body
    );
    settle_pending_changes(emulator);
    poll_until(
        emulator,
        REGION,
        row.case,
        "the primary reaching available",
        "DescribeReplicationGroups",
        &params(&[("ReplicationGroupId", row.primary)]),
        |reply| reply.text("ReplicationGroup/Status") == Some(state::STATUS_AVAILABLE),
    )
    .await
}

/// The `redis_version` the node at `address`:`port` reports for itself (`INFO`), which is
/// what a client of the cache reads the release off.
async fn reported_engine_version(
    emulator: &Emulator,
    case: &str,
    address: &str,
    port: &str,
) -> String {
    let mut session = open_in_vpc(emulator, case, address, port).await;
    let answered = command(case, &mut session, &["INFO"]).await;
    let Resp::Bulk(report) = answered else {
        panic!("case {case:?}: INFO must answer a bulk string, got {answered:?}");
    };
    report
        .lines()
        .find_map(|line| line.strip_prefix("redis_version:"))
        .unwrap_or_else(|| panic!("case {case:?}: INFO must carry a redis_version, got {report:?}"))
        .trim()
        .to_string()
}

#[tokio::test]
async fn a_global_datastore_reports_the_engine_version_its_primarys_nodes_publish() {
    let emulator = Emulator::new();
    let subnets = account_subnet_ids(&emulator).await;
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets this suite's primaries sit in",
                &subnets[..2],
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: the cache subnet group must be created, got {} {}",
        created.status, created.body
    );

    for row in ROWS {
        let primary = available_primary(&emulator, row).await;
        let members = primary.all("NodeGroupMember/CacheClusterId");
        let member = members
            .first()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the primary must report a member cluster, got {}",
                    row.case, primary.body
                )
            })
            .to_string();

        // What the primary's own nodes publish, read through the operation that owns them.
        let described = emulator
            .call(
                "DescribeCacheClusters",
                &params(&[("CacheClusterId", &member)]),
            )
            .await;
        assert_eq!(
            described.status, 200,
            "case {:?}: the member cluster must be readable, got {} {}",
            row.case, described.status, described.body
        );
        let published = described
            .text("CacheCluster/EngineVersion")
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the member cluster must publish an EngineVersion, got {}",
                    row.case, described.body
                )
            })
            .to_string();
        // And that published value IS the release behind the version the create named: the row
        // states that release itself where it named a version, and the one this service
        // resolves its own default to where it named none.
        let asked_for = row
            .requested
            .unwrap_or_else(|| state::default_engine_version(row.engine));
        let expected = row
            .release
            .unwrap_or_else(|| state::patch_release(row.engine, asked_for));
        assert_eq!(
            published, expected,
            "case {:?}: the member cluster must publish the release behind {asked_for}, \
             {expected}, got {published:?} in {}",
            row.case, described.body
        );

        // The datastore the create mints around it: its EngineVersion is the primary's,
        // because the create carries no version of its own to take it from.
        let minted = emulator
            .call(
                "CreateGlobalReplicationGroup",
                &params(&[
                    ("GlobalReplicationGroupIdSuffix", row.suffix),
                    ("GlobalReplicationGroupDescription", "a datastore"),
                    ("PrimaryReplicationGroupId", row.primary),
                ]),
            )
            .await;
        assert_eq!(
            minted.status, 200,
            "case {:?}: the datastore must be creatable, got {} {}",
            row.case, minted.status, minted.body
        );
        assert_eq!(
            minted.text("GlobalReplicationGroup/EngineVersion"),
            Some(published.as_str()),
            "case {:?}: the create must answer the primary's published version {published:?}, \
             got {}",
            row.case,
            minted.body
        );
        let datastore_id = minted
            .text("GlobalReplicationGroup/GlobalReplicationGroupId")
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the create must answer the datastore's id, got {}",
                    row.case, minted.body
                )
            })
            .to_string();

        // And the read a client compares against the primary answers the same string.
        settle_pending_changes(&emulator);
        let read = emulator
            .call(
                "DescribeGlobalReplicationGroups",
                &params(&[
                    ("GlobalReplicationGroupId", &datastore_id),
                    ("ShowMemberInfo", "true"),
                ]),
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the datastore must be readable, got {} {}",
            row.case, read.status, read.body
        );
        assert_eq!(
            (
                read.text("GlobalReplicationGroup/Engine"),
                read.text("GlobalReplicationGroup/EngineVersion"),
            ),
            (Some(row.engine), Some(published.as_str())),
            "case {:?}: the datastore must report the primary's engine and published version \
             {published:?}, got {}",
            row.case,
            read.body
        );

        // The node itself is the last reader of that same release: what a client reads as
        // `redis_version` on the endpoint the control plane published for this very member.
        let (address, port) = node_endpoint(&emulator, row.case, &member).await;
        let on_the_wire = reported_engine_version(&emulator, row.case, &address, &port).await;
        assert_eq!(
            on_the_wire, published,
            "case {:?}: the node at {address}:{port} must report the release its cluster \
             publishes, {published:?}, got {on_the_wire:?}",
            row.case
        );
    }
}
