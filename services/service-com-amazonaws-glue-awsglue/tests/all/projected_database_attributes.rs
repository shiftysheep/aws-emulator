// SPDX-License-Identifier: CC0-1.0

//! What a PROJECTED entry of a `GetDatabases` page answers with.
//!
//! RULE: `AttributesToGet` "[s]pecifies the database fields returned by the `GetDatabases`
//! call", so an entry a projection answered is not the stored database with members hidden —
//! it is answered for the attributes the request named, and what travels with them is the
//! catalog the database belongs to (`Database$CatalogId`) and an EMPTY
//! `CreateTableDefaultPermissions`. Nothing else the catalog holds comes back: not the
//! definition members the projection left out, not the grants the database actually carries,
//! and not the two identity members the Data Catalog writes onto the database a SINGLE read
//! answers with (`CatalogIdentifier` and `DatabaseId`, neither of them declared by
//! `smithy_query shape=Database`). Reading the same database WITHOUT a projection answers all
//! of it, so a projection narrows one answer and changes nothing about the record.
//!
//! The rows differ along what the rule generalises over: the grant list a database was created
//! with (none at all, so the catalog's own Lake Formation default; the empty list; one grant;
//! two grants), whether the database is a resource link, which `AttributesToGet` combination
//! is named and in which order, and whether `MaxResults` narrowed the page.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, ACCOUNT_ID};

/// The members a projected entry answers with beside the attributes it was asked for.
const ANSWERED_BESIDE_THE_ATTRIBUTES: [&str; 2] = ["CatalogId", "CreateTableDefaultPermissions"];

/// The identity the Data Catalog writes onto the database a single read answers with, which a
/// projected entry does not carry.
const IDENTITY_OF_A_WHOLE_READ: [&str; 2] = ["CatalogIdentifier", "DatabaseId"];

/// One row: a database to create, and the grant list its own read reports for it.
struct DatabaseRow {
    /// What this row varies, named in every assertion it drives.
    case: &'static str,
    /// The `DatabaseInput` the create submits.
    input: Value,
    /// How many `CreateTableDefaultPermissions` its unprojected read reports — the catalog's
    /// own default grant counts as one, an explicitly empty list as none.
    grants_held: usize,
}

/// The databases every row of this suite is driven over.
fn rows() -> Vec<DatabaseRow> {
    let analyst = "arn:aws:iam::000000000000:role/analyst";
    let engineer = "arn:aws:iam::000000000000:role/engineer";
    vec![
        DatabaseRow {
            case: "a create naming no grants, which the catalog gives its own default",
            input: json!({ "Name": "projected_default_grant_db" }),
            grants_held: 1,
        },
        DatabaseRow {
            case: "a create naming the empty grant list",
            input: json!({
                "Name": "projected_empty_grant_db",
                "CreateTableDefaultPermissions": []
            }),
            grants_held: 0,
        },
        DatabaseRow {
            case: "a create naming one grant",
            input: json!({
                "Name": "projected_one_grant_db",
                "Description": "one grant",
                "CreateTableDefaultPermissions": [
                    {
                        "Principal": { "DataLakePrincipalIdentifier": analyst },
                        "Permissions": [ "SELECT" ]
                    }
                ]
            }),
            grants_held: 1,
        },
        DatabaseRow {
            case: "a create naming two grants",
            input: json!({
                "Name": "projected_two_grant_db",
                "LocationUri": "s3://bucket/two/",
                "Parameters": { "owner": "data-eng" },
                "CreateTableDefaultPermissions": [
                    {
                        "Principal": { "DataLakePrincipalIdentifier": analyst },
                        "Permissions": [ "SELECT" ]
                    },
                    {
                        "Principal": { "DataLakePrincipalIdentifier": engineer },
                        "Permissions": [ "ALL" ]
                    }
                ]
            }),
            grants_held: 2,
        },
        DatabaseRow {
            case: "a resource link, whose projection may name its target",
            input: json!({
                "Name": "projected_linked_db",
                "TargetDatabase": {
                    "CatalogId": ACCOUNT_ID,
                    "DatabaseName": "projected_default_grant_db"
                }
            }),
            grants_held: 1,
        },
    ]
}

/// The entry `name` holds in the page `request` answers, following the listing's own
/// `NextToken` until the walk ends.
async fn listed_entry(
    router: &MultiServiceRouter,
    case: &str,
    request: &Value,
    name: &str,
) -> Option<Value> {
    let mut token: Option<String> = None;
    loop {
        let mut body = request.clone();
        if let Some(cursor) = &token {
            body["NextToken"] = json!(cursor);
        }
        let page = ok(router, "GetDatabases", &body).await;
        let entries = page["DatabaseList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: DatabaseList is a list, got {page}"))
            .clone();
        if let Some(found) = entries
            .into_iter()
            .find(|entry| entry["Name"] == json!(name))
        {
            return Some(found);
        }
        token = page
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        token.as_ref()?;
    }
}

