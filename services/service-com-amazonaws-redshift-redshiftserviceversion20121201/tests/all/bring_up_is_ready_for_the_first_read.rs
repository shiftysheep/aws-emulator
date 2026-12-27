// SPDX-License-Identifier: CC0-1.0

//! A resource this service BRINGS UP is reported as still coming up until its
//! window falls due, and is ready for the first read a polling client takes
//! after it.
//!
//! The RULE under test: a resource Amazon Redshift provisions is announced in a
//! transient status by the call that asks for it and becomes usable by itself,
//! and the only documented way a client learns it is up is to read it back — so
//! every read taken inside the window reports the transient status, and the first
//! read taken past the due instant reports the status the resource comes up in.
//! This emulator compresses the bring-up into one span
//! ([`state::PROVISIONING_SPAN`]) recorded on the record itself and nothing
//! sleeps for it: the client polls, exactly as it does against Amazon Redshift,
//! and a reader that waited the remainder of the span out would hand the settled
//! status to the very first read — a window the next request out-waits, which is
//! indistinguishable from none at all.
//!
//! The rows span what the rule generalises over: WHICH resource is brought up
//! (a cluster of either shape, a snapshot of one, a Redshift-managed VPC
//! endpoint on one, a cluster rebuilt from a snapshot), WHICH call announces it
//! and WHICH member of WHICH reader reports its status. The recorded
//! single-node `ra3.large` create is one row of it. A zero-ETL integration is
//! brought up under the same rule through `DescribeIntegrations`; its own suites
//! own the source and target it needs
//! ([`crate::transient_states_outlive_the_next_call`],
//! [`crate::zero_etl_integrations`]).
//!
//! The second test is the case a window keyed on the resource KIND rather than on
//! the resource itself cannot serve: two bring-ups of one kind in flight at once,
//! each converging on its own due instant. The third is the invariant the others
//! rest on: the transition is the CLOCK's, not the reader's. With the emulator's
//! clock stopped the due instant never arrives by itself, so the same read
//! reports the transient status — however many times it is taken, and with the
//! state gate keyed on it still refusing the writes a client makes inside the
//! window — and only an advance across the span settles it.
//!
//! Nothing here sleeps for a span or measures elapsed time: the first two tests
//! wait for the CONDITION through the harness's poll loop, and the third crosses
//! the span by moving this emulator's own clock.
//!
//! The harness is shared with [`crate::cluster_lifecycle`], which owns it.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{assert_refusal, Emulator, HARNESS_MASTER_PASSWORD};

/// The cluster the rows that hang a resource off one act on.
const SOURCE_CLUSTER: &str = "bring-up-source";
/// The snapshot one row takes of [`SOURCE_CLUSTER`], and another rebuilds a
/// cluster from.
const SNAPSHOT: &str = "bring-up-snapshot";

/// One row: a resource this service brings up, the call that announces it, the
/// reader a client polls and the two statuses that reader reports on either
/// side of the bring-up's due instant.
struct BringUp {
    /// What the row is, for every assertion message.
    case: &'static str,
    /// The call that announces the bring-up.
    announce: &'static str,
    /// Its request parameters.
    params: Vec<(&'static str, &'static str)>,
    /// The reader a client polls the bring-up out on.
    reader: &'static str,
    /// Its request parameters.
    read_params: Vec<(&'static str, &'static str)>,
    /// The element the resource reports its status in.
    member: &'static str,
    /// The status the announcing call itself answers, and every read inside the
    /// window reports.
    transient: &'static str,
    /// The status the resource comes up in.
    settled: &'static str,
}

/// The members a `CreateCluster` of the given shape carries, beyond the admin
/// credentials every create needs.
fn create_params(
    identifier: &'static str,
    shape: Vec<(&'static str, &'static str)>,
) -> Vec<(&'static str, &'static str)> {
    let mut params: Vec<(&'static str, &'static str)> = vec![
        ("ClusterIdentifier", identifier),
        ("MasterUsername", "adminuser"),
        ("MasterUserPassword", HARNESS_MASTER_PASSWORD),
    ];
    params.extend(shape);
    params
}

