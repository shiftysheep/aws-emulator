// SPDX-License-Identifier: CC0-1.0

//! What the Data Catalog REFUSES about a user-defined function: the definition it will not
//! store, the filter it will not apply, and the sentence it answers a function it holds none of
//! with.
//!
//! The rules under test:
//!
//! 1. A function governed by Lake Formation has to name the Amazon S3 location its artifacts
//!    live under: `UserDefinedFunctionInput.ArtifactLocation` is "Required when
//!    `GovernanceMode` is `LAKE_FORMATION`", so a write that would leave such a function stored
//!    without one is refused with `InvalidInputException` (HTTP 400) and nothing is stored — on
//!    the create that declares that governance and on a later write of the same function alike,
//!    the mode being fixed at the create.
//! 2. `GetUserDefinedFunctionsRequest$Pattern` is read as a REGULAR EXPRESSION exactly as
//!    written, so a value that is no expression is refused with `InvalidInputException` (HTTP
//!    400) carrying the statement the compile made about that very value, and a value that is
//!    one selects the function names it matches.
//! 3. A `FunctionName` the database holds no function under is `EntityNotFoundException` (HTTP
//!    400) stating that the function cannot be found, in fixed text naming neither the function
//!    the request addressed nor the database it looked in — on every surface that addresses one
//!    function by name.
//! 4. Every other refusal of this surface's INPUT is Glue's own, in the operation's modelled
//!    `InvalidInputException` (HTTP 400) and never in the cross-service constraint envelope: a
//!    name member supplied as null or empty, an `OwnerType` outside the enum its member targets,
//!    and a name the database already holds a function under — each in the fixed sentence this
//!    surface words that check with, naming nothing of the request.
//! 5. `MaxResults` is not held to the range its modelled type declares: a listing asking for no
//!    positive number of functions is served the default page rather than refused.
//!
//! Each suite is a TABLE whose rows differ along what its rule generalises over: which member of
//! a governed definition is missing, which class of syntax fault a pattern carries, and which
//! surface addresses the absent function. Every call goes over the wire through the shared
//! [`crate::wire`] harness.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    as_an_sdk_reports_it, call, emulator_on, error_code, error_message, ok, ACCOUNT_ID,
};

/// The database these suites write their functions into.
const DATABASE: &str = "udf_refusals";

/// The refusal a Lake Formation-governed definition carrying no artifact location earns.
const ARTIFACT_LOCATION_REQUIRED: &str = "LakeFormation-governed UDF requires artifactLocation";

/// The sentence every surface answers a function the database holds none of with.
const FUNCTION_NOT_FOUND: &str = "Cannot find function.";

/// The sentence a second create of one name in one database earns, which names no function.
const FUNCTION_ALREADY_EXISTS: &str = "Function already exists.";

/// The sentence a definition declaring an owner type outside the enum its member targets earns.
const OWNER_TYPE_NOT_VALID: &str = "Owner Type is not valid";

/// The sentence a function's OWN name member supplied as null or empty earns.
const FUNCTION_NAME_NULL_OR_EMPTY: &str = "Function name cannot be equal to null or empty";

/// The sentence a definition whose `FunctionName` is the EMPTY string earns: an empty component
/// of the path a function is addressed by.
const FUNCTION_PATH_NULL_OR_EMPTY: &str = "Some part of the path is null or an empty string.";

/// The sentence a definition carrying no `FunctionName` member at all earns.
const FUNCTION_NAME_REQUIRED: &str = "Name for function can not be null";

/// The sentence this surface refuses an empty `DatabaseName` with.
const DATABASE_NAME_NULL_OR_EMPTY: &str = "Database name cannot be equal to null or empty";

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

/// The function `name` as `GetUserDefinedFunction` reports it, or `Value::Null` for a name the
/// database holds no function under.
async fn read_function(router: &MultiServiceRouter, name: &str) -> Value {
    let (_, body) = call(
        router,
        "GetUserDefinedFunction",
        &json!({ "CatalogId": ACCOUNT_ID, "DatabaseName": DATABASE, "FunctionName": name }),
    )
    .await;
    body.get("UserDefinedFunction").cloned().unwrap_or(Value::Null)
}

/// One row of [`a_lake_formation_governed_definition_has_to_name_its_artifact_location`]: what
/// the row is, the function the create names, the `GovernanceMode` and the `ArtifactLocation`
/// its definition declares — `None` for a definition declaring neither — and whether the create
/// is refused.
type GovernanceRow = (
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    bool,
);

