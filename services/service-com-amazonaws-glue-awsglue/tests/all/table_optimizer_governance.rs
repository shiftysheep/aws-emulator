// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Lake Formation governance of a table OPTIMIZER: the
//! `CreateTableOptimizer` that registers one, the `UpdateTableOptimizer` that reconfigures
//! it and the `DeleteTableOptimizer` that removes it.
//!
//! The rule under test: an optimizer is a resource OF a Data Catalog table and the work it
//! stands for reads that table's metadata and rewrites the data files behind it, so an
//! optimizer is registered, reconfigured or removed only for a principal Lake Formation lets
//! DESCRIBE that table — on the table itself or on every table of its database, in the
//! principal's own name or through the `IAM_ALLOWED_PRINCIPALS` group, or over the whole data
//! lake as an administrator. A caller none of those cover is refused with HTTP 400
//! `AccessDeniedException` and the stored state is left exactly as it was: a refused create
//! registers nothing, a refused update leaves the configuration in force, and a refused delete
//! leaves the optimizer registered.
//!
//! Lake Formation OWNS those grants, so it is mounted beside Glue on the SAME engine and every
//! grant and revoke here goes through its own wire API — what the write consults is the state
//! those calls wrote. IAM and STS are mounted too, because the caller of these rows is an
//! assumed-role session: a principal that created neither the database nor the table, which is
//! what makes a refusal observable at all. The harness that stands that catalog and that
//! session up is the one the catalog-read suite uses
//! ([`crate::lake_formation_database_reads`]), so both suites judge one Lake Formation state.
//!
//! The rows differ along what the rule generalises over: which optimizer type is in play
//! (every value of the modelled `TableOptimizerType` enum), which resource a grant names (the
//! table itself, every table of its database, another table beside it, the database alone,
//! nothing at all), which permission that grant carries, whether the caller is an
//! administrator instead of a grantee, and which of the three writes is attempted.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::lake_formation_database_reads::{
    glue_as, governed_catalog, grant, lake_formation_ok, reader_arn, revoke_default_grant,
    DATABASE,
};
use crate::wire::{call, error_code, error_message, ACCOUNT_ID};

/// Every value of the modelled `TableOptimizerType` enum, which `Type` is one of. Source:
/// `smithy_query shape=TableOptimizerType`.
const OPTIMIZER_TYPES: [&str; 3] = ["compaction", "retention", "orphan_file_deletion"];

/// The table every row registers an optimizer on: an open-table-format table, because only
/// such a table can carry one.
const OPTIMIZED_TABLE: &str = "iceberg_events";

/// A second open-table-format table of the same database, so a row can hold a grant on a
/// table OTHER than the one it writes against.
const SIBLING_TABLE: &str = "iceberg_orders";

/// The worker role an optimizer configuration passes to the service.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/glue-table-optimizer";

/// The worker role a reconfiguration passes instead, so what an accepted update wrote is
/// observable.
const OTHER_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/glue-table-optimizer-replacement";

/// The refusal a write earns for addressing an optimizer of a table Lake Formation grants the
/// caller no permission on: the fixed sentence plus the table the request addressed.
fn expected_refusal(table: &str) -> String {
    format!("Insufficient Lake Formation permission(s): Required Describe on {table}")
}

/// Register `table` in the governed [`DATABASE`] as an Iceberg table, through Glue's own wire
/// API and by the ACCOUNT's own credential — the database hands the tables made in it no
/// `IAM_ALLOWED_PRINCIPALS` default, so the table starts out holding nothing for a principal
/// that did not create it.
async fn create_iceberg_table(router: &MultiServiceRouter, case: &str, table: &str) {
    let (status, body) = call(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": table,
                "StorageDescriptor": { "Location": format!("s3://lake/{table}/") }
            },
            "OpenTableFormatInput": { "IcebergInput": { "MetadataOperation": "CREATE" } }
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: creating {DATABASE}.{table} must succeed, got {status} with {body}"
    );
}

/// `Resource` naming the table every row writes against.
fn on_optimized_table() -> Value {
    json!({ "Table": { "DatabaseName": DATABASE, "Name": OPTIMIZED_TABLE } })
}

/// The configuration a write submits: the worker role it passes, and the optimizer enabled.
fn configuration(role_arn: &str) -> Value {
    json!({ "roleArn": role_arn, "enabled": true })
}