/// The rows, in the order one client walks them: the cluster rows first, then
/// the resources a client hangs off the cluster the first row brought up.
///
/// The node types are the published catalogue's (`state::ORDERABLE_NODE_TYPES`,
/// and `state::SINGLE_NODE_NODE_TYPES` for the single-node row), so each row
/// names a cluster this service really provisions.
fn bring_ups() -> Vec<BringUp> {
    let source = vec![("ClusterIdentifier", SOURCE_CLUSTER)];
    vec![
        BringUp {
            case: "a single-node ra3.large cluster, encrypted and private",
            announce: "CreateCluster",
            params: create_params(
                SOURCE_CLUSTER,
                vec![
                    ("NodeType", "ra3.large"),
                    ("ClusterType", "single-node"),
                    ("DBName", "dev"),
                    ("Encrypted", "true"),
                    ("PubliclyAccessible", "false"),
                    ("AutomatedSnapshotRetentionPeriod", "1"),
                ],
            ),
            reader: "DescribeClusters",
            read_params: source.clone(),
            member: "ClusterStatus",
            transient: state::STATUS_CREATING,
            settled: state::STATUS_AVAILABLE,
        },
        BringUp {
            case: "a four-node ra3.4xlarge cluster, public and unencrypted",
            announce: "CreateCluster",
            params: create_params(
                "bring-up-four-nodes",
                vec![
                    ("NodeType", "ra3.4xlarge"),
                    ("ClusterType", "multi-node"),
                    ("NumberOfNodes", "4"),
                    ("Encrypted", "false"),
                    ("PubliclyAccessible", "true"),
                ],
            ),
            reader: "DescribeClusters",
            read_params: vec![("ClusterIdentifier", "bring-up-four-nodes")],
            member: "ClusterStatus",
            transient: state::STATUS_CREATING,
            settled: state::STATUS_AVAILABLE,
        },
        BringUp {
            case: "a snapshot taken of the cluster",
            announce: "CreateClusterSnapshot",
            params: vec![
                ("SnapshotIdentifier", SNAPSHOT),
                ("ClusterIdentifier", SOURCE_CLUSTER),
            ],
            reader: "DescribeClusterSnapshots",
            read_params: vec![("SnapshotIdentifier", SNAPSHOT)],
            member: "Status",
            transient: state::STATUS_CREATING,
            settled: state::STATUS_AVAILABLE,
        },
        BringUp {
            case: "a Redshift-managed VPC endpoint published on the cluster",
            announce: "CreateEndpointAccess",
            params: vec![
                ("EndpointName", "bring-up-endpoint"),
                ("ClusterIdentifier", SOURCE_CLUSTER),
                ("SubnetGroupName", state::DEFAULT_CLUSTER_SUBNET_GROUP),
            ],
            reader: "DescribeEndpointAccess",
            read_params: vec![("EndpointName", "bring-up-endpoint")],
            member: "EndpointStatus",
            transient: state::ENDPOINT_STATUS_CREATING,
            settled: state::ENDPOINT_STATUS_ACTIVE,
        },
        BringUp {
            case: "a cluster rebuilt from that snapshot",
            announce: "RestoreFromClusterSnapshot",
            params: vec![
                ("ClusterIdentifier", "bring-up-restored"),
                ("SnapshotIdentifier", SNAPSHOT),
            ],
            reader: "DescribeClusters",
            read_params: vec![("ClusterIdentifier", "bring-up-restored")],
            member: "ClusterStatus",
            transient: state::STATUS_CREATING,
            settled: state::STATUS_AVAILABLE,
        },
    ]
}

