// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the read that FOLLOWS a DB cluster's delete, for a cluster created
//! by each operation that creates one.
//!
//! The rule under test: a DB cluster is a record of this service's own store rather than of
//! the call that created it, so the retirement its delete performs is one and the same for
//! all of them — once `DeleteDBCluster` has retired the record, `DescribeDBClusters` naming
//! that cluster answers the modelled `DBClusterNotFoundFault` (HTTP 404) worded
//! "DBCluster <identifier> not found." naming the identifier the reference carries, the
//! unnarrowed report no longer carries it, and the clusters the delete did not name are
//! reported exactly as they were. That is the answer the delete-then-wait-for-gone idiom
//! every AWS waiter is written around terminates on, and it is an ANSWER: a modelled status
//! and error code on the connection the request arrived on.
//!
//! The sibling suite `db_cluster_deletion.rs` holds the same rule for the cluster TYPES and
//! the statuses a delete may arrive in; this one spans the other thing it generalises over,
//! which that suite leaves open: WHICH operation created the cluster being retired — the
//! plain create, the point-in-time restore of a live source's latest restorable time, the
//! `copy-on-write` clone of that source, and the restore of a cluster snapshot — and the
//! forms the read may name the retired cluster by (its own spelling, another case, its ARN).
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST carrying the SigV4 credential scope
//! the router keys on, so each assertion reads the XML the emulator itself answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_clusters::the_cluster;
use crate::db_instance_engine_endpoint::{DATABASE, MASTER_PASSWORD, MASTER_USER};
use crate::db_instance_read_replicas_of_clusters::{poll_cluster_until_available, read_cluster};
use crate::db_instances::{call, emulator, expect_error, expect_ok, text, texts, REGION};
// The poll loop this one test target waits for a CONDITION with, rather than for a clock: a
// retirement this service owes becomes due a bounded span after the delete that started it.
use crate::lifecycle_poll_loops::poll_until;

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The canonical account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// A call that carries no parameters beyond `Action` and `Version`.
const NO_PARAMS: [(&str, &str); 0] = [];

/// The engine every cluster below runs, one of the values `Engine` publishes for an Aurora
/// DB cluster.
const ENGINE: &str = "aurora-postgresql";

/// The live source the two point-in-time restores read, and the control of every assertion
/// below: it is never deleted, so "the retired cluster left the store" is always read
/// against a store that still holds one.
const SOURCE: &str = "emu-retire-source";

/// The snapshot of [`SOURCE`] the snapshot restore reads.
const SOURCE_SNAPSHOT: &str = "emu-retire-source-snap";

/// The `BackupRetentionPeriod` the source is created with, which is what gives it a
/// restorable window for a point-in-time restore to name at all.
const SOURCE_RETENTION: i32 = 5;

/// `DBClusterNotFoundFault`'s wire error `<Code>`
/// (`smithy_query(query="shape", shape="DBClusterNotFoundFault")`).
const DB_CLUSTER_NOT_FOUND: &str = "DBClusterNotFoundFault";

/// The ARN of the DB cluster `identifier` in the region the harness signs for — the other
/// form every member that names a DB cluster accepts.
fn cluster_arn(identifier: &str) -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:{identifier}")
}

/// The sentence the lookup fault carries for the cluster identifier `identifier`.
fn not_found_message(identifier: &str) -> String {
    format!("DBCluster {identifier} not found.")
}

/// One operation that CREATES a DB cluster: the identifier the cluster it creates carries,
/// the action, and the members the request names beyond that identifier.
struct CreationPath {
    case: &'static str,
    identifier: &'static str,
    action: &'static str,
    request: &'static [(&'static str, &'static str)],
}

/// The operations that put a DB cluster in this service's store: the plain create, both
/// point-in-time restores of a live source (the latest restorable time and the clone that
/// names no time at all), and the restore of a cluster snapshot. The recorded flow this
/// suite was written for used the second of them.
const CREATION_PATHS: &[CreationPath] = &[
    CreationPath {
        case: "a cluster the plain create made",
        identifier: "emu-retire-created",
        action: "CreateDBCluster",
        request: &[("Engine", ENGINE)],
    },
    CreationPath {
        case: "a cluster restored to the source's latest restorable time",
        identifier: "emu-retire-pitr-latest",
        action: "RestoreDBClusterToPointInTime",
        request: &[
            ("SourceDBClusterIdentifier", SOURCE),
            ("UseLatestRestorableTime", "true"),
        ],
    },
    CreationPath {
        case: "a clone of the source, which names no time at all",
        identifier: "emu-retire-pitr-clone",
        action: "RestoreDBClusterToPointInTime",
        request: &[
            ("SourceDBClusterIdentifier", SOURCE),
            ("RestoreType", "copy-on-write"),
        ],
    },
    CreationPath {
        case: "a cluster restored from the source's snapshot",
        identifier: "emu-retire-from-snapshot",
        action: "RestoreDBClusterFromSnapshot",
        request: &[
            ("SnapshotIdentifier", SOURCE_SNAPSHOT),
            ("Engine", ENGINE),
        ],
    },
];

