// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the definition of a catalog whose databases live OUTSIDE the Glue
//! Data Catalog, and for the identity every catalog read reports.
//!
//! RULES under test:
//!
//! 1. An `UpdateCatalog` RESTATES the federation of the catalog it addresses and never changes
//!    it: where a catalog's databases live is the federation's own definition. So an input that
//!    states nothing of a federated catalog's source, one that names another source for it, and
//!    one that federates a catalog whose databases the Data Catalog itself holds are refused as
//!    invalid input; an input that restates that same source writes the Data Catalog's own
//!    record of the catalog — its description, its parameters, its properties — once it also
//!    states the Lake Formation default-permission setting of that catalog's databases, which a
//!    write naming the federation states with it.
//! 2. The Lake Formation default permissions a catalog write states for its DATABASES are a
//!    setting with two admitted values — the empty list, or one grant of `ALL` to
//!    `IAM_ALLOWED_PRINCIPALS` ("The only permitted values are an empty array or an array that
//!    contains a single JSON object that grants ALL to IAM_ALLOWED_PRINCIPALS",
//!    `DataLakeSettings$CreateDatabaseDefaultPermissions`) — so a write stating any other list
//!    is refused as invalid input and stores nothing, while a write stating NO list states
//!    nothing about the setting and is served, by the create and the update alike.
//! 3. `Catalog$CatalogIdentifier` is the id the Data Catalog ASSIGNED the catalog — an opaque
//!    id in this service's one spelling for such a value, which no client sends — and not the
//!    `CatalogId` a request addresses it by.
//! 4. `FederatedCatalog$ConnectionType` is a property of the connection the federation names,
//!    so a read reports it whether or not the write spelled it.
//!
//! Each suite is a TABLE: the rows differ along which members the write states, which managed
//! integration the federation is reached through, how the stated grant list fails the setting,
//! and how the catalog is addressed.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages;
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_property_updates::{
    get_catalog, given_linked_catalog_with_tags, resource_link, update,
};
use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID, REGION};

/// `Catalog$CatalogType` of a catalog that points outside the Glue Data Catalog.
const FEDERATED: &str = "FEDERATED";

/// The connection of one of AWS's own managed federation integrations, named under the
/// prefix AWS reserves for its own resources — which is what makes the source one a create
/// may federate to, and which is the TYPE of connection it is.
///
/// One copy, shared with [`crate::catalog_update_federation_verdict_source`] and
/// [`crate::catalog_id_miss_resolution`], so the suites that drive a federated catalog cannot
/// drift apart on which integrations exist.
pub const S3_TABLES_CONNECTION: &str = "aws:s3tables";

/// Another of them, so no row depends on one integration's name.
pub const REDSHIFT_CONNECTION: &str = "aws:redshift";

/// How many hexadecimal characters an id this service ASSIGNS a resource of its own carries,
/// and the predicate that measures one: one copy, in the suite that pins the form of every
/// generated identifier ([`crate::generated_identifier_form`]).
use crate::generated_identifier_form::{is_hex_token, ASSIGNED_ID_WIDTH};

/// The refusal a default-permission list outside the setting earns, written out here as a
/// literal rather than read from the service's own constant, so this suite pins the WORDING
/// instead of restating it: the whole sentence is fixed, and it closes with no full stop.
#[test]
fn the_default_permission_refusal_is_worded_as_glue_words_it() {
    assert_eq!(
        messages::CREATE_DATABASE_DEFAULT_UNSUPPORTED,
        "Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission",
        "unexpected default-permission refusal wording"
    );
}

/// The refusal an `UpdateCatalog` that states the federation earns, written
/// out here as a literal rather than read from the service's own constant, so this suite pins
/// the WORDING instead of restating it: the whole sentence is fixed, it carries the service's
/// own spelling of the federation, and it closes on a full stop.
#[test]
fn the_federated_update_refusal_is_worded_as_glue_words_it() {
    assert_eq!(
        messages::UPDATE_FEDERATED_CATALOG_NOT_ALLOWED,
        "Update on FederateCatalog is not allowed.",
        "unexpected federated-update refusal wording"
    );
}

/// A `FederatedCatalog` pointing at the source `name` through the managed `connection`.
///
/// One copy, shared with [`crate::catalog_update_federation_verdict_source`].
pub fn federation(connection: &str, name: &str) -> Value {
    json!({
        "Identifier": format!("arn:aws:s3tables:{REGION}:{ACCOUNT_ID}:bucket/{name}"),
        "ConnectionName": connection,
    })
}