/// One table-optimizer write of `operation` against [`OPTIMIZED_TABLE`], spoken as the role
/// session `access_key_id` identifies.
async fn write_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    optimizer_type: &str,
    role_arn: &str,
) -> (u16, Value) {
    let mut body = json!({
        "CatalogId": ACCOUNT_ID,
        "DatabaseName": DATABASE,
        "TableName": OPTIMIZED_TABLE,
        "Type": optimizer_type,
    });
    if operation != "DeleteTableOptimizer" {
        body["TableOptimizerConfiguration"] = configuration(role_arn);
    }
    glue_as(router, access_key_id, operation, &body).await
}

/// One table-optimizer write spoken by the ACCOUNT's own credential — the principal that
/// created the table, which Lake Formation reports a grant of its own for.
async fn write_as_creator(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    optimizer_type: &str,
) {
    let mut body = json!({
        "CatalogId": ACCOUNT_ID,
        "DatabaseName": DATABASE,
        "TableName": OPTIMIZED_TABLE,
        "Type": optimizer_type,
    });
    if operation != "DeleteTableOptimizer" {
        body["TableOptimizerConfiguration"] = configuration(ROLE_ARN);
    }
    let (status, answer) = call(router, operation, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the table's creator must be allowed to {operation}, got {status} with \
         {answer}"
    );
}

/// What a read of the optimizer of `optimizer_type` on [`OPTIMIZED_TABLE`] answers, asked by
/// the ACCOUNT's own credential so a refusal of the row's caller cannot hide what was stored.
async fn stored_optimizer(router: &MultiServiceRouter, optimizer_type: &str) -> (u16, Value) {
    call(
        router,
        "GetTableOptimizer",
        &json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": DATABASE,
            "TableName": OPTIMIZED_TABLE,
            "Type": optimizer_type,
        }),
    )
    .await
}

/// Assert that nothing is registered for `optimizer_type`: the read of that address is the
/// catalog's own miss.
async fn assert_no_optimizer(router: &MultiServiceRouter, case: &str, optimizer_type: &str) {
    let (status, read) = stored_optimizer(router, optimizer_type).await;
    assert_eq!(
        status, 400,
        "case {case:?}: a refused write must register nothing, got {status} with {read}"
    );
    assert_eq!(
        error_code(&read),
        "EntityNotFoundException",
        "case {case:?}: expected the optimizer to be a miss, got {read}"
    );
}

/// Assert that `body` is the Lake Formation refusal of a write against `table`.
fn assert_lake_formation_refusal(case: &str, status: u16, body: &Value, table: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: the write must be refused, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        "AccessDeniedException",
        "case {case:?}: expected AccessDeniedException, got {body}"
    );
    assert_eq!(
        error_message(body),
        expected_refusal(table),
        "case {case:?}: expected the refusal to name the table the write addressed, got {body}"
    );
}

#[tokio::test]
async fn an_optimizer_is_registered_only_where_lake_formation_grants_its_table() {
    // The rows differ along the optimizer type (every value of the modelled enum) and along the
    // permission the grant that restores the write carries: WHICH permission a grant on the
    // table carries does not decide whether the table may be described, so each row restores
    // the same write with a different one.
    let cases: [(&str, &str, &str); 3] = [
        (
            "compaction, restored by ALTER on the table",
            OPTIMIZER_TYPES[0],
            "ALTER",
        ),
        (
            "retention, restored by DESCRIBE on the table",
            OPTIMIZER_TYPES[1],
            "DESCRIBE",
        ),
        (
            "orphan_file_deletion, restored by SELECT on the table",
            OPTIMIZER_TYPES[2],
            "SELECT",
        ),
    ];

    for (case, optimizer_type, permission) in cases {
        let governed = governed_catalog().await;
        create_iceberg_table(&governed.router, case, OPTIMIZED_TABLE).await;
        revoke_default_grant(&governed.router, case, DATABASE).await;

        let (status, body) = write_as(
            &governed.router,
            &governed.session_key,
            "CreateTableOptimizer",
            optimizer_type,
            ROLE_ARN,
        )
        .await;
        assert_lake_formation_refusal(case, status, &body, OPTIMIZED_TABLE);
        assert_no_optimizer(&governed.router, case, optimizer_type).await;

        grant(
            &governed.router,
            case,
            &reader_arn(),
            on_optimized_table(),
            &[permission],
        )
        .await;

        let (status, body) = write_as(
            &governed.router,
            &governed.session_key,
            "CreateTableOptimizer",
            optimizer_type,
            ROLE_ARN,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the grant must let the optimizer be registered, got {status} with \
             {body}"
        );

        let (status, read) = stored_optimizer(&governed.router, optimizer_type).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the registered optimizer must be readable, got {status} with {read}"
        );
        assert_eq!(
            read["TableOptimizer"]["type"].as_str(),
            Some(optimizer_type),
            "case {case:?}: the read must report the type the create registered, got {read}"
        );
        assert_eq!(
            read["TableOptimizer"]["configuration"]["roleArn"].as_str(),
            Some(ROLE_ARN),
            "case {case:?}: the read must report the role the create declared, got {read}"
        );
        assert_eq!(
            read["TableOptimizer"]["configuration"]["enabled"].as_bool(),
            Some(true),
            "case {case:?}: the read must report the optimizer enabled, got {read}"
        );
    }
}

