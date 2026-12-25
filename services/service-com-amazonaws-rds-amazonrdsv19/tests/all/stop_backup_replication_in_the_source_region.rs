// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH refusal `StopDBInstanceAutomatedBackupsReplication` answers a
//! `SourceDBInstanceArn` naming the Region the call was MADE TO.
//!
//! THE RULE: this operation stops the replication of automated backups INTO the Region of the
//! call, and automated backups are replicated to a DIFFERENT Region — so an ARN whose Region
//! segment names the Region of the call (or carries no Region at all, which names that same
//! Region) describes a replication that Region can never hold, and the call is answered over the
//! REPLICATION STATE: the modelled `InvalidDBInstanceStateFault` (awsQuery code
//! `InvalidDBInstanceState`, HTTP 400), worded `DB Instance <SourceDBInstanceArn> is not
//! replicating to the current region.` over the ARN the request carried, whether the Region of
//! the call holds that DB instance or not. The cross-Region source lookup — the one whose miss is
//! the modelled `DBInstanceNotFoundFault` (awsQuery code `DBInstanceNotFound`, HTTP 404) under
//! `Requested DB Instance <identifier> not found in source region <region>` — belongs to an ARN
//! pointing at ANOTHER Region, where this Region really could hold a replication from a source it
//! has to resolve remotely. The model binds exactly those two errors to the operation
//! (`smithy_query(query="operation",
//! operation="StopDBInstanceAutomatedBackupsReplication")`), and they mean different things: one
//! says the instance does not exist, the other that it exists and replicates nothing here.
//!
//! The rows span what the rule generalises over: how the ARN comes to name the Region of the call
//! (its Region segment spelled out, upper-cased, and absent), whether that Region holds the
//! instance the ARN names, the Region of the call itself, and the engine family of a source that
//! is there — against the control rows on the other side, an ARN pointing at another Region with
//! and without an instance in it.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form POST
//! carrying the SigV4 credential scope the router keys on, and the assertions read the XML the
//! emulator answers with.
//!
//! Nothing here waits out a span: every state a transition this service owes leads to is reached
//! by polling a REPORTING call through `lifecycle_poll_loops::poll_until`.

use crate::db_instance_automated_backup_replication::{
    available_instance, describe_backups_of, start_replication, stop_replication, the_backup,
};
use crate::db_instances::{emulator, expect_error, expect_ok, optional_text, text};
use crate::lifecycle_poll_loops::poll_until;

/// The account id every generated emulator presents, which the ARN forms below are built with.
const ACCOUNT: &str = "000000000000";

/// The `awsQueryError` code of `InvalidDBInstanceStateFault`, as the model publishes it.
const INVALID_STATE: &str = "InvalidDBInstanceState";

/// The `awsQueryError` code of `DBInstanceNotFoundFault`, as the model publishes it.
const NOT_FOUND: &str = "DBInstanceNotFound";

/// The status a replicated automated backup reports while its replication is in force.
const REPLICATING: &str = "replicating";

/// The status it reports "after backup replication is stopped".
const RETAINED: &str = "retained";

/// A DB instance ARN of this service's own form, as `SourceDBInstanceArn` documents one
/// (`arn:aws:rds:us-west-2:123456789012:db:mydatabase`).
fn db_instance_arn(region: &str, identifier: &str) -> String {
    format!("arn:aws:rds:{region}:{ACCOUNT}:db:{identifier}")
}

/// The sentence a stop that names no replication into the Region of the call is refused with:
/// fixed text around the one variable part, the ARN the request carried.
fn not_replicating(source_arn: &str) -> String {
    format!("DB Instance {source_arn} is not replicating to the current region.")
}

/// One row of the table: the Region the stop is made to, the ARN it carries, and whether an
/// instance of that name exists in the Region of the call.
struct Row {
    case: &'static str,
    /// The Region the stop is made to.
    request_region: &'static str,
    /// The `SourceDBInstanceArn` the request carries, naming the Region of the call.
    source_arn: String,
}

