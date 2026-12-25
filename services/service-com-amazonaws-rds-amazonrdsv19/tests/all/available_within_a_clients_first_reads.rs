// SPDX-License-Identifier: CC0-1.0

//! The CONVERGENCE a provisioning client OBSERVES: how many reads of a reporting operation a
//! client needs before the DB instance it created reports its terminal status.
//!
//! RULE: the transient status a create is answered in is short relative to a client's first
//! few reads — an accepted create answers `creating`, and a client that then polls nothing but
//! `DescribeDBInstances`, making no other call of its own, reads `available` for that same
//! identifier within a HANDFUL of reads. That is what every AWS SDK `DBInstanceAvailable`
//! waiter encodes, and what a provisioning script does by hand before it dials the engine: the
//! status is the only signal the resource is usable, so a span that outlived a client's first
//! reads would leave every behaviour behind that gate unreachable however correct it is.
//!
//! The suites beside this one bound the WALL CLOCK a transition settles inside
//! (`lifecycle_poll_loops`, `derived_resource_readiness`: look again every 25 ms until a
//! generous deadline). They cannot see the quantity this one pins, because a 120 s deadline is
//! satisfied by a span that costs a 2 s-cadence client sixty reads. What is pinned here is the
//! READ COUNT: at most [`READS_ALLOWED`] reads, spaced [`CLIENT_POLL_INTERVAL`] apart — far
//! tighter than the 30 s an SDK waiter leaves between its attempts, so a convergence seen
//! inside this many reads is one that waiter sees inside as many attempts.
//!
//! Nothing here asserts how fast the host runs: the spacing is a client's cadence, the bound
//! is a count of reads, and each read is a REPORTING call, so the transition it observes is
//! one the clock already owed.
//!
//! The rows span what the rule generalises over: a member of a DB cluster and a standalone DB
//! instance, the graph engine a Neptune client provisions and an Aurora engine family, the
//! classes those engines are ordered in, both orders the two creates arrive in (back to back,
//! or the member once its cluster has settled), and the COUNT of members that join one
//! cluster. Sources: `smithy_query(query="doc", shape="DBInstance", member="DBInstanceStatus")`
//! ("Specifies the current state of this database") and
//! `smithy_query(query="operation", operation="CreateDBInstance")` for the members a create
//! carries.

use std::time::Duration;

use smithy_server_runtime::MultiServiceRouter;
use tokio::time::sleep;

use crate::db_clusters::describe_one as describe_one_cluster;
use crate::db_instances::{call, emulator, expect_ok, text, the_instance};

/// The status an accepted create of either resource is answered in.
const CREATING: &str = "creating";

/// The terminal status the clock owes both of them.
const AVAILABLE: &str = "available";

/// The gap this suite's client leaves between two reads of the same resource.
///
/// A provisioning script's own cadence, and far tighter than the 30 s an AWS SDK
/// `DBInstanceAvailable` waiter leaves between its attempts: a convergence observed inside
/// [`READS_ALLOWED`] reads at this spacing is one that waiter observes inside as many
/// attempts.
const CLIENT_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// How many reads a client may need before the resource reports [`AVAILABLE`] — the "handful
/// of reads" the rule is stated in. The bound is the quantity under test, so it is the one
/// limit here that is tight; everything else about the timing is generous.
const READS_ALLOWED: usize = 3;

/// When the members of a row are created, relative to the cluster they join.
#[derive(Clone, Copy, PartialEq)]
enum MemberOrder {
    /// The member's create follows the cluster's immediately, with nothing read in between.
    BackToBack,
    /// The cluster is polled to its own terminal status first, as a client that waits for one
    /// level before ordering the next does.
    OnceTheClusterIsAvailable,
}

/// One row of the convergence table.
struct Row {
    case: &'static str,
    /// The engine every resource of the row runs.
    engine: &'static str,
    /// The class every member of the row is ordered in.
    class: &'static str,
    /// The cluster the members join, or `None` for a standalone DB instance — one this
    /// service provisions from nothing rather than into a resource of its own.
    cluster: Option<MemberOrder>,
    /// How many members are created: the writer, plus one reader per further member.
    members: usize,
}

const TABLE: &[Row] = &[
    Row {
        case: "a graph cluster's writer, created back to back with its cluster",
        engine: "neptune",
        class: "db.t4g.medium",
        cluster: Some(MemberOrder::BackToBack),
        members: 1,
    },
    Row {
        case: "a graph cluster's writer, ordered once the cluster is available",
        engine: "neptune",
        class: "db.r5.large",
        cluster: Some(MemberOrder::OnceTheClusterIsAvailable),
        members: 1,
    },
    Row {
        case: "an Aurora cluster's writer and reader, created back to back",
        engine: "aurora-postgresql",
        class: "db.r6g.large",
        cluster: Some(MemberOrder::BackToBack),
        members: 2,
    },
    Row {
        case: "a standalone DB instance, provisioned from nothing",
        engine: "postgres",
        class: "db.t3.micro",
        cluster: None,
        members: 1,
    },
];

/// `CreateDBCluster` with its two required members, answered with its XML body.
async fn create_cluster(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    engine: &str,
) -> String {
    expect_ok(
        case,
        call(
            router,
            "CreateDBCluster",
            &[("DBClusterIdentifier", identifier), ("Engine", engine)],
        )
        .await,
    )
}

