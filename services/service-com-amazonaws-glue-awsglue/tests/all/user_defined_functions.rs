// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Data Catalog's USER-DEFINED FUNCTIONS and for `DeleteSchema`.
//!
//! The rules under test:
//!
//! 1. A user-defined function is a resource OF a catalog database: `CreateUserDefinedFunction`
//!    stores the whole `FunctionInput` in the database its `DatabaseName` names, and
//!    `GetUserDefinedFunction` reads back exactly what was persisted — attributed to the
//!    catalog and the database that hold it — while `GetUserDefinedFunctions` reports the same
//!    projection for every function the listing selects.
//!    `UpdateUserDefinedFunction` takes the WHOLE definition over again, so it overwrites every
//!    member it carries and clears the ones it omits, and `DeleteUserDefinedFunction` takes the
//!    record out, after which the read answers `EntityNotFoundException`.
//! 2. The namespace is the DATABASE: a second create of one name in one database is refused
//!    with `AlreadyExistsException`, while the same name in ANOTHER database is a different
//!    function; a database the catalog does not hold holds no function at all.
//! 3. `DeleteSchema` "deletes the entire schema set, including the schema set and all of its
//!    versions": the set enters `DELETING`, which is what the `GetSchema` its own documentation
//!    points a caller at reports, and a second delete of a set already draining is refused with
//!    `ConcurrentModificationException`.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: which members
//! the definition carries, which database holds the function, the pattern a listing selects
//! with, and how the schema set is addressed. Every call goes over the wire through the shared
//! [`crate::wire`] harness.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator_on, error_code, ok, ACCOUNT_ID};

/// The two databases the function suites write into, so "the same name in another database" is
/// a case the table can state.
const DATABASE: &str = "udf_estate";
const OTHER_DATABASE: &str = "udf_other";

/// A router over a fresh engine, with the two databases above created through the catalog's own
/// `CreateDatabase` — so nothing is seeded straight into the store and every precondition of
/// these suites is one a client could have established.
async fn emulator_with_databases() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine);
    for database in [DATABASE, OTHER_DATABASE] {
        ok(
            &router,
            "CreateDatabase",
            &json!({ "CatalogId": ACCOUNT_ID, "DatabaseInput": { "Name": database } }),
        )
        .await;
    }
    router
}

/// The `FunctionInput` a row declares, as the catalog takes it.
fn function_input(name: &str, class_name: &str, uris: &[&str]) -> Value {
    json!({
        "FunctionName": name,
        "ClassName": class_name,
        "OwnerName": "platform",
        "OwnerType": "USER",
        "ResourceUris": uris
            .iter()
            .map(|uri| json!({ "ResourceType": "JAR", "Uri": uri }))
            .collect::<Vec<Value>>(),
    })
}

/// RULE 1: what a create stored is what every later read of the function reports, member for
/// member, and an update replaces the whole definition.
///
/// The rows differ along the members the definition carries: a function with resource URIs, one
/// with none, and one whose class is another.
#[tokio::test]
async fn a_function_reads_back_as_it_was_created_and_an_update_replaces_it() {
    let rows: &[(&str, &str, &str, &[&str])] = &[
        (
            "a function with one resource uri",
            "redact",
            "com.example.Redact",
            &["s3://sim2real-lake/jars/redact.jar"],
        ),
        (
            "a function with no resource uri at all",
            "normalise",
            "com.example.Normalise",
            &[],
        ),
        (
            "a function with two resource uris",
            "enrich",
            "com.example.Enrich",
            &[
                "s3://sim2real-lake/jars/enrich.jar",
                "s3://sim2real-lake/jars/shared.jar",
            ],
        ),
    ];
    let router = emulator_with_databases().await;
    for (case, name, class_name, uris) in rows {
        ok(
            &router,
            "CreateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionInput": function_input(name, class_name, uris),
            }),
        )
        .await;
        let read = ok(
            &router,
            "GetUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionName": name,
            }),
        )
        .await;
        let function = read
            .get("UserDefinedFunction")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            function.get("FunctionName").and_then(Value::as_str),
            Some(*name),
            "case {case:?}: expected the stored name, got {read}"
        );
        assert_eq!(
            function.get("ClassName").and_then(Value::as_str),
            Some(*class_name),
            "case {case:?}: expected the stored class name, got {read}"
        );
        assert_eq!(
            function.get("DatabaseName").and_then(Value::as_str),
            Some(DATABASE),
            "case {case:?}: expected the function attributed to its database, got {read}"
        );
        assert_eq!(
            function.get("CatalogId").and_then(Value::as_str),
            Some(ACCOUNT_ID),
            "case {case:?}: expected the function attributed to its catalog, got {read}"
        );
        assert_eq!(
            function
                .get("ResourceUris")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(uris.len()),
            "case {case:?}: expected {} resource uris, got {read}",
            uris.len()
        );
        assert!(
            function.get("CreateTime").is_some(),
            "case {case:?}: expected the catalog to record when it stored the function, got \
             {read}"
        );

        // The update takes the WHOLE definition over again: the members it carries are
        // overwritten and the ones it omits are cleared.
        ok(
            &router,
            "UpdateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionName": name,
                "FunctionInput": { "FunctionName": name, "ClassName": "com.example.Updated" },
            }),
        )
        .await;
        let read = ok(
            &router,
            "GetUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionName": name,
            }),
        )
        .await;
        assert_eq!(
            read.pointer("/UserDefinedFunction/ClassName")
                .and_then(Value::as_str),
            Some("com.example.Updated"),
            "case {case:?}: expected the updated class name, got {read}"
        );
        assert_eq!(
            read.pointer("/UserDefinedFunction/OwnerName")
                .and_then(Value::as_str),
            None,
            "case {case:?}: expected the omitted owner to be cleared, got {read}"
        );

        // The delete takes it out, and the read then answers the catalog's own miss.
        ok(
            &router,
            "DeleteUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionName": name,
            }),
        )
        .await;
        let (status, body) = call(
            &router,
            "GetUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionName": name,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a miss after the delete, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "EntityNotFoundException",
            "case {case:?}: expected EntityNotFoundException after the delete, got {body}"
        );
    }
}