/// What one row of the suite below holds before it registers its optimizer.
enum Held {
    /// Nothing at all: the database's creation-time grant is revoked and nothing is granted.
    Nothing,
    /// `permissions` are granted to the caller on `resource`.
    Granted {
        resource: fn() -> Value,
        permissions: &'static [&'static str],
    },
    /// The caller is an administrator of the data lake instead of a grantee, so it holds every
    /// permission on every resource of the catalog implicitly.
    DataLakeAdmin,
}

impl Held {
    /// Put this row's permission state in place, through Lake Formation's own API.
    async fn apply(&self, router: &MultiServiceRouter, case: &str) {
        revoke_default_grant(router, case, DATABASE).await;
        match self {
            Self::Nothing => {}
            Self::Granted {
                resource,
                permissions,
            } => grant(router, case, &reader_arn(), resource(), permissions).await,
            Self::DataLakeAdmin => {
                lake_formation_ok(
                    router,
                    case,
                    "PutDataLakeSettings",
                    &json!({
                        "DataLakeSettings": {
                            "DataLakeAdmins": [
                                { "DataLakePrincipalIdentifier": reader_arn() },
                            ],
                        },
                    }),
                )
                .await;
            }
        }
    }
}

/// `Resource` naming every table of the governed database — "every table under a database".
fn on_every_table() -> Value {
    json!({ "Table": { "DatabaseName": DATABASE, "TableWildcard": {} } })
}

/// `Resource` naming the table BESIDE the one the rows write against.
fn on_sibling_table() -> Value {
    json!({ "Table": { "DatabaseName": DATABASE, "Name": SIBLING_TABLE } })
}

/// `Resource` naming the database the table lives in, and not the table.
fn on_database_only() -> Value {
    json!({ "Database": { "Name": DATABASE } })
}

