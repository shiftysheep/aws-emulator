// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Glue table-optimizer slice: `CreateTableOptimizer`,
//! `GetTableOptimizer`, `UpdateTableOptimizer` and `DeleteTableOptimizer`.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rule under test: an optimizer is a resource OF a table, addressed by that table and
//! by its `TableOptimizerType`. So it can only be registered on a table that exists — a
//! database or a table the catalog does not hold refuses the create with
//! `EntityNotFoundException` and persists nothing — and only on a table whose type can be
//! optimized, which is an open-table-format table (the ineligible table is refused with
//! `InvalidInputException`, which [`crate::error_classification`] covers). A table carries
//! at most one optimizer per type, a read reports the configuration the create wrote
//! together with the resource it belongs to, an update REWRITES that configuration on an
//! optimizer that already exists (and is a miss for a type that does not, registering
//! nothing), and a delete returns the table to the state where that type is a miss.
//!
//! The rows below differ along what the rule generalises over: which optimizer type is in
//! play (every value of the modelled enum), which part of the address is missing, and which
//! members the submitted `TableOptimizerConfiguration` carries.
//!
//! A read also reports WHERE the optimizer was configured and the configuration it is IN
//! FORCE with: every operation of this family addresses an optimizer by its table, so the
//! `configurationSource` of one it wrote is the table, and each member of a submitted
//! configuration block that the write left out is in force at the default the model documents
//! for it. An `UpdateTableOptimizer` REPLACES that configuration, and every later read reports
//! what it put in force.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages::TABLE_OPTIMIZER_ALREADY_EXISTS;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{assert_echoed, call, emulator, error_code, ok, ACCOUNT_ID};

/// Every value of the modelled `TableOptimizerType` enum, which `Type` is one of. Source:
/// `smithy_query shape=TableOptimizerType`.
const OPTIMIZER_TYPES: [&str; 3] = ["compaction", "retention", "orphan_file_deletion"];

/// The role an optimizer configuration passes to the service.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/glue-table-optimizer";

/// Create `database` holding `table`, as an open-table-format table: only such a table can
/// carry an optimizer, because an optimizer works on the data files of one.
async fn seed(router: &MultiServiceRouter, database: &str, table: &str) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": database } }),
    )
    .await;
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": database,
            "TableInput": {
                "Name": table,
                "StorageDescriptor": { "Location": "s3://lake/events/" }
            },
            "OpenTableFormatInput": { "IcebergInput": { "MetadataOperation": "CREATE" } }
        }),
    )
    .await;
}

/// One optimizer read, answering the HTTP status and body.
async fn get_optimizer(
    router: &MultiServiceRouter,
    database: &str,
    table: &str,
    optimizer_type: &str,
) -> (u16, Value) {
    call(
        router,
        "GetTableOptimizer",
        &json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": database,
            "TableName": table,
            "Type": optimizer_type
        }),
    )
    .await
}

// ---------------------------------------------------------------------------
// The optimizer's table has to exist
// ---------------------------------------------------------------------------

/// A create whose address does not resolve to a stored table is refused with
/// `EntityNotFoundException` and persists NOTHING, so the read that follows is the same
/// miss.
///
/// The rows differ along which part of the address is missing (the database, the table) and
/// along the optimizer type asked for — every value of the modelled enum.
#[tokio::test]
async fn an_optimizer_on_a_table_that_does_not_exist_is_not_found() {
    let router = emulator();
    seed(&router, "optimizer_db", "events").await;

    // (case, the database, the table)
    let mut missing: Vec<(String, &str, &str)> = Vec::new();
    for optimizer_type in OPTIMIZER_TYPES {
        missing.push((
            format!("a table the database does not hold, type {optimizer_type}"),
            "optimizer_db",
            "no_such_table",
        ));
        missing.push((
            format!("a database the catalog does not hold, type {optimizer_type}"),
            "no_such_db",
            "events",
        ));
    }

    for (index, (case, database, table)) in missing.iter().enumerate() {
        let optimizer_type = OPTIMIZER_TYPES[index / 2];
        let (status, body) = call(
            &router,
            "CreateTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "TableName": table,
                "Type": optimizer_type,
                "TableOptimizerConfiguration": { "roleArn": ROLE_ARN, "enabled": true }
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: an optimizer needs a stored table, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {} in {body}",
            error_code(&body)
        );

        let (status, read) = get_optimizer(&router, database, table, optimizer_type).await;
        assert_eq!(
            status, 400,
            "case {case}: the refused create persisted nothing, so the read is a miss too, \
             got {status} with {read}"
        );
        assert!(
            error_code(&read).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException from the read, got {}",
            error_code(&read)
        );
    }
}