/// RULE 1: a definition declaring Lake Formation governance has to name its artifact location,
/// and one governed by IAM alone has nothing to name.
///
/// The rows differ along the governance the definition declares and whether it names the
/// location: the mode declared without one, the mode declared without one but with the resource
/// URIs that location would hold, the mode declared with one, the other mode without one, and the
/// definition that declares no mode at all.
#[tokio::test]
async fn a_lake_formation_governed_definition_has_to_name_its_artifact_location() {
    // (case, the function name, the GovernanceMode declared, the ArtifactLocation declared,
    // whether the create is refused).
    let rows: &[GovernanceRow] = &[
        (
            "lake formation governance with no artifact location",
            "governed_bare",
            Some("LAKE_FORMATION"),
            None,
            true,
        ),
        (
            "lake formation governance with resource uris but no location",
            "governed_uris",
            Some("LAKE_FORMATION"),
            None,
            true,
        ),
        (
            "lake formation governance with its artifact location",
            "governed_located",
            Some("LAKE_FORMATION"),
            Some("s3://lake/artifacts/"),
            false,
        ),
        (
            "iam-only governance with no artifact location",
            "iam_bare",
            Some("IAM_ONLY"),
            None,
            false,
        ),
        (
            "a definition declaring no governance at all",
            "defaulted",
            None,
            None,
            false,
        ),
    ];
    let router = emulator_with_database().await;
    for (case, name, governance, artifact_location, refused) in rows {
        let mut definition = json!({ "FunctionName": name, "ClassName": "com.example.Governed" });
        if *name == "governed_uris" {
            definition["ResourceUris"] =
                json!([{ "ResourceType": "JAR", "Uri": "s3://lake/artifacts/governed.jar" }]);
        }
        if let Some(governance) = governance {
            definition["GovernanceMode"] = json!(governance);
        }
        if let Some(artifact_location) = artifact_location {
            definition["ArtifactLocation"] = json!(artifact_location);
        }
        let (status, body) = call(
            &router,
            "CreateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionInput": definition,
            }),
        )
        .await;
        if *refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the create to be refused, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidInputException",
                "case {case:?}: expected InvalidInputException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                ARTIFACT_LOCATION_REQUIRED,
                "case {case:?}: expected {ARTIFACT_LOCATION_REQUIRED:?}, got {body}"
            );
            // Nothing is stored for a definition the catalog refused.
            let read = read_function(&router, name).await;
            assert_eq!(
                read,
                Value::Null,
                "case {case:?}: expected the refused definition to store nothing, got {read}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be accepted, got {status} with body {body}"
            );
            // The accepted definition reads back through the catalog's own read.
            let read = read_function(&router, name).await;
            assert_eq!(
                read.get("FunctionName").and_then(Value::as_str),
                Some(*name),
                "case {case:?}: expected the stored function to read back, got {read}"
            );
        }
    }
}

/// RULE 1 (the later write): the governance mode is fixed at the create, so a function created
/// under Lake Formation governance stays governed by it — and every write of its definition has
/// to go on naming the artifact location, while a function governed by IAM alone never names
/// one.
///
/// The rows differ along the governance the function was CREATED under and whether the update's
/// definition names the location.
#[tokio::test]
async fn an_update_cannot_leave_a_governed_function_without_its_artifact_location() {
    // (case, the function name, the GovernanceMode the create declares, whether the update names
    // the artifact location, whether the update is refused).
    let rows: &[(&str, &str, &str, bool, bool)] = &[
        (
            "an update of a governed function that drops the location",
            "governed_dropped",
            "LAKE_FORMATION",
            false,
            true,
        ),
        (
            "an update of a governed function that keeps the location",
            "governed_kept",
            "LAKE_FORMATION",
            true,
            false,
        ),
        (
            "an update of an iam-only function that names no location",
            "iam_updated",
            "IAM_ONLY",
            false,
            false,
        ),
    ];
    let router = emulator_with_database().await;
    for (case, name, governance, names_location, refused) in rows {
        let mut definition = json!({
            "FunctionName": name,
            "ClassName": "com.example.Created",
            "GovernanceMode": governance,
        });
        if *governance == "LAKE_FORMATION" {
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

        let mut update = json!({ "FunctionName": name, "ClassName": "com.example.Updated" });
        if *names_location {
            update["ArtifactLocation"] = json!("s3://lake/artifacts/v2/");
        }
        let (status, body) = call(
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
        let read = read_function(&router, name).await;
        if *refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the update to be refused, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidInputException",
                "case {case:?}: expected InvalidInputException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                ARTIFACT_LOCATION_REQUIRED,
                "case {case:?}: expected {ARTIFACT_LOCATION_REQUIRED:?}, got {body}"
            );
            // The refused update wrote nothing: the definition the create stored is intact.
            assert_eq!(
                read.get("ClassName").and_then(Value::as_str),
                Some("com.example.Created"),
                "case {case:?}: expected the refused update to leave the definition alone, got \
                 {read}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be accepted, got {status} with body {body}"
            );
            assert_eq!(
                read.get("ClassName").and_then(Value::as_str),
                Some("com.example.Updated"),
                "case {case:?}: expected the updated definition to read back, got {read}"
            );
        }
    }
}

