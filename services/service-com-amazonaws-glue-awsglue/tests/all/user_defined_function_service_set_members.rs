// SPDX-License-Identifier: CC0-1.0

//! The members the Data Catalog itself fills in on a USER-DEFINED FUNCTION, as every read of one
//! reports them.
//!
//! The rule under test: a read of a stored resource reports each member the service populates
//! itself, so a definition that left one out reads back as the documented default rather than as
//! an absent member — a function whose definition declared no `FunctionType` is a regular
//! function, one whose definition declared no `GovernanceMode` is governed by IAM alone
//! (`UserDefinedFunctionInput.GovernanceMode`: "If you don't specify a value, the default is
//! `IAM_ONLY`"), and one carrying no resource URI carries the EMPTY `ResourceUris` list. The
//! same projection answers `GetUserDefinedFunction` and `GetUserDefinedFunctions`, and the
//! listing's `FunctionType` filter judges a function by the very type a read of it reports. The
//! one difference between the two surfaces is how they SPELL that type: the single read names
//! the modelled enum value (`REGULAR_FUNCTION`) and the multi-function listing the catalog's
//! camel-case spelling of the same type (`RegularFunction`).
//!
//! `ArtifactLocation` is reported conditionally, as `UserDefinedFunction.ArtifactLocation`
//! states: "Glue returns this field only for functions whose `GovernanceMode` is
//! `LAKE_FORMATION`".
//!
//! The suites are TABLES whose rows differ along which of the three members the definition
//! declares and which value it declares — every modelled `FunctionType`
//! (com.amazonaws.glue#FunctionType: REGULAR_FUNCTION | AGGREGATE_FUNCTION | STORED_PROCEDURE)
//! and every modelled `GovernanceMode` (com.amazonaws.glue#GovernanceMode: IAM_ONLY |
//! LAKE_FORMATION) is a row, together with the definition that declares neither.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator_on, ok, ACCOUNT_ID};

/// The database the functions of these suites live in.
const DATABASE: &str = "udf_service_set";

/// What a read reports when the definition declared no function type, and what the listing's
/// filter therefore selects such a function by.
const DEFAULT_FUNCTION_TYPE: &str = "REGULAR_FUNCTION";

/// The same type as the MULTI-function listing names it, in the catalog's camel-case spelling.
const LISTED_DEFAULT_FUNCTION_TYPE: &str = "RegularFunction";

/// What a read reports when the definition declared no governance mode.
const DEFAULT_GOVERNANCE_MODE: &str = "IAM_ONLY";

/// A router over a fresh engine holding one database, created through `CreateDatabase` so every
/// precondition is one a client could have established.
async fn emulator_with_database() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine);
    ok(
        &router,
        "CreateDatabase",
        &json!({ "CatalogId": ACCOUNT_ID, "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    router
}

/// The function `name` as `GetUserDefinedFunction` reports it.
async fn read_function(router: &MultiServiceRouter, name: &str) -> Value {
    ok(
        router,
        "GetUserDefinedFunction",
        &json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": DATABASE,
            "FunctionName": name,
        }),
    )
    .await
    .get("UserDefinedFunction")
    .cloned()
    .unwrap_or(Value::Null)
}

/// The function `name` as `GetUserDefinedFunctions` reports it, which must be the same
/// projection the single read reports.
async fn list_function(router: &MultiServiceRouter, name: &str) -> Value {
    let listed = ok(
        router,
        "GetUserDefinedFunctions",
        &json!({ "CatalogId": ACCOUNT_ID, "DatabaseName": DATABASE, "Pattern": ".*" }),
    )
    .await;
    listed
        .get("UserDefinedFunctions")
        .and_then(Value::as_array)
        .and_then(|functions| {
            functions
                .iter()
                .find(|function| function.get("FunctionName").and_then(Value::as_str) == Some(name))
                .cloned()
        })
        .unwrap_or(Value::Null)
}