/// `CreateDBInstance` for one member of `row`, joining `cluster` when the row has one.
async fn create_instance(
    router: &MultiServiceRouter,
    row: &Row,
    identifier: &str,
    cluster: Option<&str>,
) -> String {
    let mut request: Vec<(&str, &str)> = vec![
        ("DBInstanceIdentifier", identifier),
        ("Engine", row.engine),
        ("DBInstanceClass", row.class),
    ];
    if let Some(cluster) = cluster {
        request.push(("DBClusterIdentifier", cluster));
    }
    expect_ok(row.case, call(router, "CreateDBInstance", &request).await)
}

/// The `DBInstanceStatus` an identifier-scoped `DescribeDBInstances` reports right now.
async fn reported_instance_status(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> String {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", identifier)],
        )
        .await,
    );
    text(&the_instance(case, &body), "DBInstanceStatus")
}

/// The `Status` an identifier-scoped `DescribeDBClusters` reports right now, read off the one
/// `<DBCluster>` envelope through the reader `db_clusters` keeps for this test target.
async fn reported_cluster_status(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> String {
    text(&describe_one_cluster(router, case, identifier).await, "Status")
}

/// Which resource a wait is on, and so which reporting operation it reads the status through.
#[derive(Clone, Copy)]
enum Resource {
    Instance,
    Cluster,
}

impl Resource {
    /// The operation a client polls this resource's status with — named in the failure, because
    /// the bound is a count of reads of THAT operation.
    fn reporting_operation(self) -> &'static str {
        match self {
            Self::Instance => "DescribeDBInstances",
            Self::Cluster => "DescribeDBClusters",
        }
    }
}

/// The status `identifier` reports right now, through the operation `resource` is polled with.
async fn reported_status(
    router: &MultiServiceRouter,
    case: &str,
    resource: Resource,
    identifier: &str,
) -> String {
    match resource {
        Resource::Instance => reported_instance_status(router, case, identifier).await,
        Resource::Cluster => reported_cluster_status(router, case, identifier).await,
    }
}

/// Read `identifier`'s status until it reports [`AVAILABLE`], looking again
/// [`CLIENT_POLL_INTERVAL`] later and at most [`READS_ALLOWED`] times; the bound being reached
/// first is the failure, named with the status the last read answered.
async fn await_available(
    router: &MultiServiceRouter,
    case: &str,
    resource: Resource,
    identifier: &str,
) {
    let mut last = String::new();
    for read in 1..=READS_ALLOWED {
        last = reported_status(router, case, resource, identifier).await;
        if last == AVAILABLE {
            return;
        }
        if read < READS_ALLOWED {
            sleep(CLIENT_POLL_INTERVAL).await;
        }
    }
    panic!(
        "case {case:?}: {identifier:?} must report {AVAILABLE:?} within {READS_ALLOWED} reads of \
         {} spaced {CLIENT_POLL_INTERVAL:?} apart — a client that polls nothing else has only \
         its first few reads to see the transition in — and the last of them reported {last:?}",
        resource.reporting_operation()
    );
}

#[tokio::test]
async fn a_created_db_instance_reports_available_within_a_clients_first_reads() {
    for (index, row) in TABLE.iter().enumerate() {
        // Each row gets its own emulator, so one row's clock cannot settle the next row's
        // resources before that row has read them.
        let router = emulator();
        let cluster = format!("emu-firstreads-{index}");

        if let Some(order) = row.cluster {
            let created = create_cluster(&router, row.case, &cluster, row.engine).await;
            let answered = text(&created, "Status");
            assert_eq!(
                answered, CREATING,
                "case {:?}: an accepted CreateDBCluster must answer the transient {CREATING:?} \
                 it stored, got {answered:?} in {created}",
                row.case
            );
            if order == MemberOrder::OnceTheClusterIsAvailable {
                await_available(&router, row.case, Resource::Cluster, &cluster).await;
            }
        }

        let mut identifiers: Vec<String> = Vec::new();
        for position in 0..row.members {
            let identifier = format!("{cluster}-{position}");
            let created = create_instance(
                &router,
                row,
                &identifier,
                row.cluster.map(|_| cluster.as_str()),
            )
            .await;
            let answered = text(&created, "DBInstanceStatus");
            assert_eq!(
                answered, CREATING,
                "case {:?}: an accepted CreateDBInstance must answer the transient {CREATING:?} \
                 it stored — the span a provisioning instance is owed is not zero — got \
                 {answered:?} in {created}",
                row.case
            );
            identifiers.push(identifier);
        }

        for identifier in &identifiers {
            await_available(&router, row.case, Resource::Instance, identifier).await;
            // And a REPORT does not move a status that has settled: the next read answers the
            // same thing, so a client that keeps polling cannot be told the instance left the
            // state it reached.
            let again = reported_instance_status(&router, row.case, identifier).await;
            assert_eq!(
                again, AVAILABLE,
                "case {:?}: {identifier:?} must stay {AVAILABLE:?} once it is there, the next \
                 report answered {again:?}",
                row.case
            );
        }

        if row.cluster.is_some() {
            // And the cluster a client reads the connection endpoint off is available by then,
            // with no further read of its own: its own span is charged one dependency level
            // BELOW its members', so a member that has reported available cannot be in a
            // cluster that has not.
            let status = reported_cluster_status(&router, row.case, &cluster).await;
            assert_eq!(
                status, AVAILABLE,
                "case {:?}: the cluster {cluster:?} must report {AVAILABLE:?} once a member of \
                 it has, and it reported {status:?}",
                row.case
            );
        }
    }
}
