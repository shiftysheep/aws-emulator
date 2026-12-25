// SPDX-License-Identifier: CC0-1.0

//! The WINDOW a point-in-time restore of a DB instance may target, and what a restore to an
//! instant inside it serves.
//!
//! RULE under test: **the lower bound of that window is the instance's published
//! `LatestRestorableTime` minus its `BackupRetentionPeriod` in days — the span the retention
//! period buys, whatever the instance's own age or the instants its stored recovery points
//! reach back to — so a `RestoreTime` before it is refused with THAT bound and the period it
//! follows from, and an instant inside it that the backup holds nothing older than is restored,
//! serving the data the instance came up with.**
//!
//! The rows span what the rule generalises over: the retention period, across the published
//! range `BackupRetentionPeriod` takes (`smithy_query(query="doc",
//! shape="CreateDBInstanceMessage", member="BackupRetentionPeriod")`: "must be a value from 0 to
//! 35", 0 keeping no backups at all), so the bound moves with the period rather than with the
//! instant the instance was created — which is the whole of what the refusal attributes it to.

use crate::db_instance_engine_endpoint::{
    available_instance, endpoint_of, postgres_login, Transport, DATABASE, MASTER_PASSWORD,
    MASTER_USER,
};
use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, text};

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The `awsQueryError` code RDS answers a member value it will not take.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// Seconds in one day, the unit `BackupRetentionPeriod` counts in.
const SECONDS_PER_DAY: i64 = 24 * 60 * 60;

/// One retention period the window is measured over: the smallest period that keeps backups at
/// all, a middling one, and the largest the member takes.
const RETENTION_PERIODS: &[i32] = &[1, 7, 35];