/// One row of [`every_read_of_a_function_reports_the_members_the_catalog_fills_in`]: the
/// definition a create submits and what a read of the stored function then reports.
struct ReadRow {
    /// What this row is, as every assertion names it.
    case: &'static str,
    /// The definition the create submits.
    definition: Value,
    /// The `FunctionType` the single read reports, in the modelled enum's spelling, and the one
    /// the multi-function listing reports, in the catalog's camel-case spelling of the same
    /// type.
    function_type: &'static str,
    listed_function_type: &'static str,
    /// The `GovernanceMode` and the number of `ResourceUris` every read reports.
    governance_mode: &'static str,
    resource_uris: usize,
}

/// A read reports the function's type, its governance mode and its resource URIs whatever the
/// definition left out — on the single read and in the listing alike.
#[tokio::test]
async fn every_read_of_a_function_reports_the_members_the_catalog_fills_in() {
    let rows: Vec<ReadRow> = vec![
        ReadRow {
            case: "a definition declaring neither member and carrying no resource uri",
            definition: json!({ "FunctionName": "bare", "ClassName": "com.example.Bare" }),
            function_type: DEFAULT_FUNCTION_TYPE,
            listed_function_type: LISTED_DEFAULT_FUNCTION_TYPE,
            governance_mode: DEFAULT_GOVERNANCE_MODE,
            resource_uris: 0,
        },
        ReadRow {
            case: "a definition declaring the regular function type itself",
            definition: json!({
                "FunctionName": "regular",
                "ClassName": "com.example.Regular",
                "FunctionType": "REGULAR_FUNCTION",
                "ResourceUris": [{ "ResourceType": "JAR", "Uri": "s3://lake/jars/regular.jar" }],
            }),
            function_type: "REGULAR_FUNCTION",
            listed_function_type: LISTED_DEFAULT_FUNCTION_TYPE,
            governance_mode: DEFAULT_GOVERNANCE_MODE,
            resource_uris: 1,
        },
        ReadRow {
            case: "a definition declaring the aggregate function type",
            definition: json!({
                "FunctionName": "aggregate",
                "ClassName": "com.example.Aggregate",
                "FunctionType": "AGGREGATE_FUNCTION",
            }),
            function_type: "AGGREGATE_FUNCTION",
            listed_function_type: "AggregateFunction",
            governance_mode: DEFAULT_GOVERNANCE_MODE,
            resource_uris: 0,
        },
        ReadRow {
            case: "a definition declaring the stored procedure type and iam-only governance",
            definition: json!({
                "FunctionName": "procedure",
                "ClassName": "com.example.Procedure",
                "FunctionType": "STORED_PROCEDURE",
                "GovernanceMode": "IAM_ONLY",
                "ResourceUris": [
                    { "ResourceType": "JAR", "Uri": "s3://lake/jars/one.jar" },
                    { "ResourceType": "FILE", "Uri": "s3://lake/files/two.txt" },
                ],
            }),
            function_type: "STORED_PROCEDURE",
            listed_function_type: "StoredProcedure",
            governance_mode: "IAM_ONLY",
            resource_uris: 2,
        },
        ReadRow {
            case: "a definition declaring lake formation governance and its artifact location",
            definition: json!({
                "FunctionName": "governed",
                "ClassName": "com.example.Governed",
                "GovernanceMode": "LAKE_FORMATION",
                "ArtifactLocation": "s3://lake/artifacts/",
                "ResourceUris": [
                    { "ResourceType": "JAR", "Uri": "s3://lake/artifacts/governed.jar" },
                ],
            }),
            function_type: DEFAULT_FUNCTION_TYPE,
            listed_function_type: LISTED_DEFAULT_FUNCTION_TYPE,
            governance_mode: "LAKE_FORMATION",
            resource_uris: 1,
        },
    ];
    let router = emulator_with_database().await;
    for ReadRow {
        case,
        definition,
        function_type,
        listed_function_type,
        governance_mode,
        resource_uris,
    } in &rows
    {
        let name = definition
            .get("FunctionName")
            .and_then(Value::as_str)
            .expect("every row names its function")
            .to_string();
        ok(
            &router,
            "CreateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionInput": definition,
            }),
        )
        .await;

        for (surface, expected_type, read) in [
            (
                "GetUserDefinedFunction",
                *function_type,
                read_function(&router, &name).await,
            ),
            (
                "GetUserDefinedFunctions",
                *listed_function_type,
                list_function(&router, &name).await,
            ),
        ] {
            assert_eq!(
                read.get("FunctionType").and_then(Value::as_str),
                Some(expected_type),
                "case {case:?} on {surface}: expected FunctionType {expected_type}, got {read}"
            );
            assert_eq!(
                read.get("GovernanceMode").and_then(Value::as_str),
                Some(*governance_mode),
                "case {case:?} on {surface}: expected GovernanceMode {governance_mode}, got \
                 {read}"
            );
            assert_eq!(
                read.get("ResourceUris").and_then(Value::as_array).map(Vec::len),
                Some(*resource_uris),
                "case {case:?} on {surface}: expected {resource_uris} resource uris, got {read}"
            );
            // "Glue returns this field only for functions whose GovernanceMode is
            // LAKE_FORMATION".
            let artifact_location = read.get("ArtifactLocation").and_then(Value::as_str);
            if *governance_mode == "LAKE_FORMATION" {
                assert_eq!(
                    artifact_location,
                    definition.get("ArtifactLocation").and_then(Value::as_str),
                    "case {case:?} on {surface}: expected the governed function's artifact \
                     location, got {read}"
                );
            } else {
                assert_eq!(
                    artifact_location, None,
                    "case {case:?} on {surface}: expected no artifact location for a function \
                     governed by {governance_mode}, got {read}"
                );
            }
        }
    }
}