// ---------------------------------------------------------------------------
// create -> read -> delete -> miss
// ---------------------------------------------------------------------------

/// An optimizer the create registered is read back with the configuration it was created
/// with, attributed to the catalog, database and table it belongs to — and a delete returns
/// that type to being a miss.
///
/// The rows differ along the optimizer type (every value of the modelled enum) and along
/// which members the configuration carries: the role and the enabled flag alone, a
/// compaction configuration, a retention configuration, an orphan-file-deletion
/// configuration, and a VPC configuration.
#[tokio::test]
async fn the_optimizer_lifecycle_is_create_read_delete_then_a_miss() {
    // (case, the type, the configuration)
    let cases: [(&str, &str, Value); 5] = [
        (
            "compaction with the role and the enabled flag",
            "compaction",
            json!({ "roleArn": ROLE_ARN, "enabled": true }),
        ),
        (
            "compaction with an Iceberg compaction configuration",
            "compaction",
            json!({
                "roleArn": ROLE_ARN,
                "enabled": true,
                "compactionConfiguration": {
                    "icebergConfiguration": {
                        "strategy": "sort",
                        "minInputFiles": 5,
                        "deleteFileThreshold": 10
                    }
                }
            }),
        ),
        (
            "retention with an Iceberg retention configuration",
            "retention",
            json!({
                "roleArn": ROLE_ARN,
                "enabled": false,
                "retentionConfiguration": {
                    "icebergConfiguration": {
                        "snapshotRetentionPeriodInDays": 7,
                        "numberOfSnapshotsToRetain": 3,
                        "cleanExpiredFiles": true,
                        "runRateInHours": 24
                    }
                }
            }),
        ),
        (
            "orphan file deletion with its Iceberg configuration",
            "orphan_file_deletion",
            json!({
                "roleArn": ROLE_ARN,
                "enabled": true,
                "orphanFileDeletionConfiguration": {
                    "icebergConfiguration": {
                        "orphanFileRetentionPeriodInDays": 2,
                        "location": "s3://lake/events/data/",
                        "runRateInHours": 12
                    }
                }
            }),
        ),
        (
            "compaction in a customer VPC",
            "compaction",
            json!({
                "roleArn": ROLE_ARN,
                "enabled": true,
                "vpcConfiguration": { "glueConnectionName": "lake-vpc" }
            }),
        ),
    ];

    for (index, (case, optimizer_type, configuration)) in cases.iter().enumerate() {
        let router = emulator();
        let database = format!("lifecycle_db_{index}");
        let table = format!("lifecycle_table_{index}");
        seed(&router, &database, &table).await;

        ok(
            &router,
            "CreateTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "TableName": table,
                "Type": optimizer_type,
                "TableOptimizerConfiguration": configuration
            }),
        )
        .await;

        let (status, read) = get_optimizer(&router, &database, &table, optimizer_type).await;
        assert_eq!(
            status, 200,
            "case {case}: the registered optimizer must be readable, got {status} with {read}"
        );
        assert_eq!(
            read["CatalogId"].as_str(),
            Some(ACCOUNT_ID),
            "case {case}: the read must attribute the optimizer to its catalog, got {read}"
        );
        assert_eq!(
            read["DatabaseName"].as_str(),
            Some(database.as_str()),
            "case {case}: the read must attribute the optimizer to its database, got {read}"
        );
        assert_eq!(
            read["TableName"].as_str(),
            Some(table.as_str()),
            "case {case}: the read must attribute the optimizer to its table, got {read}"
        );
        assert_eq!(
            read["TableOptimizer"]["type"].as_str(),
            Some(*optimizer_type),
            "case {case}: the read must report the type it was created under, got {read}"
        );
        assert_echoed(
            case,
            configuration,
            &read["TableOptimizer"]["configuration"],
        );
        assert!(
            read["TableOptimizer"]["lastRun"].is_null(),
            "case {case}: nothing ran the optimizer, so no run may be reported, got {read}"
        );
        // Another type of the same table is a miss: an optimizer is addressed by its type.
        for other in OPTIMIZER_TYPES
            .iter()
            .filter(|other| *other != optimizer_type)
        {
            let (status, read) = get_optimizer(&router, &database, &table, other).await;
            assert_eq!(
                status, 400,
                "case {case}: no optimizer of type {other} was created, got {status} with {read}"
            );
        }

        ok(
            &router,
            "DeleteTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "TableName": table,
                "Type": optimizer_type
            }),
        )
        .await;
        let (status, read) = get_optimizer(&router, &database, &table, optimizer_type).await;
        assert_eq!(
            status, 400,
            "case {case}: the deleted optimizer must be a miss, got {status} with {read}"
        );
        assert!(
            error_code(&read).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException after the delete, got {}",
            error_code(&read)
        );
        // Deleting what is no longer there is that same miss.
        let (status, body) = call(
            &router,
            "DeleteTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "TableName": table,
                "Type": optimizer_type
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: a second delete must be refused, got {status} with {body}"
        );
        // The table it belonged to is untouched by any of this.
        let table_read = ok(
            &router,
            "GetTable",
            &json!({ "DatabaseName": database, "Name": table }),
        )
        .await;
        assert_eq!(
            table_read["Table"]["Name"].as_str(),
            Some(table.as_str()),
            "case {case}: the optimizer's table must still be readable, got {table_read}"
        );
    }
}

