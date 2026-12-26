// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the TEARDOWN of a DB CLUSTER GROUP and for the modification that
//! decides whether it can be torn down at all: `CreateDBClusterGroup` ->
//! `ModifyDBClusterGroup` -> `DeleteDBClusterGroup`, read back through
//! `DescribeDBClusterGroups`.
//!
//! Every call goes over the wire: the service is mounted on a `MultiServiceRouter` exactly as
//! the production router mounts it (through `db_instances::emulator`, the one mounting helper
//! this test target has), and each request is a real awsQuery form POST carrying the SigV4
//! credential scope the router keys on. The assertions read the XML the emulator answers with,
//! so a handler that computed nothing could not pass them.
//!
//! The rules under test:
//!
//! * a delete addressed to a group whose `DeletionProtection` is on is REFUSED — "you can't
//!   delete the DB cluster group when deletion protection is enabled" — as the modelled
//!   `InvalidDBClusterGroupStateFault` (400, `InvalidDBClusterGroupState`), and the refused
//!   delete writes nothing: the group is still reported `available`, and the delete that
//!   follows the protection being turned off is the one that takes it;
//! * `ModifyDBClusterGroup` writes the settings a request supplies onto the stored group, so
//!   every later read reports them — which is what makes the refusal above answerable from
//!   state rather than from the request;
//! * a DB cluster group reports its `PreferredMaintenanceWindow` with the day abbreviations in
//!   the `Ddd` form the member publishes its valid days in ("Valid Days: Mon, Tue, Wed, Thu,
//!   Fri, Sat, Sun"), whatever case the request wrote them in, on the create, the modify, the
//!   describe AND the delete envelope;
//! * each refusal of this resource carries the one sentence this front door words it with,
//!   whichever operation raises it and whatever identifier the request named;
//! * an engine-version upgrade is STAGED — "until the upgrade is applied, the version is shown
//!   in the `PendingModifiedValues` of the DB cluster group" — and applied as soon as possible
//!   only where `ApplyImmediately` asked for that;
//! * a group that is ready to use reports the point-in-time restore bounds its automated
//!   backups cover, and one on its way out reports none.
//!
//! The table below spans what those rules generalise over: both engines the model publishes for
//! a DB cluster group, maintenance windows written in mixed, upper and lower case and on
//! different days, the published floor and ceiling of `BackupRetentionPeriod` and a value
//! between them, and deletion protection turned on by the create as well as by a later modify.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    db_cluster_group_not_available_for_modification_message,
    DB_CLUSTER_GROUP_AUTOMATED_BACKUP_NOT_FOUND_MESSAGE, DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE,
    DELETION_PROTECTED_CLUSTER_GROUP_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_engine_versions::all_versions_of;
use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, text};
use crate::lifecycle_poll_loops::poll_until;

/// `DBClusterGroup$Status` once the group is ready to use.
const AVAILABLE: &str = "available";

/// `DBClusterGroup$Status` while its accepted delete is running.
const DELETING: &str = "deleting";

/// `DBClusterGroup$Status` while an engine-version upgrade is being applied.
const UPGRADING: &str = "upgrading";

/// The wire error `<Code>` of `DBClusterGroupNotFoundFault`, as its `awsQueryError` trait
/// declares it.
const GROUP_NOT_FOUND: &str = "DBClusterGroupNotFound";

/// The wire error `<Code>` of `DBClusterGroupAutomatedBackupNotFoundFault`, likewise.
const BACKUP_NOT_FOUND: &str = "DBClusterGroupAutomatedBackupNotFound";

