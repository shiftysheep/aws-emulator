// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Lake Formation permissions the ROLE of a data quality evaluation
//! configuration has to hold on the Data Catalog resource that configuration applies to.
//!
//! The rule under test: a standing instruction that reads a governed Data Catalog resource as
//! an IAM role is registered only while LAKE FORMATION LETS THAT ROLE DESCRIBE the resource —
//! the role named by `Role`, not the caller that registers it, because the role is what every
//! evaluation reads the resource as. A request whose role holds no such permission is refused
//! with HTTP 400 `AccessDeniedException` and stores nothing; granting the role `DESCRIBE`
//! then lets the very same request through.
//!
//! Lake Formation OWNS those grants, so it is mounted beside Glue on the SAME engine and every
//! grant here goes through its own wire API: what the create consults is the state those calls
//! wrote. The catalog is the governed one the catalog-read suite stands up
//! ([`crate::lake_formation_database_reads`]), whose databases hand their tables NO
//! `IAM_ALLOWED_PRINCIPALS` default — the state in which Lake Formation decides access at all.
//! The CALLER is covered in every row, so the only principal a row varies is the
//! configuration's role.
//!
//! The rows differ along what the rule generalises over: the level the configuration applies
//! to, which table of the database it is registered over, which resource the role's grant
//! names (that table, a sibling table, the database, nothing) and which permission it carries.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::data_quality_evaluation_config_governance::{evaluation_role_arn, given_evaluation_role};
use crate::lake_formation_database_reads::{
    glue_as, governed_catalog, grant, on_database, on_table, reader_arn, revoke_default_grant,
    Governed, DATABASE, TABLE,
};
use crate::wire::{call, error_code, error_message, ACCOUNT_ID};

/// A second table of the same database, so a row can show that a grant on ONE table of a
/// database says nothing about another table beside it.
const SIBLING_TABLE: &str = "sibling_events";

/// The permissions a row grants the configuration's role, spelled as Lake Formation's
/// `Permission` enum spells them (`smithy_query(query="shape",shape="Permission")`, Lake
/// Formation's model): `DESCRIBE` is the metadata permission this rule is about, and `ALL`
/// the permission that carries every permission of a resource, this one included.
const DESCRIBE: &str = "DESCRIBE";
const ALL: &str = "ALL";

/// What the configuration's role holds when a row registers its configuration.
enum RoleHolds {
    /// Nothing at all in the catalog.
    Nothing,
    /// `permissions` on `resource`.
    Granted {
        resource: Value,
        permissions: &'static [&'static str],
    },
}

impl RoleHolds {
    /// Put this row's grant in place, through Lake Formation's own API.
    async fn apply(&self, router: &MultiServiceRouter, case: &str) {
        if let Self::Granted {
            resource,
            permissions,
        } = self
        {
            grant(router, case, &evaluation_role_arn(), resource.clone(), permissions).await;
        }
    }
}

/// `Resource` naming the table `name` of the governed database.
fn on_named_table(name: &str) -> Value {
    json!({ "Table": { "DatabaseName": DATABASE, "Name": name } })
}