// ---------------------------------------------------------------------------
// One optimizer per type per table
// ---------------------------------------------------------------------------

/// A second create of the SAME type on one table is refused with `AlreadyExistsException`
/// and leaves the stored configuration exactly as the first create wrote it.
///
/// The rows differ along the optimizer type, so the one-per-type rule is asserted for each
/// value of the modelled enum.
#[tokio::test]
async fn a_second_optimizer_of_one_type_is_refused_and_overwrites_nothing() {
    for optimizer_type in OPTIMIZER_TYPES {
        let router = emulator();
        seed(&router, "duplicate_db", "events").await;
        let first = json!({ "roleArn": ROLE_ARN, "enabled": true });
        ok(
            &router,
            "CreateTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": "duplicate_db",
                "TableName": "events",
                "Type": optimizer_type,
                "TableOptimizerConfiguration": first
            }),
        )
        .await;
        let stored = get_optimizer(&router, "duplicate_db", "events", optimizer_type)
            .await
            .1;

        let (status, body) = call(
            &router,
            "CreateTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": "duplicate_db",
                "TableName": "events",
                "Type": optimizer_type,
                "TableOptimizerConfiguration": {
                    "roleArn": "arn:aws:iam::000000000000:role/another",
                    "enabled": false
                }
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {optimizer_type}: a second create must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("AlreadyExistsException"),
            "case {optimizer_type}: expected AlreadyExistsException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            crate::wire::error_message(&body),
            TABLE_OPTIMIZER_ALREADY_EXISTS,
            "case {optimizer_type}: the duplicate refusal must say the optimizer exists, got \
             {body}"
        );

        let after = get_optimizer(&router, "duplicate_db", "events", optimizer_type)
            .await
            .1;
        assert_eq!(
            after, stored,
            "case {optimizer_type}: a refused create must not overwrite the stored \
             configuration; expected {stored}, got {after}"
        );
    }
}

// ---------------------------------------------------------------------------
// What a read reports: the source the optimizer was configured at, and the
// configuration it is in force with
// ---------------------------------------------------------------------------

/// The value of the modelled `ConfigurationSource` enum (`catalog | table`, from
/// `smithy_query shape=ConfigurationSource`) that an optimizer configured by a write against
/// its own table reports.
const SOURCE_TABLE: &str = "table";

// The default each member of an Iceberg optimizer configuration is in force at when the write
// states none. Source: that member's own documentation,
// `smithy_query(query="doc",shape="<Shape>",member="<Member>")`:
//
// * `IcebergCompactionConfiguration$strategy` — "If an input is not provided, the default
//   value 'binpack' will be used."
// * `IcebergCompactionConfiguration$minInputFiles` — "the default value 100 will be used."
// * `IcebergCompactionConfiguration$deleteFileThreshold` — "the default value 1 will be used."
// * `IcebergRetentionConfiguration$snapshotRetentionPeriodInDays` — "the default value 5 will
//   be used."
// * `IcebergRetentionConfiguration$numberOfSnapshotsToRetain` — "the default value 1 will be
//   used."
// * `IcebergRetentionConfiguration$runRateInHours` — "the default value 24 will be used."
// * `IcebergOrphanFileDeletionConfiguration$orphanFileRetentionPeriodInDays` — "the default
//   value 3 will be used."
// * `IcebergOrphanFileDeletionConfiguration$runRateInHours` — "the default value 24 will be
//   used."
const DEFAULT_COMPACTION_STRATEGY: &str = "binpack";
const DEFAULT_MIN_INPUT_FILES: i64 = 100;
const DEFAULT_DELETE_FILE_THRESHOLD: i64 = 1;
const DEFAULT_SNAPSHOT_RETENTION_PERIOD_IN_DAYS: i64 = 5;
const DEFAULT_NUMBER_OF_SNAPSHOTS_TO_RETAIN: i64 = 1;
const DEFAULT_RETENTION_RUN_RATE_IN_HOURS: i64 = 24;
const DEFAULT_ORPHAN_FILE_RETENTION_PERIOD_IN_DAYS: i64 = 3;
const DEFAULT_ORPHAN_FILE_DELETION_RUN_RATE_IN_HOURS: i64 = 24;