/// The wire error `<Code>` of `InvalidDBClusterGroupStateFault`, likewise.
const INVALID_GROUP_STATE: &str = "InvalidDBClusterGroupState";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// One row of the teardown table.
struct TeardownCase {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    /// The `PreferredMaintenanceWindow` the create supplies, in the case it writes it.
    window: &'static str,
    /// What every envelope reports for it: the same window with its day abbreviations in the
    /// published `Ddd` form.
    reported_window: &'static str,
    /// The `PreferredMaintenanceWindow` the modify moves it to, in the case IT writes it.
    modified_window: &'static str,
    /// What every envelope reports for THAT one, likewise.
    reported_modified_window: &'static str,
    /// The `BackupRetentionPeriod` the modify sets: "must be a value from 1 to 35".
    backup_retention_period: i32,
    /// Whether the CREATE turns deletion protection on; the rest have the modify turn it on.
    protected_at_create: bool,
}

/// The rows: the engines, window spellings, retention bounds and protection paths the rules
/// generalise over, as the module docs list them.
const TEARDOWN_CASES: &[TeardownCase] = &[
    TeardownCase {
        case: "protected at create, window in mixed case",
        identifier: "emu-cg-teardown-protected-at-create",
        engine: "aurora-mysql",
        window: "Sun:10:00-Sun:10:30",
        reported_window: "Sun:10:00-Sun:10:30",
        modified_window: "Mon:23:00-Tue:00:30",
        reported_modified_window: "Mon:23:00-Tue:00:30",
        // The published floor of `BackupRetentionPeriod`.
        backup_retention_period: 1,
        protected_at_create: true,
    },
    TeardownCase {
        case: "protected by the modify, window in upper case",
        identifier: "emu-cg-teardown-protected-by-modify",
        engine: "aurora-postgresql",
        window: "WED:04:00-WED:04:30",
        reported_window: "Wed:04:00-Wed:04:30",
        modified_window: "SAT:21:15-SAT:21:45",
        reported_modified_window: "Sat:21:15-Sat:21:45",
        // The published ceiling of `BackupRetentionPeriod`.
        backup_retention_period: 35,
        protected_at_create: false,
    },
    TeardownCase {
        case: "protected by the modify, window in lower case",
        identifier: "emu-cg-teardown-lowercase-window",
        engine: "aurora-mysql",
        window: "thu:01:00-thu:01:30",
        reported_window: "Thu:01:00-Thu:01:30",
        modified_window: "fri:02:00-fri:02:30",
        reported_modified_window: "Fri:02:00-Fri:02:30",
        backup_retention_period: 7,
        protected_at_create: false,
    },
];

/// `DescribeDBClusterGroups` for one group.
async fn read_group(router: &MultiServiceRouter, named: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusterGroups",
        &params!["DBClusterGroupIdentifier" => named],
    )
    .await
}

/// `ModifyDBClusterGroup` with `settings` on the group `named`.
async fn modify_group(
    router: &MultiServiceRouter,
    named: &str,
    settings: &[(&str, String)],
) -> (u16, String) {
    let mut request = vec![("DBClusterGroupIdentifier", named.to_string())];
    request.extend(settings.iter().map(|(name, value)| (*name, value.clone())));
    call(router, "ModifyDBClusterGroup", &request).await
}

/// Assert the group `body` reports `member` as `expected`.
fn assert_member(case: &str, body: &str, member: &str, expected: &str) {
    let reported = text(body, member);
    assert_eq!(
        reported, expected,
        "case {case:?}: expected {member} {expected:?}, got {reported:?} in {body}"
    );
}

