// SPDX-License-Identifier: CC0-1.0

//! Cloud Control API over the databases the AWS Glue Data Catalog holds.
//!
//! The rule every case here holds the service to: **a resource of a type another service of this
//! emulator owns is resolved, enumerated, provisioned, patched and removed in THAT service's own
//! state, whichever API created it — "you can use this action to return information about an
//! existing resource in your account and Amazon Web Services Region, whether those resources were
//! provisioned using Cloud Control API" (`GetResource`) — and it answers to the identifier the
//! type's schema declares.** For `AWS::Glue::Database` that identifier is the name the database
//! answers to in its Data Catalog, so a database `glue:CreateDatabase` wrote is one
//! `UpdateResource` patches — the patch landing in the catalog, where `glue:GetDatabase` reports
//! it — and one `DeleteResource` removed is one that service reports as not found.
//!
//! Both directions of that rule are asserted per row, because a store held privately by one side
//! shows up only in one of them: a database the OWNING service created being acted on through this
//! API, and a database this API created being read back through `glue:GetDatabase`.
//!
//! The rows differ along what the rule generalises over: which API the database came into being
//! through, which member of the definition the patch changes, which patch operation changes it
//! (`add`, `replace`, `remove`), the casing the request spells the name in (the catalog folds a
//! name when it stores one), and whether the database carries parameters at all.
//!
//! `iot_registry_read_through`, `ssm_parameter_read_through` and `native_resource_resolution` hold
//! the same rule for other owning services, so what is asserted across the suites is where a
//! resource LIVES rather than anything about one owning service.

use serde_json::{json, Map, Value};

use super::emulator::{code, descriptions, text, Emulator, STATUS_SUCCESS};

/// The type whose resources live in the AWS Glue Data Catalog.
const DATABASE: &str = "AWS::Glue::Database";

/// The property a resource model of that type carries the database's definition in, which is the
/// structure `glue:CreateDatabase` and `glue:UpdateDatabase` take it as.
const DATABASE_INPUT: &str = "DatabaseInput";

/// Which API a row's database came into being through — the axis the rule generalises over, since
/// a database of either provenance is the SAME database to both APIs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Through {
    /// The owning service's own API (`glue:CreateDatabase`).
    OwningApi,
    /// This service (`CreateResource`).
    CloudControl,
}

/// One row of the table: how the database came into being, the definition it was created with, the
/// patch that changes it, and the definition it holds afterwards.
struct Case {
    /// What this row is about.
    name: &'static str,
    /// Which API created the database.
    through: Through,
    /// The name the create stated, which the catalog folds when it stores it.
    stated_name: &'static str,
    /// The definition the create carried, beside the name.
    definition: fn() -> Value,
    /// The patch document the update carries.
    patch: fn() -> Value,
    /// The definition members the catalog holds once that patch has been applied, beside the name.
    patched: fn() -> Value,
}

/// The `DatabaseInput` of a create: the name it states and whatever else the row carries.
fn input(name: &str, definition: &Value) -> Value {
    let mut members = definition.as_object().cloned().unwrap_or_else(Map::new);
    members.insert("Name".to_string(), json!(name));
    Value::Object(members)
}

/// The database `glue:GetDatabase` reports, required to be answered.
async fn described(emulator: &Emulator, case: &str, name: &str) -> Value {
    let answered = emulator
        .glue_ok("GetDatabase", json!({ "Name": name }))
        .await;
    assert!(
        answered["Database"].is_object(),
        "case {case:?}: expected glue:GetDatabase to report a database, got {answered:?}"
    );
    answered["Database"].clone()
}

/// The members of a definition the catalog reports for `name`, compared against what a row states:
/// only the members the row is about, so a case states the definition it cares about rather than
/// every member a read reports.
fn holds(described: &Value, stated: &Value, case: &str) {
    for (member, expected) in stated.as_object().into_iter().flatten() {
        assert_eq!(
            described.get(member),
            Some(expected),
            "case {case:?}: expected glue:GetDatabase to report {member} as {expected:?}, got \
             {described:?}"
        );
    }
}