#[tokio::test]
async fn which_resource_the_grant_names_decides_the_optimizer_write() {
    // The rows differ along WHICH resource the grant names — the table itself, every table of
    // its database, the table beside it, the database alone, nothing at all — and along
    // whether the caller is an administrator rather than a grantee. One optimizer type is
    // enough here: which type is registered is what the suite above varies, and the decision is
    // about the TABLE.
    let optimizer_type = OPTIMIZER_TYPES[1];
    let cases: Vec<(&str, Held, u16)> = vec![
        (
            "nothing at all, once the database's creation-time grant is revoked",
            Held::Nothing,
            400,
        ),
        (
            "ALTER on the table itself",
            Held::Granted {
                resource: on_optimized_table,
                permissions: &["ALTER"],
            },
            200,
        ),
        (
            "DESCRIBE on every table of the database, through the table wildcard",
            Held::Granted {
                resource: on_every_table,
                permissions: &["DESCRIBE"],
            },
            200,
        ),
        (
            "ALTER on the table BESIDE the one written against",
            Held::Granted {
                resource: on_sibling_table,
                permissions: &["ALTER"],
            },
            400,
        ),
        (
            "DESCRIBE on the database alone, which is not a permission on its tables",
            Held::Granted {
                resource: on_database_only,
                permissions: &["DESCRIBE"],
            },
            400,
        ),
        (
            "every permission of the catalog, as an administrator of its data lake",
            Held::DataLakeAdmin,
            200,
        ),
    ];

    for (case, held, expected) in &cases {
        let governed = governed_catalog().await;
        create_iceberg_table(&governed.router, case, OPTIMIZED_TABLE).await;
        create_iceberg_table(&governed.router, case, SIBLING_TABLE).await;
        held.apply(&governed.router, case).await;

        let (status, body) = write_as(
            &governed.router,
            &governed.session_key,
            "CreateTableOptimizer",
            optimizer_type,
            ROLE_ARN,
        )
        .await;
        assert_eq!(
            status, *expected,
            "case {case:?}: expected HTTP {expected} for the create, got {status} with {body}"
        );
        if *expected == 200 {
            let (status, read) = stored_optimizer(&governed.router, optimizer_type).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the registered optimizer must be readable, got {status} with \
                 {read}"
            );
            assert_eq!(
                read["TableOptimizer"]["configuration"]["roleArn"].as_str(),
                Some(ROLE_ARN),
                "case {case:?}: the read must report the role the create declared, got {read}"
            );
        } else {
            assert_lake_formation_refusal(case, status, &body, OPTIMIZED_TABLE);
            assert_no_optimizer(&governed.router, case, optimizer_type).await;
        }
    }
}

#[tokio::test]
async fn reconfiguring_and_removing_an_optimizer_need_the_same_grant_the_create_needed() {
    // The rows differ along the optimizer type (every value of the modelled enum): each row
    // registers the optimizer as the table's CREATOR, then shows the update and the delete
    // refused for a caller holding nothing — changing nothing — and accepted once the same
    // grant the create needs is held.
    for optimizer_type in OPTIMIZER_TYPES {
        let case = format!("the {optimizer_type} optimizer");
        let governed = governed_catalog().await;
        create_iceberg_table(&governed.router, &case, OPTIMIZED_TABLE).await;
        write_as_creator(
            &governed.router,
            &case,
            "CreateTableOptimizer",
            optimizer_type,
        )
        .await;
        revoke_default_grant(&governed.router, &case, DATABASE).await;

        for operation in ["UpdateTableOptimizer", "DeleteTableOptimizer"] {
            let (status, body) = write_as(
                &governed.router,
                &governed.session_key,
                operation,
                optimizer_type,
                OTHER_ROLE_ARN,
            )
            .await;
            assert_lake_formation_refusal(
                &format!("{case}, {operation} with nothing held"),
                status,
                &body,
                OPTIMIZED_TABLE,
            );
            // The refused write changed nothing: the optimizer is still registered, with the
            // configuration the create put in force.
            let (status, read) = stored_optimizer(&governed.router, optimizer_type).await;
            assert_eq!(
                status, 200,
                "case {case:?}: a refused {operation} must leave the optimizer registered, got \
                 {status} with {read}"
            );
            assert_eq!(
                read["TableOptimizer"]["configuration"]["roleArn"].as_str(),
                Some(ROLE_ARN),
                "case {case:?}: a refused {operation} must leave the configuration in force, got \
                 {read}"
            );
        }

        grant(
            &governed.router,
            &case,
            &reader_arn(),
            on_optimized_table(),
            &["ALTER"],
        )
        .await;

        let (status, body) = write_as(
            &governed.router,
            &governed.session_key,
            "UpdateTableOptimizer",
            optimizer_type,
            OTHER_ROLE_ARN,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the grant must let the optimizer be reconfigured, got {status} with \
             {body}"
        );
        let (status, read) = stored_optimizer(&governed.router, optimizer_type).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the reconfigured optimizer must be readable, got {status} with {read}"
        );
        assert_eq!(
            read["TableOptimizer"]["configuration"]["roleArn"].as_str(),
            Some(OTHER_ROLE_ARN),
            "case {case:?}: the read must report the role the update put in force, got {read}"
        );

        let (status, body) = write_as(
            &governed.router,
            &governed.session_key,
            "DeleteTableOptimizer",
            optimizer_type,
            OTHER_ROLE_ARN,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the grant must let the optimizer be removed, got {status} with {body}"
        );
        assert_no_optimizer(&governed.router, &case, optimizer_type).await;
    }
}