/// RULE: a DB cluster group whose deletion protection is on is not torn down — the delete is
/// the modelled state fault and writes nothing — and the settings a modify supplies, the
/// protection among them, are what every later read of the group reports.
#[tokio::test]
async fn a_protected_db_cluster_group_survives_its_delete_until_the_protection_is_off() {
    let router = emulator();

    for row in TEARDOWN_CASES {
        let folded = row.identifier.to_ascii_lowercase();
        let mut create = params![
            "DBClusterGroupIdentifier" => row.identifier,
            "Engine" => row.engine,
            "PreferredMaintenanceWindow" => row.window,
        ]
        .to_vec();
        if row.protected_at_create {
            create.push(("DeletionProtection", "true".to_string()));
        }
        let created = expect_ok(row.case, call(&router, "CreateDBClusterGroup", &create).await);
        // The window is reported in the published form, on the create envelope first.
        assert_member(
            row.case,
            &created,
            "PreferredMaintenanceWindow",
            row.reported_window,
        );

        // The group reaches `available` on its own; the poll makes only REPORTING calls, so
        // only a transition this service's clock owes can end it.
        let (ready, _polls) = poll_until(
            row.case,
            "the group to become available",
            || read_group(&router, &folded),
            |status, body| status == 200 && text(body, "Status") == AVAILABLE,
        )
        .await;
        assert_member(
            row.case,
            &ready,
            "PreferredMaintenanceWindow",
            row.reported_window,
        );

        // The modification writes its settings onto the stored group: the window in the case IT
        // supplies, the retention period, the copy-tags setting and — for the rows that are not
        // protected yet — the deletion protection the delete below is refused for.
        let modified = expect_ok(
            row.case,
            modify_group(
                &router,
                &folded,
                &params![
                    "PreferredMaintenanceWindow" => row.modified_window,
                    "BackupRetentionPeriod" => row.backup_retention_period,
                    "CopyTagsToSnapshot" => true,
                    "DeletionProtection" => true,
                ],
            )
            .await,
        );
        for (member, expected) in [
            (
                "PreferredMaintenanceWindow",
                row.reported_modified_window.to_string(),
            ),
            (
                "BackupRetentionPeriod",
                row.backup_retention_period.to_string(),
            ),
            ("CopyTagsToSnapshot", "true".to_string()),
            ("DeletionProtection", "true".to_string()),
        ] {
            assert_member(row.case, &modified, member, &expected);
        }
        // ... and the READ of the group reports the same, which is what makes the loss or the
        // keeping of a setting observable at all.
        let stored = expect_ok(row.case, read_group(&router, &folded).await);
        for (member, expected) in [
            (
                "PreferredMaintenanceWindow",
                row.reported_modified_window.to_string(),
            ),
            (
                "BackupRetentionPeriod",
                row.backup_retention_period.to_string(),
            ),
            ("CopyTagsToSnapshot", "true".to_string()),
            ("DeletionProtection", "true".to_string()),
            ("Status", AVAILABLE.to_string()),
        ] {
            assert_member(row.case, &stored, member, &expected);
        }

        // The delete is REFUSED while the protection is on.
        let refused = expect_error(
            row.case,
            call(
                &router,
                "DeleteDBClusterGroup",
                &params!["DBClusterGroupIdentifier" => folded.clone()],
            )
            .await,
            400,
            INVALID_GROUP_STATE,
        );
        let message = text(&refused, "Message");
        assert_eq!(
            message, DELETION_PROTECTED_CLUSTER_GROUP_MESSAGE,
            "case {:?}: expected {DELETION_PROTECTED_CLUSTER_GROUP_MESSAGE:?}, got {message:?}",
            row.case
        );
        // ... and it wrote nothing: the group is still there, still `available`, still carrying
        // every setting the modification gave it.
        let survived = expect_ok(row.case, read_group(&router, &folded).await);
        for (member, expected) in [
            ("Status", AVAILABLE.to_string()),
            ("DeletionProtection", "true".to_string()),
            (
                "PreferredMaintenanceWindow",
                row.reported_modified_window.to_string(),
            ),
        ] {
            assert_member(row.case, &survived, member, &expected);
        }

        // With the protection turned off, the same delete is accepted and answers the group as
        // it now stands — `deleting`, with the window still spelled as it was supplied.
        let unprotected = expect_ok(
            row.case,
            modify_group(
                &router,
                &folded,
                &params!["DeletionProtection" => false],
            )
            .await,
        );
        assert_member(row.case, &unprotected, "DeletionProtection", "false");
        let deleting = expect_ok(
            row.case,
            call(
                &router,
                "DeleteDBClusterGroup",
                &params!["DBClusterGroupIdentifier" => folded.clone()],
            )
            .await,
        );
        for (member, expected) in [
            ("DBClusterGroupIdentifier", folded.clone()),
            ("Status", DELETING.to_string()),
            (
                "PreferredMaintenanceWindow",
                row.reported_modified_window.to_string(),
            ),
        ] {
            assert_member(row.case, &deleting, member, &expected);
        }
        // A group on its way out is no longer restorable, so the delete envelope carries no
        // point-in-time bounds — unlike the read of the group while it was available.
        for member in ["EarliestRestorableTime", "LatestRestorableTime"] {
            let reported = optional_text(&deleting, member);
            assert!(
                reported.is_none(),
                "case {:?}: expected no {member} on the delete envelope, got {reported:?}",
                row.case
            );
            let while_available = optional_text(&survived, member);
            assert!(
                while_available
                    .as_deref()
                    .is_some_and(|value| value.starts_with("20") && value.ends_with('Z')),
                "case {:?}: expected a UTC {member} while the group was available, got \
                 {while_available:?}",
                row.case
            );
        }

        // ... and once the removal the clock owes comes due, every read of the identifier is
        // the modelled not-found fault, worded as this front door words it.
        let (gone, _polls) = poll_until(
            row.case,
            "the deleted group to stop being reported",
            || read_group(&router, &folded),
            |status, _body| status == 404,
        )
        .await;
        let message = text(&gone, "Message");
        assert_eq!(
            message, DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE,
            "case {:?}: expected {DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE:?}, got {message:?}",
            row.case
        );
        assert_eq!(
            text(&gone, "Code"),
            GROUP_NOT_FOUND,
            "case {:?}: expected the modelled not-found code, got {gone}",
            row.case
        );
        // A modification of a group that is on its way out is refused for the state it is in,
        // never performed on a record this store is about to drop.
        expect_error(
            row.case,
            modify_group(&router, &folded, &params!["DeletionProtection" => true]).await,
            404,
            GROUP_NOT_FOUND,
        );
    }
}

