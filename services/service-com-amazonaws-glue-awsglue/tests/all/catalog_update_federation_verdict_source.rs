// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHERE `UpdateCatalog` reads its federation verdict from.
//!
//! RULE under test: whether a catalog definition write is refused for the catalog's source is
//! decided by comparing the federation the request STATES with the federation the ADDRESSED
//! catalog holds in the store — so one and the same `CatalogInput` is refused against a
//! catalog whose databases live in a federated source and served against a catalog whose own
//! definition the Data Catalog holds, and an input that states a federation for a catalog
//! holding none is refused just as one that states none for a catalog holding one is. The
//! verdict is therefore a property of the catalog the id addresses and not of the members the
//! request restates, and it is reached before anything is written, so a refused write leaves
//! the stored catalog exactly as it was.
//!
//! [`crate::federated_catalog_definition`] pins the refusal's own wording and the rest of that
//! suite's rows; this suite is about the SOURCE of the verdict, so every row drives the SAME
//! input against both kinds of catalog and compares the two answers.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages;
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_property_updates::{get_catalog, given_linked_catalog_with_tags, resource_link};
use crate::federated_catalog_definition::{
    federation, given_federated_catalog, iam_allowed_grant, REDSHIFT_CONNECTION,
    S3_TABLES_CONNECTION,
};
use crate::wire::{call, emulator, error_code, error_message};

/// Register one catalog whose own definition this Data Catalog holds — a Redshift resource
/// link — so a row can drive its input against a catalog that carries no federation.
async fn given_native_catalog(router: &MultiServiceRouter, name: &str) {
    given_linked_catalog_with_tags(router, name, &json!({ "owner": "data-platform" })).await;
}

/// Drive `input` as an `UpdateCatalog` of `catalog_id` and report the status and body.
async fn update_catalog(
    router: &MultiServiceRouter,
    catalog_id: &str,
    input: &Value,
) -> (u16, Value) {
    call(
        router,
        "UpdateCatalog",
        &json!({ "CatalogId": catalog_id, "CatalogInput": input }),
    )
    .await
}

/// Assert that `status`/`body` is the refusal a write whose stated federation is not the
/// addressed catalog's own earns, and that the catalog is untouched by it.
async fn assert_refused_and_unchanged(
    router: &MultiServiceRouter,
    case: &str,
    catalog_id: &str,
    before: &Value,
    status: u16,
    body: &Value,
) {
    assert_eq!(
        status, 400,
        "case {case}: expected 400, got {status} with {body}"
    );
    assert!(
        error_code(body).ends_with("InvalidInputException"),
        "case {case}: expected InvalidInputException, got {}",
        error_code(body)
    );
    assert_eq!(
        error_message(body),
        messages::UPDATE_FEDERATED_CATALOG_NOT_ALLOWED,
        "case {case}: expected the federated-catalog refusal, got {:?}",
        error_message(body)
    );
    let after = get_catalog(router, catalog_id).await;
    assert_eq!(
        after, *before,
        "case {case}: a refused update must leave the stored catalog as it was, got {after}"
    );
}