/// RULE 2: the listing's `Pattern` is a regular expression, and a value that is no expression is
/// refused with the statement the compile made about it.
///
/// The rows differ along the CLASS of fault the value carries — a quantifier with nothing to
/// repeat, a group and a character class the value never closes, a closing parenthesis nothing
/// opened, a counted repetition whose bounds run backwards, an expression whose matcher is
/// larger than this service builds — and along where in the value the fault sits.
#[tokio::test]
async fn a_pattern_that_is_no_expression_is_refused_with_the_compilers_statement() {
    let router = emulator_with_database().await;
    ok(
        &router,
        "CreateUserDefinedFunction",
        &json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": DATABASE,
            "FunctionInput": { "FunctionName": "listed", "ClassName": "com.example.Listed" },
        }),
    )
    .await;

    // (case, the Pattern the listing sends, the whole sentence it earns).
    let rows: &[(&str, &str, &str)] = &[
        (
            "a quantifier with nothing to repeat",
            "*",
            "Invalid pattern syntax: error parsing regexp: missing argument to repetition \
             operator: `*`",
        ),
        (
            "a quantifier with nothing to repeat after an alternation",
            "listed|+",
            "Invalid pattern syntax: error parsing regexp: missing argument to repetition \
             operator: `+`",
        ),
        (
            "a group the pattern never closes",
            "(listed",
            "Invalid pattern syntax: error parsing regexp: missing closing ): `(listed`",
        ),
        (
            "a closing parenthesis nothing opened",
            "listed)",
            "Invalid pattern syntax: error parsing regexp: unexpected ): `listed)`",
        ),
        (
            "a character class the pattern never closes",
            "listed[a-z",
            "Invalid pattern syntax: error parsing regexp: missing closing ]: `[a-z`",
        ),
        (
            "a counted repetition whose bounds run backwards",
            "listed{2,1}",
            "Invalid pattern syntax: error parsing regexp: invalid repeat count: `{2,1}`",
        ),
        (
            // An expression that PARSES and whose matcher the catalog will not build: the
            // program it compiles to is larger than the ceiling every caller-written pattern of
            // this service compiles under.
            "an expression whose matcher is larger than the catalog builds",
            "(listed{200}){2000}",
            "Invalid pattern syntax: error parsing regexp: expression too large: \
             `(listed{200}){2000}`",
        ),
    ];
    for (case, pattern, expected) in rows {
        let (status, body) = call(
            &router,
            "GetUserDefinedFunctions",
            &json!({ "CatalogId": ACCOUNT_ID, "DatabaseName": DATABASE, "Pattern": pattern }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the listing to be refused, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {case:?}: expected InvalidInputException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            *expected,
            "case {case:?}: expected {expected:?}, got {body}"
        );
    }
}

