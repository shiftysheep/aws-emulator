// SPDX-License-Identifier: CC0-1.0

//! Every clock-owed transition of this service is OBSERVABLE on both sides of
//! its due instant, and settles for a client that polls for it.
//!
//! The RULE under test, over every resource of this service that is announced in
//! a transient status: the call that announces the transition reports the
//! transient status on its own answer, the resource keeps reporting that status
//! until the transition's span has passed — so a caller inside that window still
//! observes the work in flight, and the state gates Amazon Redshift raises from
//! it are reachable — and it reports the settled status from the due instant on,
//! which is what a client that only READS the resource converges to, whatever
//! wall-clock budget its session has left.
//!
//! The table spans what the rule generalises over: WHICH call announces the work
//! (a create, a restart, a key rotation, a suspension, a resumption, a snapshot,
//! a managed VPC endpoint), which RESOURCE carries the status (the cluster, a
//! snapshot of it, an endpoint on it) and which MEMBER reports it
//! (`ClusterStatus`, `Status`, `EndpointStatus`) — not the one recorded create.
//!
//! Both halves are asserted over that same table:
//!
//! * with the emulator's clock RUNNING, the announcing call reports the
//!   transient status on its own answer and a client that only reads the
//!   resource back reaches the settled status — the convergence the service owes
//!   a client of the SERVED emulator, which cannot move this clock and need not
//!   wait for it;
//! * with the clock STOPPED, the read after the announcing call reports the
//!   transient status still, and the advance across the span is what settles it —
//!   the half that keeps the transient status, and the state gates that go with
//!   it, observable however long the host takes over the calls inside the window.
//!
//! The third case is the INVARIANT both halves rest on: the due instant is the
//! clock's, so HOW OFTEN a client reports the resource inside the window changes
//! nothing — one read and several report the same transient status, and only the
//! advance across the span settles it. A transition that advanced because the
//! resource had been read would settle on the first read any client takes, which
//! would leave the window unobservable for every caller that takes one; that is
//! what the case pins against.
//!
//! Nothing here sleeps outside a poll loop or measures elapsed time: the clock the
//! transitions are decided against is this emulator's own, and the stopped half
//! crosses the span by moving it rather than by waiting for it.
//!
//! The harness is shared with [`crate::cluster_lifecycle`], which owns it.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{Emulator, HARNESS_MASTER_PASSWORD};

/// The cluster every row acts on, and the resources the later rows hang off it.
const CLUSTER: &str = "next-read-cluster";
/// The snapshot one row takes of [`CLUSTER`].
const SNAPSHOT: &str = "next-read-snap";
/// The Redshift-managed VPC endpoint one row publishes for [`CLUSTER`].
const ENDPOINT: &str = "next-read-endpoint";

/// One row: a call that announces a clock-owed transition, the read that reports
/// the resource it announced, the member carrying the status and the two values
/// that member takes on either side of the due instant.
struct Transition {
    /// What the row is, for every assertion message.
    case: &'static str,
    /// The call that announces the transition.
    action: &'static str,
    /// Its request parameters.
    params: Vec<(&'static str, &'static str)>,
    /// The reporting call a client reads the resource back through.
    read_action: &'static str,
    /// Its request parameters.
    read_params: Vec<(&'static str, &'static str)>,
    /// The element the resource reports its status in.
    member: &'static str,
    /// The status the announcing call itself reports.
    transient: &'static str,
    /// The status the transition settles to.
    settled: &'static str,
}