/// A read reports the optimizer's `configurationSource` as the table it was configured on,
/// and reports every member of a submitted configuration block that the write left out at the
/// default the model documents for that member — while a block the write did not submit is
/// not materialised at all.
///
/// The rows differ along the optimizer type (every value of the modelled enum), along which
/// members of the submitted block are left out (all of them, some, none), and along whether a
/// configuration block was submitted at all.
#[tokio::test]
async fn a_read_reports_the_configuration_source_and_the_configuration_in_force() {
    // (case, the type, the configuration submitted, the members the read must report inside
    // the optimizer's `configuration`)
    let cases: [(&str, &str, Value, Value); 7] = [
        (
            "a compaction block stating nothing of its own",
            "compaction",
            json!({ "roleArn": ROLE_ARN, "enabled": true, "compactionConfiguration": { "icebergConfiguration": {} } }),
            json!({
                "compactionConfiguration": { "icebergConfiguration": {
                    "strategy": DEFAULT_COMPACTION_STRATEGY,
                    "minInputFiles": DEFAULT_MIN_INPUT_FILES,
                    "deleteFileThreshold": DEFAULT_DELETE_FILE_THRESHOLD
                } }
            }),
        ),
        (
            "a compaction block stating only its strategy",
            "compaction",
            json!({
                "roleArn": ROLE_ARN,
                "compactionConfiguration": { "icebergConfiguration": { "strategy": "sort" } }
            }),
            json!({
                "compactionConfiguration": { "icebergConfiguration": {
                    "strategy": "sort",
                    "minInputFiles": DEFAULT_MIN_INPUT_FILES,
                    "deleteFileThreshold": DEFAULT_DELETE_FILE_THRESHOLD
                } }
            }),
        ),
        (
            "a retention block stating only whether to clean expired files",
            "retention",
            json!({
                "roleArn": ROLE_ARN,
                "retentionConfiguration": { "icebergConfiguration": { "cleanExpiredFiles": true } }
            }),
            json!({
                "retentionConfiguration": { "icebergConfiguration": {
                    "cleanExpiredFiles": true,
                    "snapshotRetentionPeriodInDays": DEFAULT_SNAPSHOT_RETENTION_PERIOD_IN_DAYS,
                    "numberOfSnapshotsToRetain": DEFAULT_NUMBER_OF_SNAPSHOTS_TO_RETAIN,
                    "runRateInHours": DEFAULT_RETENTION_RUN_RATE_IN_HOURS
                } }
            }),
        ),
        (
            "a retention block stating every member it has",
            "retention",
            json!({
                "roleArn": ROLE_ARN,
                "retentionConfiguration": { "icebergConfiguration": {
                    "snapshotRetentionPeriodInDays": 9,
                    "numberOfSnapshotsToRetain": 2,
                    "cleanExpiredFiles": false,
                    "runRateInHours": 72
                } }
            }),
            json!({
                "retentionConfiguration": { "icebergConfiguration": {
                    "snapshotRetentionPeriodInDays": 9,
                    "numberOfSnapshotsToRetain": 2,
                    "cleanExpiredFiles": false,
                    "runRateInHours": 72
                } }
            }),
        ),
        (
            "an orphan-file-deletion block stating only where to look",
            "orphan_file_deletion",
            json!({
                "roleArn": ROLE_ARN,
                "orphanFileDeletionConfiguration": { "icebergConfiguration": {
                    "location": "s3://lake/events/data/"
                } }
            }),
            json!({
                "orphanFileDeletionConfiguration": { "icebergConfiguration": {
                    "location": "s3://lake/events/data/",
                    "orphanFileRetentionPeriodInDays": DEFAULT_ORPHAN_FILE_RETENTION_PERIOD_IN_DAYS,
                    "runRateInHours": DEFAULT_ORPHAN_FILE_DELETION_RUN_RATE_IN_HOURS
                } }
            }),
        ),
        (
            "an orphan-file-deletion block stating a run rate of its own",
            "orphan_file_deletion",
            json!({
                "roleArn": ROLE_ARN,
                "orphanFileDeletionConfiguration": { "icebergConfiguration": {
                    "runRateInHours": 3
                } }
            }),
            json!({
                "orphanFileDeletionConfiguration": { "icebergConfiguration": {
                    "runRateInHours": 3,
                    "orphanFileRetentionPeriodInDays": DEFAULT_ORPHAN_FILE_RETENTION_PERIOD_IN_DAYS,
                    // Where to look defaults to the table's own location rather than to a
                    // directory of its own, so nothing is recorded for it.
                    "location": Value::Null
                } }
            }),
        ),
        (
            "a configuration stating no block at all",
            "compaction",
            json!({ "roleArn": ROLE_ARN, "enabled": false }),
            json!({
                "roleArn": ROLE_ARN,
                "enabled": false,
                "compactionConfiguration": Value::Null,
                "retentionConfiguration": Value::Null,
                "orphanFileDeletionConfiguration": Value::Null
            }),
        ),
    ];

    for (index, (case, optimizer_type, submitted, expected)) in cases.iter().enumerate() {
        let router = emulator();
        let database = format!("in_force_db_{index}");
        let table = format!("in_force_table_{index}");
        seed(&router, &database, &table).await;
        ok(
            &router,
            "CreateTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "TableName": table,
                "Type": optimizer_type,
                "TableOptimizerConfiguration": submitted
            }),
        )
        .await;

        let (status, read) = get_optimizer(&router, &database, &table, optimizer_type).await;
        assert_eq!(
            status, 200,
            "case {case}: the registered optimizer must be readable, got {status} with {read}"
        );
        let optimizer = &read["TableOptimizer"];
        assert_eq!(
            optimizer["configurationSource"].as_str(),
            Some(SOURCE_TABLE),
            "case {case}: the optimizer was configured on its table, so the read must say so, \
             got {read}"
        );
        // What the write submitted still round-trips, and the members it left out are in
        // force at their documented defaults.
        assert_echoed(case, submitted, &optimizer["configuration"]);
        assert_echoed(case, expected, &optimizer["configuration"]);
    }
}