/// RULE 2 (the other half): a `Pattern` that IS an expression filters the listing by it, every
/// function whose name the expression matches being reported.
///
/// The rows differ along the expression: one matching anything, a literal, an anchored one, a
/// character class and a quantifier, and one that matches no stored name.
#[tokio::test]
async fn a_pattern_that_is_an_expression_selects_the_names_it_matches() {
    let router = emulator_with_database().await;
    for name in ["alpha_one", "alpha_two", "beta_one"] {
        ok(
            &router,
            "CreateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionInput": { "FunctionName": name, "ClassName": "com.example.Listed" },
            }),
        )
        .await;
    }

    // (case, the Pattern, the names it selects, in the order the listing keeps them in).
    let rows: &[(&str, &str, &[&str])] = &[
        (
            "an expression matching any name",
            ".*",
            &["alpha_one", "alpha_two", "beta_one"],
        ),
        ("a literal name", "beta_one", &["beta_one"]),
        (
            "an expression anchored at the start",
            "^alpha",
            &["alpha_one", "alpha_two"],
        ),
        (
            "a character class and a quantifier",
            "a[a-z]+_two",
            &["alpha_two"],
        ),
        ("an expression matching nothing stored", "gamma", &[]),
    ];
    for (case, pattern, expected) in rows {
        let listed = ok(
            &router,
            "GetUserDefinedFunctions",
            &json!({ "CatalogId": ACCOUNT_ID, "DatabaseName": DATABASE, "Pattern": pattern }),
        )
        .await;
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

/// RULE 3: every surface addressing one function by name answers a name the database holds none
/// of with the one fixed sentence, which names neither the function nor the database.
///
/// The rows differ along the surface — the read, the update and the delete — and along the name
/// the request addresses: one never created, and one created and then deleted.
#[tokio::test]
async fn an_absent_function_is_refused_with_one_fixed_sentence() {
    let router = emulator_with_database().await;
    let deleted = "was_here";
    ok(
        &router,
        "CreateUserDefinedFunction",
        &json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": DATABASE,
            "FunctionInput": { "FunctionName": deleted, "ClassName": "com.example.Doomed" },
        }),
    )
    .await;
    ok(
        &router,
        "DeleteUserDefinedFunction",
        &json!({ "CatalogId": ACCOUNT_ID, "DatabaseName": DATABASE, "FunctionName": deleted }),
    )
    .await;

    for name in ["never_created", deleted] {
        for operation in [
            "GetUserDefinedFunction",
            "UpdateUserDefinedFunction",
            "DeleteUserDefinedFunction",
        ] {
            let case = format!("{operation} of {name}");
            let mut request = json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionName": name,
            });
            if operation == "UpdateUserDefinedFunction" {
                request["FunctionInput"] =
                    json!({ "FunctionName": name, "ClassName": "com.example.Updated" });
            }
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the call to be refused, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                "EntityNotFoundException",
                "case {case:?}: expected EntityNotFoundException, got {body}"
            );
            let message = error_message(&body);
            assert_eq!(
                message, FUNCTION_NOT_FOUND,
                "case {case:?}: expected {FUNCTION_NOT_FOUND:?}, got {body}"
            );
            assert!(
                !message.contains(name) && !message.contains(DATABASE),
                "case {case:?}: expected the sentence to name nothing of the request, got \
                 {message:?}"
            );
        }
    }
}

/// RULE 4 (the owner): "the owner type" of a function is a `PrincipalType`, so a definition
/// declaring a value outside that enum is refused in this surface's own words and nothing is
/// written.
///
/// The rows differ along the value declared: every member of the enum the model publishes
/// (com.amazonaws.glue#PrincipalType: GROUP | ROLE | USER, read off
/// `crate::ops::types::PRINCIPAL_TYPE_VALUES`), a value outside it, one of its members in
/// another case, and the definition that declares no owner type at all. Each row is submitted
/// to the create AND to the update, which take the same definition shape.
#[tokio::test]
async fn an_owner_type_outside_the_enum_its_member_targets_is_refused() {
    // (case, the OwnerType declared, whether the write is refused).
    let rows: &[(&str, Option<&str>, bool)] = &[
        ("the user principal type", Some("USER"), false),
        ("the role principal type", Some("ROLE"), false),
        ("the group principal type", Some("GROUP"), false),
        ("a principal type outside the enum", Some("TEAM"), true),
        ("a member of the enum in another case", Some("user"), true),
        ("a definition declaring no owner type", None, false),
    ];
    let router = emulator_with_database().await;
    for (index, (case, owner_type, refused)) in rows.iter().enumerate() {
        let name = format!("owned_{index}");
        let mut definition = json!({ "FunctionName": name, "ClassName": "com.example.Owned" });
        if let Some(owner_type) = owner_type {
            definition["OwnerType"] = json!(owner_type);
        }
        let (status, body) = call(
            &router,
            "CreateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionInput": definition,
            }),
        )
        .await;
        if *refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the create to be refused, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidInputException",
                "case {case:?}: expected InvalidInputException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                OWNER_TYPE_NOT_VALID,
                "case {case:?}: expected {OWNER_TYPE_NOT_VALID:?}, got {body}"
            );
            let read = read_function(&router, &name).await;
            assert_eq!(
                read,
                Value::Null,
                "case {case:?}: expected the refused definition to store nothing, got {read}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be accepted, got {status} with body {body}"
        );
        let read = read_function(&router, &name).await;
        assert_eq!(
            read.get("OwnerType").and_then(Value::as_str),
            *owner_type,
            "case {case:?}: expected the stored owner type to read back, got {read}"
        );

        // The UPDATE takes the same definition shape, so it asks the same question of it: the
        // accepted function above is updated to each row's owner type in turn.
        for (update_case, update_owner_type, update_refused) in rows {
            let mut update = json!({ "FunctionName": name, "ClassName": "com.example.Updated" });
            if let Some(update_owner_type) = update_owner_type {
                update["OwnerType"] = json!(update_owner_type);
            }
            let (status, body) = call(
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
            let expected_status = if *update_refused { 400 } else { 200 };
            assert_eq!(
                status, expected_status,
                "case {update_case:?} on the update: expected {expected_status}, got {status} \
                 with body {body}"
            );
            if *update_refused {
                assert_eq!(
                    error_message(&body),
                    OWNER_TYPE_NOT_VALID,
                    "case {update_case:?} on the update: expected {OWNER_TYPE_NOT_VALID:?}, got \
                     {body}"
                );
            }
        }
    }
}