/// The rows, in the order one cluster walks them: each row acts on the state the
/// row before it settled into.
fn transitions() -> Vec<Transition> {
    let cluster = vec![("ClusterIdentifier", CLUSTER)];
    vec![
        Transition {
            case: "a cluster being provisioned",
            action: "CreateCluster",
            params: vec![
                ("ClusterIdentifier", CLUSTER),
                ("NodeType", "ra3.xlplus"),
                ("MasterUsername", "adminuser"),
                ("MasterUserPassword", HARNESS_MASTER_PASSWORD),
                ("ClusterType", "single-node"),
                // The key rotation row below is admitted only on a cluster whose
                // data is encrypted.
                ("Encrypted", "true"),
            ],
            read_action: "DescribeClusters",
            read_params: cluster.clone(),
            member: "ClusterStatus",
            transient: state::STATUS_CREATING,
            settled: state::STATUS_AVAILABLE,
        },
        Transition {
            case: "a cluster being restarted",
            action: "RebootCluster",
            params: cluster.clone(),
            read_action: "DescribeClusters",
            read_params: cluster.clone(),
            member: "ClusterStatus",
            transient: state::STATUS_REBOOTING,
            settled: state::STATUS_AVAILABLE,
        },
        Transition {
            case: "a cluster whose encryption key is being rotated",
            action: "RotateEncryptionKey",
            params: cluster.clone(),
            read_action: "DescribeClusters",
            read_params: cluster.clone(),
            member: "ClusterStatus",
            transient: state::STATUS_ROTATING_KEYS,
            settled: state::STATUS_AVAILABLE,
        },
        Transition {
            case: "a cluster whose compute is being suspended",
            action: "PauseCluster",
            params: cluster.clone(),
            read_action: "DescribeClusters",
            read_params: cluster.clone(),
            member: "ClusterStatus",
            transient: state::STATUS_PAUSING,
            settled: state::STATUS_PAUSED,
        },
        Transition {
            case: "a cluster whose compute is being brought back",
            action: "ResumeCluster",
            params: cluster.clone(),
            read_action: "DescribeClusters",
            read_params: cluster.clone(),
            member: "ClusterStatus",
            transient: state::STATUS_RESUMING,
            settled: state::STATUS_AVAILABLE,
        },
        Transition {
            case: "a snapshot being taken of the cluster",
            action: "CreateClusterSnapshot",
            params: vec![
                ("SnapshotIdentifier", SNAPSHOT),
                ("ClusterIdentifier", CLUSTER),
            ],
            read_action: "DescribeClusterSnapshots",
            read_params: vec![("SnapshotIdentifier", SNAPSHOT)],
            member: "Status",
            transient: state::STATUS_CREATING,
            settled: state::STATUS_AVAILABLE,
        },
        Transition {
            case: "a managed VPC endpoint being published for the cluster",
            action: "CreateEndpointAccess",
            params: vec![
                ("EndpointName", ENDPOINT),
                ("ClusterIdentifier", CLUSTER),
                ("SubnetGroupName", state::DEFAULT_CLUSTER_SUBNET_GROUP),
            ],
            read_action: "DescribeEndpointAccess",
            read_params: vec![("EndpointName", ENDPOINT)],
            member: "EndpointStatus",
            transient: state::ENDPOINT_STATUS_CREATING,
            settled: state::ENDPOINT_STATUS_ACTIVE,
        },
    ]
}

/// Make `row`'s announcing call and assert it reports the transient status on
/// its own answer — the span is never zero, so the transient status is always on
/// the wire of the call that starts the work.
async fn announce(emulator: &Emulator, row: &Transition) {
    let announced = emulator.call(row.action, &row.params).await;
    assert_eq!(
        announced.status, 200,
        "case {}: expected {} 200, got {} with body {}",
        row.case, row.action, announced.status, announced.body
    );
    assert_eq!(
        announced.text(row.member).as_deref(),
        Some(row.transient),
        "case {}: expected {} to answer {}={}, got {:?} with body {}",
        row.case,
        row.action,
        row.member,
        row.transient,
        announced.text(row.member),
        announced.body
    );
}

/// The status `row`'s read reports now.
async fn read_status(emulator: &Emulator, row: &Transition) -> Option<String> {
    let read = emulator.call(row.read_action, &row.read_params).await;
    assert_eq!(
        read.status, 200,
        "case {}: expected {} 200, got {} with body {}",
        row.case, row.read_action, read.status, read.body
    );
    read.text(row.member)
}

