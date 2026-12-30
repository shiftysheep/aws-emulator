// SPDX-License-Identifier: CC0-1.0

//! A resource this service brings up becomes usable WITHIN the call sequence the
//! client itself makes, and the surface its status gates is served from then on.
//!
//! The RULE under test: **a resource Amazon Redshift provisions is announced in a
//! transient status by the call that asks for it and becomes usable by itself;
//! the only documented way a client learns it is up is to read it back, so the
//! bring-up this emulator compresses the provisioning into
//! ([`state::PROVISIONING_SPAN`]) is crossed within the sequence of calls a client
//! makes — the announcing call answers the transient status, the span passes, the
//! reader answers the settled one, and the surface Amazon Redshift gates on that
//! status is then served rather than refused with `InvalidClusterState`.** A
//! client whose session has no wall-clock budget to spend is the case this is
//! about: its next request is already past the span, so create, poll, use is a
//! sequence it can complete.
//!
//! Both sides of each window are observed through the clock they are measured
//! against — STOPPED before any work starts and ADVANCED by one span when the case
//! is ready to cross it — so no row depends on how fast the host runs, and the
//! transient side (with the state refusal keyed on it) is asserted on the same
//! record as the settled one.
//!
//! The rows span what the rule generalises over:
//!
//! * the cluster's SHAPE, which the settlement looks at in no way — the recorded
//!   single-node `ra3.large`, encrypted and private, is one row beside a
//!   multi-node one and a row left on every default;
//! * WHICH resource is brought up and through which reader it is read back — the
//!   cluster (`DescribeClusters`), a backup of it (`DescribeClusterSnapshots`), a
//!   Redshift-managed VPC endpoint on it (`DescribeEndpointAccess`) and a cluster
//!   rebuilt from that backup;
//! * WHAT the client does with the resource next: the cluster-scoped surface the
//!   `ClusterStatus` gates (a usage limit on one of the cluster's features, read
//!   back on its own id) and the snapshot-scoped one the snapshot's `Status`
//!   gates (a restore from it).
//!
//! The harness is shared with [`crate::cluster_lifecycle`], which owns it.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{all_text, assert_refusal, Emulator, HARNESS_MASTER_PASSWORD};

/// One row: a cluster shape a client provisions and then configures.
struct Shape {
    /// What the row is, for every assertion message.
    case: &'static str,
    /// The cluster the row provisions.
    identifier: &'static str,
    /// What its `CreateCluster` carries beyond the identifier and the admin
    /// credentials every create needs.
    members: Vec<(&'static str, &'static str)>,
    /// The feature the row sets a usage limit on, with the limit type that
    /// feature takes — the pairing `CreateUsageLimit` admits.
    feature: (&'static str, &'static str),
}

/// The rows, each a cluster shape a create admits.
///
/// The node types are the published catalogue's (`state::ORDERABLE_NODE_TYPES`,
/// and `state::SINGLE_NODE_NODE_TYPES` for the single-node rows), and the
/// feature/limit-type pairs are the modelled `UsageLimitFeatureType` /
/// `UsageLimitLimitType` values, so every row names something this service really
/// serves.
fn shapes() -> Vec<Shape> {
    vec![
        Shape {
            case: "a single-node ra3.large cluster, encrypted and private",
            identifier: "usable-single",
            members: vec![
                ("NodeType", "ra3.large"),
                ("ClusterType", "single-node"),
                ("DBName", "dev"),
                ("Encrypted", "true"),
                ("PubliclyAccessible", "false"),
                ("AutomatedSnapshotRetentionPeriod", "1"),
            ],
            feature: ("spectrum", "data-scanned"),
        },
        Shape {
            case: "a two-node dc2.large cluster",
            identifier: "usable-two-nodes",
            members: vec![
                ("NodeType", "dc2.large"),
                ("ClusterType", "multi-node"),
                ("NumberOfNodes", "2"),
            ],
            feature: ("concurrency-scaling", "time"),
        },
        Shape {
            case: "a single-node rg.large cluster left on every default",
            identifier: "usable-defaults",
            members: vec![("NodeType", "rg.large"), ("ClusterType", "single-node")],
            feature: ("cross-region-datasharing", "data-scanned"),
        },
    ]
}

/// The whole `CreateCluster` request of one row.
fn create_params(row: &Shape) -> Vec<(&str, &str)> {
    let mut params: Vec<(&str, &str)> = vec![
        ("ClusterIdentifier", row.identifier),
        ("MasterUsername", "adminuser"),
        ("MasterUserPassword", HARNESS_MASTER_PASSWORD),
    ];
    params.extend_from_slice(&row.members);
    params
}