/// RULE 4 (the taken name): a second create of one name in one database is refused in fixed
/// text that names neither the function nor the database, and the function the first create
/// stored stays as it was. An update that RENAMES a function onto a name the database already
/// holds is the same collision, stated the same way.
#[tokio::test]
async fn a_name_the_database_already_holds_is_refused_in_fixed_text() {
    let router = emulator_with_database().await;
    for name in ["taken", "other"] {
        ok(
            &router,
            "CreateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionInput": { "FunctionName": name, "ClassName": "com.example.First" },
            }),
        )
        .await;
    }

    // (case, the request that collides with the stored name).
    let rows: &[(&str, &str, Value)] = &[
        (
            "a second create of the taken name",
            "CreateUserDefinedFunction",
            json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionInput": { "FunctionName": "taken", "ClassName": "com.example.Second" },
            }),
        ),
        (
            "an update renaming another function onto the taken name",
            "UpdateUserDefinedFunction",
            json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionName": "other",
                "FunctionInput": { "FunctionName": "taken", "ClassName": "com.example.Renamed" },
            }),
        ),
    ];
    for (case, operation, request) in rows {
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the collision to be refused, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "AlreadyExistsException",
            "case {case:?}: expected AlreadyExistsException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            FUNCTION_ALREADY_EXISTS,
            "case {case:?}: expected {FUNCTION_ALREADY_EXISTS:?}, got {body}"
        );
        // The definition the first create stored is untouched by the refused write.
        let read = read_function(&router, "taken").await;
        assert_eq!(
            read.get("ClassName").and_then(Value::as_str),
            Some("com.example.First"),
            "case {case:?}: expected the stored function to be left alone, got {read}"
        );
    }
}