/// RULE: a stop whose ARN names the Region of the call is refused the replication-state fault —
/// never the cross-Region not-found one — because that Region replicates nothing into itself.
#[tokio::test]
async fn a_stop_naming_the_region_of_the_call_is_refused_over_the_replication_state() {
    let router = emulator();

    // Two instances that DO exist in the Region a row below calls, so the rule is pinned for a
    // source the Region of the call holds as well as for one it does not.
    let case = "an instance in the Region the stop is made to";
    let (_, local) =
        available_instance(&router, case, "us-east-1", "emu-stop-local-src", "postgres", 1).await;
    let case = "another engine's instance in the Region the stop is made to";
    let (_, local_mysql) = available_instance(
        &router,
        case,
        "eu-west-1",
        "emu-stop-local-src-mysql",
        "mysql",
        2,
    )
    .await;

    let rows: Vec<Row> = vec![
        Row {
            case: "an ARN of the Region of the call, naming an instance that is there",
            request_region: "us-east-1",
            source_arn: local.clone(),
        },
        Row {
            case: "the same instance, named by an ARN with no Region segment",
            request_region: "us-east-1",
            source_arn: format!("arn:aws:rds::{ACCOUNT}:db:emu-stop-local-src"),
        },
        Row {
            case: "the same instance, named by an ARN whose Region segment is upper-cased",
            request_region: "us-east-1",
            source_arn: db_instance_arn("US-EAST-1", "emu-stop-local-src"),
        },
        Row {
            case: "an ARN of the Region of the call naming no instance at all",
            request_region: "us-east-1",
            source_arn: db_instance_arn("us-east-1", "emu-stop-local-ghost"),
        },
        Row {
            case: "an ARN with no Region segment naming no instance of the Region of the call",
            request_region: "us-east-1",
            source_arn: format!("arn:aws:rds::{ACCOUNT}:db:emu-stop-local-ghost-bare"),
        },
        Row {
            case: "another Region of the call, holding the instance the ARN names",
            request_region: "eu-west-1",
            source_arn: local_mysql.clone(),
        },
        Row {
            case: "another Region of the call, holding no instance of that name",
            request_region: "ap-southeast-2",
            source_arn: db_instance_arn("ap-southeast-2", "emu-stop-local-ghost-far"),
        },
    ];

    for row in &rows {
        let expected = not_replicating(&row.source_arn);
        let refused = expect_error(
            row.case,
            stop_replication(&router, row.request_region, &row.source_arn).await,
            400,
            INVALID_STATE,
        );
        assert_eq!(
            text(&refused, "Message"),
            expected,
            "case {:?}: expected {expected:?}, got {refused}",
            row.case
        );
    }

    // The control on the other side of the rule: an ARN pointing at ANOTHER Region is the one
    // that asks for a cross-Region lookup, so a source that is not there is the not-found fault
    // — naming the identifier the ARN carried and the Region it pointed at — while a source that
    // IS there and replicates nothing here is the state fault again.
    let case = "a source of another Region that was never created";
    let absent = db_instance_arn("us-west-2", "emu-stop-remote-ghost");
    let refused = expect_error(
        case,
        stop_replication(&router, "us-east-1", &absent).await,
        404,
        NOT_FOUND,
    );
    let expected = "Requested DB Instance emu-stop-remote-ghost not found in source region \
                    us-west-2";
    assert_eq!(
        text(&refused, "Message"),
        expected,
        "case {case:?}: expected {expected:?}, got {refused}"
    );

    let case = "a source of another Region that exists and replicates nothing here";
    let (remote_id, remote) =
        available_instance(&router, case, "us-west-2", "emu-stop-remote-src", "mariadb", 1).await;
    let refused = expect_error(
        case,
        stop_replication(&router, "us-east-1", &remote).await,
        400,
        INVALID_STATE,
    );
    assert_eq!(
        text(&refused, "Message"),
        not_replicating(&remote),
        "case {case:?}: expected the state fault over the ARN the request carried, got {refused}"
    );

    // And the replication this Region really does hold from that remote source is SERVED, so
    // none of the refusals above is a blanket one.
    expect_ok(
        case,
        start_replication(&router, "us-east-1", &remote, &[]).await,
    );
    poll_until(
        case,
        "the replicated backups reaching replicating",
        || describe_backups_of(&router, "us-east-1", &remote_id),
        |status, body| {
            status == 200 && optional_text(body, "Status").as_deref() == Some(REPLICATING)
        },
    )
    .await;
    let stopped = expect_ok(case, stop_replication(&router, "us-east-1", &remote).await);
    assert_eq!(
        text(&the_backup(case, &stopped), "Status"),
        RETAINED,
        "case {case:?}: the stop retains the backups it had taken, got {stopped}"
    );
}