/// The one grant the Lake Formation default-permission setting admits beside the empty list.
///
/// One copy, shared with [`crate::catalog_update_federation_verdict_source`].
pub fn iam_allowed_grant() -> Value {
    json!({
        "Principal": { "DataLakePrincipalIdentifier": "IAM_ALLOWED_PRINCIPALS" },
        "Permissions": ["ALL"],
    })
}

/// Whether `id` is an id this service assigned: [`ASSIGNED_ID_WIDTH`] lowercase hexadecimal
/// characters.
fn is_assigned_id(id: &str) -> bool {
    is_hex_token(id, ASSIGNED_ID_WIDTH)
}

/// Register the federated catalog `name`, reached through `connection`.
///
/// One copy, shared with [`crate::catalog_update_federation_verdict_source`] and
/// [`crate::catalog_id_miss_resolution`]: the request a federated create is driven with is
/// maintained here.
pub async fn given_federated_catalog(router: &MultiServiceRouter, name: &str, connection: &str) {
    ok(
        router,
        "CreateCatalog",
        &json!({
            "Name": name,
            "CatalogInput": {
                "Description": "the definition the create stored",
                "FederatedCatalog": federation(connection, name),
            },
        }),
    )
    .await;
}

/// Register one catalog that is a Redshift resource link — the kind of catalog whose own
/// definition this Data Catalog holds, and so the kind an update of its properties writes —
/// so a row can drive an update that is NOT refused for the catalog's kind.
///
/// The create request itself is the one [`crate::catalog_property_updates`] maintains, so the
/// suites that drive a catalog update cannot drift apart on what such a catalog looks like.
async fn given_linked_catalog(router: &MultiServiceRouter, name: &str) {
    given_linked_catalog_with_tags(router, name, &json!({ "owner": "data-platform" })).await;
}

// ---------------------------------------------------------------------------
// The write a federated catalog does NOT take
// ---------------------------------------------------------------------------

