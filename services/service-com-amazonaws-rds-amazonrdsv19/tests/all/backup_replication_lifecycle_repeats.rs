// SPDX-License-Identifier: CC0-1.0

//! End-to-end test for the cross-Region automated-backups replication lifecycle driven MORE THAN
//! ONCE over the same source DB instance and the same destination Region: start, read the
//! replicated backups in the destination, see the source list the replication, stop, see the list
//! empty, have a second stop refused, delete the backups the stop retained — and then run the whole
//! thing again.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper this
//! test target has, as a real awsQuery form POST carrying the SigV4 credential scope the router
//! keys on — each call signed for the Region it belongs to, which is what makes the source and the
//! destination two different Regions of one emulator. The assertions read the XML the emulator
//! answers with, so a handler that computed nothing could not pass them.
//!
//! The rule under test: EVERY pass of that lifecycle settles in bounded time, because each stage is
//! a transition this service's clock owes and the next reporting call materialises it — so a client
//! that tears a disaster-recovery setup down (`StopDBInstanceAutomatedBackupsReplication` then
//! `DeleteDBInstanceAutomatedBackup`) and builds it again reaches the settled state of each stage
//! on every pass rather than polling for one that never arrives. A pass leaves nothing behind that
//! would change the next: once the retained backups are deleted the destination Region reports none
//! of them, a new start mints a fresh `pending` record under that same ARN which reaches
//! `replicating`, and the source instance's `DBInstanceAutomatedBackupsReplications` fills and
//! empties again.
//!
//! The rows span what the rule generalises over: the engine family the source runs, the Region pair
//! the replication runs between, how many passes the lifecycle is driven through, and the
//! `BackupRetentionPeriod` each pass asks for — including a pass that asks for none and so inherits
//! the source instance's own.
//!
//! Nothing here waits out a span: every state a transition this service owes leads to is reached by
//! polling a REPORTING call through `lifecycle_poll_loops::poll_until`.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_automated_backup_replication::{
    available_instance, describe_backups_of, start_replication, stop_replication, the_backup,
};
use crate::db_instances::{
    call_in, emulator, expect_error, expect_ok, optional_text, subtrees, text, texts,
};
use crate::lifecycle_poll_loops::poll_until;

/// The status a replicated automated backup reports while its replication is being established.
const PENDING: &str = "pending";

/// The status it reports while that replication is in force.
const REPLICATING: &str = "replicating";

/// The status it reports "after backup replication is stopped".
const RETAINED: &str = "retained";

/// The status a LIVE instance's own automated backup reports in its own Region, which a
/// replication of it never changes.
const ACTIVE: &str = "active";

/// The `awsQueryError` code of `InvalidDBInstanceStateFault`, which a stop answers when the Region
/// of the call holds no replication from the source the request names.
const INVALID_STATE: &str = "InvalidDBInstanceState";

/// The `awsQueryError` code of `DBInstanceAutomatedBackupNotFoundFault`, which the report answers
/// for backups it no longer holds.
const NOT_FOUND_BACKUP: &str = "DBInstanceAutomatedBackupNotFound";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// One row of the table: a source DB instance in one Region whose automated backups are replicated
/// into another, taken through the whole start/list/stop/delete lifecycle once per entry of
/// `passes`.
struct RepeatedLifecycleCase {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    /// The Region the source DB instance is created in.
    source_region: &'static str,
    /// The Region its automated backups are replicated into — the Region every start is made to.
    destination_region: &'static str,
    /// The `BackupRetentionPeriod` the source instance keeps its own backups for.
    source_retention: i32,
    /// One entry per pass: the `BackupRetentionPeriod` that pass's start asks for, or `None` for a
    /// pass that asks for none and so inherits `source_retention`.
    passes: &'static [Option<i32>],
}

/// The automated-backups ARN this service publishes for the backups of the instance whose resource
/// id is `resource_id`, held in `region`, read through the one derivation of that form this service
/// has.
fn backups_arn(region: &str, resource_id: &str) -> String {
    service_com_amazonaws_rds_amazonrdsv19::state::instance_automated_backups_arn(
        region,
        resource_id,
    )
}

/// `DescribeDBInstances` for one instance in `region`.
async fn describe_instance(
    router: &MultiServiceRouter,
    region: &str,
    identifier: &str,
) -> (u16, String) {
    call_in(
        router,
        region,
        "DescribeDBInstances",
        &params!["DBInstanceIdentifier" => identifier],
    )
    .await
}

/// `DescribeDBInstanceAutomatedBackups` in `region`, narrowed to the backups their own ARN names —
/// the member a client holds after a start answered it.
async fn describe_backups_by_arn(
    router: &MultiServiceRouter,
    region: &str,
    arn: &str,
) -> (u16, String) {
    call_in(
        router,
        region,
        "DescribeDBInstanceAutomatedBackups",
        &params!["DBInstanceAutomatedBackupsArn" => arn],
    )
    .await
}

