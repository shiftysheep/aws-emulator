// SPDX-License-Identifier: CC0-1.0

//! WHAT a cache cluster created from a snapshot serves, and at WHICH address, when the
//! restore asks for a cache shaped differently from the one the snapshot was taken of.
//!
//! The rule under test: `CreateCacheCluster$SnapshotName` is "the name of a Valkey or Redis
//! OSS snapshot from which to restore data into the new node group (shard)", so the data set
//! the new cluster starts from is the one that snapshot captured while the rest of the new
//! cluster is configured by its OWN request — the port it publishes, the node type it runs
//! on, the engine version it runs, the backups it keeps — and the keys are served at the
//! endpoint THAT cluster publishes, not at the source's. The second half of the member's
//! documentation is asserted with it: "the snapshot status changes to restoring while the new
//! node group (shard) is being created", so the named snapshot reports that phase while the
//! restore is outstanding and is a restore source again, `available`, once the clock has
//! carried the new cluster through.
//!
//! The rows span what the rule generalises over: WHICH member of the restored cluster's own
//! configuration differs from the source cache's — none (the recorded row), the port, the
//! node type, the engine version, the backup retention — because what the snapshot decides is
//! the DATA and not the cache. Each row dials the address its own cluster published, which is
//! a socket of its own, and each reads back the whole set of keys the source held
//! ([`crate::cache_data_consequences::written`], which spans the size and shape of a value)
//! plus one key no cache of this suite ever stored.
//!
//! What this adds to its siblings: [`crate::cache_data_consequences`] spans WHICH snapshot a
//! restore names (an earlier one, a later one, a copy, one of a cache that held nothing) with
//! every restored cluster shaped alike, and
//! [`crate::snapshot_restore_round_trip_convergence_bound`] bounds the reads the whole
//! recorded round trip costs; neither varies the restored cluster's own configuration.
//!
//! Every assertion goes over the wire: the `awsQuery` router for the control plane, and a
//! RESP session on the published address for the data plane. Nothing here sleeps — the
//! outstanding change is held out of reach ([`crate::harness::hold_pending_changes`]) for the
//! `restoring` half and made due for the settled one, and every status is waited for by
//! looking again rather than for a fixed time.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_data_consequences::{
    assert_reads_back, cache_cluster, cluster_available, cluster_snapshot, snapshot_available,
    write_all, written,
};
use crate::cache_data_plane::{endpoint_of, open_in_vpc};
use crate::harness::{
    cluster_create_params, hold_pending_changes, params, release_pending_changes, Emulator,
};

/// The cache the keys are written to, and the snapshot taken of it.
const SOURCE: &str = "restore-shape-source";
/// See [`SOURCE`].
const SNAPSHOT: &str = "restore-shape-snap";

/// A key no cache of this suite ever stored, so a restored cache's answer for it is the
/// engine's own miss rather than anything the restore invented.
const NEVER_WRITTEN: &str = "restore-shape-never-written";

/// One row: the case it names, the cluster the restore creates, what the create asks for
/// beside the restore source, and what its own describe must report back.
struct Shape {
    case: &'static str,
    id: &'static str,
    extra: &'static [(&'static str, &'static str)],
    reports: &'static [(&'static str, &'static str)],
}

/// The `CreateCacheCluster` request of one row: a single-node Redis cluster seeded from
/// [`SNAPSHOT`], with the row's own members beside it. Built through the shared request
/// builder, so a row that names its own node type keeps it.
fn restore_request(id: &str, extra: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut named: Vec<(&str, &str)> = vec![
        ("Engine", "redis"),
        ("NumCacheNodes", "1"),
        ("SnapshotName", SNAPSHOT),
    ];
    named.extend_from_slice(extra);
    cluster_create_params(id, &named)
}