/// Whether `id` has the form of a UUID: five hyphen-separated groups of
/// lowercase hexadecimal of the published lengths.
fn is_uuid(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == 5
        && groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|group| group.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Every row: the create announces `creating` and the surface the status gates is
/// refused inside the window; past the span the reader answers `available` and
/// that surface is served and round-trips.
#[tokio::test]
async fn a_cluster_is_configurable_once_its_bring_up_span_is_crossed() {
    let emulator = Emulator::new();
    // Stopped BEFORE any work starts, so each row's window stays open for the
    // calls it makes inside it and only the advance crosses the span.
    emulator.stop_clock();

    for row in shapes() {
        let created = emulator.call("CreateCluster", &create_params(&row)).await;
        assert_eq!(
            created.status, 200,
            "case {}: expected CreateCluster 200, got {} with body {}",
            row.case, created.status, created.body
        );
        // The transient side of the transition is on the wire of the call that
        // starts the work, which is where a client reads it.
        assert_eq!(
            created.text("ClusterStatus").as_deref(),
            Some(state::STATUS_CREATING),
            "case {}: expected CreateCluster to answer ClusterStatus={}, got {:?} with body {}",
            row.case,
            state::STATUS_CREATING,
            created.text("ClusterStatus"),
            created.body
        );

        // Inside the window the cluster-scoped surface is refused, which is what
        // makes the bring-up observable rather than a no-op.
        let (feature, limit_type) = row.feature;
        let limit_params = vec![
            ("ClusterIdentifier", row.identifier),
            ("FeatureType", feature),
            ("LimitType", limit_type),
            ("Amount", "100"),
        ];
        let refused = emulator.call("CreateUsageLimit", &limit_params).await;
        assert_refusal(
            row.case,
            &refused,
            400,
            "InvalidClusterState",
            &format!(
                "Cluster {} is in state {}; it must be {} to set a usage limit.",
                row.identifier,
                state::STATUS_CREATING,
                state::STATUS_AVAILABLE
            ),
        );

        // The span passes on the clock it is measured against, and the reader a
        // client polls then answers the status the cluster comes up in.
        emulator.advance_clock(state::PROVISIONING_SPAN);
        let read = emulator
            .call("DescribeClusters", &[("ClusterIdentifier", row.identifier)])
            .await;
        assert_eq!(
            read.text("ClusterStatus").as_deref(),
            Some(state::STATUS_AVAILABLE),
            "case {}: expected the read past the span to report ClusterStatus={}, got {:?} with \
             body {}",
            row.case,
            state::STATUS_AVAILABLE,
            read.text("ClusterStatus"),
            read.body
        );
        assert_eq!(
            read.text("ClusterAvailabilityStatus").as_deref(),
            Some(state::AVAILABILITY_STATUS_AVAILABLE),
            "case {}: expected ClusterAvailabilityStatus={} on that read, got {:?} with body {}",
            row.case,
            state::AVAILABILITY_STATUS_AVAILABLE,
            read.text("ClusterAvailabilityStatus"),
            read.body
        );
        // A cluster that is serving publishes the address a client connects to,
        // which it did not while it was being provisioned.
        let address = read.text("Address").unwrap_or_default();
        assert!(
            !address.is_empty(),
            "case {}: expected the settled cluster to publish its endpoint address, got {:?} \
             with body {}",
            row.case,
            read.text("Address"),
            read.body
        );

        // And the surface Amazon Redshift gates on the cluster's status is served
        // from then on, and round-trips: the limit is reported back on the
        // cluster it was set on, under the id the create minted.
        let limit = emulator.call("CreateUsageLimit", &limit_params).await;
        assert_eq!(
            limit.status, 200,
            "case {}: expected CreateUsageLimit on the settled cluster to be served, got {} with \
             body {}",
            row.case, limit.status, limit.body
        );
        let usage_limit_id = limit.text("UsageLimitId").unwrap_or_default();
        assert!(
            is_uuid(&usage_limit_id),
            "case {}: expected a minted UUID UsageLimitId, got {usage_limit_id:?} with body {}",
            row.case,
            limit.body
        );
        let listed = emulator
            .call(
                "DescribeUsageLimits",
                &[("ClusterIdentifier", row.identifier)],
            )
            .await;
        assert_eq!(
            all_text(&listed.body, "UsageLimitId"),
            vec![usage_limit_id.clone()],
            "case {}: expected the cluster's limits to be exactly the one just minted \
             ({usage_limit_id}), got {:?} with body {}",
            row.case,
            all_text(&listed.body, "UsageLimitId"),
            listed.body
        );
    }
}

/// The same rule over the resources a client hangs off such a cluster: a backup of
/// it, a Redshift-managed VPC endpoint on it and a cluster rebuilt from that
/// backup are each announced transient, reported transient inside their window,
/// and reported settled past it — and the snapshot-scoped surface its `Status`
/// gates is then served.
#[tokio::test]
async fn the_resources_hung_off_a_cluster_carry_the_same_bring_up_rule() {
    let emulator = Emulator::new();
    emulator.stop_clock();
    let cluster = "usable-source";
    let snapshot = "usable-snapshot";
    let endpoint = "usable-endpoint";
    let restored = "usable-restored";

    let created = emulator.create_minimal(cluster).await;
    assert_eq!(
        created.status, 200,
        "case seed the source cluster: expected 200, got {} with body {}",
        created.status, created.body
    );
    emulator.advance_clock(state::PROVISIONING_SPAN);
    let read = emulator
        .call("DescribeClusters", &[("ClusterIdentifier", cluster)])
        .await;
    assert_eq!(
        read.text("ClusterStatus").as_deref(),
        Some(state::STATUS_AVAILABLE),
        "case seed the source cluster: expected it available past its span, got {:?} with body {}",
        read.text("ClusterStatus"),
        read.body
    );

    // A BACKUP of it: announced `creating`, still `creating` inside its window,
    // `available` past it.
    let taken = emulator
        .call(
            "CreateClusterSnapshot",
            &[
                ("SnapshotIdentifier", snapshot),
                ("ClusterIdentifier", cluster),
            ],
        )
        .await;
    assert_eq!(
        (taken.status, taken.text("Status").as_deref()),
        (200, Some(state::STATUS_CREATING)),
        "case take the backup: expected 200 and {}, got {} with body {}",
        state::STATUS_CREATING,
        taken.status,
        taken.body
    );
    let inside = emulator
        .call(
            "DescribeClusterSnapshots",
            &[("SnapshotIdentifier", snapshot)],
        )
        .await;
    assert_eq!(
        inside.text("Status").as_deref(),
        Some(state::STATUS_CREATING),
        "case take the backup: expected the read inside its window to report {}, got {:?} with \
         body {}",
        state::STATUS_CREATING,
        inside.text("Status"),
        inside.body
    );
    emulator.advance_clock(state::PROVISIONING_SPAN);
    let settled = emulator
        .call(
            "DescribeClusterSnapshots",
            &[("SnapshotIdentifier", snapshot)],
        )
        .await;
    assert_eq!(
        settled.text("Status").as_deref(),
        Some(state::STATUS_AVAILABLE),
        "case take the backup: expected the read past its span to report {}, got {:?} with body {}",
        state::STATUS_AVAILABLE,
        settled.text("Status"),
        settled.body
    );

    // A managed VPC ENDPOINT on it: announced `creating`, `active` past its span.
    let published = emulator
        .call(
            "CreateEndpointAccess",
            &[
                ("EndpointName", endpoint),
                ("ClusterIdentifier", cluster),
                ("SubnetGroupName", state::DEFAULT_CLUSTER_SUBNET_GROUP),
            ],
        )
        .await;
    assert_eq!(
        (published.status, published.text("EndpointStatus").as_deref()),
        (200, Some(state::ENDPOINT_STATUS_CREATING)),
        "case publish the endpoint: expected 200 and {}, got {} with body {}",
        state::ENDPOINT_STATUS_CREATING,
        published.status,
        published.body
    );
    emulator.advance_clock(state::PROVISIONING_SPAN);
    let active = emulator
        .call("DescribeEndpointAccess", &[("EndpointName", endpoint)])
        .await;
    assert_eq!(
        active.text("EndpointStatus").as_deref(),
        Some(state::ENDPOINT_STATUS_ACTIVE),
        "case publish the endpoint: expected the read past its span to report {}, got {:?} with \
         body {}",
        state::ENDPOINT_STATUS_ACTIVE,
        active.text("EndpointStatus"),
        active.body
    );

    // And the surface the snapshot's own status gates: a cluster rebuilt from the
    // backup, itself announced `creating` and reported `available` past its span.
    let rebuilt = emulator
        .call(
            "RestoreFromClusterSnapshot",
            &[
                ("ClusterIdentifier", restored),
                ("SnapshotIdentifier", snapshot),
            ],
        )
        .await;
    assert_eq!(
        (rebuilt.status, rebuilt.text("ClusterStatus").as_deref()),
        (200, Some(state::STATUS_CREATING)),
        "case rebuild from the backup: expected 200 and {}, got {} with body {}",
        state::STATUS_CREATING,
        rebuilt.status,
        rebuilt.body
    );
    emulator.advance_clock(state::PROVISIONING_SPAN);
    let serving = emulator
        .call("DescribeClusters", &[("ClusterIdentifier", restored)])
        .await;
    assert_eq!(
        serving.text("ClusterStatus").as_deref(),
        Some(state::STATUS_AVAILABLE),
        "case rebuild from the backup: expected the read past its span to report {}, got {:?} \
         with body {}",
        state::STATUS_AVAILABLE,
        serving.text("ClusterStatus"),
        serving.body
    );
}
