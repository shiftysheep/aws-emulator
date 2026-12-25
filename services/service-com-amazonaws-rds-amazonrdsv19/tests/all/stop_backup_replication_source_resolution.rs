// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what `StopDBInstanceAutomatedBackupsReplication` RESOLVES of the
//! source its `SourceDBInstanceArn` names: the replication of that source's automated backups
//! into the Region the call was made to, read from the Region and identifier the ARN carries.
//!
//! The rule under test: the member names the resource the call is about, and the lookup it asks
//! for is the CROSS-REGION one — an ARN pointing at a Region OTHER than the one the call was made
//! to and naming no DB instance there earns the modelled `DBInstanceNotFoundFault` (awsQuery code
//! `DBInstanceNotFound`, HTTP 404) under the Region-qualified sentence `Requested DB Instance
//! <identifier> not found in source region <region>`, from BOTH legs of the pair, which read
//! that one member one way. The modelled `InvalidDBInstanceStateFault` (awsQuery code
//! `InvalidDBInstanceState`, HTTP 400), worded `DB Instance <SourceDBInstanceArn> is not
//! replicating to the current region.` over the ARN the request carried, is what the stop
//! answers for every source the Region of the call replicates nothing from — including one named
//! by an ARN of that Region itself, which replicates nothing into itself and so asks for no
//! cross-Region lookup at all.
//!
//! The rows span what the rule generalises over: the Region the ARN points at against the
//! Region of the call, an identifier that exists in ANOTHER Region than the ARN names, an ARN
//! with no Region segment at all, the casing of the ARN's Region and of its identifier, and
//! the identifier's own shape. The rows on the other side keep it honest: a replication that IS
//! in force here is SERVED and retains the backups it had taken, and a value that is no DB
//! instance ARN at all is still the parameter refusal it always was.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form
//! POST carrying the SigV4 credential scope the router keys on, and the assertions read the
//! XML the emulator answers with.
//!
//! Nothing here waits out a span: the one state a transition this service owes leads to is
//! reached by polling a REPORTING call through `lifecycle_poll_loops::poll_until`.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_automated_backup_replication::{
    available_instance, describe_backups_of, start_replication, stop_replication, the_backup,
};
use crate::db_instances::{emulator, expect_error, expect_ok, optional_text, text};
use crate::lifecycle_poll_loops::poll_until;

/// The account id every generated emulator presents, which the ARN forms below are built with.
const ACCOUNT: &str = "000000000000";

/// The `awsQueryError` code of `InvalidDBInstanceStateFault`, the refusal a stop that has
/// nothing to stop in the Region of the call answers.
const INVALID_STATE: &str = "InvalidDBInstanceState";

/// The `awsQueryError` code of `DBInstanceNotFoundFault`, the refusal either leg answers for
/// a `SourceDBInstanceArn` that resolves to no DB instance.
const NOT_FOUND: &str = "DBInstanceNotFound";

/// The Query API error code Amazon RDS answers a value a parameter does not accept with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The status a replicated automated backup reports while its replication is in force.
const REPLICATING: &str = "replicating";

/// The status it reports "after backup replication is stopped".
const RETAINED: &str = "retained";

/// A DB instance ARN of this service's own form, as `SourceDBInstanceArn` documents one.
fn db_instance_arn(region: &str, identifier: &str) -> String {
    format!("arn:aws:rds:{region}:{ACCOUNT}:db:{identifier}")
}

/// The sentence a stop that has nothing to stop in the Region of the call is refused with:
/// fixed text around the ARN the request carried.
fn not_replicating(source_arn: &str) -> String {
    format!("DB Instance {source_arn} is not replicating to the current region.")
}

/// The sentence a stop whose source DB instance the store cannot resolve is refused with: the
/// identifier the ARN carried and the Region it pointed at are its two variable parts.
fn source_not_found(identifier: &str, source_region: &str) -> String {
    format!("Requested DB Instance {identifier} not found in source region {source_region}")
}

/// One row: a `SourceDBInstanceArn` that resolves to no DB instance, the Region the stop is
/// made to, and the two parts the START leg's sentence names.
struct NoSuchSource {
    case: &'static str,
    /// The Region the stop is made to — the destination whose replication it would stop.
    request_region: &'static str,
    source_arn: String,
    /// The identifier the ARN carries, as the request spelled it.
    identifier: &'static str,
    /// The Region the source was looked for in, as this service folds it.
    source_region: &'static str,
}

