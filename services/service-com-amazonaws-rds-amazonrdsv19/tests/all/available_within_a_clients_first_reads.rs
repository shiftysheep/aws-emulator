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
//! satisfied by a span that costs a 2 s-cadence client sixty reads. What is pinned here is what
//! the convergence COSTS the client waiting for it, from three sides:
//!
//! * the READ COUNT: at most [`READS_ALLOWED`] reads, spaced [`CLIENT_POLL_INTERVAL`] apart —
//!   far tighter than the 30 s an SDK waiter leaves between its attempts, so a convergence seen
//!   inside this many reads is one that waiter sees inside as many attempts;
//! * the WALL CLOCK those reads are spent over ([`CONVERGENCE_BUDGET`], from the create that
//!   started the transition to the read that observes the terminal status); and
//! * the WALL CLOCK the control-plane calls AHEAD of the wait cost ([`BRING_UP_BUDGET`]),
//!   because a client that has to wait for a terminal status is one whose own budget the creates
//!   before the wait have already been taken from, and one with nothing left never reads at all.
//!
//! Each bound is the quantity under test, so each is finite; every other limit here is generous,
//! and none of them says how fast the host must run — the two wall-clock budgets sit an order of
//! magnitude above what the emulator spends.
//!
//! Nothing here asserts how fast the host runs: the spacing is a client's cadence, the bounds
//! are a count of reads and two budgets two orders of magnitude above what this emulator spends,
//! and each read is a REPORTING call, so the transition it observes is one the clock already
//! owed.
//!
//! The rows span what the rule generalises over: a member of a DB cluster and a standalone DB
//! instance, the graph engine a Neptune client provisions and an Aurora engine family, the
//! classes those engines are ordered in, both orders the two creates arrive in (back to back,
//! or the member once its cluster has settled), and the COUNT of members that join one
//! cluster. Sources: `smithy_query(query="doc", shape="DBInstance", member="DBInstanceStatus")`
//! ("Specifies the current state of this database") and
//! `smithy_query(query="operation", operation="CreateDBInstance")` for the members a create
//! carries.

use std::time::{Duration, Instant};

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

/// How long the convergence may take from the create that started it, and how many reads this
/// suite makes before it gives up.
///
/// [`READS_ALLOWED`] bounds what a client SPENDS; this bounds how long it spends it over, which
/// is what a client that has only seconds of its own budget left actually has. The give-up count
/// is deliberately LARGER than [`READS_ALLOWED`], so a convergence slower than this budget is
/// caught by the wall-clock bound itself rather than hidden behind a read count that ran out
/// first. Generous: the transition is owed about half a second after the create, so a loaded
/// host has an order of magnitude to spend before either bound is near.
const CONVERGENCE_BUDGET: Duration = Duration::from_secs(10);
const READS_BEFORE_GIVING_UP: usize = 12;

/// What the control-plane calls AHEAD of the first read may cost the client: the creates of the
/// row's cluster and of every member it carries, plus the reads of the cluster's own
/// convergence where the row waits for it.
///
/// Generous for the same reason, and finite because a create path that grew into a client's
/// provisioning budget would leave it no reads to spend — a client that has to wait for a
/// terminal status is one whose budget the calls before the wait have already been taken from.
const BRING_UP_BUDGET: Duration = Duration::from_secs(10);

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
/// [`CLIENT_POLL_INTERVAL`] later: it must do so within [`READS_ALLOWED`] reads AND within
/// [`CONVERGENCE_BUDGET`] of `created_at`, the instant the create that started the transition
/// was answered. Either bound being reached first is the failure, named with the status the
/// last read answered and what that read cost.
async fn await_available(
    router: &MultiServiceRouter,
    case: &str,
    resource: Resource,
    identifier: &str,
    created_at: Instant,
) {
    let mut last = String::new();
    for read in 1..=READS_BEFORE_GIVING_UP {
        last = reported_status(router, case, resource, identifier).await;
        let spent = created_at.elapsed();
        if last == AVAILABLE {
            assert!(
                spent <= CONVERGENCE_BUDGET,
                "case {case:?}: {identifier:?} reported {AVAILABLE:?} only {spent:?} after its \
                 create, past the {CONVERGENCE_BUDGET:?} a client may spend waiting for it"
            );
            assert!(
                read <= READS_ALLOWED,
                "case {case:?}: {identifier:?} cost {read} reads of {} spaced \
                 {CLIENT_POLL_INTERVAL:?} apart before it answered {AVAILABLE:?} ({spent:?} \
                 after its create), more than the {READS_ALLOWED} a client that polls nothing \
                 else can spend",
                resource.reporting_operation()
            );
            return;
        }
        assert!(
            spent <= CONVERGENCE_BUDGET,
            "case {case:?}: {identifier:?} still reported {last:?} {spent:?} after its create, \
             past the {CONVERGENCE_BUDGET:?} a client may spend waiting for {AVAILABLE:?} with \
             nothing but reports of its own"
        );
        sleep(CLIENT_POLL_INTERVAL).await;
    }
    panic!(
        "case {case:?}: {identifier:?} must report {AVAILABLE:?} within {READS_ALLOWED} reads of \
         {} spaced {CLIENT_POLL_INTERVAL:?} apart — a client that polls nothing else has only \
         its first few reads to see the transition in — and {READS_BEFORE_GIVING_UP} of them all \
         reported {last:?}",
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
        // What the client spends BEFORE it may wait for the member: the creates of this row,
        // and the cluster's own convergence where the row waits for that first. The reads it
        // then waits with are what is left of its budget after this.
        let sequence_began = Instant::now();

        if let Some(order) = row.cluster {
            let created = create_cluster(&router, row.case, &cluster, row.engine).await;
            let answered = text(&created, "Status");
            assert_eq!(
                answered, CREATING,
                "case {:?}: an accepted CreateDBCluster must answer the transient {CREATING:?} \
                 it stored, got {answered:?} in {created}",
                row.case
            );
            let cluster_created_at = Instant::now();
            if order == MemberOrder::OnceTheClusterIsAvailable {
                await_available(
                    &router,
                    row.case,
                    Resource::Cluster,
                    &cluster,
                    cluster_created_at,
                )
                .await;
            }
        }

        let mut identifiers: Vec<String> = Vec::new();
        let mut created_at: Vec<Instant> = Vec::new();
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
            created_at.push(Instant::now());
            identifiers.push(identifier);
        }
        let spent_before_the_wait = sequence_began.elapsed();
        assert!(
            spent_before_the_wait <= BRING_UP_BUDGET,
            "case {:?}: the control-plane calls ahead of the provisioning wait cost the client \
             {spent_before_the_wait:?}, past the {BRING_UP_BUDGET:?} it may spend before its \
             first read — a client whose budget the create path consumes never reads at all",
            row.case
        );

        for (position, identifier) in identifiers.iter().enumerate() {
            await_available(
                &router,
                row.case,
                Resource::Instance,
                identifier,
                created_at[position],
            )
            .await;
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