/// One row of [`an_update_leaves_a_function_with_the_members_the_catalog_fills_in`]: what the
/// create declares, what the update submits, and what the read then reports.
struct UpdateRow {
    /// What this row is, as every assertion names it.
    case: &'static str,
    /// The `GovernanceMode` the CREATE declares, or `None` for a create that declares none.
    created_governance: Option<&'static str>,
    /// The `FunctionType` the CREATE declares.
    created_type: &'static str,
    /// The definition the UPDATE submits.
    update: Value,
    /// The `FunctionType` and the resource-uri count a read reports after the update.
    function_type: &'static str,
    resource_uris: usize,
}

/// An UPDATE submits the whole definition over again, so the members it omits read back as the
/// defaults the catalog fills in — except the GOVERNANCE MODE, which
/// `UserDefinedFunctionInput.GovernanceMode` states cannot be changed after the function is
/// created and so stays exactly as the create set it.
#[tokio::test]
async fn an_update_leaves_a_function_with_the_members_the_catalog_fills_in() {
    let rows: Vec<UpdateRow> = vec![
        UpdateRow {
            case: "an update that declares nothing but the class",
            created_governance: None,
            created_type: "AGGREGATE_FUNCTION",
            update: json!({ "FunctionName": "cleared", "ClassName": "com.example.Updated" }),
            function_type: DEFAULT_FUNCTION_TYPE,
            resource_uris: 0,
        },
        UpdateRow {
            case: "an update that declares another function type and a resource uri",
            created_governance: None,
            created_type: "REGULAR_FUNCTION",
            update: json!({
                "FunctionName": "retyped",
                "ClassName": "com.example.Updated",
                "FunctionType": "STORED_PROCEDURE",
                "ResourceUris": [{ "ResourceType": "JAR", "Uri": "s3://lake/jars/new.jar" }],
            }),
            function_type: "STORED_PROCEDURE",
            resource_uris: 1,
        },
        UpdateRow {
            case: "an update of a lake formation governed function that declares no governance",
            created_governance: Some("LAKE_FORMATION"),
            created_type: "REGULAR_FUNCTION",
            // The artifact location is "Required when GovernanceMode is LAKE_FORMATION"
            // (`UserDefinedFunctionInput.ArtifactLocation`), and this function stays governed by
            // Lake Formation whatever the update declares, so the definition it submits names
            // the location too.
            update: json!({
                "FunctionName": "still_governed",
                "ClassName": "com.example.Updated",
                "ArtifactLocation": "s3://lake/artifacts/",
            }),
            function_type: DEFAULT_FUNCTION_TYPE,
            resource_uris: 0,
        },
    ];
    let router = emulator_with_database().await;
    for UpdateRow {
        case,
        created_governance,
        created_type,
        update,
        function_type,
        resource_uris,
    } in &rows
    {
        let name = update
            .get("FunctionName")
            .and_then(Value::as_str)
            .expect("every row names its function")
            .to_string();
        let mut definition = json!({
            "FunctionName": name,
            "ClassName": "com.example.Created",
            "FunctionType": created_type,
            "ResourceUris": [{ "ResourceType": "JAR", "Uri": "s3://lake/jars/created.jar" }],
        });
        if let Some(governance) = created_governance {
            definition["GovernanceMode"] = json!(governance);
            definition["ArtifactLocation"] = json!("s3://lake/artifacts/");
        }
        ok(
            &router,
            "CreateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionInput": definition,
            }),
        )
        .await;
        ok(
            &router,
            "UpdateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionName": name,
                "FunctionInput": update,
            }),
        )
        .await;

        let read = read_function(&router, &name).await;
        assert_eq!(
            read.get("FunctionType").and_then(Value::as_str),
            Some(*function_type),
            "case {case:?}: expected FunctionType {function_type} after the update, got {read}"
        );
        assert_eq!(
            read.get("ClassName").and_then(Value::as_str),
            update.get("ClassName").and_then(Value::as_str),
            "case {case:?}: expected the class the update submitted, got {read}"
        );
        assert_eq!(
            read.get("GovernanceMode").and_then(Value::as_str),
            Some(created_governance.unwrap_or(DEFAULT_GOVERNANCE_MODE)),
            "case {case:?}: expected the governance mode the create set, got {read}"
        );
        assert_eq!(
            read.get("ResourceUris").and_then(Value::as_array).map(Vec::len),
            Some(*resource_uris),
            "case {case:?}: expected {resource_uris} resource uris after the update, got {read}"
        );
    }
}

