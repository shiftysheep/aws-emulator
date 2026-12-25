// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT `StopDBInstanceAutomatedBackupsReplication` resolves of the source
//! its `SourceDBInstanceArn` names: the Region and the identifier that ARN carries, which name
//! the replication of automated backups into the Region the call was made to — and nothing else
//! of that instance.
//!
//! The rule under test: a stop RESOLVES the DB instance its ARN names in the Region that ARN
//! carries, and that lookup is the CROSS-REGION one — an ARN pointing at a Region OTHER than the
//! one the call was made to and naming no such instance earns the modelled
//! `DBInstanceNotFoundFault` (awsQuery code `DBInstanceNotFound`, HTTP 404) under the sentence
//! `Requested DB Instance <identifier> not found in source region <region>`, whether the
//! instance was never created or has since been deleted. What it then asks is whether the Region
//! of the call holds a replication in force FROM it, refusing a source this Region replicates
//! nothing from the modelled `InvalidDBInstanceStateFault` (awsQuery code
//! `InvalidDBInstanceState`, HTTP 400), worded `DB Instance <SourceDBInstanceArn> is not
//! replicating to the current region.` over the ARN the request carried — whether the source
//! replicates nowhere, replicates into another Region, has already been stopped here, or is named
//! by an ARN of the Region of the call, which replicates nothing into itself and so asks for no
//! cross-Region lookup at all. The other side of the same rule: the backups a Region replicated
//! OUTLIVE the instance they are of ("retained" being the status
//! `DescribeDBInstanceAutomatedBackups` documents for "automated
//! backups for deleted instances and after backup replication is stopped"), so a destination
//! Region keeps REPORTING them after its source instance is gone.
//!
//! The rows span what the rule generalises over: a destination holding no replication at all, a
//! source that exists and replicates into another Region, a source addressed from a third
//! Region, a source that was never created, a source named by an ARN of the Region of the call,
//! and a source deleted after its replication started.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form
//! POST carrying the SigV4 credential scope the router keys on — each call signed for the
//! Region it belongs to, which is what makes a source Region and a destination Region two
//! Regions of one emulator — and the assertions read the XML the emulator answers with.
//!
//! Nothing here waits out a span: every state a transition this service owes leads to is
//! reached by polling a REPORTING call through `lifecycle_poll_loops::poll_until`.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_automated_backup_replication::{
    available_instance, describe_backups_of, start_replication, stop_replication, the_backup,
};
use crate::db_instances::{call_in, emulator, expect_error, expect_ok, optional_text, text};
use crate::lifecycle_poll_loops::poll_until;

/// The account id every generated emulator presents, which the ARN forms below are built with.
const ACCOUNT: &str = "000000000000";

/// The `awsQueryError` code of `InvalidDBInstanceStateFault`, as the model publishes it.
const INVALID_STATE: &str = "InvalidDBInstanceState";

/// The `awsQueryError` code of `DBInstanceNotFoundFault`, as the model publishes it — what
/// either leg answers for a `SourceDBInstanceArn` naming no DB instance.
const NOT_FOUND: &str = "DBInstanceNotFound";

/// The status a replicated automated backup reports while its replication is in force.
const REPLICATING: &str = "replicating";

/// The status it reports "after backup replication is stopped".
const RETAINED: &str = "retained";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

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

/// The sentence a stop whose source DB instance the store cannot resolve is refused with: the
/// identifier the ARN carried and the Region it pointed at are its two variable parts.
fn source_not_found(identifier: &str, source_region: &str) -> String {
    format!("Requested DB Instance {identifier} not found in source region {source_region}")
}

/// Start a replication of `source_arn`'s backups into `destination` and poll them to
/// `replicating`, so the stop under test acts on a replication fully in force.
async fn replication_in_force(
    router: &MultiServiceRouter,
    case: &str,
    destination: &str,
    source_arn: &str,
    resource_id: &str,
) {
    expect_ok(
        case,
        start_replication(router, destination, source_arn, &[]).await,
    );
    poll_until(
        case,
        "the replicated backups reaching replicating",
        || describe_backups_of(router, destination, resource_id),
        |status, body| {
            status == 200 && optional_text(body, "Status").as_deref() == Some(REPLICATING)
        },
    )
    .await;
}

/// `DeleteDBInstance` in `region`, polled until that Region reports the instance no more — the
/// removal being a transition the clock owes rather than one the call completes.
async fn delete_instance(router: &MultiServiceRouter, case: &str, region: &str, identifier: &str) {
    expect_ok(
        case,
        call_in(
            router,
            region,
            "DeleteDBInstance",
            &params![
                "DBInstanceIdentifier" => identifier,
                "SkipFinalSnapshot" => true,
                "DeleteAutomatedBackups" => true,
            ],
        )
        .await,
    );
    let describe = params!["DBInstanceIdentifier" => identifier];
    poll_until(
        case,
        &format!("{identifier} being gone from {region}"),
        || call_in(router, region, "DescribeDBInstances", &describe),
        |status, _| status == 404,
    )
    .await;
}

