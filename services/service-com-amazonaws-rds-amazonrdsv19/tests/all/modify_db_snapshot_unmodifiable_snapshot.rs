// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what `ModifyDBSnapshot` answers for a snapshot it does not modify.
//!
//! THE RULE: `ModifyDBSnapshot` "updates a MANUAL DB snapshot with a new engine version", so a
//! snapshot the account cannot modify through it — the ones the service itself took for an
//! instance's automated backups — is refused the modelled `InvalidDBSnapshotStateFault`
//! (awsQuery code `InvalidDBSnapshotState`, HTTP 400,
//! `smithy_query(query="operation", operation="ModifyDBSnapshot")`) with the FIXED sentence
//! Amazon RDS words it with: `RDS can't modify automated snapshots, shared snapshots, or public
//! snapshots.` It names the kinds of snapshot the call does not serve and has no variable part at
//! all — not the snapshot the request named, not a remedy — and the refused call leaves the
//! snapshot exactly as it stood.
//!
//! The rows span what the rule generalises over: the engine family of the instance whose backups
//! took the snapshot (the two families whose releases are numbered differently) and the target
//! release the refused request named (a later minor and a later major). The control on the other
//! side keeps it honest: a MANUAL snapshot of the same instance, asked for the same upgrade, is
//! served.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form POST,
//! and the snapshots the calls act on are the ones the instance's own automated backups took, so
//! every assertion reads state this emulator computed. Nothing here waits out a span: the
//! snapshot a backup owes is waited for by polling a REPORTING call through
//! `lifecycle_poll_loops::poll_until`.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, subtrees, text};
use crate::lifecycle_poll_loops::poll_until;

/// The whole sentence the refusal carries, written out here rather than read off the crate under
/// test: the wording is part of what this suite pins, and it has no variable part.
const UNMODIFIABLE_MESSAGE: &str =
    "RDS can't modify automated snapshots, shared snapshots, or public snapshots.";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// One row: an instance of `engine` at `engine_version` whose automated backups take a snapshot,
/// and the release a refused request asks that snapshot to be upgraded to.
struct Row {
    case: &'static str,
    instance: &'static str,
    engine: &'static str,
    /// A release this service publishes for that engine, which every snapshot of the instance
    /// records.
    engine_version: &'static str,
    /// The targets the refused requests name — a later build and a later major version.
    targets: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a PostgreSQL instance's automated snapshot",
        instance: "emu-mds-auto-postgres",
        engine: "postgres",
        engine_version: "15.13",
        targets: &["15.14", "16.9"],
    },
    Row {
        case: "a MySQL instance's automated snapshot",
        instance: "emu-mds-auto-mysql",
        engine: "mysql",
        engine_version: "8.0.30",
        targets: &["8.0.40", "8.4.3"],
    },
];

/// Create the row's instance with automated backups turned on, and poll it to `available`.
async fn available_instance(router: &MultiServiceRouter, row: &Row) {
    expect_ok(
        row.case,
        call(
            router,
            "CreateDBInstance",
            &params![
                "DBInstanceIdentifier" => row.instance,
                "Engine" => row.engine,
                "EngineVersion" => row.engine_version,
                "DBInstanceClass" => "db.t3.micro",
                "AllocatedStorage" => 20,
                "BackupRetentionPeriod" => 1,
            ],
        )
        .await,
    );
    let read = params!["DBInstanceIdentifier" => row.instance];
    poll_until(
        row.case,
        "the DB instance reaching available",
        || call(router, "DescribeDBInstances", &read),
        |status, body| {
            status == 200 && optional_text(body, "DBInstanceStatus").as_deref() == Some("available")
        },
    )
    .await;
}

/// The identifier of the snapshot the instance's own automated backups took, polled for: the
/// snapshot is a change the clock owes, so the loop waits for the CONDITION.
async fn automated_snapshot(router: &MultiServiceRouter, row: &Row) -> String {
    let read = params![
        "DBInstanceIdentifier" => row.instance,
        "SnapshotType" => "automated",
    ];
    let (body, _) = poll_until(
        row.case,
        "the instance's automated snapshot being taken",
        || call(router, "DescribeDBSnapshots", &read),
        |status, body| status == 200 && !subtrees(body, "DBSnapshot").is_empty(),
    )
    .await;
    text(&subtrees(&body, "DBSnapshot")[0], "DBSnapshotIdentifier")
}

/// `ModifyDBSnapshot(DBSnapshotIdentifier=snapshot, EngineVersion=target)`.
async fn modify(router: &MultiServiceRouter, snapshot: &str, target: &str) -> (u16, String) {
    call(
        router,
        "ModifyDBSnapshot",
        &params![
            "DBSnapshotIdentifier" => snapshot,
            "EngineVersion" => target,
        ],
    )
    .await
}

/// The `EngineVersion` the snapshot reports now.
async fn reported_version(router: &MultiServiceRouter, case: &str, snapshot: &str) -> String {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeDBSnapshots",
            &params!["DBSnapshotIdentifier" => snapshot],
        )
        .await,
    );
    text(&body, "EngineVersion")
}

#[tokio::test]
async fn an_automated_snapshot_is_refused_with_the_sentence_aws_words_it() {
    for row in ROWS {
        // Each row gets its own emulator, so one row's snapshots cannot be read as another's.
        let router = emulator();
        available_instance(&router, row).await;
        let snapshot = automated_snapshot(&router, row).await;

        for target in row.targets {
            let case = format!("{} — upgraded to {target}", row.case);
            let refused = expect_error(
                &case,
                modify(&router, &snapshot, target).await,
                400,
                "InvalidDBSnapshotState",
            );
            let message = text(&refused, "Message");
            assert_eq!(
                message, UNMODIFIABLE_MESSAGE,
                "case {case:?}: expected the sentence Amazon RDS words this refusal with, got \
                 {message:?}"
            );
            assert!(
                !message.contains(&snapshot),
                "case {case:?}: the refusal states the kinds of snapshot the call does not \
                 serve and names none, got {message:?}"
            );
            // The refused call wrote nothing: the snapshot still records the release it was
            // taken at.
            let version = reported_version(&router, &case, &snapshot).await;
            assert_eq!(
                version, row.engine_version,
                "case {case:?}: a refused modification must leave the snapshot as it stood, got \
                 {version:?}"
            );
        }

        // The control: a MANUAL snapshot of the same instance, asked for the same upgrade, is
        // served — so the refusal is about which snapshot it is and not about the request.
        let case = format!("{} — a manual snapshot of the same instance", row.case);
        let manual = format!("{}-manual", row.instance);
        expect_ok(
            &case,
            call(
                &router,
                "CreateDBSnapshot",
                &params![
                    "DBInstanceIdentifier" => row.instance,
                    "DBSnapshotIdentifier" => manual,
                ],
            )
            .await,
        );
        let read = params!["DBSnapshotIdentifier" => manual];
        poll_until(
            &case,
            "the manual DB snapshot reaching available",
            || call(&router, "DescribeDBSnapshots", &read),
            |status, body| {
                status == 200 && optional_text(body, "Status").as_deref() == Some("available")
            },
        )
        .await;
        let target = row.targets[0];
        let answered = expect_ok(&case, modify(&router, &manual, target).await);
        let envelope = subtrees(&answered, "DBSnapshot")
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: the answer must carry the snapshot"));
        assert_eq!(
            text(&envelope, "EngineVersion"),
            target,
            "case {case:?}: a manual snapshot is upgraded to the release the request named, got \
             {envelope}"
        );
    }
}
