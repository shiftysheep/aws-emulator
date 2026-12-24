// SPDX-License-Identifier: CC0-1.0

//! What a `CatalogId` RESOLVES to against the catalogs an account actually holds, driven end
//! to end over the wire through the shared [`crate::wire`] harness.
//!
//! RULE under test: a `CatalogId` addresses exactly the catalog this account registered under
//! that id's own catalog path, folded as the catalog stores a name; every other id holds no
//! catalog, however near a held catalog's name it is spelled and whatever kind of catalog the
//! account holds, so each operation that takes one — `GetCatalog`, `UpdateCatalog` and
//! `DeleteCatalog`, which all model `EntityNotFoundException` at HTTP 400 (`smithy_query
//! operation=GetCatalog,UpdateCatalog,DeleteCatalog`) — answers that miss with the catalog
//! surface's own fixed sentence, and the update writes nothing under the id it was refused for.
//!
//! The write path and the read path therefore agree on one id: a well-formed id that resolves
//! is served (the resource-link catalog below takes its update, and the federated one answers
//! the refusal its KIND earns) while an id nothing registered misses on all three, so an
//! `UpdateCatalog` can never report a success for a catalog that does not exist.
//!
//! The rows differ along HOW an id misses: a held name with a suffix or a prefix, a held name
//! one character short, a nested path under a held name, the account-qualified spelling of a
//! name nobody created, a casing no fold reaches a held catalog from, and a name no create in
//! this suite ever mentioned. Each row is driven against an account holding catalogs of every
//! kind a create registers — federated through two managed integrations, and a resource link.
//!
//! What a HELD id resolves to is pinned elsewhere and not restated here: the casing fold by
//! [`crate::catalog_property_updates`] and [`crate::catalog_resources`], and where the
//! federation verdict of a resolved catalog is read from by
//! [`crate::catalog_update_federation_verdict_source`]. This suite drives only the one contrast
//! that keeps its own table from passing vacuously — a resolved id is answered by the catalog
//! it addresses, never by the miss.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_id_grammar::CATALOG_NOT_FOUND;
use crate::catalog_property_updates::{get_catalog, given_linked_catalog_with_tags};
use crate::federated_catalog_definition::{
    given_federated_catalog, REDSHIFT_CONNECTION, S3_TABLES_CONNECTION,
};
use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// The catalog this account holds through AWS's own S3 Tables integration.
const S3_TABLES_CATALOG: &str = "s3tables-held-catalog";

/// The catalog it holds through the Redshift one, so no row depends on a single integration.
const REDSHIFT_CATALOG: &str = "redshift-held-catalog";

/// The catalog it holds as a Redshift resource link — the kind whose own definition the Data
/// Catalog holds, and so the kind an update of its properties writes.
const LINKED_CATALOG: &str = "linked-held-catalog";

/// The `Description` both staging helpers store, which is what a read must still report after
/// every refused call below.
const STORED_DESCRIPTION: &str = "the definition the create stored";

/// The refusal an `UpdateCatalog` of a catalog whose databases live in a federated source
/// earns, pinned by [`crate::federated_catalog_definition`]: it is the answer a resolved
/// federated catalog gives where a miss gives [`CATALOG_NOT_FOUND`], which is how a row tells
/// "resolved" from "holds nothing".
const UPDATE_FEDERATED_NOT_ALLOWED: &str = "Update on FederateCatalog is not allowed.";

/// Stage the three catalogs every row of this suite is driven against.
async fn given_the_held_catalogs(router: &MultiServiceRouter) {
    given_federated_catalog(router, S3_TABLES_CATALOG, S3_TABLES_CONNECTION).await;
    given_federated_catalog(router, REDSHIFT_CATALOG, REDSHIFT_CONNECTION).await;
    given_linked_catalog_with_tags(router, LINKED_CATALOG, &json!({ "owner": "data-platform" }))
        .await;
}