#[tokio::test]
async fn a_stop_resolves_a_cross_region_source_and_then_this_regions_replication() {
    let router = emulator();
    let destination = "eu-west-1";

    // What this Region DOES hold: one replication in force, from an instance in another Region.
    let case = "the replication this Region holds";
    let (held_id, held) = available_instance(
        &router,
        case,
        "us-west-2",
        "emu-stop-resolves-held",
        "mysql",
        2,
    )
    .await;
    replication_in_force(&router, case, destination, &held, &held_id).await;

    // An instance that exists and replicates into ANOTHER Region than the call.
    let case = "an instance replicating into another Region";
    let (elsewhere_id, elsewhere) = available_instance(
        &router,
        case,
        "us-west-2",
        "emu-stop-resolves-elsewhere",
        "mariadb",
        1,
    )
    .await;
    replication_in_force(&router, case, "sa-east-1", &elsewhere, &elsewhere_id).await;

    // An instance whose replication into this Region is in force and whose source is then
    // DELETED: the Region keeps reporting the backups it replicated.
    let case = "a source deleted after its replication started";
    let (gone_id, gone) = available_instance(
        &router,
        case,
        "us-west-2",
        "emu-stop-resolves-gone",
        "postgres",
        1,
    )
    .await;
    replication_in_force(&router, case, destination, &gone, &gone_id).await;
    delete_instance(&router, case, "us-west-2", "emu-stop-resolves-gone").await;

    // The rows this Region holds no replication for: an instance that exists and replicates
    // elsewhere, the source of the replication this Region DOES hold addressed from a third
    // Region, and two ARNs that name the Region of the call itself — which replicates nothing
    // into itself, so no cross-Region source lookup is asked for and nothing of that Region's
    // own instances is reported. All are the state fault over the ARN the request carried.
    let nothing_to_stop: Vec<(&str, &str, String)> = vec![
        (
            "an instance that exists and replicates into another Region",
            destination,
            elsewhere.clone(),
        ),
        (
            "the held source, addressed from a Region holding no replication of it",
            "ap-northeast-1",
            held.clone(),
        ),
        (
            "an ARN naming the Region of the call, whose instance was never created",
            destination,
            db_instance_arn(destination, "emu-stop-resolves-ghost-local"),
        ),
        (
            "a Region-less ARN, which names the Region of the call",
            destination,
            format!("arn:aws:rds::{ACCOUNT}:db:emu-stop-resolves-ghost-bare"),
        ),
    ];
    for (case, request_region, source_arn) in &nothing_to_stop {
        let expected = not_replicating(source_arn);
        let refused = expect_error(
            case,
            stop_replication(&router, request_region, source_arn).await,
            400,
            INVALID_STATE,
        );
        assert_eq!(
            text(&refused, "Message"),
            expected,
            "case {case:?}: expected {expected:?}, got {refused}"
        );
    }

    // The rows whose ARN points at ANOTHER Region and names no DB instance there: one that was
    // never created, and one whose instance was deleted after its replication started. Both are
    // the not-found fault, naming the identifier the ARN carried and the Region it pointed at.
    let no_such_source: Vec<(&str, &str, String, &str, &str)> = vec![
        (
            "an instance that was never created",
            destination,
            db_instance_arn("us-west-2", "emu-stop-resolves-ghost"),
            "emu-stop-resolves-ghost",
            "us-west-2",
        ),
        (
            "a source deleted after its replication started",
            destination,
            gone.clone(),
            "emu-stop-resolves-gone",
            "us-west-2",
        ),
    ];
    for (case, request_region, source_arn, identifier, source_region) in &no_such_source {
        let expected = source_not_found(identifier, source_region);
        let refused = expect_error(
            case,
            stop_replication(&router, request_region, source_arn).await,
            404,
            NOT_FOUND,
        );
        assert_eq!(
            text(&refused, "Message"),
            expected,
            "case {case:?}: expected {expected:?}, got {refused}"
        );
    }

    // The backups the deleted source's replication had taken are still REPORTED by the Region
    // that replicated them: they outlive the instance they are of, which is why the refusal
    // above is about the instance the request named and not about those backups.
    let case = "the backups of a replication whose source instance is gone";
    let reported = expect_ok(
        case,
        describe_backups_of(&router, destination, &gone_id).await,
    );
    assert_eq!(
        text(&the_backup(case, &reported), "Status"),
        REPLICATING,
        "case {case:?}: that Region keeps reporting the backups it replicated, got {reported}"
    );

    // The replications the refusals walked past are untouched: each is still stopped by the
    // Region that holds it, and retains the backups it had taken.
    for (case, region, source_arn, resource_id) in [
        (
            "the replication this Region holds, after the refusals",
            destination,
            &held,
            &held_id,
        ),
        (
            "the replication another Region holds, after the refusals",
            "sa-east-1",
            &elsewhere,
            &elsewhere_id,
        ),
    ] {
        let stopped = expect_ok(case, stop_replication(&router, region, source_arn).await);
        assert_eq!(
            text(&the_backup(case, &stopped), "Status"),
            RETAINED,
            "case {case:?}: the Region holding the replication stops it, got {stopped}"
        );
        let reported = expect_ok(
            case,
            describe_backups_of(&router, region, resource_id).await,
        );
        assert_eq!(
            text(&the_backup(case, &reported), "Status"),
            RETAINED,
            "case {case:?}: that Region keeps reporting the retained backups, got {reported}"
        );
    }
}