/// RULE: every front door of a DB cluster group answers a reference it cannot resolve with the
/// ONE sentence this service words that fault with — nothing of the request is interpolated, so
/// the sentence does not vary with the identifier, its case or its form.
#[tokio::test]
async fn the_db_cluster_group_refusals_carry_one_sentence_whatever_was_asked_for() {
    let router = emulator();

    // Identifiers no create of this Region ever stored, spanning the spellings the member
    // admits: short, long, mixed case.
    for named in [
        "a",
        "emu-cluster-group-nothing-created",
        "Emu-Cluster-Group-Mixed-Case-Absent",
    ] {
        for (operation, request) in [
            (
                "DescribeDBClusterGroups",
                params!["DBClusterGroupIdentifier" => named],
            ),
            (
                "DeleteDBClusterGroup",
                params!["DBClusterGroupIdentifier" => named],
            ),
            (
                "ModifyDBClusterGroup",
                params!["DBClusterGroupIdentifier" => named],
            ),
        ] {
            let case = format!("{operation} for {named:?}");
            let body = expect_error(
                &case,
                call(&router, operation, &request).await,
                404,
                GROUP_NOT_FOUND,
            );
            let message = text(&body, "Message");
            assert_eq!(
                message, DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE,
                "case {case:?}: expected {DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE:?}, got {message:?}"
            );
        }
    }

    // ... and the automated backups of a DB cluster group have their own sentence, shared by
    // the report that reads them and the delete that reclaims them.
    for resource_id in [
        "clustergroup-00000000000000000000000000000000",
        "clustergroup-abcdef0123456789",
    ] {
        for operation in [
            "DescribeDBClusterGroupAutomatedBackups",
            "DeleteDBClusterGroupAutomatedBackup",
        ] {
            let case = format!("{operation} for {resource_id:?}");
            let body = expect_error(
                &case,
                call(
                    &router,
                    operation,
                    &params!["DBClusterGroupResourceId" => resource_id],
                )
                .await,
                404,
                BACKUP_NOT_FOUND,
            );
            let message = text(&body, "Message");
            assert_eq!(
                message, DB_CLUSTER_GROUP_AUTOMATED_BACKUP_NOT_FOUND_MESSAGE,
                "case {case:?}: expected \
                 {DB_CLUSTER_GROUP_AUTOMATED_BACKUP_NOT_FOUND_MESSAGE:?}, got {message:?}"
            );
        }
    }
}