/// Every row: the announcing call answers the transient status, the FIRST read a
/// client takes still reports it, and the read loop reaches the status the
/// resource comes up in.
///
/// Nothing is stopped, advanced or slept on: the settling is waited for as a
/// CONDITION under the harness's own deadline, so a loaded host only costs a row
/// more polls.
#[tokio::test]
async fn a_bring_up_is_reported_until_its_window_falls_due_and_then_settles() {
    let emulator = Emulator::new();

    for row in bring_ups() {
        let announced = emulator.call(row.announce, &row.params).await;
        assert_eq!(
            announced.status, 200,
            "case {}: expected {} 200, got {} with body {}",
            row.case, row.announce, announced.status, announced.body
        );
        // The span is never zero, so the transient status is on the wire of the
        // call that starts the work — which is where a client reads it.
        assert_eq!(
            announced.text(row.member).as_deref(),
            Some(row.transient),
            "case {}: expected {} to answer {}={}, got {:?} with body {}",
            row.case,
            row.announce,
            row.member,
            row.transient,
            announced.text(row.member),
            announced.body
        );

        // The FIRST read a client takes is served from inside the window, so it
        // reports the transient status too: nothing waits the bring-up out on the
        // client's behalf.
        let read = emulator.call(row.reader, &row.read_params).await;
        assert_eq!(
            read.status, 200,
            "case {}: expected {} 200, got {} with body {}",
            row.case, row.reader, read.status, read.body
        );
        assert_eq!(
            read.text(row.member).as_deref(),
            Some(row.transient),
            "case {}: expected the FIRST {} after {} to report {}={}, got {:?} with body {}",
            row.case,
            row.reader,
            row.announce,
            row.member,
            row.transient,
            read.text(row.member),
            read.body
        );

        // And the client's own poll loop converges on the status the resource
        // comes up in, which is the whole of the wait-then-use sequence.
        let (settled, polls) = emulator
            .poll_until(row.case, row.reader, &row.read_params, |answer| {
                answer.text(row.member).as_deref() == Some(row.settled)
            })
            .await;
        assert_eq!(
            settled.text(row.member).as_deref(),
            Some(row.settled),
            "case {}: expected {}={} after {polls} poll(s), got {:?} with body {}",
            row.case,
            row.member,
            row.settled,
            settled.text(row.member),
            settled.body
        );
    }
}

/// Two bring-ups of ONE kind in flight at once: each resource is reported from
/// ITS OWN record, whichever order the reads are taken in, and each converges on
/// its own due instant.
///
/// This is the case a window keyed on the kind rather than on the resource cannot
/// serve. The rows read the LATER resource first, which is the order that pins
/// it, and then the earlier one; the snapshot rows carry the same shape for a
/// second kind, so the rule is read over more than one kind of record.
#[tokio::test]
async fn overlapping_bring_ups_of_one_kind_are_each_reported_from_their_own_record() {
    let emulator = Emulator::new();

    // Two clusters brought up back to back, so both windows are open at once.
    let first = "overlapping-first";
    let second = "overlapping-second";
    for identifier in [first, second] {
        let created = emulator
            .call(
                "CreateCluster",
                &create_params(
                    identifier,
                    vec![("NodeType", "ra3.xlplus"), ("ClusterType", "single-node")],
                ),
            )
            .await;
        assert_eq!(
            (created.status, created.text("ClusterStatus").as_deref()),
            (200, Some(state::STATUS_CREATING)),
            "case bring up {identifier} beside its sibling: expected 200 and {}, got {} with \
             body {}",
            state::STATUS_CREATING,
            created.status,
            created.body
        );
    }

    // The LATER cluster read FIRST: each read reports the record it names, so
    // both are still coming up while both windows are open.
    for identifier in [second, first] {
        let read = emulator
            .call("DescribeClusters", &[("ClusterIdentifier", identifier)])
            .await;
        assert_eq!(
            read.text("ClusterStatus").as_deref(),
            Some(state::STATUS_CREATING),
            "case read {identifier} while both bring-ups were in flight: expected {}, got {:?} \
             with body {}",
            state::STATUS_CREATING,
            read.text("ClusterStatus"),
            read.body
        );
    }
    // Both converge, each on its own due instant.
    for identifier in [second, first] {
        emulator
            .poll_until(
                "overlapping clusters settle",
                "DescribeClusters",
                &[("ClusterIdentifier", identifier)],
                |answer| answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE),
            )
            .await;
    }

    // The same shape for a second kind: two snapshots of those settled clusters,
    // the later one read first.
    let early_snapshot = "overlapping-snap-early";
    let late_snapshot = "overlapping-snap-late";
    for (snapshot, cluster) in [(early_snapshot, first), (late_snapshot, second)] {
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
            "case take {snapshot} beside its sibling: expected 200 and {}, got {} with body {}",
            state::STATUS_CREATING,
            taken.status,
            taken.body
        );
    }
    for snapshot in [late_snapshot, early_snapshot] {
        let read = emulator
            .call("DescribeClusterSnapshots", &[("SnapshotIdentifier", snapshot)])
            .await;
        assert_eq!(
            read.text("Status").as_deref(),
            Some(state::STATUS_CREATING),
            "case read {snapshot} while both backups were in flight: expected {}, got {:?} with \
             body {}",
            state::STATUS_CREATING,
            read.text("Status"),
            read.body
        );
    }
    for snapshot in [late_snapshot, early_snapshot] {
        emulator
            .poll_until(
                "overlapping snapshots settle",
                "DescribeClusterSnapshots",
                &[("SnapshotIdentifier", snapshot)],
                |answer| answer.text("Status").as_deref() == Some(state::STATUS_AVAILABLE),
            )
            .await;
    }
}