// ---------------------------------------------------------------------------
// The update configures an optimizer that already exists
// ---------------------------------------------------------------------------

/// `UpdateTableOptimizer` REPLACES the configuration of an optimizer the table already
/// carries under the type addressed, so the read that follows reports what the update wrote
/// — including dropping a nested configuration the create had written — while the
/// optimizer's identity (its type, its table) and the rest of the table are untouched.
///
/// The rows differ along the optimizer type and along how the submitted configuration
/// differs from the stored one: another role and the enabled flag flipped, a nested
/// configuration added, a nested configuration rewritten, a nested configuration dropped,
/// and a VPC configuration added.
#[tokio::test]
async fn an_update_replaces_the_stored_configuration_of_an_existing_optimizer() {
    /// Another role, so a row can assert the update rewrote the stored one.
    const OTHER_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/glue-optimizer-replacement";

    // (case, the type, what the create wrote, what the update submits, what the read must
    //  then report — a `null` member asserting the update dropped it)
    let cases: [(&str, &str, Value, Value, Value); 5] = [
        (
            "another role and the enabled flag flipped",
            "compaction",
            json!({ "roleArn": ROLE_ARN, "enabled": true }),
            json!({ "roleArn": OTHER_ROLE_ARN, "enabled": false }),
            json!({ "roleArn": OTHER_ROLE_ARN, "enabled": false }),
        ),
        (
            "a compaction configuration the create did not carry",
            "compaction",
            json!({ "roleArn": ROLE_ARN, "enabled": true }),
            json!({
                "roleArn": ROLE_ARN,
                "enabled": true,
                "compactionConfiguration": {
                    "icebergConfiguration": {
                        "strategy": "binpack",
                        "minInputFiles": 7,
                        "deleteFileThreshold": 2
                    }
                }
            }),
            json!({
                "roleArn": ROLE_ARN,
                "enabled": true,
                "compactionConfiguration": {
                    "icebergConfiguration": {
                        "strategy": "binpack",
                        "minInputFiles": 7,
                        "deleteFileThreshold": 2
                    }
                }
            }),
        ),
        (
            "a retention configuration rewritten",
            "retention",
            json!({
                "roleArn": ROLE_ARN,
                "enabled": true,
                "retentionConfiguration": {
                    "icebergConfiguration": {
                        "snapshotRetentionPeriodInDays": 7,
                        "numberOfSnapshotsToRetain": 3,
                        "cleanExpiredFiles": true,
                        "runRateInHours": 24
                    }
                }
            }),
            json!({
                "roleArn": ROLE_ARN,
                "enabled": true,
                "retentionConfiguration": {
                    "icebergConfiguration": {
                        "snapshotRetentionPeriodInDays": 30,
                        "numberOfSnapshotsToRetain": 10,
                        "cleanExpiredFiles": false,
                        "runRateInHours": 6
                    }
                }
            }),
            json!({
                "roleArn": ROLE_ARN,
                "enabled": true,
                "retentionConfiguration": {
                    "icebergConfiguration": {
                        "snapshotRetentionPeriodInDays": 30,
                        "numberOfSnapshotsToRetain": 10,
                        "cleanExpiredFiles": false,
                        "runRateInHours": 6
                    }
                }
            }),
        ),
        (
            "the nested configuration dropped",
            "orphan_file_deletion",
            json!({
                "roleArn": ROLE_ARN,
                "enabled": true,
                "orphanFileDeletionConfiguration": {
                    "icebergConfiguration": {
                        "orphanFileRetentionPeriodInDays": 2,
                        "location": "s3://lake/events/data/",
                        "runRateInHours": 12
                    }
                }
            }),
            json!({ "roleArn": ROLE_ARN, "enabled": false }),
            json!({
                "roleArn": ROLE_ARN,
                "enabled": false,
                "orphanFileDeletionConfiguration": null
            }),
        ),
        (
            "a VPC configuration added",
            "compaction",
            json!({ "roleArn": ROLE_ARN, "enabled": true }),
            json!({
                "roleArn": ROLE_ARN,
                "enabled": true,
                "vpcConfiguration": { "glueConnectionName": "lake-vpc" }
            }),
            json!({
                "roleArn": ROLE_ARN,
                "enabled": true,
                "vpcConfiguration": { "glueConnectionName": "lake-vpc" }
            }),
        ),
    ];

    for (index, (case, optimizer_type, created, submitted, expected)) in cases.iter().enumerate() {
        let router = emulator();
        let database = format!("update_db_{index}");
        let table = format!("update_table_{index}");
        seed(&router, &database, &table).await;

        ok(
            &router,
            "CreateTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "TableName": table,
                "Type": optimizer_type,
                "TableOptimizerConfiguration": created
            }),
        )
        .await;

        ok(
            &router,
            "UpdateTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "TableName": table,
                "Type": optimizer_type,
                "TableOptimizerConfiguration": submitted
            }),
        )
        .await;

        let (status, read) = get_optimizer(&router, &database, &table, optimizer_type).await;
        assert_eq!(
            status, 200,
            "case {case}: the updated optimizer must still be readable, got {status} with {read}"
        );
        assert_eq!(
            read["TableOptimizer"]["type"].as_str(),
            Some(*optimizer_type),
            "case {case}: the update must not change the type the optimizer is addressed by, \
             got {read}"
        );
        assert_eq!(
            read["TableName"].as_str(),
            Some(table.as_str()),
            "case {case}: the updated optimizer must stay attributed to its table, got {read}"
        );
        assert_echoed(case, expected, &read["TableOptimizer"]["configuration"]);
        // The update was written against the table too, so that is still the source of the
        // configuration in force.
        assert_eq!(
            read["TableOptimizer"]["configurationSource"].as_str(),
            Some(SOURCE_TABLE),
            "case {case}: the update configured the optimizer on its table, so the read must \
             say so, got {read}"
        );
        assert!(
            read["TableOptimizer"]["lastRun"].is_null(),
            "case {case}: nothing ran the optimizer, so no run may be reported, got {read}"
        );
        // The update configures ONE optimizer: every other type of the same table is still a
        // miss, so nothing was registered beside the one addressed.
        for other in OPTIMIZER_TYPES
            .iter()
            .filter(|other| *other != optimizer_type)
        {
            let (status, body) = get_optimizer(&router, &database, &table, other).await;
            assert_eq!(
                status, 400,
                "case {case}: the update must register no optimizer of type {other}, got \
                 {status} with {body}"
            );
        }
    }
}