/// RULE 4 (the name members): a name member this surface was given no value for — the member
/// left out, or supplied as the empty string — is refused in the sentence this surface words
/// that check with, in its own modelled error rather than in the cross-service constraint
/// envelope.
///
/// The rows differ along WHICH member carries no value (the function's own name, the name
/// inside the definition a write submits, the database the function lives in), along HOW it
/// carries none (absent or empty), and along the surface that reads it.
#[tokio::test]
async fn a_name_member_given_no_value_is_refused_in_this_surfaces_own_words() {
    let router = emulator_with_database().await;
    // (case, the operation, the request, the sentence it earns).
    let rows: &[(&str, &str, Value, &str)] = &[
        (
            "a read whose function name is the empty string",
            "GetUserDefinedFunction",
            json!({ "CatalogId": ACCOUNT_ID, "DatabaseName": DATABASE, "FunctionName": "" }),
            FUNCTION_NAME_NULL_OR_EMPTY,
        ),
        (
            "a delete whose function name is the empty string",
            "DeleteUserDefinedFunction",
            json!({ "CatalogId": ACCOUNT_ID, "DatabaseName": DATABASE, "FunctionName": "" }),
            FUNCTION_NAME_NULL_OR_EMPTY,
        ),
        (
            "a delete carrying no function name at all",
            "DeleteUserDefinedFunction",
            json!({ "CatalogId": ACCOUNT_ID, "DatabaseName": DATABASE }),
            FUNCTION_NAME_NULL_OR_EMPTY,
        ),
        (
            "a create whose definition names the empty string",
            "CreateUserDefinedFunction",
            json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionInput": { "FunctionName": "", "ClassName": "com.example.Nameless" },
            }),
            FUNCTION_PATH_NULL_OR_EMPTY,
        ),
        (
            "a create whose definition carries no name at all",
            "CreateUserDefinedFunction",
            json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionInput": { "ClassName": "com.example.Nameless" },
            }),
            FUNCTION_NAME_REQUIRED,
        ),
        (
            "a delete whose database name is the empty string",
            "DeleteUserDefinedFunction",
            json!({ "CatalogId": ACCOUNT_ID, "DatabaseName": "", "FunctionName": "whatever" }),
            DATABASE_NAME_NULL_OR_EMPTY,
        ),
        (
            "a create whose database name is the empty string",
            "CreateUserDefinedFunction",
            json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": "",
                "FunctionInput": { "FunctionName": "named", "ClassName": "com.example.Named" },
            }),
            DATABASE_NAME_NULL_OR_EMPTY,
        ),
    ];
    for (case, operation, request, expected) in rows {
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {case:?}: expected InvalidInputException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            *expected,
            "case {case:?}: expected {expected:?}, got {body}"
        );
    }
}

/// RULE 5: the listing does not hold `MaxResults` to the range its modelled type declares — a
/// request asking for no positive number of functions states no page size of its own and is
/// served the default page, a size above that range is served as asked, and only a size above
/// the bound the catalog's getters enforce is refused.
///
/// The rows differ along the page size: zero, a negative value, each published bound of the
/// modelled range (1 and 100), a size that truncates the enumeration, the top the getters
/// admit, and one past it — the pair that makes the bound itself assertable.
#[tokio::test]
async fn a_page_size_outside_the_modelled_range_is_served_rather_than_refused() {
    let router = emulator_with_database().await;
    let stored = ["page_one", "page_three", "page_two"];
    for name in stored {
        ok(
            &router,
            "CreateUserDefinedFunction",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "FunctionInput": { "FunctionName": name, "ClassName": "com.example.Paged" },
            }),
        )
        .await;
    }

    // (case, the MaxResults the listing asks for, how many functions the page holds — `None`
    // for a size the listing refuses). The modelled range of `CatalogGetterPageSize` is 1..100
    // (`smithy_query(query="shape",shape="CatalogGetterPageSize")`), so 1 and 100 are its
    // published bounds and 0, -1, 1000 and 1001 are outside it; the catalog's getters serve a
    // page of up to a thousand.
    let rows: &[(&str, i64, Option<usize>)] = &[
        ("a page size of zero", 0, Some(stored.len())),
        ("a negative page size", -1, Some(stored.len())),
        ("the bottom of the modelled range", 1, Some(1)),
        ("a page size that truncates the enumeration", 2, Some(2)),
        ("the top of the modelled range", 100, Some(stored.len())),
        (
            "the largest page the catalog's getters serve",
            1000,
            Some(stored.len()),
        ),
        ("a page size past that bound", 1001, None),
    ];
    for (case, max_results, expected) in rows {
        let (status, body) = call(
            &router,
            "GetUserDefinedFunctions",
            &json!({
                "CatalogId": ACCOUNT_ID,
                "DatabaseName": DATABASE,
                "Pattern": ".*",
                "MaxResults": max_results,
            }),
        )
        .await;
        let Some(expected) = expected else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the page size to be refused, got {status} with body \
                 {body}"
            );
            assert!(
                as_an_sdk_reports_it(&body).contains("1000"),
                "case {case:?}: expected the refusal to name the bound it missed, got {body}"
            );
            continue;
        };
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to be served, got {status} with body {body}"
        );
        let listed = body
            .get("UserDefinedFunctions")
            .and_then(Value::as_array)
            .map(Vec::len);
        assert_eq!(
            listed,
            Some(*expected),
            "case {case:?}: expected {expected} functions, got {body}"
        );
        // A page that stopped short of the enumeration continues it, and one that reached its
        // end continues nothing — so the size asked for was really applied.
        let continues = body.get("NextToken").is_some();
        assert_eq!(
            continues,
            *expected < stored.len(),
            "case {case:?}: expected a continuation token only for a truncated page, got {body}"
        );
    }
}