/// The ids this account holds no catalog under, each with the case name every assertion of
/// that row reports. Every one keeps inside `CatalogNameString`'s grammar and length, so what
/// it is refused for is the entity it addresses and not the way it is spelled
/// ([`crate::catalog_id_grammar`] pins the malformed-address rule).
fn ids_that_hold_no_catalog() -> Vec<(&'static str, String)> {
    // The names are ASCII, so a byte slice of one is a character slice of it.
    let one_character_shorter = &S3_TABLES_CATALOG[..S3_TABLES_CATALOG.len() - 1];
    vec![
        (
            "a held catalog's name with a suffix",
            format!("{S3_TABLES_CATALOG}-missing"),
        ),
        (
            "a held catalog's name with a prefix",
            format!("missing-{S3_TABLES_CATALOG}"),
        ),
        (
            "a held catalog's name one character shorter",
            one_character_shorter.to_string(),
        ),
        (
            "a nested path under a held catalog's name",
            format!("{S3_TABLES_CATALOG}/child"),
        ),
        (
            "the account-qualified spelling of a name nobody created",
            format!("{ACCOUNT_ID}:{S3_TABLES_CATALOG}-missing"),
        ),
        (
            "a resource link's name with a suffix",
            format!("{LINKED_CATALOG}-missing"),
        ),
        (
            "an upper-case name no fold reaches a held catalog from",
            "NO-SUCH-CATALOG".to_string(),
        ),
        (
            "a name no create in this account ever mentioned",
            "catalog_nobody_created".to_string(),
        ),
    ]
}

/// Every operation that addresses one catalog answers an id this account registered no catalog
/// under with the surface's own miss — HTTP 400, `EntityNotFoundException`, the fixed sentence
/// — and the refused update writes nothing: the id still holds no catalog afterwards and every
/// catalog the account DOES hold reports the definition its create stored.
#[tokio::test]
async fn an_id_no_create_registered_misses_on_every_catalog_operation() {
    let router = emulator();
    given_the_held_catalogs(&router).await;

    for (case, catalog_id) in ids_that_hold_no_catalog() {
        // The read comes after the write, so the same loop shows the refused update registered
        // nothing under the id it was refused for.
        for operation in ["UpdateCatalog", "GetCatalog", "DeleteCatalog"] {
            let mut request = json!({ "CatalogId": &catalog_id });
            if operation == "UpdateCatalog" {
                // The whole definition such a write would state, had the id resolved.
                request["CatalogInput"] =
                    json!({ "Description": "a description nobody should ever see applied" });
            }
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case} on {operation} with {catalog_id:?}: expected 400, got {status} with \
                 {body}"
            );
            assert!(
                error_code(&body).contains("EntityNotFoundException"),
                "case {case} on {operation} with {catalog_id:?}: expected \
                 EntityNotFoundException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                CATALOG_NOT_FOUND,
                "case {case} on {operation} with {catalog_id:?}: expected the catalog miss, got \
                 {body}"
            );
        }
    }

    // Nor did any of them reach a catalog the account holds.
    for name in [S3_TABLES_CATALOG, REDSHIFT_CATALOG, LINKED_CATALOG] {
        let held = get_catalog(&router, name).await;
        assert_eq!(
            held.get("Name").and_then(Value::as_str),
            Some(name),
            "the held catalog {name} must still report its own name, got {held}"
        );
        assert_eq!(
            held.get("Description").and_then(Value::as_str),
            Some(STORED_DESCRIPTION),
            "the held catalog {name} must still report the definition its create stored, got \
             {held}"
        );
    }
}

/// The other side of the same rule: an id that DOES resolve is answered by the catalog it
/// addresses and never by the miss — the resource link takes the update and a later read
/// reports what it wrote, while the federated catalog answers the refusal its kind earns
/// ([`crate::catalog_update_federation_verdict_source`] pins where that verdict is read from).
/// So the miss above is the verdict on the entity, not the answer this surface gives every
/// update.
#[tokio::test]
async fn an_id_a_create_registered_resolves_to_its_own_catalog() {
    let router = emulator();
    given_the_held_catalogs(&router).await;

    let written = "the definition the update stated";
    ok(
        &router,
        "UpdateCatalog",
        &json!({
            "CatalogId": LINKED_CATALOG,
            "CatalogInput": { "Description": written },
        }),
    )
    .await;
    let read = get_catalog(&router, LINKED_CATALOG).await;
    assert_eq!(
        read.get("Description").and_then(Value::as_str),
        Some(written),
        "case a resource link addressed by its own name: the update must be written, got {read}"
    );

    let (status, body) = call(
        &router,
        "UpdateCatalog",
        &json!({
            "CatalogId": S3_TABLES_CATALOG,
            "CatalogInput": { "Description": "stated of a federated catalog" },
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case the federated catalog {S3_TABLES_CATALOG}: expected 400, got {status} with {body}"
    );
    assert!(
        error_code(&body).contains("InvalidInputException"),
        "case the federated catalog {S3_TABLES_CATALOG}: expected InvalidInputException, got \
         {body}"
    );
    assert_eq!(
        error_message(&body),
        UPDATE_FEDERATED_NOT_ALLOWED,
        "case the federated catalog {S3_TABLES_CATALOG}: a resolved catalog must answer the \
         refusal its kind earns, not the miss, got {body}"
    );
}
