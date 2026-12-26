// SPDX-License-Identifier: CC0-1.0

//! WHICH connection types `DescribeConnectionType` serves, over the whole set the service
//! advertises.
//!
//! RULE: a connection type the service ADVERTISES is described rather than refused — the read
//! answers HTTP 200 carrying that type's metadata document — and a name the service advertises
//! no type under is the only HTTP 400. What the service advertises is the key space of
//! `ConnectionInput$ConnectionType`, which is the modelled `ConnectionType` enum
//! (`smithy_query(query="shape", shape="ConnectionType")`, read here as the generated
//! `CONNECTION_TYPE_VALUES`) widened by the CUSTOM types this account registered
//! (`RegisterConnectionType`: the identifier it writes "can be used to reference the connection
//! type in other Glue operations"). So the set a create admits and the set this read describes
//! are ONE set: a type a connection can be created with is described, whichever kind of
//! connector it is and whether or not the discovery listing publishes a brief of its own for
//! it, and a type the read describes is a type a create admits.
//!
//! What this suite adds to the suites that read the CONTENT of one entry
//! (`crate::connection_type_catalog`, `crate::connection_type_published_entry_set`) and to the
//! ones that read the REFUSAL (`crate::connection_type_namespace_absence`,
//! `crate::connection_type_absent_refusal`) is the COVERAGE itself, asserted in both
//! directions: that no type the service advertises is answered with the absence refusal, that
//! each one is answered with the whole document the service publishes for every type rather
//! than with a fragment of it, and that the one set a create admits is the one set the read
//! serves — the connector kinds differ, the answer never does.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::types::CONNECTION_TYPE_VALUES;
use smithy_server_runtime::MultiServiceRouter;

use crate::connection_type_namespace_absence::{
    assert_refused, describe, registration, DOES_NOT_EXIST, NOT_AVAILABLE, PREFIX,
};
use crate::wire::{call, emulator, ok};

/// The members the service publishes for EVERY connection type it serves, whichever kind of
/// connector the type is: the type it was asked about, the publication the catalog records for
/// it, the capabilities a client gates its connector choice on, and the three property maps a
/// create and a job state their values in.
///
/// `ConnectionType`, `Capabilities`, `ConnectionProperties`, `ConnectionOptions` and
/// `PhysicalConnectionRequirements` are members of `DescribeConnectionTypeResponse`
/// (`smithy_query(query="operation", operation="DescribeConnectionType")`); `DisplayName`,
/// `Categories` and `LogoUrl` are the publication both connection-type reads answer
/// (`smithy-model/LOCAL-ADDITIONS.md`). The members a type carries only where something states
/// one — `Vendor`, `DocumentationUrl`, `RestConfiguration`, the per-environment property maps,
/// and the `Description` a registration may leave unstated — are not here: a type nothing
/// states them for is complete without them.
const PUBLISHED_FOR_EVERY_TYPE: &[&str] = &[
    "ConnectionType",
    "DisplayName",
    "Categories",
    "Capabilities",
    "ConnectionProperties",
    "ConnectionOptions",
    "PhysicalConnectionRequirements",
    "LogoUrl",
];

/// The three lists a type's `Capabilities` publishes, the members of the modelled `Capabilities`
/// structure (`smithy_query(query="shape", shape="Capabilities")`) a client reads to decide
/// whether a connector will serve it.
const CAPABILITY_LISTS: &[&str] = &[
    "SupportedAuthenticationTypes",
    "SupportedComputeEnvironments",
    "SupportedDataOperations",
];

