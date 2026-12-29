// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Lake Formation governance of `SearchTables`: WHICH tables of a
//! governed Data Catalog a caller discovers, and WHICH columns of a hit it is told about.
//!
//! The rule under test: a Data Catalog resource is governed by Lake Formation, so a metadata
//! read of a table is answered only to a principal holding a Lake Formation permission on that
//! table — on the table itself, on named columns of it, on every table of its database through
//! a table wildcard, or over the whole data lake as an administrator — and the SEARCH over a
//! catalog is that same decision applied to every candidate: a table the caller holds nothing
//! on is not a hit, and a hit is answered with the columns the caller's grants on it cover and
//! no others. That is the decision `GetTable` and the `GetTables` listing already make, which
//! is why these rows are read beside [`crate::lake_formation_database_reads`]'s fixture: the
//! catalog, the roles and the reader's session are the same, so what varies between the rows is
//! only the Lake Formation state.
//!
//! The rows of the discovery table differ along what the rule generalises over: whether the
//! creation-time grant is still there, which resource the grant names (the table itself, named
//! columns of it, every table of the database, a table of ANOTHER database), which permission
//! it carries, and whether the reader is an administrator instead of a grantee. The rows of the
//! column table differ along the SCOPE the grant covers: every column, one named column, two of
//! them, every column but one, and the same scopes under a permission that is not `SELECT`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::lake_formation_database_reads::{
    glue_as, governed_catalog, grant, lake_formation_ok, reader_arn, revoke_default_grant, Governed,
};
use crate::wire::call;

/// The database these rows search, held apart from the fixture's own so the table inside it
/// carries the columns a narrowing is observable over.
const DATABASE: &str = "lfsearch_db";

/// The table inside it, whose name is also the free text every search below looks for.
const TABLE: &str = "support_tickets";

/// A second table of the same database, so a row can show that a grant on one table does not
/// disclose the other.
const OTHER_TABLE: &str = "support_refunds";

/// The columns the searched table carries, in the order the catalog records them, as
/// `(name, type, comment)`.
const COLUMNS: [(&str, &str, &str); 3] = [
    ("ticket_id", "string", "support ticket key"),
    ("opened_at", "timestamp", "when the ticket was raised"),
    ("priority", "int", "one is the most urgent"),
];

/// `Resource` naming the searched table itself.
fn on_table() -> Value {
    json!({ "Table": { "DatabaseName": DATABASE, "Name": TABLE } })
}

/// `Resource` naming every table of the searched database (`TableResource$TableWildcard`).
fn on_every_table() -> Value {
    json!({ "Table": { "DatabaseName": DATABASE, "TableWildcard": {} } })
}

/// `Resource` naming the other table of the same database.
fn on_other_table() -> Value {
    json!({ "Table": { "DatabaseName": DATABASE, "Name": OTHER_TABLE } })
}

/// `Resource` naming `columns` of the searched table.
fn on_columns(columns: &[&str]) -> Value {
    json!({
        "TableWithColumns": {
            "DatabaseName": DATABASE,
            "Name": TABLE,
            "ColumnNames": columns,
        }
    })
}