/// RULE: a stop whose `SourceDBInstanceArn` names an instance the Region that ARN points at does
/// not hold is refused HTTP 404 `DBInstanceNotFound`, naming the identifier the ARN carried and
/// the Region it pointed at — the same refusal, worded the same way, that the START leg of the
/// pair answers the same ARN with, the two legs reading one member one way.
#[tokio::test]
async fn a_stop_whose_source_db_instance_does_not_exist_is_refused_not_found() {
    let router = emulator();

    // An instance that DOES exist, addressed below by an ARN naming another Region: the source
    // is looked for in the Region its ARN names, so it is missing there.
    let case = "the instance that exists";
    let (_, exists_west) =
        available_instance(&router, case, "us-west-2", "emu-stop-src-exists", "postgres", 1).await;
    assert_eq!(
        exists_west,
        db_instance_arn("us-west-2", "emu-stop-src-exists"),
        "case {case:?}: the instance must report the ARN form the rows are built with, got \
         {exists_west}"
    );

    let table: &[NoSuchSource] = &[
        NoSuchSource {
            case: "a source west of the call that was never created",
            request_region: "us-east-1",
            source_arn: db_instance_arn("us-west-2", "emu-stop-src-ghost"),
            identifier: "emu-stop-src-ghost",
            source_region: "us-west-2",
        },
        NoSuchSource {
            case: "the same identifier, in another source Region",
            request_region: "us-east-1",
            source_arn: db_instance_arn("eu-central-1", "emu-stop-src-ghost"),
            identifier: "emu-stop-src-ghost",
            source_region: "eu-central-1",
        },
        NoSuchSource {
            // The identifier DOES exist — in us-west-2 — so the Region the sentence names is
            // the one the ARN pointed at and not the one holding the instance.
            case: "an existing identifier addressed by an ARN naming another Region",
            request_region: "us-east-1",
            source_arn: db_instance_arn("ap-southeast-2", "emu-stop-src-exists"),
            identifier: "emu-stop-src-exists",
            source_region: "ap-southeast-2",
        },
        NoSuchSource {
            // The identifier is named as the REQUEST spelled it, while the Region is the one
            // the lookup consulted, which this service folds to its published lowercase form.
            case: "a source ARN whose Region segment is upper-cased",
            request_region: "us-east-1",
            source_arn: db_instance_arn("EU-WEST-1", "emu-stop-src-cased"),
            identifier: "emu-stop-src-cased",
            source_region: "eu-west-1",
        },
        NoSuchSource {
            case: "a source ARN whose identifier is upper-cased",
            request_region: "us-east-1",
            source_arn: db_instance_arn("us-east-2", "EMU-STOP-SRC-SHOUTED"),
            identifier: "EMU-STOP-SRC-SHOUTED",
            source_region: "us-east-2",
        },
        NoSuchSource {
            case: "a one-label identifier",
            request_region: "sa-east-1",
            source_arn: db_instance_arn("us-east-2", "db"),
            identifier: "db",
            source_region: "us-east-2",
        },
        NoSuchSource {
            case: "a long identifier carrying digits and hyphens",
            request_region: "eu-west-3",
            source_arn: db_instance_arn(
                "ap-northeast-1",
                "emu-stop-0123456789-abcdefghij-probe-x9z",
            ),
            identifier: "emu-stop-0123456789-abcdefghij-probe-x9z",
            source_region: "ap-northeast-1",
        },
    ];

    for row in table {
        let expected = source_not_found(row.identifier, row.source_region);
        let refused = expect_error(
            row.case,
            stop_replication(&router, row.request_region, &row.source_arn).await,
            404,
            NOT_FOUND,
        );
        assert_eq!(
            text(&refused, "Message"),
            expected,
            "case {:?}: expected {expected:?}, got {refused}",
            row.case
        );

        // The START leg of the same pair, on the same ARN: it resolves the same member the same
        // way, so it answers the same sentence — the two legs cannot part on a missing source.
        let refused = expect_error(
            row.case,
            start_replication(&router, row.request_region, &row.source_arn, &[]).await,
            404,
            NOT_FOUND,
        );
        assert_eq!(
            text(&refused, "Message"),
            expected,
            "case {:?}: the start resolves the same source, expected {expected:?}, got \
             {refused}",
            row.case
        );
    }
}

