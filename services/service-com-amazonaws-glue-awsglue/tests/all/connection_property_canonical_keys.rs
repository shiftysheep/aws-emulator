// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the KEYS a connection's `ConnectionProperties` is stored and read
//! back under.
//!
//! The rule under test: the Data Catalog keys a connection's `ConnectionProperties` by the
//! canonical, UPPER-CASE property key — `ConnectionProperties`' key targets
//! `ConnectionPropertyKey`
//! (`smithy_query(query="shape",shape="ConnectionProperties,ConnectionPropertyKey")`), an enum
//! whose every value is spelled in upper case, and the key the catalog publishes for the base
//! address of a REST-reached type is `URL` whatever the registration called its declaration
//! (`ConnectionPropertiesConfiguration$Url`, "the base instance URL for the endpoint that this
//! connection type will connect to"). So a value written under any casing of a key reads back
//! under the upper-case one, from the create's own answer path and from every later read, and
//! the stored keys do not depend on the connection TYPE still being resolvable: deleting the
//! custom connection type a connection was created with leaves that connection's properties
//! exactly where they were.
//!
//! The rows differ along what the rule generalises over: the casing of the key as written
//! (upper, lower, mixed, title case), the number of properties a connection carries, whether
//! the connection's type is one the service ships or one this account registered, and whether
//! the read happens before or after that registration is deleted.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, ok};

/// The custom connection type this suite registers: the `REST-` prefix
/// `RegisterConnectionTypeRequest$ConnectionType` requires ("must be prefixed with "REST-" to
/// indicate it is a REST-based connector").
const CUSTOM_TYPE: &str = "REST-INVENTORY";

/// The base address a connection of [`CUSTOM_TYPE`] is created with.
const BASE_URL: &str = "https://inventory.example.com";

/// The canonical key the catalog keys a connection property by for the base address of a
/// REST-reached type: `ConnectionPropertyKey`'s values are spelled this way throughout, and the
/// registration's declaration of the address is the member
/// `ConnectionPropertiesConfiguration$Url`.
const URL_KEY: &str = "URL";

/// The registration of [`CUSTOM_TYPE`]: the smallest well-formed one, declaring the base
/// address and basic credentials.
fn registration() -> Value {
    json!({
        "ConnectionType": CUSTOM_TYPE,
        "IntegrationType": "REST",
        "ConnectionProperties": {
            "Url": {
                "Name": "Instance URL",
                "Required": true,
                "PropertyType": "USER_INPUT",
            },
        },
        "ConnectorAuthenticationConfiguration": {
            "AuthenticationTypes": ["BASIC"],
            "BasicAuthenticationProperties": {
                "Username": { "Name": "Username", "Required": true, "PropertyType": "USER_INPUT" },
                "Password": { "Name": "Password", "Required": true, "PropertyType": "SECRET" },
            },
        },
        "RestConfiguration": {
            "GlobalSourceConfiguration": {
                "RequestMethod": "GET",
                "RequestPath": "/v1",
                "ResponseConfiguration": { "ResultPath": "$.records" },
            },
        },
    })
}

/// The `ConnectionProperties` of the connection named `name`, as a `GetConnection` with
/// `HidePassword` reports them.
async fn read_properties(router: &MultiServiceRouter, name: &str) -> Value {
    let read = ok(
        router,
        "GetConnection",
        &json!({ "Name": name, "HidePassword": true }),
    )
    .await;
    read["Connection"]["ConnectionProperties"].clone()
}

/// A property written under ANY casing of its key reads back under the canonical upper-case
/// key, for a connection of a type the service ships and for one of a type this account
/// registered alike.
///
/// The rows differ along the casing of each key as written and along how many properties the
/// connection carries.
#[tokio::test]
async fn a_property_reads_back_under_the_canonical_upper_case_key() {
    let router = emulator();
    ok(&router, "RegisterConnectionType", &registration()).await;

    // (case, the connection type, the properties as WRITTEN, the properties as the catalog must
    // report them)
    let rows: Vec<(&str, &str, Value, Value)> = vec![
        (
            "title case key on a registered type",
            CUSTOM_TYPE,
            json!({ "Url": BASE_URL }),
            json!({ URL_KEY: BASE_URL }),
        ),
        (
            "lower case key on a registered type",
            CUSTOM_TYPE,
            json!({ "url": BASE_URL }),
            json!({ URL_KEY: BASE_URL }),
        ),
        (
            "mixed case key on a registered type",
            CUSTOM_TYPE,
            json!({ "uRl": BASE_URL }),
            json!({ URL_KEY: BASE_URL }),
        ),
        (
            "the canonical key itself",
            CUSTOM_TYPE,
            json!({ URL_KEY: BASE_URL }),
            json!({ URL_KEY: BASE_URL }),
        ),
        (
            "several keys of mixed casing on a shipped type",
            "JDBC",
            json!({
                "Host": "db.internal",
                "port": "5432",
                "JDBC_CONNECTION_URL": "jdbc:postgresql://db.internal:5432/sales",
            }),
            json!({
                "HOST": "db.internal",
                "PORT": "5432",
                "JDBC_CONNECTION_URL": "jdbc:postgresql://db.internal:5432/sales",
            }),
        ),
        (
            "no properties at all",
            "JDBC",
            json!({}),
            json!({}),
        ),
    ];

    for (index, (case, connection_type, written, expected)) in rows.iter().enumerate() {
        let name = format!("connection-{index}");
        ok(
            &router,
            "CreateConnection",
            &json!({
                "ConnectionInput": {
                    "Name": name,
                    "ConnectionType": connection_type,
                    "ConnectionProperties": written,
                }
            }),
        )
        .await;
        let reported = read_properties(&router, &name).await;
        assert_eq!(
            &reported, expected,
            "case {case:?}: a property written as {written} must read back as {expected}, got \
             {reported}"
        );
    }
}