/// An `UpdateCatalog` whose `CatalogInput` does not RESTATE the federation of the catalog it
/// addresses is REFUSED as invalid input: where a catalog's databases live is the federation's
/// own definition, so an update restates that source and never changes it. The refusal is
/// pre-write, so the definition the create stored is exactly what a later read reports.
///
/// The rows differ along HOW the input fails to restate it — it names another source, it names
/// the same source through another connection, it states nothing of the federation at all,
/// alone or beside other members the Data Catalog does hold — and along which managed
/// integration the stored catalog is reached through.
#[tokio::test]
async fn an_update_that_does_not_restate_the_catalogs_own_federation_is_refused() {
    let router = emulator();

    let cases: Vec<(&str, &str, &str, Value)> = vec![
        (
            "another source, through the same connection",
            "federated-update-other-source",
            S3_TABLES_CONNECTION,
            json!({ "FederatedCatalog": federation(S3_TABLES_CONNECTION, "restated") }),
        ),
        (
            "another source, beside a new description",
            "federated-update-other-source-described",
            S3_TABLES_CONNECTION,
            json!({
                "Description": "restating another source",
                "FederatedCatalog": federation(S3_TABLES_CONNECTION, "restated"),
            }),
        ),
        (
            "another source, beside a description and parameters",
            "federated-update-other-source-parameterised",
            REDSHIFT_CONNECTION,
            json!({
                "Description": "described and parameterised",
                "Parameters": { "owner": "lakeformation", "tier": "gold" },
                "FederatedCatalog": federation(REDSHIFT_CONNECTION, "restated"),
            }),
        ),
        (
            "another source, beside the empty default-permission list the setting admits",
            "federated-update-other-source-governed",
            S3_TABLES_CONNECTION,
            json!({
                "FederatedCatalog": federation(S3_TABLES_CONNECTION, "restated"),
                "CreateDatabaseDefaultPermissions": [],
            }),
        ),
        (
            "another source, beside the one grant the database setting admits",
            "federated-update-other-source-granted",
            REDSHIFT_CONNECTION,
            json!({
                "Description": "open to every IAM-allowed principal",
                "FederatedCatalog": federation(REDSHIFT_CONNECTION, "restated"),
                "CreateDatabaseDefaultPermissions": [iam_allowed_grant()],
            }),
        ),
        (
            "the catalog's own source, through another managed integration's connection",
            "federated-update-other-connection",
            S3_TABLES_CONNECTION,
            json!({
                "FederatedCatalog": federation(REDSHIFT_CONNECTION, "federated-update-other-connection"),
                "CreateDatabaseDefaultPermissions": [],
            }),
        ),
        (
            "nothing of the federation, beside a new description",
            "federated-update-unstated-described",
            S3_TABLES_CONNECTION,
            json!({ "Description": "stated without the federation" }),
        ),
        (
            "nothing of the federation, beside the setting the write admits",
            "federated-update-unstated-governed",
            REDSHIFT_CONNECTION,
            json!({ "CreateDatabaseDefaultPermissions": [iam_allowed_grant()] }),
        ),
        (
            "nothing at all",
            "federated-update-unstated-empty",
            REDSHIFT_CONNECTION,
            json!({}),
        ),
    ];

    for (case, name, connection, input) in cases.iter() {
        let name = (*name).to_string();
        given_federated_catalog(&router, &name, connection).await;
        let created = get_catalog(&router, &name).await;

        let (status, body) = call(
            &router,
            "UpdateCatalog",
            &json!({ "CatalogId": &name, "CatalogInput": input }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::UPDATE_FEDERATED_CATALOG_NOT_ALLOWED,
            "case {case}: expected the federated-catalog refusal, got {:?}",
            error_message(&body)
        );
        // The refusal is pre-write: the catalog is exactly the one the create registered,
        // down to the description the input tried to state.
        assert_eq!(
            get_catalog(&router, &name).await,
            created,
            "case {case}: a refused update must change nothing"
        );
        assert_eq!(
            created.get("CatalogType").and_then(Value::as_str),
            Some(FEDERATED),
            "case {case}: the row must address a federated catalog, got {created}"
        );
        assert_eq!(
            created["FederatedCatalog"]["ConnectionName"]
                .as_str()
                .unwrap_or_default(),
            *connection,
            "case {case}: the federation's connection must survive the refusal, got {created}"
        );
    }
}

/// Where an input states a default-permission list the setting does not admit while RESTATING
/// the catalog's own federation, the verdict on the list it carries is the one answered: the
/// write states the federation the catalog holds, so what is left to judge is the governance
/// value it carries.
///
/// The rows differ along how the stated list fails the setting and along which managed
/// integration the catalog is reached through.
#[tokio::test]
async fn a_default_permission_outside_the_setting_is_refused_beside_a_restated_federation() {
    let router = emulator();
    let analyst = format!("arn:aws:iam::{ACCOUNT_ID}:role/analyst");

    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "another principal, granted everything",
            S3_TABLES_CONNECTION,
            json!([{
                "Principal": { "DataLakePrincipalIdentifier": analyst },
                "Permissions": ["ALL"],
            }]),
        ),
        (
            "the admitted principal, granted something narrower",
            REDSHIFT_CONNECTION,
            json!([{
                "Principal": { "DataLakePrincipalIdentifier": "IAM_ALLOWED_PRINCIPALS" },
                "Permissions": ["SELECT"],
            }]),
        ),
        (
            "a grant naming no principal",
            S3_TABLES_CONNECTION,
            json!([{ "Permissions": ["ALL"] }]),
        ),
    ];

    for (index, (case, connection, stated)) in cases.iter().enumerate() {
        let name = format!("federated-both-rules-{index}");
        given_federated_catalog(&router, &name, connection).await;
        let created = get_catalog(&router, &name).await;

        let (status, body) = call(
            &router,
            "UpdateCatalog",
            &json!({
                "CatalogId": &name,
                "CatalogInput": {
                    "Description": "states a list the setting does not admit",
                    "FederatedCatalog": federation(connection, &name),
                    "CreateDatabaseDefaultPermissions": stated,
                },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            messages::CREATE_DATABASE_DEFAULT_UNSUPPORTED,
            "case {case}: expected the setting's refusal for the list it states, got {:?}",
            error_message(&body)
        );
        assert_eq!(
            get_catalog(&router, &name).await,
            created,
            "case {case}: a refused update must change nothing"
        );
    }
}

/// The rule's other side: an `UpdateCatalog` that RESTATES the catalog's own federation, and
/// states the Lake Formation default-permission setting of its databases with it, writes the
/// Data Catalog's own record of that catalog — its description, its parameters, its property
/// map, its governance — and a later read reports what the write stated, federation included.
///
/// The rows differ along which members the input states beside the restated federation (a
/// description alone, a description and parameters, a property map, nothing at all), along
/// which admitted default-permission value it states, along whether it spells the connection's
/// type out, and along which managed integration the catalog is reached through.
#[tokio::test]
async fn an_update_that_restates_the_catalogs_own_federation_writes_the_catalogs_own_record() {
    let router = emulator();

    let cases: Vec<(&str, &str, &str, Value, Value, usize)> = vec![
        (
            "a new description beside the empty setting",
            "federated-restated-described",
            S3_TABLES_CONNECTION,
            json!({
                "Description": "stated through UpdateCatalog",
                "FederatedCatalog": federation(
                    S3_TABLES_CONNECTION,
                    "federated-restated-described",
                ),
                "CreateDatabaseDefaultPermissions": [],
            }),
            json!("stated through UpdateCatalog"),
            0,
        ),
        (
            "a description and parameters beside the one grant the setting admits",
            "federated-restated-parameterised",
            REDSHIFT_CONNECTION,
            json!({
                "Description": "described and parameterised",
                "Parameters": { "owner": "lakeformation", "tier": "gold" },
                "FederatedCatalog": federation(
                    REDSHIFT_CONNECTION,
                    "federated-restated-parameterised",
                ),
                "CreateDatabaseDefaultPermissions": [iam_allowed_grant()],
            }),
            json!("described and parameterised"),
            1,
        ),
        (
            "a property map",
            "federated-restated-propertied",
            REDSHIFT_CONNECTION,
            json!({
                "Description": "with properties",
                "CatalogProperties": { "CustomProperties": { "lineage": "enabled" } },
                "FederatedCatalog": federation(
                    REDSHIFT_CONNECTION,
                    "federated-restated-propertied",
                ),
                "CreateDatabaseDefaultPermissions": [],
            }),
            json!("with properties"),
            0,
        ),
        (
            "the source restated with the connection's type spelled out",
            "federated-restated-typed",
            S3_TABLES_CONNECTION,
            json!({
                "Description": "restated with the connection type",
                "FederatedCatalog": {
                    "Identifier": federation(S3_TABLES_CONNECTION, "federated-restated-typed")
                        ["Identifier"]
                        .clone(),
                    "ConnectionName": S3_TABLES_CONNECTION,
                    "ConnectionType": S3_TABLES_CONNECTION,
                },
                "CreateDatabaseDefaultPermissions": [],
            }),
            json!("restated with the connection type"),
            0,
        ),
        (
            "nothing beside the restated federation and the empty setting",
            "federated-restated-bare",
            S3_TABLES_CONNECTION,
            json!({
                "FederatedCatalog": federation(S3_TABLES_CONNECTION, "federated-restated-bare"),
                "CreateDatabaseDefaultPermissions": [],
            }),
            // The input states the catalog's whole record, so a member it omits is cleared.
            Value::Null,
            0,
        ),
    ];

    for (case, name, connection, input, described, grants) in cases.iter() {
        let name = (*name).to_string();
        given_federated_catalog(&router, &name, connection).await;

        update(&router, &name, input).await;
        let read = get_catalog(&router, &name).await;
        assert_eq!(
            read.get("Description").cloned().unwrap_or(Value::Null),
            *described,
            "case {case}: the description the update stated must be written, got {read}"
        );
        assert_eq!(
            read["CreateDatabaseDefaultPermissions"]
                .as_array()
                .map(Vec::len),
            Some(*grants),
            "case {case}: the setting the update stated must be written, got {read}"
        );
        // The federation the write restated is the one the catalog keeps.
        assert_eq!(
            read.get("CatalogType").and_then(Value::as_str),
            Some(FEDERATED),
            "case {case}: the catalog must still be federated, got {read}"
        );
        assert_eq!(
            read["FederatedCatalog"]["ConnectionName"]
                .as_str()
                .unwrap_or_default(),
            *connection,
            "case {case}: the federation's connection must survive the write, got {read}"
        );
        assert_eq!(
            read["FederatedCatalog"]["Identifier"],
            federation(connection, &name)["Identifier"],
            "case {case}: the federation's source must survive the write, got {read}"
        );
    }

    // A catalog whose own definition this Data Catalog holds carries no federation, so an input
    // that states none of one restates that catalog's federation too, and is written.
    given_linked_catalog(&router, "linked-beside-the-federated").await;
    update(
        &router,
        "linked-beside-the-federated",
        &json!({
            "Description": "stated through UpdateCatalog",
            "TargetRedshiftCatalog": resource_link("linked-beside-the-federated"),
        }),
    )
    .await;
    let read = get_catalog(&router, "linked-beside-the-federated").await;
    assert_eq!(
        read.get("Description").and_then(Value::as_str),
        Some("stated through UpdateCatalog"),
        "an update of a catalog the Data Catalog holds must be written, got {read}"
    );
}

/// An `UpdateCatalog` that RESTATES the federation states the Lake Formation governance of that
/// catalog's databases with it: the default-permission setting
/// (`CatalogInput$CreateDatabaseDefaultPermissions`) has to carry one of the two values it
/// admits, so a federation-restating write that leaves it unstated is refused as invalid input
/// with that setting's own refusal, and nothing is written.
///
/// The rows differ along what the input states beside the restated federation — nothing, a
/// description, parameters, the TABLE default permissions, so the rule turns on the DATABASE
/// member — and along which managed integration the catalog is reached through.
#[tokio::test]
async fn a_federation_restating_update_must_state_the_database_default_permissions() {
    let router = emulator();

    let cases: Vec<(&str, &str, &str, Value)> = vec![
        (
            "the federation alone",
            "federated-unstated-setting-bare",
            S3_TABLES_CONNECTION,
            json!({
                "FederatedCatalog": federation(
                    S3_TABLES_CONNECTION,
                    "federated-unstated-setting-bare",
                ),
            }),
        ),
        (
            "the federation beside a new description",
            "federated-unstated-setting-described",
            S3_TABLES_CONNECTION,
            json!({
                "Description": "a description no write applies",
                "FederatedCatalog": federation(
                    S3_TABLES_CONNECTION,
                    "federated-unstated-setting-described",
                ),
            }),
        ),
        (
            "the federation beside parameters",
            "federated-unstated-setting-parameterised",
            REDSHIFT_CONNECTION,
            json!({
                "Parameters": { "owner": "lakeformation" },
                "FederatedCatalog": federation(
                    REDSHIFT_CONNECTION,
                    "federated-unstated-setting-parameterised",
                ),
            }),
        ),
        (
            "the federation beside the TABLE default permissions",
            "federated-unstated-setting-tables",
            REDSHIFT_CONNECTION,
            json!({
                "CreateTableDefaultPermissions": [iam_allowed_grant()],
                "FederatedCatalog": federation(
                    REDSHIFT_CONNECTION,
                    "federated-unstated-setting-tables",
                ),
            }),
        ),
    ];

    for (case, name, connection, input) in cases.iter() {
        let name = (*name).to_string();
        given_federated_catalog(&router, &name, connection).await;
        let created = get_catalog(&router, &name).await;

        let (status, body) = call(
            &router,
            "UpdateCatalog",
            &json!({ "CatalogId": &name, "CatalogInput": input }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::CREATE_DATABASE_DEFAULT_UNSUPPORTED,
            "case {case}: expected the setting's refusal, got {:?}",
            error_message(&body)
        );
        assert_eq!(
            get_catalog(&router, &name).await,
            created,
            "case {case}: a refused update must change nothing"
        );
    }
}

// ---------------------------------------------------------------------------
// The Lake Formation default-permission setting
// ---------------------------------------------------------------------------

/// A `CreateDatabaseDefaultPermissions` outside the two values the setting admits is refused
/// as invalid input — by the create and by the update alike, since it is the same member of
/// the same input — and nothing is written for it.
///
/// The rows differ along HOW the stated list fails the setting: another principal, the
/// admitted principal with another permission, the admitted principal with more than the
/// admitted permission, a grant carrying no permission at all, a grant naming no principal,
/// and two grants of which one is the admitted grant.
#[tokio::test]
async fn a_database_default_permission_outside_the_setting_is_refused() {
    let router = emulator();
    let analyst = format!("arn:aws:iam::{ACCOUNT_ID}:role/analyst");
    given_linked_catalog(&router, "governed").await;
    let before = get_catalog(&router, "governed").await;

    let cases: Vec<(&str, Value)> = vec![
        (
            "another principal, granted everything",
            json!([{
                "Principal": { "DataLakePrincipalIdentifier": analyst },
                "Permissions": ["ALL"],
            }]),
        ),
        (
            "the admitted principal, granted something narrower",
            json!([{
                "Principal": { "DataLakePrincipalIdentifier": "IAM_ALLOWED_PRINCIPALS" },
                "Permissions": ["SELECT"],
            }]),
        ),
        (
            "the admitted principal, granted more than the one permission",
            json!([{
                "Principal": { "DataLakePrincipalIdentifier": "IAM_ALLOWED_PRINCIPALS" },
                "Permissions": ["ALL", "SELECT"],
            }]),
        ),
        (
            "a grant carrying no permission at all",
            json!([{ "Principal": { "DataLakePrincipalIdentifier": "IAM_ALLOWED_PRINCIPALS" } }]),
        ),
        (
            "a grant naming no principal",
            json!([{ "Permissions": ["ALL"] }]),
        ),
        (
            "two grants, one of them the admitted one",
            json!([
                iam_allowed_grant(),
                {
                    "Principal": { "DataLakePrincipalIdentifier": "IAM_ALLOWED_PRINCIPALS" },
                    "Permissions": ["ALL"],
                },
            ]),
        ),
    ];

    for (index, (case, stated)) in cases.iter().enumerate() {
        // The UPDATE of a catalog that exists.
        let (status, body) = call(
            &router,
            "UpdateCatalog",
            &json!({
                "CatalogId": "governed",
                "CatalogInput": {
                    "Description": "states a list the setting does not admit",
                    "CreateDatabaseDefaultPermissions": stated,
                },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: the update must be refused with 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::CREATE_DATABASE_DEFAULT_UNSUPPORTED,
            "case {case}: expected the setting's refusal, got {:?}",
            error_message(&body)
        );
        assert_eq!(
            get_catalog(&router, "governed").await,
            before,
            "case {case}: a refused update must change nothing"
        );

        // And the CREATE of a new one.
        let name = format!("ungovernable-{index}");
        let (status, body) = call(
            &router,
            "CreateCatalog",
            &json!({
                "Name": &name,
                "CatalogInput": {
                    "FederatedCatalog": federation(S3_TABLES_CONNECTION, &name),
                    "CreateDatabaseDefaultPermissions": stated,
                },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: the create must be refused with 400, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            messages::CREATE_DATABASE_DEFAULT_UNSUPPORTED,
            "case {case}: expected the setting's refusal from the create, got {:?}",
            error_message(&body)
        );
        let (status, body) = call(&router, "GetCatalog", &json!({ "CatalogId": &name })).await;
        assert_eq!(
            status, 400,
            "case {case}: the refused create must have stored nothing under {name:?}, got \
             {status} with {body}"
        );
    }
}

/// A `CatalogInput` that states NO default-permission list for the catalog's databases states
/// nothing about that setting, which is not a value outside it: the update is SERVED and the
/// members it did state are written, exactly as a create that states no list is served.
///
/// The rows differ along what else the input states — nothing, a description, the resource link
/// restated, the TABLE default permissions beside the missing database ones — so the rule turns
/// on the member and not on the rest of the input.
#[tokio::test]
async fn an_update_stating_no_database_default_permissions_is_served() {
    let router = emulator();
    given_linked_catalog(&router, "unstated").await;

    for (case, input) in [
        ("an input carrying nothing at all", json!({})),
        (
            "a description alone",
            json!({ "Description": "no setting stated" }),
        ),
        (
            "the resource link restated",
            json!({ "TargetRedshiftCatalog": resource_link("unstated") }),
        ),
        (
            "the table default permissions alone",
            json!({ "CreateTableDefaultPermissions": [] }),
        ),
    ] {
        let (status, body) = call(
            &router,
            "UpdateCatalog",
            &json!({ "CatalogId": "unstated", "CatalogInput": &input }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: expected the update to be served, got {status} with {body}"
        );
        let read = get_catalog(&router, "unstated").await;
        // The input states the catalog's whole definition, so the members it carries are
        // written and the ones it omits are cleared — the setting among them, which a read
        // reports as the empty list a catalog configuring no grants carries.
        assert_eq!(
            read.get("Description").cloned().unwrap_or(Value::Null),
            input.get("Description").cloned().unwrap_or(Value::Null),
            "case {case}: the update must state the description, got {read}"
        );
        assert_eq!(
            read["CreateDatabaseDefaultPermissions"]
                .as_array()
                .map(Vec::len),
            Some(0),
            "case {case}: a setting no write stated is reported empty, got {read}"
        );
    }
}

/// The two values the setting DOES admit are served, by the create and the update alike, and
/// read back as stated — and a CREATE that states none is served too, because it leaves Glue's
/// own default in place rather than stating a value outside the setting.
#[tokio::test]
async fn the_admitted_database_default_permissions_are_served() {
    let router = emulator();

    for (index, (case, stated)) in [
        ("no list at all", None),
        ("the empty list", Some(json!([]))),
        (
            "one grant of ALL to IAM_ALLOWED_PRINCIPALS",
            Some(json!([iam_allowed_grant()])),
        ),
    ]
    .iter()
    .enumerate()
    {
        let name = format!("admitted-{index}");
        let mut input = json!({ "FederatedCatalog": federation(S3_TABLES_CONNECTION, &name) });
        if let Some(stated) = stated {
            input["CreateDatabaseDefaultPermissions"] = stated.clone();
        }
        ok(
            &router,
            "CreateCatalog",
            &json!({ "Name": &name, "CatalogInput": &input }),
        )
        .await;
        let read = get_catalog(&router, &name).await;
        let expected = stated.clone().unwrap_or_else(|| json!([]));
        assert_eq!(
            read["CreateDatabaseDefaultPermissions"]
                .as_array()
                .map(Vec::len),
            expected.as_array().map(Vec::len),
            "case {case}: expected the stated grants back, got {read}"
        );

        // The two ADMITTED values, stated through the update of a catalog that already
        // exists — a catalog whose own definition this Data Catalog holds, so the input needs
        // to restate no federation; the create's "no list at all" is driven here as the empty
        // list it leaves behind.
        let linked = format!("admitted-link-{index}");
        given_linked_catalog(&router, &linked).await;
        let mut updated = json!({ "TargetRedshiftCatalog": resource_link(&linked) });
        updated["CreateDatabaseDefaultPermissions"] = expected.clone();
        update(&router, &linked, &updated).await;
        let read = get_catalog(&router, &linked).await;
        assert_eq!(
            read["CreateDatabaseDefaultPermissions"]
                .as_array()
                .map(Vec::len),
            expected.as_array().map(Vec::len),
            "case {case}: expected the stated grants back after the update, got {read}"
        );
    }
}

// ---------------------------------------------------------------------------
// The identity a catalog read reports
// ---------------------------------------------------------------------------

/// `CatalogIdentifier` is the id the Data Catalog ASSIGNED the catalog: an opaque id in this
/// service's own spelling, carrying nothing of the name or the account the request sent, held
/// for the life of the catalog and shared by no two catalogs. The id a client ADDRESSES the
/// catalog by is reported beside it, as `CatalogId`.
///
/// The rows differ along the kind of catalog (a federated source, a Redshift resource link),
/// the spelling the read addresses it by, and whether the catalog is the account's own Data
/// Catalog or a record a create wrote.
#[tokio::test]
async fn a_catalog_reports_the_identifier_the_catalog_assigned_it() {
    let router = emulator();
    given_federated_catalog(&router, "identified", S3_TABLES_CONNECTION).await;
    ok(
        &router,
        "CreateCatalog",
        &json!({
            "Name": "linked",
            "CatalogInput": {
                "TargetRedshiftCatalog": {
                    "CatalogArn": format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:catalog/remote"),
                },
            },
        }),
    )
    .await;

    let mut assigned: BTreeSet<String> = BTreeSet::new();
    for (case, catalog_id, expected_own_id) in [
        (
            "a federated catalog",
            "identified".to_string(),
            format!("{ACCOUNT_ID}:identified"),
        ),
        (
            "the same catalog, qualified by its account",
            format!("{ACCOUNT_ID}:identified"),
            format!("{ACCOUNT_ID}:identified"),
        ),
        (
            "the same catalog, in another casing",
            "IDENTIFIED".to_string(),
            format!("{ACCOUNT_ID}:identified"),
        ),
        (
            "a Redshift resource link",
            "linked".to_string(),
            format!("{ACCOUNT_ID}:linked"),
        ),
    ] {
        let read = get_catalog(&router, &catalog_id).await;
        let identifier = read
            .get("CatalogIdentifier")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case}: every catalog reports one, got {read}"));
        assert!(
            is_assigned_id(identifier),
            "case {case}: expected {ASSIGNED_ID_WIDTH} lowercase hexadecimal characters, got \
             {identifier:?}"
        );
        assert!(
            !identifier.contains(ACCOUNT_ID) && !identifier.contains("identified"),
            "case {case}: an assigned identifier carries nothing of the request, got \
             {identifier:?}"
        );
        assert_eq!(
            read.get("CatalogId").and_then(Value::as_str),
            Some(expected_own_id.as_str()),
            "case {case}: CatalogId is the id the catalog is addressed by, got {read}"
        );
        assigned.insert(identifier.to_string());
    }

    // Three of the four rows address ONE catalog, which reports one identifier however it is
    // addressed; the fourth is another catalog, which was assigned another.
    assert_eq!(
        assigned.len(),
        2,
        "two catalogs must hold two identifiers, one each however they are addressed, got \
         {assigned:?}"
    );

    // The account's own Data Catalog is no record a create wrote: it is the container the
    // others live in, and the identifier it reports is the account's own number.
    let container = get_catalog(&router, ACCOUNT_ID).await;
    assert_eq!(
        container.get("CatalogIdentifier").and_then(Value::as_str),
        Some(ACCOUNT_ID),
        "the account's own Data Catalog reports the account's number, got {container}"
    );
    assert!(
        !assigned.contains(ACCOUNT_ID),
        "no created catalog may be assigned the account's own number, got {assigned:?}"
    );
}

// ---------------------------------------------------------------------------
// The connection a federation is reached through
// ---------------------------------------------------------------------------

/// A read of a federated catalog reports the TYPE of connection its federation is reached
/// through: for one of AWS's own managed integrations that is the reserved-prefix name the
/// integration's connection is addressed by, and a write that stated a type of its own keeps
/// that value.
///
/// The rows differ along which managed integration the federation names, whether the write
/// stated the type, and whether the federation carries an identifier — and each is read back
/// through both the single read and the paging one, so the value comes from the store.
#[tokio::test]
async fn a_federated_catalog_reports_the_type_of_its_connection() {
    let router = emulator();

    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "a managed connection and an identifier, with no type stated",
            json!({
                "Identifier": format!("arn:aws:s3tables:{REGION}:{ACCOUNT_ID}:bucket/typed"),
                "ConnectionName": S3_TABLES_CONNECTION,
            }),
            S3_TABLES_CONNECTION,
        ),
        (
            "a managed connection alone",
            json!({ "ConnectionName": S3_TABLES_CONNECTION }),
            S3_TABLES_CONNECTION,
        ),
        (
            "another managed integration's connection",
            json!({ "ConnectionName": REDSHIFT_CONNECTION }),
            REDSHIFT_CONNECTION,
        ),
        (
            "a type the write stated for itself",
            json!({
                "ConnectionName": REDSHIFT_CONNECTION,
                "ConnectionType": "REDSHIFT",
            }),
            "REDSHIFT",
        ),
    ];

    for (index, (case, federated, expected_type)) in cases.iter().enumerate() {
        let name = format!("connection-type-{index}");
        ok(
            &router,
            "CreateCatalog",
            &json!({
                "Name": &name,
                "CatalogInput": { "FederatedCatalog": federated },
            }),
        )
        .await;

        let read = get_catalog(&router, &name).await;
        assert_eq!(
            read["FederatedCatalog"]["ConnectionType"]
                .as_str()
                .unwrap_or_default(),
            *expected_type,
            "case {case}: expected the connection type {expected_type:?}, got {read}"
        );
        // Every member the write DID state comes back as sent.
        for member in ["Identifier", "ConnectionName"] {
            if let Some(stated) = federated.get(member) {
                assert_eq!(
                    read["FederatedCatalog"].get(member),
                    Some(stated),
                    "case {case}: {member} must come back as the create sent it, got {read}"
                );
            }
        }

        // The same value through the paging read, so it is the store's and not one handler's.
        let body = ok(&router, "GetCatalogs", &json!({})).await;
        let listed = body["CatalogList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: GetCatalogs must report a list, got {body}"))
            .iter()
            .find(|catalog| catalog.get("Name").and_then(Value::as_str) == Some(name.as_str()))
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: GetCatalogs must report {name}, got {body}"));
        assert_eq!(
            listed["FederatedCatalog"]["ConnectionType"],
            read["FederatedCatalog"]["ConnectionType"],
            "case {case}: the paging read must report the same connection type, got {listed}"
        );
    }
}