/// Stand up the fixture's governed catalog and add [`DATABASE`] to it: two tables, the searched
/// one carrying [`COLUMNS`], neither handed a creation-time default for the tables made in it,
/// and the database's own default grant revoked — the state a client that has handed its
/// catalog to Lake Formation is in.
async fn searchable_catalog(case: &str) -> Governed {
    let governed = governed_catalog().await;
    let (status, body) = call(
        &governed.router,
        "CreateDatabase",
        &json!({
            "DatabaseInput": { "Name": DATABASE, "CreateTableDefaultPermissions": [] },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: creating the database must answer 200, got {status} with {body}"
    );
    let columns: Vec<Value> = COLUMNS
        .iter()
        .map(|(name, kind, comment)| json!({ "Name": name, "Type": kind, "Comment": comment }))
        .collect();
    for (table, columns) in [(TABLE, Some(columns)), (OTHER_TABLE, None)] {
        let mut input = json!({ "Name": table });
        if let Some(columns) = columns {
            input["StorageDescriptor"] = json!({ "Columns": columns });
        }
        let (status, body) = call(
            &governed.router,
            "CreateTable",
            &json!({ "DatabaseName": DATABASE, "TableInput": input }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: creating {table} must answer 200, got {status} with {body}"
        );
    }
    revoke_default_grant(&governed.router, case, DATABASE).await;
    governed
}

/// The `TableList` of a search for `text`, made as the reader's own session.
async fn searched_as_reader(governed: &Governed, case: &str, text: &str) -> Vec<Value> {
    let (status, body) = glue_as(
        &governed.router,
        &governed.session_key,
        "SearchTables",
        &json!({ "SearchText": text }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a search is served whatever it finds, got {status} with {body}"
    );
    body["TableList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: SearchTables must report a TableList, got {body}"))
        .clone()
}

/// The names of the tables a search answered, in the order it answered them.
fn names_of(hits: &[Value]) -> Vec<String> {
    hits.iter()
        .map(|table| table["Name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `(name, type, comment)` triples of one hit's storage-descriptor columns.
fn columns_of(hit: &Value) -> Vec<(String, String, String)> {
    hit.pointer("/StorageDescriptor/Columns")
        .and_then(Value::as_array)
        .map(|columns| {
            columns
                .iter()
                .map(|column| {
                    (
                        column["Name"].as_str().unwrap_or_default().to_string(),
                        column["Type"].as_str().unwrap_or_default().to_string(),
                        column["Comment"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Make the reader an administrator of the data lake, who holds every permission of the
/// catalog implicitly.
async fn make_reader_an_administrator(router: &MultiServiceRouter, case: &str) {
    lake_formation_ok(
        router,
        case,
        "PutDataLakeSettings",
        &json!({
            "DataLakeSettings": {
                "DataLakeAdmins": [{ "DataLakePrincipalIdentifier": reader_arn() }],
            },
        }),
    )
    .await;
}

/// What a row holds in Lake Formation when its search is made.
enum Held {
    /// Nothing: the database's default grant is revoked and nothing else is granted.
    Nothing,
    /// `permissions` on `resource`, granted to the reader.
    Granted {
        resource: fn() -> Value,
        permissions: &'static [&'static str],
    },
    /// The reader administers the data lake rather than holding a grant.
    DataLakeAdmin,
}

#[tokio::test]
async fn a_search_finds_only_the_tables_lake_formation_grants_the_caller() {
    // Each row: what the reader holds, and the tables of the searched database its search must
    // then find.
    let cases: Vec<(&str, Held, Vec<&str>)> = vec![
        ("nothing at all", Held::Nothing, vec![]),
        (
            "DESCRIBE on the searched table itself",
            Held::Granted {
                resource: on_table,
                permissions: &["DESCRIBE"],
            },
            vec![TABLE],
        ),
        (
            "SELECT on named columns of it",
            Held::Granted {
                resource: || on_columns(&["ticket_id"]),
                permissions: &["SELECT"],
            },
            vec![TABLE],
        ),
        (
            "ALL on the table, the permission that carries every other",
            Held::Granted {
                resource: on_table,
                permissions: &["ALL"],
            },
            vec![TABLE],
        ),
        (
            "a grant on the OTHER table of the same database",
            Held::Granted {
                resource: on_other_table,
                permissions: &["DESCRIBE"],
            },
            vec![],
        ),
        (
            "a wildcard grant on every table of the database",
            Held::Granted {
                resource: on_every_table,
                permissions: &["DESCRIBE"],
            },
            vec![TABLE],
        ),
        (
            "administration of the data lake instead of a grant",
            Held::DataLakeAdmin,
            vec![TABLE],
        ),
    ];

    for (case, held, expected) in &cases {
        let governed = searchable_catalog(case).await;
        match held {
            Held::Nothing => {}
            Held::Granted {
                resource,
                permissions,
            } => {
                grant(
                    &governed.router,
                    case,
                    &reader_arn(),
                    resource(),
                    permissions,
                )
                .await;
            }
            Held::DataLakeAdmin => {
                make_reader_an_administrator(&governed.router, case).await;
            }
        }

        // The free text names the searched table, so a hit for it is the table itself rather
        // than anything else the catalog holds.
        let hits = searched_as_reader(&governed, case, TABLE).await;
        let found = names_of(&hits);
        let expected: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            found, expected,
            "case {case:?}: expected the search to find {expected:?}, got {found:?}"
        );
    }
}

#[tokio::test]
async fn a_hit_carries_only_the_columns_the_grant_covers() {
    // The scopes a grant on a table's columns can cover, and the columns of the hit each one
    // leaves: an explicit list is exactly those columns, a wildcard with exclusions is every
    // column but them, and a grant on the table itself covers all of them. The casing a grant
    // spells a column in is varied too, because the catalog holds its names folded and the
    // spelling a grant used cannot decide what the grant covers.
    let every: Vec<&str> = COLUMNS.iter().map(|(name, _, _)| *name).collect();
    let cases: Vec<(&str, Value, &'static [&'static str], Vec<&str>)> = vec![
        (
            "SELECT on one named column",
            on_columns(&["ticket_id"]),
            &["SELECT"],
            vec!["ticket_id"],
        ),
        (
            "SELECT on the same column spelled in another casing",
            on_columns(&["Ticket_Id"]),
            &["SELECT"],
            vec!["ticket_id"],
        ),
        (
            "SELECT on two named columns",
            on_columns(&["priority", "ticket_id"]),
            &["SELECT"],
            vec!["ticket_id", "priority"],
        ),
        (
            "SELECT on every column but one",
            json!({
                "TableWithColumns": {
                    "DatabaseName": DATABASE,
                    "Name": TABLE,
                    "ColumnWildcard": { "ExcludedColumnNames": ["priority"] },
                }
            }),
            &["SELECT"],
            vec!["ticket_id", "opened_at"],
        ),
        (
            "SELECT on the table itself, which covers every column",
            on_table(),
            &["SELECT"],
            every.clone(),
        ),
    ];

    for (case, resource, permissions, expected) in &cases {
        let governed = searchable_catalog(case).await;
        grant(
            &governed.router,
            case,
            &reader_arn(),
            resource.clone(),
            permissions,
        )
        .await;

        let hits = searched_as_reader(&governed, case, TABLE).await;
        assert_eq!(
            names_of(&hits),
            vec![TABLE.to_string()],
            "case {case:?}: the grant covers the table, so the search must find it, got {hits:?}"
        );
        let carried = columns_of(&hits[0]);
        // The columns the grant covers, in the order the catalog records them: a projection
        // narrows the definition and does not reorder or rewrite it.
        let expected: Vec<(String, String, String)> = COLUMNS
            .iter()
            .filter(|(name, _, _)| expected.contains(name))
            .map(|(name, kind, comment)| {
                ((*name).to_string(), (*kind).to_string(), (*comment).to_string())
            })
            .collect();
        assert_eq!(
            carried, expected,
            "case {case:?}: expected the hit to carry {expected:?}, got {carried:?}"
        );
    }
}