#[tokio::test]
async fn the_refusal_states_the_bound_the_retention_period_buys() {
    let router = emulator();
    for retention in RETENTION_PERIODS {
        let case = format!("a backup retention period of {retention} days");
        let identifier = format!("emu-pitr-window-{retention}");
        available_instance(
            &router,
            &identifier,
            "postgres",
            &params!["BackupRetentionPeriod" => retention],
        )
        .await;
        // The published point the window hangs off, read the way a client reads it before it
        // works out the window: polled for, because an instance that has just come up publishes
        // none until its backup covers an instant.
        let before = published_point(&router, &case, &identifier).await;
        // An instant a century back, which is outside any window this member can state.
        let refused = expect_error(
            &case,
            call(
                &router,
                "RestoreDBInstanceToPointInTime",
                &params![
                    "SourceDBInstanceIdentifier" => &identifier,
                    "TargetDBInstanceIdentifier" => format!("{identifier}-target"),
                    "RestoreTime" => "1926-01-01T00:00:00Z",
                ],
            )
            .await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        // The point advances on its own, so the call may have been answered under the step
        // after the one that was read: the bound has to follow the period from the point this
        // instance published around the call, which is one of those two.
        let after = published_point(&router, &case, &identifier).await;
        let reported = text(&refused, "Message");
        let expected: Vec<String> = [before, after]
            .iter()
            .map(|point| expected_refusal(*point, *retention))
            .collect();
        assert!(
            expected.contains(&reported),
            "case {case:?}: expected one of {expected:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn an_instant_the_backup_holds_nothing_older_than_restores_what_the_instance_came_up_with() {
    let router = emulator();
    let case = "an instant inside the window and before the instance existed";
    let (address, port) = available_instance(
        &router,
        "emu-pitr-initial-source",
        "postgres",
        &params!["BackupRetentionPeriod" => 1],
    )
    .await;
    let mut source = postgres_login(
        &address,
        port,
        Transport::Tls,
        MASTER_USER,
        MASTER_PASSWORD,
        Some(DATABASE),
    )
    .await
    .expect("the master user must be admitted on the source");
    for statement in [
        "CREATE TABLE ledger (id int PRIMARY KEY, note text)",
        "INSERT INTO ledger VALUES (1, 'written after the instance came up')",
    ] {
        source
            .query(statement)
            .await
            .unwrap_or_else(|refusal| panic!("case {case:?}: {statement:?} must run, got {refusal:?}"));
    }
    // An hour back: inside the one day the retention period states and before this instance
    // existed at all, so nothing its backup holds is older.
    let an_hour_back = ::aws_smithy_types::DateTime::from_secs(
        ::aws_smithy_types::DateTime::from(std::time::SystemTime::now()).secs() - 3_600,
    );
    expect_ok(
        case,
        call(
            &router,
            "RestoreDBInstanceToPointInTime",
            &params![
                "SourceDBInstanceIdentifier" => "emu-pitr-initial-source",
                "TargetDBInstanceIdentifier" => "emu-pitr-initial-target",
                "RestoreTime" => an_hour_back
                    .fmt(::aws_smithy_types::date_time::Format::DateTime)
                    .expect("an instant renders in the UTC form RestoreTime takes"),
            ],
        )
        .await,
    );
    let described = poll_until_available(&router, case, "emu-pitr-initial-target").await;
    let (restored_address, restored_port) = endpoint_of(&described);
    let mut restored = postgres_login(
        &restored_address,
        restored_port,
        Transport::Tls,
        MASTER_USER,
        MASTER_PASSWORD,
        Some(DATABASE),
    )
    .await
    .expect("the restored instance must admit the source's master user");
    // The data the source CAME UP with holds no table the client created afterwards: the
    // restore served the earliest state the backup holds and not a later commit's. PostgreSQL
    // answers a relation it does not hold with SQLSTATE 42P01 (`undefined_table`).
    let read_back = restored.query("SELECT id, note FROM ledger ORDER BY id").await;
    let refusal = read_back.expect_err(
        "case: a restore to an instant before the instance existed must hold none of the rows \
         committed later",
    );
    assert_eq!(
        (refusal.code.as_str(), refusal.message.contains("ledger")),
        ("42P01", true),
        "case {case:?}: expected the restored instance to answer `undefined_table` for the \
         table the source created later, got {refusal:?}"
    );
}

/// The sentence a `RestoreTime` before the window is refused with, as this service words it:
/// the bound the retention period buys, and the period it follows from.
fn expected_refusal(published: ::aws_smithy_types::DateTime, retention: i32) -> String {
    let bound = ::aws_smithy_types::DateTime::from_secs(
        published.secs() - i64::from(retention) * SECONDS_PER_DAY,
    );
    format!(
        "The specified instance cannot be restored to a time earlier than {} because its \
         backup retention period is set to {retention} days.",
        bound
            .fmt(::aws_smithy_types::date_time::Format::DateTime)
            .expect("an instant renders")
    )
}

/// The `LatestRestorableTime` `identifier` publishes, read again until it publishes one.
///
/// The point advances on its own, so what is waited for is the CONDITION — the member being
/// there at all — under a deadline far longer than the span it advances in.
async fn published_point(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> ::aws_smithy_types::DateTime {
    let deadline = std::time::SystemTime::now() + std::time::Duration::from_secs(120);
    loop {
        let described = describe_instance(router, case, identifier).await;
        if let Some(published) = optional_text(&described, "LatestRestorableTime") {
            if let Ok(instant) = ::aws_smithy_types::DateTime::from_str(
                &published,
                ::aws_smithy_types::date_time::Format::DateTime,
            ) {
                return instant;
            }
        }
        assert!(
            std::time::SystemTime::now() < deadline,
            "case {case:?}: the instance must publish a LatestRestorableTime, last read \
             {described}"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Read `identifier` until it reports itself `available`, and answer the instance it reported
/// then — the condition a client waits for before it connects.
async fn poll_until_available(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> String {
    let deadline = std::time::SystemTime::now() + std::time::Duration::from_secs(120);
    loop {
        let described = describe_instance(router, case, identifier).await;
        if optional_text(&described, "DBInstanceStatus").as_deref() == Some("available") {
            return described;
        }
        assert!(
            std::time::SystemTime::now() < deadline,
            "case {case:?}: the restored instance must settle to available, last read \
             {described}"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// The one `<DBInstance>` `DescribeDBInstances` reports for `identifier`.
async fn describe_instance(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> String {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeDBInstances",
            &params!["DBInstanceIdentifier" => identifier],
        )
        .await,
    );
    crate::db_instances::the_instance(case, &body)
}