/// A projected entry answers the attributes named, the catalog the database belongs to and an
/// empty grant list — whatever grants the database itself carries.
#[tokio::test]
async fn a_projected_entry_answers_the_attributes_named_and_an_empty_grant_list() {
    let router = emulator();
    let rows = rows();
    for row in &rows {
        ok(
            &router,
            "CreateDatabase",
            &json!({ "DatabaseInput": row.input }),
        )
        .await;
    }

    // (case, the projection, the attribute members an entry it answers carries). Source:
    // `smithy_query shape=DatabaseAttributes`, whose values are exactly `NAME` and
    // `TARGET_DATABASE`, and `GetDatabasesRequest$AttributesToGet`, whose "request must
    // include the NAME".
    let projections: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "NAME alone",
            json!({ "AttributesToGet": [ "NAME" ] }),
            vec!["Name"],
        ),
        (
            "NAME and TARGET_DATABASE",
            json!({ "AttributesToGet": [ "NAME", "TARGET_DATABASE" ] }),
            vec!["Name", "TargetDatabase"],
        ),
        (
            "TARGET_DATABASE and NAME, the other order",
            json!({ "AttributesToGet": [ "TARGET_DATABASE", "NAME" ] }),
            vec!["Name", "TargetDatabase"],
        ),
        (
            "NAME over a page narrowed to one entry at a time",
            json!({ "AttributesToGet": [ "NAME" ], "MaxResults": 1 }),
            vec!["Name"],
        ),
    ];

    for (projection, request, attributes) in &projections {
        for row in &rows {
            let name = row.input["Name"].as_str().expect("a database name");
            let case = format!("{projection} / {}", row.case);
            let entry = listed_entry(&router, &case, request, name)
                .await
                .unwrap_or_else(|| panic!("case {case}: {name} must be listed"));

            assert_eq!(
                entry["CatalogId"],
                json!(ACCOUNT_ID),
                "case {case}: expected CatalogId {ACCOUNT_ID}, got {:?}",
                entry["CatalogId"]
            );
            assert_eq!(
                entry["CreateTableDefaultPermissions"],
                json!([]),
                "case {case}: a projected entry answers an empty CreateTableDefaultPermissions \
                 whatever the {} grant(s) the database holds, got {:?}",
                row.grants_held,
                entry["CreateTableDefaultPermissions"]
            );
            for member in IDENTITY_OF_A_WHOLE_READ {
                assert!(
                    entry.get(member).is_none_or(Value::is_null),
                    "case {case}: a projected entry must not carry {member}, got {:?}",
                    entry[member]
                );
            }

            // Exactly the attributes the projection named, and the two members answered
            // beside them: a `TargetDatabase` is reported only for the link that has one,
            // and only where the projection asked for it.
            let mut expected: Vec<String> = ANSWERED_BESIDE_THE_ATTRIBUTES
                .iter()
                .copied()
                .chain(
                    attributes
                        .iter()
                        .copied()
                        .filter(|member| *member != "TargetDatabase" || row.input.get(member).is_some()),
                )
                .map(str::to_string)
                .collect();
            expected.sort();
            let mut answered: Vec<String> = entry
                .as_object()
                .unwrap_or_else(|| panic!("case {case}: an entry is a structure, got {entry}"))
                .keys()
                .cloned()
                .collect();
            answered.sort();
            assert_eq!(
                answered, expected,
                "case {case}: expected the members {expected:?}, got {answered:?}"
            );
        }
    }
}

/// The same databases, read WITHOUT a projection: every grant the create named comes back, and
/// so does the identity the catalog wrote onto the database — the projection narrowed one
/// answer and changed nothing about the record.
#[tokio::test]
async fn an_unprojected_entry_answers_the_whole_database_the_single_read_answers() {
    let router = emulator();
    let rows = rows();
    for row in &rows {
        ok(
            &router,
            "CreateDatabase",
            &json!({ "DatabaseInput": row.input }),
        )
        .await;
    }

    for row in &rows {
        let case = row.case;
        let name = row.input["Name"].as_str().expect("a database name");
        let entry = listed_entry(&router, case, &json!({}), name)
            .await
            .unwrap_or_else(|| panic!("case {case}: {name} must be listed"));
        let read = ok(&router, "GetDatabase", &json!({ "Name": name })).await;

        assert_eq!(
            entry, read["Database"],
            "case {case}: an unprojected entry is the database's own read, got {entry:?} \
             against {:?}",
            read["Database"]
        );
        assert_eq!(
            entry["CreateTableDefaultPermissions"]
                .as_array()
                .map(Vec::len),
            Some(row.grants_held),
            "case {case}: expected {} grant(s) on the unprojected entry, got {:?}",
            row.grants_held,
            entry["CreateTableDefaultPermissions"]
        );
        for member in IDENTITY_OF_A_WHOLE_READ {
            assert!(
                entry.get(member).is_some_and(|held| !held.is_null()),
                "case {case}: an unprojected entry carries {member}, got {entry:?}"
            );
        }
    }
}