/// Assert that `read` is the metadata document of `connection_type` and not a fragment of one:
/// it names the type it was asked about and carries every member the service publishes for
/// every type, with the text members saying something and the capability lists reported as
/// lists.
///
/// The one cross-member expectation is on the credentials: a type whose capabilities publish an
/// authentication type publishes how a connection of it supplies its credentials, and a type
/// that publishes none — a VPC path, where the connection IS the placement — publishes no
/// credential descriptors at all rather than an empty set of them.
fn assert_metadata_document(case: &str, connection_type: &str, read: &Value) {
    assert_eq!(
        read["ConnectionType"].as_str(),
        Some(connection_type),
        "case {case:?}: the document must name the type it was asked about, got {read}"
    );
    for member in PUBLISHED_FOR_EVERY_TYPE {
        assert!(
            read.get(*member).is_some_and(|value| !value.is_null()),
            "case {case:?}: every served type publishes {member}, got {read}"
        );
    }
    for member in ["DisplayName", "LogoUrl"] {
        assert!(
            read[member].as_str().is_some_and(|text| !text.is_empty()),
            "case {case:?}: {member} must say something, got {read}"
        );
    }
    assert!(
        read["Categories"]
            .as_array()
            .is_some_and(|categories| !categories.is_empty()),
        "case {case:?}: every served type is filed under at least one category, got {read}"
    );
    for member in CAPABILITY_LISTS {
        assert!(
            read["Capabilities"][*member].is_array(),
            "case {case:?}: the capabilities publish {member} as a list, got {read}"
        );
    }

    let takes_credentials = read["Capabilities"]["SupportedAuthenticationTypes"]
        .as_array()
        .is_some_and(|types| !types.is_empty());
    assert_eq!(
        read.get("AuthenticationConfiguration")
            .is_some_and(|configuration| !configuration.is_null()),
        takes_credentials,
        "case {case:?}: a type publishes credential descriptors exactly where it publishes an \
         authentication type, got {read}"
    );
}

/// EVERY type a connection can be created with is DESCRIBED: the read answers 200 with that
/// type's metadata document, and none of the modelled types is answered with either namespace's
/// absence refusal — the refusal belongs to a name the service advertises no type under, and
/// that is the whole of the 400 path.
///
/// The sweep spans the whole class the rule generalises over, because it IS the whole class:
/// every value of the modelled enum, so every connector kind the catalog publishes (a vendor's
/// own SaaS application, a REST integration published by the protocol it speaks, a relational
/// engine, a document store, a record stream, a VPC path, a view validation, an Amazon Web
/// Services service, a table catalog), and a custom type this account registered beside them.
#[tokio::test]
async fn every_connection_type_the_service_advertises_is_described_rather_than_refused() {
    let router = emulator();

    for connection_type in CONNECTION_TYPE_VALUES {
        let (status, read) = describe(&router, connection_type).await;
        assert_eq!(
            status, 200,
            "case {connection_type}: a type a connection can be created with is described, got \
             {status} with {read}"
        );
        assert_metadata_document(connection_type, connection_type, &read);
        // A connector the SERVICE ships is described in the text the catalog records for it —
        // the vendor's own account of the product, or the catalog's own entry line over the
        // name it displays that product under — so no type it ships is served without one.
        assert!(
            read["Description"]
                .as_str()
                .is_some_and(|description| !description.is_empty()),
            "case {connection_type}: a connector the service ships says what it connects to, \
             got {read}"
        );
    }

    // The other half of the advertised set: a type this ACCOUNT registered is described from
    // its registration, so the same rule holds over a set the model cannot enumerate.
    let registered = format!("{PREFIX}coverage-api");
    ok(&router, "RegisterConnectionType", &registration(&registered)).await;
    let (status, read) = describe(&router, &registered).await;
    assert_eq!(
        status, 200,
        "case a registered custom type: a type this account registered is described, got \
         {status} with {read}"
    );
    assert_metadata_document("a registered custom type", &registered, &read);

    // And the 400 path is the names outside that set, in each namespace's own words: the read
    // refuses an absence and nothing else.
    assert_refused(
        &router,
        "a name the service advertises no type under",
        "NO-SUCH-CONNECTOR",
        NOT_AVAILABLE,
    )
    .await;
    assert_refused(
        &router,
        "a custom name this account registered nothing under",
        &format!("{PREFIX}never-registered"),
        DOES_NOT_EXIST,
    )
    .await;
}

/// One row of the kinds table: a connection type and what makes it a different KIND of
/// connector from the rows beside it.
struct ServedType {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type described and then created with.
    connection_type: &'static str,
    /// The name the connection created with it is stored under.
    connection_name: &'static str,
}