/// How many times the stopped-clock case repeats the read inside the window: a
/// client polls rather than reading once, so the transient status has to survive
/// the whole run of reads it takes.
const READS_INSIDE_THE_WINDOW: usize = 3;

/// The transition is the CLOCK's: a read reports it, it does not bring it
/// forward.
///
/// With the clock stopped the due instant never arrives by itself, so every read
/// inside the window reports the transient status, the state gate Amazon Redshift
/// keys on it still refuses a write made there, and only an advance across the
/// span settles the resource. A reader that advanced the transition because it
/// had been read would settle on the first of those reads instead.
#[tokio::test]
async fn a_stopped_clock_holds_the_bring_up_window_open_for_reads_and_for_its_gates() {
    let emulator = Emulator::new();
    // Stopped BEFORE any work starts, so every due instant below is this clock's
    // and only the advance can cross it.
    emulator.stop_clock();

    for row in bring_ups() {
        let announced = emulator.call(row.announce, &row.params).await;
        assert_eq!(
            announced.status, 200,
            "case {}: expected {} 200, got {} with body {}",
            row.case, row.announce, announced.status, announced.body
        );

        for read in 1..=READS_INSIDE_THE_WINDOW {
            let inside = emulator.call(row.reader, &row.read_params).await;
            assert_eq!(
                inside.text(row.member).as_deref(),
                Some(row.transient),
                "case {}: expected read {read} of {READS_INSIDE_THE_WINDOW} inside the window to \
                 report {}={}, got {:?} with body {}",
                row.case,
                row.member,
                row.transient,
                inside.text(row.member),
                inside.body
            );
        }

        // The gate the in-flight state raises is reached by a write made inside
        // that window: "a cluster that is paused or being modified cannot be
        // paused", so a cluster still coming up refuses one.
        if row.member == "ClusterStatus" {
            let identifier = row
                .read_params
                .iter()
                .find(|(name, _)| *name == "ClusterIdentifier")
                .map(|(_, value)| *value)
                .expect("a cluster row reads its cluster by identifier");
            let refused = emulator
                .call("PauseCluster", &[("ClusterIdentifier", identifier)])
                .await;
            assert_refusal(
                row.case,
                &refused,
                400,
                "InvalidClusterState",
                state::PAUSE_REQUIRES_ACTIVE_CLUSTER,
            );
        }

        emulator.advance_clock(state::PROVISIONING_SPAN);
        let past = emulator.call(row.reader, &row.read_params).await;
        assert_eq!(
            past.text(row.member).as_deref(),
            Some(row.settled),
            "case {}: expected the read past the due instant to report {}={}, got {:?} with \
             body {}",
            row.case,
            row.member,
            row.settled,
            past.text(row.member),
            past.body
        );
    }
}