/// One and the same `CatalogInput` — one stating nothing of any federation — is REFUSED when
/// the id addresses a catalog the store holds a federation for and SERVED when it addresses a
/// catalog whose own definition the Data Catalog holds. So the verdict comes off the stored
/// catalog, not off the members the request restates.
///
/// The rows differ along what the input states beside no federation at all (nothing, a
/// description, parameters, a property map, the table default permissions, each admitted value
/// of the database default-permission setting) and along which managed integration the
/// federated catalog of the row is reached through.
#[tokio::test]
async fn the_federation_verdict_follows_the_addressed_catalog_and_not_the_input() {
    let router = emulator();

    let cases: Vec<(&str, &str, Value)> = vec![
        ("an input carrying nothing at all", S3_TABLES_CONNECTION, json!({})),
        (
            "a description alone",
            S3_TABLES_CONNECTION,
            json!({ "Description": "stated without the federation" }),
        ),
        (
            "parameters alone",
            REDSHIFT_CONNECTION,
            json!({ "Parameters": { "owner": "lakeformation", "tier": "gold" } }),
        ),
        (
            "a description beside a property map",
            REDSHIFT_CONNECTION,
            json!({
                "Description": "with properties",
                "CatalogProperties": { "CustomProperties": { "lineage": "enabled" } },
            }),
        ),
        (
            "the table default permissions alone",
            S3_TABLES_CONNECTION,
            json!({ "CreateTableDefaultPermissions": [iam_allowed_grant()] }),
        ),
        (
            "the empty database default-permission list",
            REDSHIFT_CONNECTION,
            json!({
                "Description": "governed by Lake Formation",
                "CreateDatabaseDefaultPermissions": [],
            }),
        ),
        (
            "the one grant the database setting admits",
            S3_TABLES_CONNECTION,
            json!({ "CreateDatabaseDefaultPermissions": [iam_allowed_grant()] }),
        ),
    ];

    for (index, (case, connection, input)) in cases.iter().enumerate() {
        // The SAME input, against a catalog the store holds a federation for …
        let federated = format!("verdict-federated-{index}");
        given_federated_catalog(&router, &federated, connection).await;
        let created = get_catalog(&router, &federated).await;
        let (status, body) = update_catalog(&router, &federated, input).await;
        assert_refused_and_unchanged(&router, case, &federated, &created, status, &body).await;

        // … and against a catalog whose own definition this Data Catalog holds, which the same
        // input states as much of and which takes the write.
        let native = format!("verdict-native-{index}");
        given_native_catalog(&router, &native).await;
        let (status, body) = update_catalog(&router, &native, input).await;
        assert_eq!(
            status, 200,
            "case {case}: the same input must be served against a catalog holding no \
             federation, got {status} with {body}"
        );
        assert_eq!(
            body,
            json!({}),
            "case {case}: UpdateCatalog answers an empty structure, got {body}"
        );
        let read = get_catalog(&router, &native).await;
        assert_eq!(
            read.get("Description").cloned().unwrap_or(Value::Null),
            input.get("Description").cloned().unwrap_or(Value::Null),
            "case {case}: the description the input stated must be written, got {read}"
        );
    }
}

/// The other side of the same comparison: an input that STATES a federation for a catalog the
/// store holds none for is refused with that same sentence, and writes nothing — the request
/// restating a federation is no more a reason to serve the write than restating none is a
/// reason to refuse it.
///
/// The rows differ along which managed integration the stated federation names, whether it
/// names a source identifier at all, and what the input states beside it.
#[tokio::test]
async fn an_update_that_federates_a_catalog_the_data_catalog_holds_is_refused() {
    let router = emulator();

    let cases: Vec<(&str, Value)> = vec![
        (
            "a managed connection and a source identifier",
            json!({ "FederatedCatalog": federation(S3_TABLES_CONNECTION, "federate-the-native") }),
        ),
        (
            "another managed integration's connection",
            json!({ "FederatedCatalog": federation(REDSHIFT_CONNECTION, "federate-the-native") }),
        ),
        (
            "a connection naming no source identifier",
            json!({ "FederatedCatalog": { "ConnectionName": S3_TABLES_CONNECTION } }),
        ),
        (
            "a federation carrying nothing at all",
            json!({ "FederatedCatalog": {} }),
        ),
        (
            "a federation beside the description and the setting the write admits",
            json!({
                "Description": "federating a catalog the Data Catalog holds",
                "FederatedCatalog": federation(S3_TABLES_CONNECTION, "federate-the-native"),
                "CreateDatabaseDefaultPermissions": [],
            }),
        ),
        (
            "a federation beside the resource link the catalog already holds",
            json!({
                "FederatedCatalog": federation(REDSHIFT_CONNECTION, "federate-the-native"),
                "TargetRedshiftCatalog": resource_link("verdict-federating"),
                "CreateDatabaseDefaultPermissions": [],
            }),
        ),
    ];

    for (index, (case, input)) in cases.iter().enumerate() {
        let name = format!("verdict-federating-{index}");
        given_native_catalog(&router, &name).await;
        let created = get_catalog(&router, &name).await;

        let (status, body) = update_catalog(&router, &name, input).await;
        assert_refused_and_unchanged(&router, case, &name, &created, status, &body).await;
    }
}