/// The listing's `FunctionType` filter judges a function by the type a read of it reports, so a
/// function whose definition declared no type is selected by the regular-function value and by
/// no other.
#[tokio::test]
async fn the_listing_filters_by_the_function_type_a_read_reports() {
    let router = emulator_with_database().await;
    for (name, declared_type) in [
        ("typeless", None),
        ("regular", Some("REGULAR_FUNCTION")),
        ("aggregate", Some("AGGREGATE_FUNCTION")),
        ("procedure", Some("STORED_PROCEDURE")),
    ] {
        let mut definition = json!({ "FunctionName": name, "ClassName": "com.example.Filtered" });
        if let Some(declared_type) = declared_type {
            definition["FunctionType"] = json!(declared_type);
        }
        ok(
            &router,
            "CreateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionInput": definition,
            }),
        )
        .await;
    }

    // (case, the FunctionType the listing filters by, the names it reports in order). Every
    // modelled FunctionType value is a row.
    let rows: &[(&str, Option<&str>, &[&str])] = &[
        (
            "no filter at all",
            None,
            &["aggregate", "procedure", "regular", "typeless"],
        ),
        (
            "the regular function type, which the typeless function is of too",
            Some("REGULAR_FUNCTION"),
            &["regular", "typeless"],
        ),
        (
            "the aggregate function type",
            Some("AGGREGATE_FUNCTION"),
            &["aggregate"],
        ),
        (
            "the stored procedure type",
            Some("STORED_PROCEDURE"),
            &["procedure"],
        ),
    ];
    for (case, function_type, expected) in rows {
        let mut request = json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": DATABASE,
            "Pattern": ".*",
        });
        if let Some(function_type) = function_type {
            request["FunctionType"] = json!(function_type);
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