/// An update is a configuration change to an optimizer that EXISTS, so an address that
/// resolves to none is refused with `EntityNotFoundException` and registers nothing: the
/// read that follows is still a miss, and the create is still the call that registers one.
///
/// The rows differ along which part of the address resolves to nothing — a type the table
/// carries no optimizer of (every value of the modelled enum), a table the database does not
/// hold, a database the catalog does not hold — and the refusal names the optimizer the
/// request addressed.
#[tokio::test]
async fn an_update_of_an_optimizer_that_is_not_registered_is_not_found() {
    let router = emulator();
    seed(&router, "update_miss_db", "events").await;
    // One registered optimizer, so the misses below are about the ADDRESS and not about a
    // table that carries no optimizer at all.
    ok(
        &router,
        "CreateTableOptimizer",
        &json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": "update_miss_db",
            "TableName": "events",
            "Type": "compaction",
            "TableOptimizerConfiguration": { "roleArn": ROLE_ARN, "enabled": true }
        }),
    )
    .await;

    // (case, the database, the table, the type, whether the refusal must name the optimizer)
    let mut misses: Vec<(String, &str, &str, &str, bool)> = Vec::new();
    for optimizer_type in OPTIMIZER_TYPES {
        misses.push((
            format!("a table the database does not hold, type {optimizer_type}"),
            "update_miss_db",
            "no_such_table",
            optimizer_type,
            false,
        ));
        misses.push((
            format!("a database the catalog does not hold, type {optimizer_type}"),
            "no_such_db",
            "events",
            optimizer_type,
            false,
        ));
    }
    for optimizer_type in OPTIMIZER_TYPES.iter().filter(|kind| **kind != "compaction") {
        misses.push((
            format!("a type the table carries no optimizer of, {optimizer_type}"),
            "update_miss_db",
            "events",
            optimizer_type,
            true,
        ));
    }

    for (case, database, table, optimizer_type, names_the_optimizer) in &misses {
        let (status, body) = call(
            &router,
            "UpdateTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "TableName": table,
                "Type": optimizer_type,
                "TableOptimizerConfiguration": { "roleArn": ROLE_ARN, "enabled": true }
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: an update configures an optimizer that exists, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {} in {body}",
            error_code(&body)
        );
        if *names_the_optimizer {
            // The miss of ONE optimizer is worded with the two parts that address it: the
            // type asked for and the table it was asked of.
            let message = crate::wire::error_message(&body);
            assert!(
                message.contains(optimizer_type) && message.contains(table),
                "case {case}: the refusal must name the optimizer addressed (type \
                 {optimizer_type} of table {table}), got {message}"
            );
        }

        let (status, read) = get_optimizer(&router, database, table, optimizer_type).await;
        assert_eq!(
            status, 400,
            "case {case}: the refused update registered nothing, so the read is a miss too, \
             got {status} with {read}"
        );
        assert!(
            error_code(&read).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException from the read, got {}",
            error_code(&read)
        );
    }

    // The optimizer that WAS registered is untouched by every refusal above.
    let (status, read) = get_optimizer(&router, "update_miss_db", "events", "compaction").await;
    assert_eq!(
        status, 200,
        "the registered optimizer must survive the refused updates, got {status} with {read}"
    );
    assert_eq!(
        read["TableOptimizer"]["configuration"]["roleArn"].as_str(),
        Some(ROLE_ARN),
        "the registered optimizer's configuration must be unchanged, got {read}"
    );
}