#[tokio::test]
async fn a_catalog_database_is_one_resource_through_both_apis() {
    let emulator = Emulator::with_glue();
    // One row per provenance and definition, each with the patch that changes it and the members
    // the database carries afterwards.
    let rows = [
        Case {
            name: "created through the owning API, its description replaced",
            through: Through::OwningApi,
            stated_name: "cc-glue-database-0",
            definition: || json!({ "Description": "before" }),
            patch: || json!([{
                "op": "replace",
                "path": "/DatabaseInput/Description",
                "value": "after",
            }]),
            patched: || json!({ "Description": "after" }),
        },
        Case {
            name: "created through the owning API with no location, one added",
            through: Through::OwningApi,
            stated_name: "cc-glue-database-1",
            definition: || json!({ "Description": "a database with nowhere to be" }),
            patch: || json!([{
                "op": "add",
                "path": "/DatabaseInput/LocationUri",
                "value": "s3://cc-glue-bucket/warehouse",
            }]),
            patched: || json!({ "LocationUri": "s3://cc-glue-bucket/warehouse" }),
        },
        Case {
            name: "created through the owning API with parameters, one of them replaced",
            through: Through::OwningApi,
            stated_name: "cc-glue-database-2",
            definition: || json!({ "Parameters": { "classification": "csv", "owner": "data" } }),
            patch: || json!([{
                "op": "replace",
                "path": "/DatabaseInput/Parameters/classification",
                "value": "parquet",
            }]),
            patched: || json!({ "Parameters": { "classification": "parquet", "owner": "data" } }),
        },
        Case {
            name: "created through Cloud Control, its description removed",
            through: Through::CloudControl,
            stated_name: "cc-glue-database-3",
            definition: || {
                json!({
                    "Description": "a database this API provisioned",
                    "LocationUri": "s3://cc-glue-bucket/three",
                })
            },
            patch: || json!([{ "op": "remove", "path": "/DatabaseInput/Description" }]),
            patched: || json!({ "LocationUri": "s3://cc-glue-bucket/three" }),
        },
        Case {
            name: "created through Cloud Control under a name of mixed case, the whole \
                   definition replaced",
            through: Through::CloudControl,
            stated_name: "CC-Glue-Database-Four",
            definition: || json!({ "Description": "before" }),
            patch: || json!([{
                "op": "replace",
                "path": "/DatabaseInput",
                "value": {
                    "Name": "cc-glue-database-four",
                    "Description": "after",
                    "Parameters": { "stage": "prod" },
                },
            }]),
            patched: || {
                json!({ "Description": "after", "Parameters": { "stage": "prod" } })
            },
        },
    ];

    for Case {
        name: case,
        through,
        stated_name,
        definition,
        patch,
        patched,
    } in &rows
    {
        // The catalog folds a database's name when it stores it, so that folded name is the one
        // every read reports and the identifier of the Cloud Control resource.
        let name = stated_name.to_ascii_lowercase();
        let definition = definition();
        match through {
            Through::OwningApi => {
                emulator
                    .glue_ok(
                        "CreateDatabase",
                        json!({ "DatabaseInput": input(stated_name, &definition) }),
                    )
                    .await;
            }
            Through::CloudControl => {
                let desired =
                    json!({ DATABASE_INPUT: input(stated_name, &definition) });
                let identifier = emulator.provision(DATABASE, &desired).await;
                assert_eq!(
                    identifier, name,
                    "case {case:?}: expected the database's own name to identify it, got \
                     {identifier:?}"
                );
            }
        }

        // The OWNING service holds the database, whichever API created it, and this service
        // reports the model that service's own read reports — the catalog it is in, the name it
        // answers to, and the definition it holds.
        let reported = described(&emulator, case, stated_name).await;
        holds(&reported, &definition, case);
        let model = emulator.properties(DATABASE, stated_name).await;
        assert_eq!(
            (
                model["CatalogId"].as_str(),
                model["DatabaseName"].as_str(),
                model[DATABASE_INPUT]["Name"].as_str(),
            ),
            (
                reported["CatalogId"].as_str(),
                Some(name.as_str()),
                Some(name.as_str()),
            ),
            "case {case:?}: expected GetResource to report the database the catalog holds, got \
             {model:?} against {reported:?}"
        );
        holds(&model[DATABASE_INPUT], &definition, case);

        // ...and the patch is applied THERE: the owning service's own read reports what the
        // update left behind.
        let settled = emulator
            .update_and_settle(DATABASE, stated_name, &patch())
            .await;
        assert_eq!(
            (
                text(&settled, "OperationStatus"),
                text(&settled, "Identifier"),
            ),
            (STATUS_SUCCESS.to_string(), name.clone()),
            "case {case:?}: expected the patch to settle SUCCESS on the database's own name, got \
             {settled:?}"
        );
        let reported = described(&emulator, case, &name).await;
        holds(&reported, &patched(), case);
        let model = emulator.properties(DATABASE, &name).await;
        holds(&model[DATABASE_INPUT], &patched(), case);

        // ...and the inventory of the type is the catalog's own.
        let listed = emulator.list(DATABASE, None, None).await;
        let identifiers: Vec<String> = descriptions(&listed)
            .iter()
            .map(|description| text(description, "Identifier"))
            .collect();
        assert!(
            identifiers.contains(&name),
            "case {case:?}: expected the inventory of the type to report {name:?}, got \
             {identifiers:?}"
        );

        // ...and a delete removes it from the catalog, which no longer holds it.
        emulator.delete_and_settle(DATABASE, &name).await;
        let (status, body) = emulator.glue("GetDatabase", json!({ "Name": name })).await;
        assert_eq!(
            (status, code(&body).as_str()),
            (400, "EntityNotFoundException"),
            "case {case:?}: expected glue:GetDatabase to report the deleted database as not \
             found, got {status} with body {body:?}"
        );
    }
}