/// RULE (the other side): a stop that names no replication into the Region of the call is
/// refused the STATE fault over the ARN the request carried — whether the source exists there,
/// exists elsewhere, or does not exist at all — because a source of the Region of the call asks
/// for no cross-Region lookup; the not-found fault answers only an ARN pointing at ANOTHER
/// Region that holds no such instance.
#[tokio::test]
async fn a_stop_whose_source_exists_and_replicates_nothing_here_is_refused_the_state_fault() {
    let router = emulator();

    // One source in another Region than the call, and one in the Region of the call itself.
    let case = "a source that exists and replicates nothing";
    let (_, idle) =
        available_instance(&router, case, "us-west-2", "emu-stop-src-idle", "mysql", 2).await;
    let case = "a source in the Region the stop is made to";
    let (_, local) =
        available_instance(&router, case, "us-east-1", "emu-stop-src-local", "mariadb", 1).await;

    let table: &[(&str, &str, String)] = &[
        (
            "a source that exists and replicates nothing anywhere",
            "us-east-1",
            idle.clone(),
        ),
        (
            "the same source, named by an ARN whose identifier is upper-cased",
            "us-east-1",
            db_instance_arn("us-west-2", "EMU-STOP-SRC-IDLE"),
        ),
        (
            "the same source, named by an ARN whose Region segment is upper-cased",
            "us-east-1",
            db_instance_arn("US-WEST-2", "emu-stop-src-idle"),
        ),
        (
            // A Region-less ARN names the Region of the call, which replicates nothing into
            // itself: an instance that does exist there is judged on that rather than reported
            // missing.
            "a source in the Region of the call, named by a Region-less ARN",
            "us-east-1",
            format!("arn:aws:rds::{ACCOUNT}:db:emu-stop-src-local"),
        ),
        (
            "the same source, named by the ARN it reports",
            "us-east-1",
            local.clone(),
        ),
        (
            // And an ARN of the Region of the call naming NO instance at all: the Region of the
            // call still replicates nothing from itself, so there is no cross-Region source to
            // look for and the answer is the same state fault.
            "an ARN of the Region of the call naming no instance",
            "us-east-1",
            db_instance_arn("us-east-1", "emu-stop-src-local-ghost"),
        ),
        (
            "a Region-less ARN naming no instance of the Region of the call",
            "ca-central-1",
            format!("arn:aws:rds::{ACCOUNT}:db:emu-stop-src-region-less"),
        ),
    ];

    for (case, request_region, source_arn) in table {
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

    // The control on the other side of the rule: a replication into the Region of the call IS
    // stopped there, and the backups it had taken are retained — so the refusals above are the
    // questions this operation answers and not a blanket refusal.
    let case = "a source replicating into the Region of the call";
    let (resource_id, replicating) = available_instance(
        &router,
        case,
        "eu-west-1",
        "emu-stop-src-replicating",
        "postgres",
        3,
    )
    .await;
    expect_ok(
        case,
        start_replication(&router, "us-east-1", &replicating, &[]).await,
    );
    poll_until(
        case,
        "the replicated backups reaching replicating",
        || describe_backups_of(&router, "us-east-1", &resource_id),
        |status, body| {
            status == 200 && optional_text(body, "Status").as_deref() == Some(REPLICATING)
        },
    )
    .await;
    let served = expect_ok(
        case,
        stop_replication(&router, "us-east-1", &replicating).await,
    );
    assert_eq!(
        text(&the_backup(case, &served), "Status"),
        RETAINED,
        "case {case:?}: the stop retains the backups it had taken, got {served}"
    );
}

/// RULE (the other side of the member's own reading): a value that is not the ARN of a DB
/// instance states no source at all, so it is still the parameter refusal — the state fault is
/// the answer for an ARN this operation COULD read, not for one it could not.
#[tokio::test]
async fn a_stop_whose_arn_names_no_db_instance_is_refused_for_the_parameter() {
    let router: MultiServiceRouter = emulator();
    for named in [
        "emu-stop-bare-identifier",
        &format!("arn:aws:rds:us-west-2:{ACCOUNT}:cluster:emu-stop-cluster"),
        &format!("arn:aws:ec2:us-west-2:{ACCOUNT}:instance:i-0123456789abcdef0"),
    ] {
        let case = format!("a stop whose SourceDBInstanceArn is {named}");
        let refused = expect_error(
            &case,
            stop_replication(&router, "us-east-1", named).await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        assert_eq!(
            text(&refused, "Message"),
            format!(
                "The parameter SourceDBInstanceArn must name the ARN of a DB instance; got \
                 {named}."
            ),
            "case {case:?}: the refusal must state what the member accepts, got {refused}"
        );
    }
}