/// The ARNs a DB instance's own `DBInstanceAutomatedBackupsReplications` names.
fn instance_replication_arns(body: &str) -> Vec<String> {
    subtrees(body, "DBInstanceAutomatedBackupsReplications")
        .iter()
        .flat_map(|list| texts(list, "DBInstanceAutomatedBackupsArn"))
        .collect()
}

/// How many times `arn` appears in the unfiltered `DescribeDBInstanceAutomatedBackups` report of
/// `region`.
async fn times_listed(router: &MultiServiceRouter, case: &str, region: &str, arn: &str) -> usize {
    let no_narrowing: [(&str, String); 0] = [];
    let listed = expect_ok(
        case,
        call_in(
            router,
            region,
            "DescribeDBInstanceAutomatedBackups",
            &no_narrowing,
        )
        .await,
    );
    texts(&listed, "DBInstanceAutomatedBackupsArn")
        .iter()
        .filter(|listed| *listed == arn)
        .count()
}

/// Drive ONE pass of the lifecycle: start, reach `replicating`, see the source list it, stop, see
/// the list empty, have a second stop refused, and delete the retained backups.
///
/// Every wait is a poll of a REPORTING call, so only a transition this service's clock owes can end
/// it, and the pass asserts the settled state of each stage rather than that a call was accepted.
async fn drive_one_pass(
    router: &MultiServiceRouter,
    case: &str,
    row: &RepeatedLifecycleCase,
    resource_id: &str,
    source_arn: &str,
    destination_arn: &str,
    requested_retention: Option<i32>,
) {
    // Where every pass begins and ends: this Region holds no backups of that source, and the source
    // reports no replication of its own.
    assert_eq!(
        times_listed(router, case, row.destination_region, destination_arn).await,
        0,
        "case {case:?}: a pass begins with the destination Region holding no replicated backups"
    );
    let described = expect_ok(
        case,
        describe_instance(router, row.source_region, row.identifier).await,
    );
    assert!(
        instance_replication_arns(&described).is_empty(),
        "case {case:?}: a pass begins with the source replicating nowhere, got {described}"
    );

    // The start answers the backups it began replicating: `pending`, under their own ARN in the
    // destination Region, carrying the SOURCE instance's identity and Region.
    let extra: Vec<(&str, String)> = requested_retention
        .map(|period| params!["BackupRetentionPeriod" => period].to_vec())
        .unwrap_or_default();
    let started = expect_ok(
        case,
        start_replication(router, row.destination_region, source_arn, &extra).await,
    );
    let backup = the_backup(case, &started);
    assert_eq!(
        text(&backup, "Status"),
        PENDING,
        "case {case:?}: a replication just enabled is not in force yet, got {backup}"
    );
    assert_eq!(
        text(&backup, "DBInstanceAutomatedBackupsArn"),
        destination_arn,
        "case {case:?}: the replicated backups' ARN is in the destination Region, got {backup}"
    );
    assert_eq!(
        text(&backup, "Region"),
        row.source_region,
        "case {case:?}: Region is the source instance's, got {backup}"
    );
    assert_eq!(
        text(&backup, "DBInstanceArn"),
        source_arn,
        "case {case:?}: DBInstanceArn is the source instance's, got {backup}"
    );
    assert_eq!(
        text(&backup, "DbiResourceId"),
        resource_id,
        "case {case:?}: DbiResourceId is the source instance's, got {backup}"
    );
    let expected_retention = requested_retention.unwrap_or(row.source_retention);
    assert_eq!(
        text(&backup, "BackupRetentionPeriod"),
        expected_retention.to_string(),
        "case {case:?}: expected the replicated backups to be kept for {expected_retention} days, \
         got {backup}"
    );

    // The destination Region takes them to `replicating`, which is the state a client polls the
    // report for.
    let (reported, _) = poll_until(
        case,
        "the replicated backups reaching replicating",
        || describe_backups_by_arn(router, row.destination_region, destination_arn),
        |status, body| status == 200 && optional_text(body, "Status").as_deref() == Some(REPLICATING),
    )
    .await;
    assert_eq!(
        text(&the_backup(case, &reported), "DBInstanceAutomatedBackupsArn"),
        destination_arn,
        "case {case:?}: the destination reports them under their own ARN, got {reported}"
    );
    assert_eq!(
        times_listed(router, case, row.destination_region, destination_arn).await,
        1,
        "case {case:?}: the destination lists the replicated backups exactly once per pass"
    );

    // The SOURCE instance lists that replication, which is the other half of the same relationship.
    let (described, _) = poll_until(
        case,
        "the source instance listing the replication",
        || describe_instance(router, row.source_region, row.identifier),
        |status, body| status == 200 && !instance_replication_arns(body).is_empty(),
    )
    .await;
    assert_eq!(
        instance_replication_arns(&described),
        vec![destination_arn.to_string()],
        "case {case:?}: the source must list the one replication of its backups, got {described}"
    );

    // The stop answers the backups as they now stand — retained by the destination Region — and the
    // source's list empties.
    let stopped = expect_ok(
        case,
        stop_replication(router, row.destination_region, source_arn).await,
    );
    assert_eq!(
        text(&the_backup(case, &stopped), "Status"),
        RETAINED,
        "case {case:?}: a stop retains the backups it had replicated, got {stopped}"
    );
    let (described, _) = poll_until(
        case,
        "the source instance listing no replication",
        || describe_instance(router, row.source_region, row.identifier),
        |status, body| status == 200 && instance_replication_arns(body).is_empty(),
    )
    .await;
    assert!(
        instance_replication_arns(&described).is_empty(),
        "case {case:?}: a stopped replication is no longer one the source lists, got {described}"
    );

    // A second stop has nothing to stop in this Region, on this pass as on every other.
    let refused = expect_error(
        case,
        stop_replication(router, row.destination_region, source_arn).await,
        400,
        INVALID_STATE,
    );
    assert_eq!(
        text(&refused, "Message"),
        format!("DB Instance {source_arn} is not replicating to the current region."),
        "case {case:?}: the refusal must name the ARN the request carried, got {refused}"
    );

    // The backups SURVIVE the stop, and only the delete removes them.
    let surviving = expect_ok(
        case,
        describe_backups_by_arn(router, row.destination_region, destination_arn).await,
    );
    assert_eq!(
        text(&the_backup(case, &surviving), "Status"),
        RETAINED,
        "case {case:?}: the stopped replication's backups are still reported, got {surviving}"
    );
    expect_ok(
        case,
        call_in(
            router,
            row.destination_region,
            "DeleteDBInstanceAutomatedBackup",
            &params!["DBInstanceAutomatedBackupsArn" => destination_arn],
        )
        .await,
    );
    let (gone, _) = poll_until(
        case,
        "the deleted backups reading not found",
        || describe_backups_by_arn(router, row.destination_region, destination_arn),
        |status, body| {
            status == 404 && optional_text(body, "Code").as_deref() == Some(NOT_FOUND_BACKUP)
        },
    )
    .await;
    assert_eq!(
        optional_text(&gone, "Code").as_deref(),
        Some(NOT_FOUND_BACKUP),
        "case {case:?}: the deleted backups must read not-found, got {gone}"
    );
}