/// RULE: an engine-version upgrade of a DB cluster group's members is STAGED in
/// `PendingModifiedValues` and is applied as soon as possible only where `ApplyImmediately`
/// asked for that; a group being upgraded reports `upgrading` and comes back `available` on its
/// own, with nothing pending.
#[tokio::test]
async fn an_engine_version_upgrade_is_staged_until_the_clock_applies_it() {
    let router = emulator();

    for engine in ["aurora-mysql", "aurora-postgresql"] {
        // The versions the upgrade is held to are the catalogue's own, read off the report that
        // publishes them rather than written here.
        let published = all_versions_of(&router, engine).await;
        let target = published
            .last()
            .unwrap_or_else(|| panic!("case {engine:?}: the catalogue publishes no version"))
            .engine_version
            .clone();
        let identifier = format!("emu-cg-upgrade-{}", engine.replace('-', ""));
        expect_ok(
            engine,
            call(
                &router,
                "CreateDBClusterGroup",
                &params![
                    "DBClusterGroupIdentifier" => identifier.clone(),
                    "Engine" => engine,
                    // The window names an occurrence this run is not inside, so an upgrade left
                    // for the window stays pending for the whole test.
                    "PreferredMaintenanceWindow" => "Mon:00:00-Mon:00:30",
                ],
            )
            .await,
        );
        poll_until(
            engine,
            "the group to become available",
            || read_group(&router, &identifier),
            |status, body| status == 200 && text(body, "Status") == AVAILABLE,
        )
        .await;

        // Left for the next maintenance window: the version is reported as pending and the
        // group keeps the status it had.
        let staged = expect_ok(
            engine,
            modify_group(
                &router,
                &identifier,
                &params!["EngineVersion" => target.clone()],
            )
            .await,
        );
        let pending = optional_text(&staged, "EngineVersion");
        assert_eq!(
            pending.as_deref(),
            Some(target.as_str()),
            "case {engine:?}: expected the staged upgrade to {target:?}, got {staged}"
        );
        assert_member(engine, &staged, "Status", AVAILABLE);

        // Asked for as soon as possible: the group reports `upgrading` for the span the
        // upgrade takes, then comes back with nothing pending.
        let upgrading = expect_ok(
            engine,
            modify_group(
                &router,
                &identifier,
                &params![
                    "EngineVersion" => target.clone(),
                    "ApplyImmediately" => true,
                ],
            )
            .await,
        );
        assert_member(engine, &upgrading, "Status", UPGRADING);
        let (applied, _polls) = poll_until(
            engine,
            "the upgrade to be applied",
            || read_group(&router, &identifier),
            |status, body| status == 200 && text(body, "Status") == AVAILABLE,
        )
        .await;
        assert!(
            optional_text(&applied, "EngineVersion").is_none(),
            "case {engine:?}: an applied upgrade leaves nothing pending, got {applied}"
        );

        // A group whose delete has been accepted takes no further modification: the refusal
        // names the status it is in.
        expect_ok(
            engine,
            call(
                &router,
                "DeleteDBClusterGroup",
                &params!["DBClusterGroupIdentifier" => identifier.clone()],
            )
            .await,
        );
        let refused = expect_error(
            engine,
            modify_group(
                &router,
                &identifier,
                &params!["BackupRetentionPeriod" => 3],
            )
            .await,
            400,
            INVALID_GROUP_STATE,
        );
        let expected = db_cluster_group_not_available_for_modification_message(DELETING);
        let message = text(&refused, "Message");
        assert_eq!(
            message, expected,
            "case {engine:?}: expected {expected:?}, got {message:?}"
        );
    }
}