/// On a RUNNING clock the announcing call reports the work in flight on its own
/// answer, and a client that does nothing but read the resource reaches the
/// settled status: every transition this service announces is observable and
/// converges without the client waiting for, or moving, this emulator's clock.
///
/// The transient status is asserted on the ANNOUNCING call as well as on the
/// reads that follow it, because a client reads it there first; what this case
/// is about is that the reads alone CONVERGE on the settled status, with no
/// other call made and nothing done to this emulator's clock. The window itself,
/// and the state gates that go with it, are pinned by the stopped-clock case
/// below and by [`crate::transient_states_outlive_the_next_call`].
///
/// The loop waits for the CONDITION rather than for a fixed time (it is the
/// harness's [`Emulator::poll_until`]), so a slow or loaded host only costs it
/// more polls.
#[tokio::test]
async fn a_polling_client_reaches_the_settled_status_past_the_transient_one() {
    let emulator = Emulator::new();

    for row in transitions() {
        announce(&emulator, &row).await;
        let settled = row.settled;
        let member = row.member;
        let (reported, _) = emulator
            .poll_until(row.case, row.read_action, &row.read_params, |answer| {
                answer.text(member).as_deref() == Some(settled)
            })
            .await;
        assert_eq!(
            reported.text(row.member).as_deref(),
            Some(row.settled),
            "case {}: expected polling {} after {} to report {}={}, got {:?}",
            row.case,
            row.read_action,
            row.action,
            row.member,
            row.settled,
            reported.text(row.member)
        );
    }
}

/// How many times a client reports the resource inside the window, which is what
/// the invariant below generalises over: the reads a polling client takes before
/// the span is crossed. The single read is left to
/// [`a_stopped_clock_holds_the_transient_status_open_until_the_span_is_crossed`],
/// which already walks this table with one.
const READS_INSIDE_THE_WINDOW: [usize; 2] = [2, 5];

/// Reading the resource does not move it: however many times a client reports a
/// resource inside the window, it reports the TRANSIENT status every time, and
/// only the clock crossing the due instant settles it.
///
/// The clock is stopped, so the window stays open however long the host takes
/// over the reads inside it; each row is walked once per read count, on an
/// emulator of its own so no count observes another's state.
#[tokio::test]
async fn reads_inside_the_window_report_the_transient_status_however_many_are_taken() {
    for reads in READS_INSIDE_THE_WINDOW {
        let emulator = Emulator::new();
        // Stopped BEFORE any work starts, so every due instant below is this
        // clock's and only the advance can cross it.
        emulator.stop_clock();

        for row in transitions() {
            announce(&emulator, &row).await;
            for read in 1..=reads {
                let inside = read_status(&emulator, &row).await;
                assert_eq!(
                    inside.as_deref(),
                    Some(row.transient),
                    "case {}: expected read {read} of {reads} inside the span to report {}={}, \
                     got {:?}",
                    row.case,
                    row.member,
                    row.transient,
                    inside
                );
            }

            emulator.advance_clock(state::PROVISIONING_SPAN);
            let past = read_status(&emulator, &row).await;
            assert_eq!(
                past.as_deref(),
                Some(row.settled),
                "case {}: expected the read past the due instant, after {reads} read(s) inside \
                 the span, to report {}={}, got {:?}",
                row.case,
                row.member,
                row.settled,
                past
            );
        }
    }
}

/// On a STOPPED clock the same read reports the transient status still, and the
/// advance across the span is what settles it: the transient side of every
/// transition stays observable, however long the host takes over the calls
/// inside it.
#[tokio::test]
async fn a_stopped_clock_holds_the_transient_status_open_until_the_span_is_crossed() {
    let emulator = Emulator::new();
    // Stopped BEFORE any work starts, so every due instant below is this clock's
    // and the span is crossed only by the advances.
    emulator.stop_clock();

    for row in transitions() {
        announce(&emulator, &row).await;
        let inside = read_status(&emulator, &row).await;
        assert_eq!(
            inside.as_deref(),
            Some(row.transient),
            "case {}: expected the read inside the span to report {}={}, got {:?}",
            row.case,
            row.member,
            row.transient,
            inside
        );

        emulator.advance_clock(state::PROVISIONING_SPAN);
        let past = read_status(&emulator, &row).await;
        assert_eq!(
            past.as_deref(),
            Some(row.settled),
            "case {}: expected the read past the due instant to report {}={}, got {:?}",
            row.case,
            row.member,
            row.settled,
            past
        );
    }
}