/// The rows: one per kind of connector the catalog publishes, so the pair of assertions below
/// is made across the whole surface the rule covers rather than on the kind one recorded walk
/// happened to read. The hyphenated REST integration and the plain one are both here because
/// the catalog publishes such connectors under names of either form.
const SERVED_TYPES: &[ServedType] = &[
    ServedType {
        case: "a SaaS application its own vendor publishes the connector of",
        connection_type: "SALESFORCE",
        connection_name: "saas-vendor",
    },
    ServedType {
        case: "a REST integration published by the protocol its connector speaks",
        connection_type: "ATTIO",
        connection_name: "rest-integration",
    },
    ServedType {
        case: "a REST integration published under a hyphenated name",
        connection_type: "AMPLITUDE-EXPERIMENT",
        connection_name: "rest-integration-hyphenated",
    },
    ServedType {
        case: "an Amazon Web Services service reached with the caller's own identity",
        connection_type: "CLOUDWATCHMETRICS",
        connection_name: "aws-service",
    },
    ServedType {
        case: "a relational engine a federated catalog can query",
        connection_type: "DB2AS400",
        connection_name: "relational-federated",
    },
    ServedType {
        case: "a table catalog read over the Iceberg REST protocol",
        connection_type: "SNOWFLAKEICEBERGRESTCATALOG",
        connection_name: "table-catalog",
    },
    ServedType {
        case: "a record stream",
        connection_type: "MSK",
        connection_name: "stream",
    },
    ServedType {
        case: "a VPC path, which carries no credentials at all",
        connection_type: "NETWORK",
        connection_name: "network-path",
    },
    ServedType {
        case: "a view validation, a legacy kind",
        connection_type: "VIEW_VALIDATION_REDSHIFT",
        connection_name: "view-validation",
    },
    ServedType {
        case: "a modelled spelling the discovery listing publishes no brief of its own for",
        connection_type: "BLACKBAUDRAISEREDGENXT",
        connection_name: "published-under-another",
    },
];

/// Create one connection of `connection_type` and read it back, answering the stored
/// definition: the create states nothing but the type, so what the read reports about the type
/// comes from the service and not from the request's own properties.
async fn create_and_read_back(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    connection_type: &str,
) -> Value {
    let (status, created) = call(
        router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": name,
                "ConnectionType": connection_type,
                "ConnectionProperties": {},
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a type the read describes is a type a create admits, got {status} with \
         {created}"
    );
    let answer = ok(router, "GetConnection", &json!({ "Name": name })).await;
    answer
        .get("Connection")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: GetConnection must report a Connection, got {answer}"))
}

/// The two sets are ONE set, row by row: each kind of connector the catalog publishes is
/// described with its metadata document AND admitted by a create, and the connection the create
/// stored reads back under that same type.
#[tokio::test]
async fn a_type_the_read_describes_is_a_type_a_create_admits() {
    let router = emulator();

    for row in SERVED_TYPES {
        let (status, read) = describe(&router, row.connection_type).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the type to be described, got {status} with {read}",
            row.case
        );
        assert_metadata_document(row.case, row.connection_type, &read);

        let connection = create_and_read_back(
            &router,
            row.case,
            row.connection_name,
            row.connection_type,
        )
        .await;
        assert_eq!(
            connection["ConnectionType"].as_str(),
            Some(row.connection_type),
            "case {:?}: the stored connection reads back under the type it was created with, \
             got {connection}",
            row.case
        );
    }

    // The converse at the boundary of the set: a name the service advertises no type under is
    // refused by BOTH surfaces, so neither surface serves a type the other does not.
    let outside = "NO-SUCH-CONNECTOR";
    assert_refused(
        &router,
        "a name the service advertises no type under",
        outside,
        NOT_AVAILABLE,
    )
    .await;
    let (status, refused) = call(
        &router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": "outside-the-set",
                "ConnectionType": outside,
                "ConnectionProperties": {},
            },
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case a name the service advertises no type under: a create of it is refused, got \
         {status} with {refused}"
    );
    let (status, missing) = call(&router, "GetConnection", &json!({ "Name": "outside-the-set" })).await;
    assert_eq!(
        status, 400,
        "case a name the service advertises no type under: the refused create stored nothing, \
         got {status} with {missing}"
    );
}