/// RULE: every stage of the cross-Region automated-backups replication lifecycle settles in bounded
/// time on EVERY pass — a client that stops and deletes a replication and then starts it again
/// reaches `pending`, `replicating`, the source's filled and emptied replication list, the refusal
/// of a second stop and the not-found of the deleted backups once per pass, with no pass leaving
/// state behind that stalls the next.
#[tokio::test]
async fn the_cross_region_backup_replication_lifecycle_settles_on_every_pass() {
    let router = emulator();
    let table: &[RepeatedLifecycleCase] = &[
        RepeatedLifecycleCase {
            case: "a postgres source replicated west to east, twice, retention asked for then \
                   inherited",
            identifier: "emu-abrr-postgres",
            engine: "postgres",
            source_region: "us-west-2",
            destination_region: "us-east-1",
            source_retention: 1,
            passes: &[Some(3), None],
        },
        RepeatedLifecycleCase {
            case: "a mysql source replicated across continents, three passes, each asking for a \
                   different retention",
            identifier: "emu-abrr-mysql",
            engine: "mysql",
            source_region: "eu-west-2",
            destination_region: "ap-southeast-1",
            source_retention: 7,
            passes: &[None, Some(14), Some(35)],
        },
    ];

    for row in table {
        let (resource_id, source_arn) = available_instance(
            &router,
            row.case,
            row.source_region,
            row.identifier,
            row.engine,
            row.source_retention,
        )
        .await;
        let destination_arn = backups_arn(row.destination_region, &resource_id);

        for (index, requested_retention) in row.passes.iter().enumerate() {
            let case = format!("{}: pass {}", row.case, index + 1);
            drive_one_pass(
                &router,
                &case,
                row,
                &resource_id,
                &source_arn,
                &destination_arn,
                *requested_retention,
            )
            .await;
        }

        // The SOURCE instance's own automated backup is untouched by however many passes ran over
        // it: it is its Region's own backup, not a replication of anything.
        let at_source = expect_ok(
            row.case,
            describe_backups_of(&router, row.source_region, &resource_id).await,
        );
        assert_eq!(
            text(&the_backup(row.case, &at_source), "Status"),
            ACTIVE,
            "case {:?}: the source keeps its own active backup, got {at_source}",
            row.case
        );
    }
}