/// RULE 2: the namespace is the DATABASE — one name twice in one database collides, the same
/// name in another database does not, and a database the catalog does not hold holds no
/// function at all.
#[tokio::test]
async fn a_functions_name_is_taken_only_inside_its_own_database() {
    let router = emulator_with_databases().await;
    let name = "shared_name";
    ok(
        &router,
        "CreateUserDefinedFunction",
        &json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": DATABASE,
            "FunctionInput": function_input(name, "com.example.First", &[]),
        }),
    )
    .await;

    // (case, the database the second create names, the error code it earns — `None` for a
    // create the catalog accepts).
    let rows: &[(&str, &str, Option<&str>)] = &[
        (
            "the same name in the same database",
            DATABASE,
            Some("AlreadyExistsException"),
        ),
        ("the same name in another database", OTHER_DATABASE, None),
        (
            "a database the catalog does not hold",
            "no_such_database",
            Some("EntityNotFoundException"),
        ),
    ];
    for (case, database, expected) in rows {
        let (status, body) = call(
            &router,
            "CreateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "FunctionInput": function_input(name, "com.example.Second", &[]),
            }),
        )
        .await;
        match expected {
            Some(code) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the create to be refused, got {status} with body \
                     {body}"
                );
                assert_eq!(
                    error_code(&body),
                    *code,
                    "case {case:?}: expected {code}, got {body}"
                );
            }
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be accepted, got {status} with body {body}"
            ),
        }
    }

    // A create carrying a definition with no name at all names no function, so nothing is
    // stored for it.
    let (status, body) = call(
        &router,
        "CreateUserDefinedFunction",
        &json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": DATABASE,
            "FunctionInput": { "ClassName": "com.example.Nameless" },
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "expected a definition with no FunctionName to be refused, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidInputException",
        "expected InvalidInputException for a definition with no FunctionName, got {body}"
    );
}