// ---------------------------------------------------------------------------
// The interval an optimizer runs at is bounded
// ---------------------------------------------------------------------------

/// The range a table-optimizer job interval has to be inside, published on the member itself:
/// "The value must be between 3 and 168 hours (7 days)"
/// (`smithy_query(query="doc",shape="IcebergRetentionConfiguration",member="runRateInHours")`,
/// and the same sentence on `IcebergOrphanFileDeletionConfiguration$runRateInHours`).
const MIN_RUN_RATE_IN_HOURS: i64 = 3;
/// See [`MIN_RUN_RATE_IN_HOURS`]: the other published bound, the hours of a week.
const MAX_RUN_RATE_IN_HOURS: i64 = 168;
/// The table format whose configuration block an optimizer's interval is stated in, as the
/// refusal of an out-of-range interval names it
/// (`smithy_query(query="shape",shape="RetentionConfiguration")` binds the interval under
/// `icebergConfiguration` only).
const RUN_RATE_TABLE_FORMAT: &str = "ICEBERG";

/// The configuration member each optimizer type states its job interval in, under that type's
/// own Iceberg block.
fn run_rate_block(optimizer_type: &str) -> &'static str {
    match optimizer_type {
        "retention" => "retentionConfiguration",
        _ => "orphanFileDeletionConfiguration",
    }
}

/// A configuration for `optimizer_type` whose Iceberg block states `run_rate` as the interval
/// the optimizer runs at, or states none at all.
fn configuration_with_run_rate(optimizer_type: &str, run_rate: Option<i64>) -> Value {
    let mut iceberg = json!({});
    if let Some(run_rate) = run_rate {
        iceberg["runRateInHours"] = json!(run_rate);
    }
    json!({
        "roleArn": ROLE_ARN,
        "enabled": true,
        run_rate_block(optimizer_type): { "icebergConfiguration": iceberg }
    })
}