/// The parameters one creation path's call carries: the identifier of the cluster it
/// creates, plus the members the row names.
fn creation_request(path: &CreationPath) -> Vec<(&'static str, String)> {
    let mut request: Vec<(&'static str, String)> =
        vec![("DBClusterIdentifier", path.identifier.to_string())];
    request.extend(
        path.request
            .iter()
            .map(|(name, value)| (*name, (*value).to_string())),
    );
    request
}

/// The three forms the read may name a retired cluster by, each with the identifier the
/// fault must name for it.
///
/// A reference's case is left exactly as the request spelled it — the members are documented
/// "this parameter isn't case-sensitive", so folding is the store's business — while an ARN
/// is reduced to the identifier it names before the lookup, so one cluster is reported under
/// one name whichever form the request used.
fn reference_forms(identifier: &str) -> Vec<(&'static str, String, String)> {
    vec![
        (
            "its own spelling",
            identifier.to_string(),
            identifier.to_string(),
        ),
        (
            "another case",
            identifier.to_ascii_uppercase(),
            identifier.to_ascii_uppercase(),
        ),
        ("its ARN", cluster_arn(identifier), identifier.to_string()),
    ]
}

/// Create the live source the restores read and poll it to `available`.
async fn create_source(router: &MultiServiceRouter) {
    let case = "the live source the restores read";
    expect_ok(
        case,
        call(
            router,
            "CreateDBCluster",
            &params![
                "DBClusterIdentifier" => SOURCE,
                "Engine" => ENGINE,
                "MasterUsername" => MASTER_USER,
                "MasterUserPassword" => MASTER_PASSWORD,
                "DatabaseName" => DATABASE,
                "BackupRetentionPeriod" => SOURCE_RETENTION,
            ],
        )
        .await,
    );
    poll_cluster_until_available(router, case, SOURCE).await;
}

/// Snapshot the live source and poll the snapshot to `available`, which is the state the
/// restore below reads it in.
async fn snapshot_the_source(router: &MultiServiceRouter) {
    let case = "the snapshot the restore reads";
    expect_ok(
        case,
        call(
            router,
            "CreateDBClusterSnapshot",
            &params![
                "DBClusterIdentifier" => SOURCE,
                "DBClusterSnapshotIdentifier" => SOURCE_SNAPSHOT,
            ],
        )
        .await,
    );
    let read = [("DBClusterSnapshotIdentifier", SOURCE_SNAPSHOT)];
    poll_until(
        case,
        &format!("DB cluster snapshot {SOURCE_SNAPSHOT} reaching available"),
        || call(router, "DescribeDBClusterSnapshots", &read),
        |status, body| status == 200 && body.contains("<Status>available</Status>"),
    )
    .await;
}

/// Poll the report of `identifier` until it is the modelled not-found, which is what the
/// retirement this service owes an accepted delete makes due.
async fn poll_until_retired(router: &MultiServiceRouter, case: &str, identifier: &str) {
    poll_until(
        case,
        &format!("DB cluster {identifier} leaving the store"),
        || read_cluster(router, identifier),
        |status, _| status == 404,
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_retired_cluster_is_the_modelled_not_found_whatever_created_it() {
    let router = emulator();
    create_source(&router).await;
    snapshot_the_source(&router).await;

    // Every path's cluster is asked for first and polled afterwards, so the clusters settle
    // beside each other rather than one span after another.
    for path in CREATION_PATHS {
        expect_ok(
            path.case,
            call(&router, path.action, &creation_request(path)).await,
        );
    }
    for path in CREATION_PATHS {
        let settled = the_cluster(
            path.case,
            &poll_cluster_until_available(&router, path.case, path.identifier).await,
        );
        let reported = text(&settled, "DBClusterIdentifier");
        assert_eq!(
            reported, path.identifier,
            "case {:?}: expected the cluster to be reported as {:?}, got {reported:?} in \
             {settled}",
            path.case, path.identifier
        );
        // The ARN the cluster publishes, which the retired read below names it by: the
        // reference form is pinned against the one the service itself reports.
        let arn = text(&settled, "DBClusterArn");
        let expected_arn = cluster_arn(path.identifier);
        assert_eq!(
            arn, expected_arn,
            "case {:?}: expected the cluster's ARN to be {expected_arn:?}, got {arn:?}",
            path.case
        );
    }

    for path in CREATION_PATHS {
        expect_ok(
            path.case,
            call(
                &router,
                "DeleteDBCluster",
                &params![
                    "DBClusterIdentifier" => path.identifier,
                    "SkipFinalSnapshot" => true,
                ],
            )
            .await,
        );
    }

    for path in CREATION_PATHS {
        poll_until_retired(&router, path.case, path.identifier).await;
        for (form, named, named_identifier) in reference_forms(path.identifier) {
            let case = format!("{}, read by {form}", path.case);
            let body = expect_error(
                &case,
                call(
                    &router,
                    "DescribeDBClusters",
                    &[("DBClusterIdentifier", named.as_str())],
                )
                .await,
                404,
                DB_CLUSTER_NOT_FOUND,
            );
            let message = text(&body, "Message");
            let expected = not_found_message(&named_identifier);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // The control: retiring those four records left the one the delete never named, and the
    // unnarrowed report carries it alone.
    let remaining = texts(
        &expect_ok(
            "the clusters the region still holds",
            call(&router, "DescribeDBClusters", &NO_PARAMS).await,
        ),
        "DBClusterIdentifier",
    );
    assert_eq!(
        remaining,
        vec![SOURCE.to_string()],
        "case {:?}: expected only the cluster no delete named to be reported, got {remaining:?}",
        "the clusters the region still holds"
    );
}