#[tokio::test]
async fn a_restore_seeds_the_captured_keyspace_whatever_shape_the_new_cluster_asks_for() {
    let emulator = Emulator::new();

    // The cache the data is written to, and the snapshot that captures it.
    let (address, port) = cache_cluster(&emulator, SOURCE, &[]).await;
    let rows = written();
    let mut writing = open_in_vpc(&emulator, SOURCE, &address, &port).await;
    write_all(SOURCE, &mut writing, &rows).await;
    cluster_snapshot(&emulator, SNAPSHOT, SOURCE).await;

    let shapes = [
        // The recorded row: a restore that asks for nothing but the snapshot.
        Shape {
            case: "the recorded shape",
            id: "restore-shape-plain",
            extra: &[],
            reports: &[("CacheNodeType", "cache.t3.micro")],
        },
        Shape {
            case: "a port of its own",
            id: "restore-shape-port",
            extra: &[("Port", "16379")],
            reports: &[],
        },
        Shape {
            case: "a node type of its own",
            id: "restore-shape-node-type",
            extra: &[("CacheNodeType", "cache.m5.large")],
            reports: &[("CacheNodeType", "cache.m5.large")],
        },
        // A create that names an engine FAMILY is answered with the release of that family
        // this service offers, which is what the restored cluster then reports
        // (`crate::cache_engine_versions` covers that resolution).
        Shape {
            case: "an engine version of its own",
            id: "restore-shape-engine-version",
            extra: &[("EngineVersion", "6.2")],
            reports: &[("EngineVersion", "6.2.6")],
        },
        Shape {
            case: "backups of its own to keep",
            id: "restore-shape-retention",
            extra: &[("SnapshotRetentionLimit", "5")],
            reports: &[("SnapshotRetentionLimit", "5")],
        },
    ];

    for shape in &shapes {
        let created = emulator
            .call("CreateCacheCluster", &restore_request(shape.id, shape.extra))
            .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: a restore of {} must answer 200, got {} {}",
            shape.case, shape.id, created.status, created.body
        );
        assert_eq!(
            created.text("CacheClusterStatus"),
            Some(state::STATUS_CREATING),
            "case {:?}: the create's own answer must report the provisioning it started, got {}",
            shape.case,
            created.body
        );

        // While that node group is being created, the snapshot it is being created from
        // reports it: the change the clock owes is held out of reach, so what this asserts is
        // the phase and not how fast the host runs.
        hold_pending_changes(&emulator);
        let restoring = emulator
            .call("DescribeSnapshots", &params(&[("SnapshotName", SNAPSHOT)]))
            .await;
        assert_eq!(
            restoring.text("SnapshotStatus"),
            Some(state::SNAPSHOT_STATUS_RESTORING),
            "case {:?}: the snapshot the restore names must report {:?} while the new node \
             group is being created, got {:?} in {}",
            shape.case,
            state::SNAPSHOT_STATUS_RESTORING,
            restoring.text("SnapshotStatus"),
            restoring.body
        );
        release_pending_changes(&emulator);

        let described = cluster_available(&emulator, shape.id).await;
        for (member, value) in shape.reports {
            assert_eq!(
                described.text(member),
                Some(*value),
                "case {:?}: the restored cluster must report the {member} its own create asked \
                 for ({value:?}), got {:?} in {}",
                shape.case,
                described.text(member),
                described.body
            );
        }
        let (address, port) = endpoint_of(
            &described,
            "CacheNodes/CacheNode/Endpoint/Address",
            "CacheNodes/CacheNode/Endpoint/Port",
            shape.case,
        );
        assert!(
            port.parse::<u16>().is_ok_and(|port| port > 0),
            "case {:?}: the restored cluster must publish its node at the port its engine accepts \
             connections on, got {port}",
            shape.case
        );

        // And what it serves there is the data set the snapshot captured.
        let mut reading = open_in_vpc(&emulator, shape.case, &address, &port).await;
        assert_reads_back(shape.case, &mut reading, &rows, &[NEVER_WRITTEN]).await;

        // The snapshot is a restore source again, and is reported as one: the restore it fed
        // did not consume it.
        let settled = snapshot_available(&emulator, SNAPSHOT).await;
        assert_eq!(
            settled.text("Snapshot/CacheClusterId"),
            Some(SOURCE),
            "case {:?}: the snapshot must still record the cluster it was taken of, got {}",
            shape.case,
            settled.body
        );
    }
}