/// An interval outside the published range is refused with `InvalidInputException` and nothing
/// is written — by the create, which stores no optimizer, and by the update, which leaves the
/// stored configuration exactly as it was — while an interval inside it is accepted and read
/// back.
///
/// The rows differ along the optimizer type whose block carries an interval (both of them),
/// along the interval itself — each published bound, one past each bound, one well inside, and
/// none stated at all, which runs at the documented default — so the bound is asserted on its
/// edges rather than on one value.
#[tokio::test]
async fn an_optimizer_job_interval_outside_the_published_range_is_refused() {
    let expected_refusal = format!(
        "Request Validation Failed with error: Run rate for {RUN_RATE_TABLE_FORMAT} tables must \
         be between {MIN_RUN_RATE_IN_HOURS} and {MAX_RUN_RATE_IN_HOURS} hours"
    );

    // (case, the type, the interval the configuration states, whether it is accepted)
    let mut rows: Vec<(String, &str, Option<i64>, bool)> = Vec::new();
    for optimizer_type in ["retention", "orphan_file_deletion"] {
        for (run_rate, accepted) in [
            (Some(MIN_RUN_RATE_IN_HOURS), true),
            (Some(MAX_RUN_RATE_IN_HOURS), true),
            (Some(MIN_RUN_RATE_IN_HOURS - 1), false),
            (Some(MAX_RUN_RATE_IN_HOURS + 1), false),
            (Some(48), true),
            (None, true),
        ] {
            rows.push((
                format!("{optimizer_type} at {run_rate:?} hours"),
                optimizer_type,
                run_rate,
                accepted,
            ));
        }
    }

    for (index, (case, optimizer_type, run_rate, accepted)) in rows.iter().enumerate() {
        let router = emulator();
        let database = format!("run_rate_db_{index}");
        let table = format!("run_rate_table_{index}");
        seed(&router, &database, &table).await;

        let configuration = configuration_with_run_rate(optimizer_type, *run_rate);
        let (status, body) = call(
            &router,
            "CreateTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "TableName": table,
                "Type": optimizer_type,
                "TableOptimizerConfiguration": configuration
            }),
        )
        .await;

        if *accepted {
            assert_eq!(
                status, 200,
                "case {case}: an interval inside the published range must be accepted, got \
                 {status} with {body}"
            );
            let (status, read) = get_optimizer(&router, &database, &table, optimizer_type).await;
            assert_eq!(
                status, 200,
                "case {case}: the registered optimizer must be readable, got {status} with {read}"
            );
            // An interval the write stated NONE of is in force at the documented default.
            let expected = run_rate.unwrap_or(DEFAULT_RETENTION_RUN_RATE_IN_HOURS);
            let stored = read["TableOptimizer"]["configuration"][run_rate_block(optimizer_type)]
                ["icebergConfiguration"]["runRateInHours"]
                .as_i64();
            assert_eq!(
                stored,
                Some(expected),
                "case {case}: expected the interval {expected} in force, got {read}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case}: an interval outside the published range must be refused, got {status} \
             with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        let message = crate::wire::error_message(&body);
        assert!(
            message.starts_with(&expected_refusal),
            "case {case}: expected the refusal {expected_refusal:?}, got {message:?}"
        );
        // The rule clause names the table format the interval was stated for, never the
        // request member it was stated in.
        assert!(
            !message.contains("runRateInHours"),
            "case {case}: the refusal must not name the request member, got {message:?}"
        );
        assert!(
            message[expected_refusal.len()..]
                .starts_with(" (Service: glue; Status Code: 400; Error Code: \
                              InvalidInputException; Request ID: "),
            "case {case}: expected the diagnostic clause after the refusal, got {message:?}"
        );
        assert!(
            message.ends_with("; Proxy: null)"),
            "case {case}: expected the diagnostic clause to close the refusal, got {message:?}"
        );
        // Nothing was stored, so the read of that type is still a miss.
        let (status, read) = get_optimizer(&router, &database, &table, optimizer_type).await;
        assert_eq!(
            status, 400,
            "case {case}: the refused create stored nothing, so the read is a miss too, got \
             {status} with {read}"
        );

        // The same bound holds for the UPDATE: an optimizer registered with an interval inside
        // the range keeps it when an update states one outside it.
        ok(
            &router,
            "CreateTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "TableName": table,
                "Type": optimizer_type,
                "TableOptimizerConfiguration": configuration_with_run_rate(
                    optimizer_type,
                    Some(MIN_RUN_RATE_IN_HOURS),
                )
            }),
        )
        .await;
        let (status, body) = call(
            &router,
            "UpdateTableOptimizer",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "TableName": table,
                "Type": optimizer_type,
                "TableOptimizerConfiguration": configuration
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: the update must hold the same bound as the create, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException from the update, got {} in {body}",
            error_code(&body)
        );
        let update_message = crate::wire::error_message(&body);
        assert!(
            update_message.starts_with(&expected_refusal),
            "case {case}: expected the update to state the refusal {expected_refusal:?}, got \
             {update_message:?}"
        );
        let (status, read) = get_optimizer(&router, &database, &table, optimizer_type).await;
        assert_eq!(
            status, 200,
            "case {case}: the refused update must leave the optimizer registered, got {status} \
             with {read}"
        );
        let stored = read["TableOptimizer"]["configuration"][run_rate_block(optimizer_type)]
            ["icebergConfiguration"]["runRateInHours"]
            .as_i64();
        assert_eq!(
            stored,
            Some(MIN_RUN_RATE_IN_HOURS),
            "case {case}: the refused update must leave the stored interval where it was, got \
             {read}"
        );
    }
}