/// A governed catalog holding two tables of the same database, with the configuration's role
/// created in IAM and the CALLER granted `DESCRIBE` on the database and on both tables — so
/// every row below reaches the decision about the ROLE.
async fn governed_two_table_database(case: &str) -> Governed {
    let governed = governed_catalog().await;
    given_evaluation_role(&governed.router).await;
    // The sibling table is created by the ACCOUNT's own credential, like the rest of this
    // catalog, in a database that hands its tables no `IAM_ALLOWED_PRINCIPALS` default.
    let (status, body) = call(
        &governed.router,
        "CreateTable",
        &json!({ "DatabaseName": DATABASE, "TableInput": { "Name": SIBLING_TABLE } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: creating the sibling table must answer 200, got {status} with {body}"
    );

    revoke_default_grant(&governed.router, case, DATABASE).await;
    for resource in [on_database(), on_table(), on_named_table(SIBLING_TABLE)] {
        grant(&governed.router, case, &reader_arn(), resource, &[DESCRIBE]).await;
    }
    governed
}

/// The `CreateDataQualityEvaluationConfig` body for a configuration at `level` over the table
/// `pattern` of the governed database, evaluated as the role the rows grant.
fn configuration(name: &str, level: &str, pattern: Option<&str>) -> Value {
    json!({
        "Name": name,
        "Level": level,
        "DataSource": { "GlueTables": glue_tables(pattern) },
        "Role": evaluation_role_arn(),
    })
}

/// The `GlueTables` of a configuration over the table `pattern` of the governed database.
/// `CatalogId` is carried because the modelled member is `@required`
/// (`smithy_query(query="shape",shape="DataQualityEvaluationConfigGlueTables")`).
fn glue_tables(pattern: Option<&str>) -> Value {
    let mut tables = json!({ "CatalogId": ACCOUNT_ID, "DatabaseName": DATABASE });
    if let Some(pattern) = pattern {
        tables["TableNamePattern"] = json!(pattern);
    }
    tables
}

/// RULE: the create registers a configuration over a governed Data Catalog resource only
/// while Lake Formation lets the configuration's ROLE describe that resource, and refuses
/// every other request `AccessDeniedException` without storing anything.
#[tokio::test]
async fn an_evaluation_configuration_needs_its_role_to_hold_lake_formation_describe() {
    // The rows: the level, the table the configuration is registered over, what the
    // configuration's ROLE holds, and the status that earns.
    let cases: Vec<(&str, &str, Option<&str>, RoleHolds, u16)> = vec![
        (
            "a role holding nothing in the catalog",
            "TABLE",
            Some(TABLE),
            RoleHolds::Nothing,
            400,
        ),
        (
            "a role granted DESCRIBE on the table in scope",
            "TABLE",
            Some(TABLE),
            RoleHolds::Granted {
                resource: on_table(),
                permissions: &[DESCRIBE],
            },
            200,
        ),
        (
            "a role granted DESCRIBE on a SIBLING table only",
            "TABLE",
            Some(TABLE),
            RoleHolds::Granted {
                resource: on_named_table(SIBLING_TABLE),
                permissions: &[DESCRIBE],
            },
            400,
        ),
        (
            "that same grant, with the configuration over the table it names",
            "TABLE",
            Some(SIBLING_TABLE),
            RoleHolds::Granted {
                resource: on_named_table(SIBLING_TABLE),
                permissions: &[DESCRIBE],
            },
            200,
        ),
        (
            "a role granted DESCRIBE on the containing DATABASE only",
            "TABLE",
            Some(TABLE),
            RoleHolds::Granted {
                resource: on_database(),
                permissions: &[DESCRIBE],
            },
            400,
        ),
        (
            "a role granted every permission of the table in scope",
            "TABLE",
            Some(TABLE),
            RoleHolds::Granted {
                resource: on_table(),
                permissions: &[ALL],
            },
            200,
        ),
        (
            "a database level configuration whose role holds nothing",
            "DATABASE",
            None,
            RoleHolds::Nothing,
            400,
        ),
        (
            "a database level configuration whose role is granted that database",
            "DATABASE",
            None,
            RoleHolds::Granted {
                resource: on_database(),
                permissions: &[DESCRIBE],
            },
            200,
        ),
        (
            "a database level configuration whose role is granted a table INSIDE it",
            "DATABASE",
            None,
            RoleHolds::Granted {
                resource: on_table(),
                permissions: &[DESCRIBE],
            },
            200,
        ),
    ];

    for (case, level, pattern, held, expected) in &cases {
        // A fresh emulator per row: the governed catalog with its two tables, the role the
        // evaluations would assume, and this row's grant to that role.
        let governed = governed_two_table_database(case).await;
        held.apply(&governed.router, case).await;

        let name = "role-governed-config";
        let (status, body) = glue_as(
            &governed.router,
            &governed.session_key,
            "CreateDataQualityEvaluationConfig",
            &configuration(name, level, *pattern),
        )
        .await;
        assert_eq!(
            status, *expected,
            "case {case:?}: expected HTTP {expected}, got {status} with {body}"
        );
        if *expected == 400 {
            assert_eq!(
                error_code(&body),
                "AccessDeniedException",
                "case {case:?}: a create whose role Lake Formation does not cover must be \
                 refused as unauthorized, got {body}"
            );
        }

        // What the store holds afterwards: the configuration only where the create was
        // served, and nothing at all where it was refused.
        let (read_status, read) = glue_as(
            &governed.router,
            &governed.session_key,
            "GetDataQualityEvaluationConfig",
            &json!({ "Name": name }),
        )
        .await;
        if *expected == 200 {
            assert_eq!(
                read_status, 200,
                "case {case:?}: the registered configuration must read back, got {read_status} \
                 with {read}"
            );
        } else {
            assert_eq!(
                error_code(&read),
                "EntityNotFoundException",
                "case {case:?}: a refused create must store nothing, got {read_status} with \
                 {read}"
            );
        }
    }
}

/// RULE: the refusal names the role that was judged, the database-qualified table it was
/// judged on and the `Describe` it was missing — and granting that permission lets the very
/// same request through, which is the deny-then-grant workflow a client drives.
#[tokio::test]
async fn the_refusal_names_the_role_and_the_table_and_a_grant_lifts_it() {
    let case = "a role granted DESCRIBE on a sibling table only";
    let governed = governed_two_table_database(case).await;
    RoleHolds::Granted {
        resource: on_named_table(SIBLING_TABLE),
        permissions: &[DESCRIBE],
    }
    .apply(&governed.router, case)
    .await;

    let name = "withheld-table-config";
    let request = configuration(name, "TABLE", Some(TABLE));
    let (status, body) = glue_as(
        &governed.router,
        &governed.session_key,
        "CreateDataQualityEvaluationConfig",
        &request,
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body}"
    );
    let role_arn = evaluation_role_arn();
    let expected = format!(
        "Data quality evaluation configuration role {role_arn} does not have the Lake \
         Formation DESCRIBE permission on the table {DATABASE}.{TABLE}: Insufficient Lake \
         Formation permission(s): Required Describe on {TABLE}"
    );
    assert_eq!(
        error_message(&body),
        expected,
        "case {case:?}: expected the refusal to read {expected:?}, got {body}"
    );

    // The control: the same call for the table the role DOES hold DESCRIBE on is served, so
    // the refusal above is about the resource and not about the role as such.
    let (status, served) = glue_as(
        &governed.router,
        &governed.session_key,
        "CreateDataQualityEvaluationConfig",
        &configuration("granted-table-config", "TABLE", Some(SIBLING_TABLE)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the configuration over the granted table must be registered, got \
         {status} with {served}"
    );

    // Grant the withheld table and retry the refused request: the deny-then-grant workflow.
    grant(
        &governed.router,
        case,
        &role_arn,
        on_table(),
        &[DESCRIBE],
    )
    .await;
    let (status, retried) = glue_as(
        &governed.router,
        &governed.session_key,
        "CreateDataQualityEvaluationConfig",
        &request,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the same request must be served once the role holds DESCRIBE, got \
         {status} with {retried}"
    );
    assert_eq!(
        retried.get("Name").and_then(Value::as_str),
        Some(name),
        "case {case:?}: the create must answer the name it stored the configuration under, \
         got {retried}"
    );
    let (status, read) = glue_as(
        &governed.router,
        &governed.session_key,
        "GetDataQualityEvaluationConfig",
        &json!({ "Name": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the configuration registered after the grant must read back, got \
         {status} with {read}"
    );
}

/// RULE: the same decision governs the UPDATE that repoints a configuration, on either side
/// of the pair — the Data Catalog resource in scope and the role the evaluations run as — so
/// a configuration registered over a resource its role may describe cannot be repointed at
/// one it may not, and the stored record is left exactly as it was.
#[tokio::test]
async fn repointing_a_configuration_is_decided_the_same_way() {
    let case = "an update repointing a configuration at a table its role may not describe";
    let governed = governed_two_table_database(case).await;
    RoleHolds::Granted {
        resource: on_named_table(SIBLING_TABLE),
        permissions: &[DESCRIBE],
    }
    .apply(&governed.router, case)
    .await;

    let name = "repointed-config";
    let (status, body) = glue_as(
        &governed.router,
        &governed.session_key,
        "CreateDataQualityEvaluationConfig",
        &configuration(name, "TABLE", Some(SIBLING_TABLE)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the configuration over the granted table must be registered, got \
         {status} with {body}"
    );

    let (status, refused) = glue_as(
        &governed.router,
        &governed.session_key,
        "UpdateDataQualityEvaluationConfig",
        // An update that states anything beyond `PauseRuns` names the role the evaluations
        // are performed as, which here is the role the configuration was registered with:
        // what the rows differ along is the Lake Formation grant, not the role.
        &json!({
            "Name": name,
            "DataSource": { "GlueTables": glue_tables(Some(TABLE)) },
            "Role": evaluation_role_arn(),
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "AccessDeniedException",
        "case {case:?}: an update whose role Lake Formation does not cover must be refused as \
         unauthorized, got {refused}"
    );

    // The stored configuration still names the table it was registered over: the refused
    // update wrote nothing.
    let (status, read) = glue_as(
        &governed.router,
        &governed.session_key,
        "GetDataQualityEvaluationConfig",
        &json!({ "Name": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the configuration must still read back, got {status} with {read}"
    );
    assert_eq!(
        read.pointer("/DataSource/GlueTables/TableNamePattern")
            .and_then(Value::as_str),
        Some(SIBLING_TABLE),
        "case {case:?}: the refused update must leave the stored data source as it was, got \
         {read}"
    );

    // The same update is served once the role holds DESCRIBE on the table it repoints to.
    grant(
        &governed.router,
        case,
        &evaluation_role_arn(),
        on_table(),
        &[DESCRIBE],
    )
    .await;
    let (status, updated) = glue_as(
        &governed.router,
        &governed.session_key,
        "UpdateDataQualityEvaluationConfig",
        // An update that states anything beyond `PauseRuns` names the role the evaluations
        // are performed as, which here is the role the configuration was registered with:
        // what the rows differ along is the Lake Formation grant, not the role.
        &json!({
            "Name": name,
            "DataSource": { "GlueTables": glue_tables(Some(TABLE)) },
            "Role": evaluation_role_arn(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the same update must be served once the role holds DESCRIBE, got \
         {status} with {updated}"
    );
    assert_eq!(
        updated
            .pointer("/DataSource/GlueTables/TableNamePattern")
            .and_then(Value::as_str),
        Some(TABLE),
        "case {case:?}: the served update must report the data source it wrote, got {updated}"
    );
}