#[tokio::test]
async fn an_update_of_a_catalog_database_is_a_recorded_update_request() {
    let emulator = Emulator::with_glue();
    let name = "cc-glue-database-recorded";
    emulator
        .glue_ok(
            "CreateDatabase",
            json!({ "DatabaseInput": { "Name": name, "Description": "before" } }),
        )
        .await;

    let patch = json!([{ "op": "replace", "path": "/DatabaseInput/Description", "value": "after" }]);
    let settled = emulator.update_and_settle(DATABASE, name, &patch).await;
    let request_token = text(&settled, "RequestToken");

    // A patch a client applied is a resource operation request of this service, so a listing
    // narrowed to UPDATE reports it for the type and the identifier it was made against.
    let listed = emulator
        .cc_ok(
            "ListResourceRequests",
            json!({ "ResourceRequestStatusFilter": { "Operations": ["UPDATE"] } }),
        )
        .await;
    let summaries: Vec<(String, String, String)> = listed["ResourceRequestStatusSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| {
            (
                text(summary, "RequestToken"),
                text(summary, "TypeName"),
                text(summary, "Identifier"),
            )
        })
        .collect();
    assert_eq!(
        summaries,
        vec![(
            request_token,
            DATABASE.to_string(),
            name.to_string()
        )],
        "case \"the recorded update\": expected the listing of UPDATE requests to hold exactly \
         the patch this case applied, got {listed:?}"
    );

    // ...and the patch landed in the catalog, which is what the request reports having done.
    let reported = described(&emulator, "the recorded update", name).await;
    assert_eq!(
        reported["Description"].as_str(),
        Some("after"),
        "case \"the recorded update\": expected the catalog to hold the patched description, got \
         {reported:?}"
    );
}

#[tokio::test]
async fn a_database_the_catalog_does_not_hold_is_the_one_not_found() {
    let emulator = Emulator::with_glue();
    let patch = json!([{ "op": "replace", "path": "/DatabaseInput/Description", "value": "after" }]);
    // The refusal is reserved for a reference that names no database: nothing of this name is in
    // the catalog, so no handler could resolve it.
    let (status, body) = emulator
        .update(DATABASE, "cc-glue-database-absent", &patch, None)
        .await;
    // The status is the one this service answers every not-found refusal with
    // (`not_found_refusal_status`), which is what the recorded wire carries.
    assert_eq!(
        (status, code(&body).as_str()),
        (400, "ResourceNotFoundException"),
        "case \"an absent database\": expected the not-found refusal, got {status} with body \
         {body:?}"
    );
}