/// An update rewrites the whole definition, and the keys it writes are canonicalised exactly as
/// the create's are: a client that replays a definition it read keeps reading the same keys.
#[tokio::test]
async fn an_update_keys_the_definition_it_writes_the_same_way() {
    let router = emulator();
    let name = "updated-connection";
    ok(
        &router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": name,
                "ConnectionType": "JDBC",
                "ConnectionProperties": { "Host": "first.internal" },
            }
        }),
    )
    .await;
    assert_eq!(
        read_properties(&router, name).await,
        json!({ "HOST": "first.internal" }),
        "the create must store the canonical key"
    );

    for (case, written, expected) in [
        (
            "lower case on the update",
            json!({ "host": "second.internal", "port": "5432" }),
            json!({ "HOST": "second.internal", "PORT": "5432" }),
        ),
        (
            "the canonical keys replayed",
            json!({ "HOST": "third.internal", "PORT": "5433" }),
            json!({ "HOST": "third.internal", "PORT": "5433" }),
        ),
    ] {
        ok(
            &router,
            "UpdateConnection",
            &json!({
                "Name": name,
                "ConnectionInput": {
                    "Name": name,
                    "ConnectionType": "JDBC",
                    "ConnectionProperties": written,
                }
            }),
        )
        .await;
        let reported = read_properties(&router, name).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: the update must store {expected}, got {reported}"
        );
    }
}

/// Deleting the custom connection type a connection was created with does not disturb that
/// connection: it still reads back with its `ConnectionType`, its authentication type and the
/// address it was created with under the canonical key, because the stored definition is keyed
/// by the catalog's own keys and not by anything the type is resolved through.
#[tokio::test]
async fn a_connection_keeps_its_properties_when_its_connection_type_is_deleted() {
    let router = emulator();
    ok(&router, "RegisterConnectionType", &registration()).await;

    let name = "inventory";
    ok(
        &router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": name,
                "ConnectionType": CUSTOM_TYPE,
                "ConnectionProperties": { "Url": BASE_URL },
                "AuthenticationConfiguration": {
                    "AuthenticationType": "BASIC",
                },
            }
        }),
    )
    .await;

    let before = read_properties(&router, name).await;
    assert_eq!(
        before[URL_KEY].as_str(),
        Some(BASE_URL),
        "before the delete the address must read back under {URL_KEY:?}, got {before}"
    );

    ok(
        &router,
        "DeleteConnectionType",
        &json!({ "ConnectionType": CUSTOM_TYPE }),
    )
    .await;

    // The registration is gone, so the TYPE no longer reads as one this endpoint serves.
    let (status, described) = call(
        &router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": CUSTOM_TYPE }),
    )
    .await;
    assert_eq!(
        status, 400,
        "the deleted type must no longer be readable, got {status} with {described}"
    );
    assert!(
        error_code(&described).ends_with("InvalidInputException"),
        "expected InvalidInputException from the type read, got {:?} in {described}",
        error_code(&described)
    );

    // The CONNECTION is untouched: same type, same authentication type, same address.
    let read = ok(
        &router,
        "GetConnection",
        &json!({ "Name": name, "HidePassword": true }),
    )
    .await;
    let connection = &read["Connection"];
    assert_eq!(
        connection["ConnectionType"].as_str(),
        Some(CUSTOM_TYPE),
        "after the delete the connection must still report its type, got {read}"
    );
    assert_eq!(
        connection["AuthenticationConfiguration"]["AuthenticationType"].as_str(),
        Some("BASIC"),
        "after the delete the connection must still report its authentication type, got {read}"
    );
    assert_eq!(
        connection["ConnectionProperties"][URL_KEY].as_str(),
        Some(BASE_URL),
        "after the delete the address must still read back under {URL_KEY:?}, got {read}"
    );
}