/// RULE 1 (the listing half): `GetUserDefinedFunctions` reports the functions the `Pattern`
/// selects, in name order, scoped to the database the request names or to every database of the
/// catalog.
///
/// The rows differ along the pattern, the database scope and how many functions each selects.
#[tokio::test]
async fn the_listing_reports_the_functions_the_pattern_selects() {
    let router = emulator_with_databases().await;
    for (database, name) in [
        (DATABASE, "alpha_one"),
        (DATABASE, "alpha_two"),
        (DATABASE, "beta_one"),
        (OTHER_DATABASE, "gamma_one"),
    ] {
        ok(
            &router,
            "CreateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": database,
                "FunctionInput": function_input(name, "com.example.Listed", &[]),
            }),
        )
        .await;
    }

    // (case, the database scope — `None` for every database of the catalog, the pattern, the
    // names it reports in order). The pattern is a regular expression, matched against each
    // function's name.
    let rows: &[(&str, Option<&str>, &str, &[&str])] = &[
        (
            "every function of one database",
            Some(DATABASE),
            ".*",
            &["alpha_one", "alpha_two", "beta_one"],
        ),
        (
            "a prefix pattern inside one database",
            Some(DATABASE),
            "alpha.*",
            &["alpha_one", "alpha_two"],
        ),
        (
            "a pattern that selects nothing",
            Some(DATABASE),
            "delta.*",
            &[],
        ),
        (
            "every function of every database of the catalog",
            None,
            ".*",
            &["alpha_one", "alpha_two", "beta_one", "gamma_one"],
        ),
    ];
    for (case, database, pattern, expected) in rows {
        let mut request = json!({ "CatalogId": ACCOUNT_ID, "Pattern": pattern });
        if let Some(database) = database {
            request["DatabaseName"] = json!(database);
        }
        let listed = ok(&router, "GetUserDefinedFunctions", &request).await;
        let names: Vec<String> = listed
            .get("UserDefinedFunctions")
            .and_then(Value::as_array)
            .map(|functions| {
                functions
                    .iter()
                    .filter_map(|function| {
                        function
                            .get("FunctionName")
                            .and_then(Value::as_str)
                            .map(ToString::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            names, *expected,
            "case {case:?}: expected {expected:?}, got {names:?} from {listed}"
        );
    }
}

/// RULE 3: `DeleteSchema` puts the schema set into `DELETING`, which the read its own
/// documentation points a caller at reports, and a second delete of a draining set is refused.
///
/// The rows differ along how the `SchemaId` addresses the set: by the registry-and-schema pair
/// and by the set's own ARN.
#[tokio::test]
async fn deleting_a_schema_set_drains_it_and_a_second_delete_is_refused() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine);
    let registry = "deletions";
    ok(
        &router,
        "CreateRegistry",
        &json!({ "RegistryName": registry }),
    )
    .await;
    // (case, the schema name, whether the delete addresses the set by its ARN).
    let rows: &[(&str, &str, bool)] = &[
        ("addressed by the registry and schema names", "by_name", false),
        ("addressed by the schema set's own ARN", "by_arn", true),
    ];
    for (case, schema, by_arn) in rows {
        let created = ok(
            &router,
            "CreateSchema",
            &json!({
                "RegistryId": { "RegistryName": registry },
                "SchemaName": schema,
                "DataFormat": "AVRO",
                "SchemaDefinition": r#"{"type":"string"}"#,
            }),
        )
        .await;
        let schema_arn = created
            .get("SchemaArn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let schema_id = if *by_arn {
            json!({ "SchemaArn": schema_arn })
        } else {
            json!({ "RegistryName": registry, "SchemaName": schema })
        };

        let deleted = ok(&router, "DeleteSchema", &json!({ "SchemaId": schema_id })).await;
        assert_eq!(
            deleted.get("SchemaName").and_then(Value::as_str),
            Some(*schema),
            "case {case:?}: expected the delete to name the schema it accepted, got {deleted}"
        );
        assert_eq!(
            deleted.get("Status").and_then(Value::as_str),
            Some("DELETING"),
            "case {case:?}: expected the delete to report the draining status, got {deleted}"
        );
        assert_eq!(
            deleted.get("SchemaArn").and_then(Value::as_str),
            Some(schema_arn.as_str()),
            "case {case:?}: expected the delete to report the set's ARN, got {deleted}"
        );

        // "To get the status of the delete operation, you can call the GetSchema API after the
        // asynchronous call": the record is still read, in the status the delete put it in.
        let read = ok(
            &router,
            "GetSchema",
            &json!({ "SchemaId": { "SchemaArn": schema_arn } }),
        )
        .await;
        assert_eq!(
            read.get("SchemaStatus").and_then(Value::as_str),
            Some("DELETING"),
            "case {case:?}: expected GetSchema to report the delete's progress, got {read}"
        );

        // The write this second request asks for is the one already under way.
        let (status, body) = call(
            &router,
            "DeleteSchema",
            &json!({ "SchemaId": { "SchemaArn": schema_arn } }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a second delete to be refused, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "ConcurrentModificationException",
            "case {case:?}: expected ConcurrentModificationException, got {body}"
        );

        // A draining set serves no WRITE either: registering a further version against it is
        // refused as a set that is not there.
        let (status, body) = call(
            &router,
            "RegisterSchemaVersion",
            &json!({
                "SchemaId": { "SchemaArn": schema_arn },
                "SchemaDefinition": r#"{"type":"long"}"#,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a draining set to serve no registration, got {status} with \
             body {body}"
        );
        assert_eq!(
            error_code(&body),
            "EntityNotFoundException",
            "case {case:?}: expected EntityNotFoundException for a draining set, got {body}"
        );
    }

    // A `SchemaId` naming a set this endpoint holds none of is the schema's own miss, and one
    // naming a registry it holds none of is the REGISTRY's.
    for (case, schema_id, expected) in [
        (
            "a schema the registry does not hold",
            json!({ "RegistryName": registry, "SchemaName": "absent" }),
            "EntityNotFoundException",
        ),
        (
            "a registry this endpoint does not hold",
            json!({ "RegistryName": "no-such-registry", "SchemaName": "absent" }),
            "EntityNotFoundException",
        ),
    ] {
        let (status, body) = call(&router, "DeleteSchema", &json!({ "SchemaId": schema_id })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the delete to be refused, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            expected,
            "case {case:?}: expected {expected}, got {body}"
        );
    }
}
