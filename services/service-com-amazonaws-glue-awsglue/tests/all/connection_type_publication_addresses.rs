// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a connection-type brief ANNOUNCES: the capability the catalog
//! publishes about retrieving a source's resources, the address of the page that documents the
//! type, and how much of the catalogue one answer carries.
//!
//! RULES under test:
//!
//! 1. A listing's brief publishes every capability the catalog records about the type, the one
//!    stating whether the connector RETRIEVES the resources of its source among them: a brief is
//!    the discovery document a client gates its connector choice on, so a capability left out of
//!    it would read false by omission. Every other capability member the brief carries is the
//!    member a read of that one type carries, with the same value.
//! 2. A URL a brief answers names no host other than the one the request reached the service on:
//!    the address of the page documenting a type is published as a host-free PATH, and the logo
//!    is published on the endpoint the request arrived on. A client that follows either is never
//!    sent to a host this service does not answer.
//! 3. `MaxResults` bounds the page a caller asked to have bounded, and a request that names none
//!    is answered with the whole discovery listing in one page, carrying no continuation token.
//!
//! The rows differ along what the rules generalise over: who publishes the connector (this
//! service, the source's own vendor, the protocol a REST integration speaks, an account's own
//! registration), the kind of source it reaches, whether the catalog documents the type itself,
//! and the page size asked for (none, each published bound, and sizes between them). Each rule is
//! then swept over EVERY type the catalogue publishes an entry for, where a hand-written row
//! cannot hide.
//!
//! Members read: `ConnectionTypeBrief$Capabilities` and `$LogoUrl`, and the `DocumentationUrl`
//! and capability flags this crate's overlay model declares beside them
//! (`smithy_query(query="shape",shape="ConnectionTypeBrief,Capabilities")`,
//! `smithy-model/LOCAL-ADDITIONS.md`); the page size bounds are the range of
//! `ListConnectionTypesRequest$MaxResults`
//! (`smithy_query(query="operation",operation="ListConnectionTypes")`).
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::types::CONNECTION_TYPE_VALUES;
use service_com_amazonaws_glue_awsglue::state::publishes_own_listing_entry;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// The capability member stating whether the connector retrieves the resources of its source.
const RESOURCE_RETRIEVAL: &str = "SupportsResourceRetrieval";

/// The page the catalog documents the configuration of every type it maintains on. Source: the
/// recorded listing, whose brief for a type this service maintains names a section of this page
/// (`crate::state::connection_properties_section_path` composes it in one place).
const CONNECTION_PROPERTIES_PAGE: &str = "/glue/latest/dg/connection-properties.html";

/// The smallest page the listing serves: the minimum of `MaxResults`'s modelled range.
const MIN_PAGE_SIZE: i64 = 1;

/// The largest page it serves: the maximum of that range.
const MAX_PAGE_SIZE: i64 = 100;

/// The custom connection type this suite registers, so every rule is asserted on an account's
/// own connector beside the connectors the service ships. The prefix is the one a registration
/// requires.
const REGISTERED_TYPE: &str = "REST-publication-probe";

/// One row of the publication table: a connection type and what its brief must announce.
struct Row {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type listed.
    connection_type: &'static str,
    /// Whether the catalog publishes the address of a page of this service's own documentation
    /// for it, which it does exactly for the connectors it maintains itself.
    documents_the_type: bool,
}

/// One row per kind of connector the catalogue publishes. `AZURECOSMOS` and `ASANA` are types the
/// recorded listing was filed about; every other row is a type it did not cite.
const ROWS: &[Row] = &[
    Row {
        case: "a document store the service maintains the connector of",
        connection_type: "AZURECOSMOS",
        documents_the_type: true,
    },
    Row {
        case: "a SaaS application published by the source's own vendor",
        connection_type: "ASANA",
        documents_the_type: false,
    },
    Row {
        case: "a relational engine reached over JDBC",
        connection_type: "POSTGRESQL",
        documents_the_type: true,
    },
    Row {
        case: "an Amazon Web Services service authorized by the service itself",
        connection_type: "TIMESTREAM",
        documents_the_type: true,
    },
    Row {
        case: "a connector published as a REST integration, by the protocol it speaks",
        connection_type: "TYPEFORM",
        documents_the_type: false,
    },
    Row {
        case: "a model provider reached with the key its vendor issues",
        connection_type: "ANTHROPIC",
        documents_the_type: false,
    },
    Row {
        case: "a table catalog read over the Iceberg REST protocol",
        connection_type: "ICEBERGRESTCATALOG",
        documents_the_type: true,
    },
    Row {
        case: "a VPC path that reaches no data source at all",
        connection_type: "NETWORK",
        documents_the_type: true,
    },
];

/// One page of the listing, which must be answered.
async fn list(router: &MultiServiceRouter, request: &Value) -> Value {
    ok(router, "ListConnectionTypes", request).await
}

/// Read one connection type's own description, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// Register the custom REST connector the rows read back, so each rule is asserted on a type an
/// account registered as well.
async fn given_registration(router: &MultiServiceRouter) {
    ok(
        router,
        "RegisterConnectionType",
        &json!({
            "ConnectionType": REGISTERED_TYPE,
            "IntegrationType": "REST",
            "Description": "A REST connector registered to read its publication back.",
            "ConnectionProperties": {
                "Url": { "Name": "InstanceUrl", "Required": true, "PropertyType": "USER_INPUT" }
            },
            "ConnectorAuthenticationConfiguration": { "AuthenticationTypes": ["BASIC"] },
            "RestConfiguration": {
                "GlobalSourceConfiguration": { "RequestMethod": "GET", "RequestPath": "/v1" }
            }
        }),
    )
    .await;
}

/// Every brief the listing reports, keyed by the type it is about, read by walking the pages.
async fn briefs_of(router: &MultiServiceRouter) -> BTreeMap<String, Value> {
    let mut briefs: BTreeMap<String, Value> = BTreeMap::new();
    let mut token: Option<String> = None;
    // A page carries at least one type, so a terminating walk takes no more calls than the
    // catalogue holds types; the bound is several times that, generous room before a walk that
    // hands out tokens for ever is reported as the failure it is.
    for _ in 0..(4 * CONNECTION_TYPE_VALUES.len() + 16) {
        let mut request = json!({ "MaxResults": MAX_PAGE_SIZE });
        if let Some(token) = token.as_deref() {
            request["NextToken"] = json!(token);
        }
        let page = list(router, &request).await;
        for brief in page["ConnectionTypes"].as_array().unwrap_or_else(|| {
            panic!("every answer must report a ConnectionTypes list, got {page}")
        }) {
            let Some(connection_type) = brief["ConnectionType"].as_str() else {
                continue;
            };
            briefs.insert(connection_type.to_string(), brief.clone());
        }
        token = page["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            return briefs;
        }
    }
    panic!("the walk over the listing must terminate")
}

/// The types a page reports, in the order the service returned them.
fn types_in(page: &Value) -> Vec<String> {
    page["ConnectionTypes"]
        .as_array()
        .unwrap_or_else(|| panic!("every answer must report a ConnectionTypes list, got {page}"))
        .iter()
        .filter_map(|brief| brief["ConnectionType"].as_str().map(str::to_string))
        .collect()
}

/// Each row's brief publishes the resource-retrieval capability, with the value the catalog
/// records for the type — this service routes to no connector's resources, so every type it
/// serves is published as retrieving none — and every other capability member of the brief is
/// the member a read of that one type publishes, with the same value.
#[tokio::test]
async fn every_published_type_announces_whether_its_resources_are_retrieved() {
    let router = emulator();
    given_registration(&router).await;
    let briefs = briefs_of(&router).await;

    for case_type in ROWS
        .iter()
        .map(|row| (row.case, row.connection_type))
        .chain([("an account's own registered connector", REGISTERED_TYPE)])
    {
        let (case, connection_type) = case_type;
        let brief = briefs.get(connection_type).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the listing must report a brief for {connection_type}, got {:?}",
                briefs.keys().collect::<Vec<&String>>()
            )
        });
        let listed = &brief["Capabilities"];
        assert_eq!(
            listed.get(RESOURCE_RETRIEVAL).and_then(Value::as_bool),
            Some(false),
            "case {case:?}: expected {RESOURCE_RETRIEVAL} published as false, got {listed}"
        );
        let read = describe(&router, connection_type).await;
        let mut listed_rest = listed.clone();
        let mut read_rest = read["Capabilities"].clone();
        for document in [&mut listed_rest, &mut read_rest] {
            if let Some(members) = document.as_object_mut() {
                members.remove(RESOURCE_RETRIEVAL);
            }
        }
        assert_eq!(
            listed_rest, read_rest,
            "case {case:?}: a brief and a read of one type publish the same capabilities beside \
             it, got {brief} and {read}"
        );
    }
}

/// And the capability is published for EVERY type the catalogue publishes an entry for, so a
/// client reading it never reads false by omission for a type no row above names.
#[tokio::test]
async fn the_resource_retrieval_capability_is_published_for_every_listed_type() {
    let router = emulator();
    let briefs = briefs_of(&router).await;

    for (connection_type, brief) in &briefs {
        assert_eq!(
            brief["Capabilities"]
                .get(RESOURCE_RETRIEVAL)
                .and_then(Value::as_bool),
            Some(false),
            "case {connection_type}: every brief publishes {RESOURCE_RETRIEVAL}, got {brief}"
        );
    }
}

/// Each row's brief names the page documenting the type exactly where the service maintains the
/// connector, as the host-free PATH of that page — and the logo it publishes is on the endpoint
/// the request arrived on, so neither address sends a client to a host this service does not
/// answer.
#[tokio::test]
async fn a_brief_names_no_host_other_than_the_one_it_was_reached_on() {
    let router = emulator();
    given_registration(&router).await;
    let briefs = briefs_of(&router).await;

    for row in ROWS {
        let case = row.case;
        let brief = briefs.get(row.connection_type).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the listing must report a brief for {}, got {:?}",
                row.connection_type,
                briefs.keys().collect::<Vec<&String>>()
            )
        });
        let expected = row.documents_the_type.then(|| {
            format!(
                "{CONNECTION_PROPERTIES_PAGE}#connection-properties-{}",
                row.connection_type.to_ascii_lowercase()
            )
        });
        assert_eq!(
            brief.get("DocumentationUrl").and_then(Value::as_str),
            expected.as_deref(),
            "case {case:?}: expected the documentation address {expected:?}, got {brief}"
        );
        // The same address a read of that one type publishes, so the two cannot name different
        // pages.
        let read = describe(&router, row.connection_type).await;
        assert_eq!(
            read.get("DocumentationUrl").and_then(Value::as_str),
            expected.as_deref(),
            "case {case:?}: a read must publish the same documentation address, got {read}"
        );
    }
}

/// And NO brief the catalogue publishes names a foreign host: every address it answers is either
/// a host-free path into this service's own documentation or an address on the endpoint the
/// request arrived on.
#[tokio::test]
async fn no_published_address_names_a_foreign_host() {
    let router = emulator();
    given_registration(&router).await;
    let briefs = briefs_of(&router).await;

    for (connection_type, brief) in &briefs {
        let case = connection_type;
        if let Some(documentation) = brief.get("DocumentationUrl").and_then(Value::as_str) {
            assert!(
                documentation.starts_with(CONNECTION_PROPERTIES_PAGE),
                "case {case}: a documentation address is the host-free path of the page that \
                 documents the type, got {documentation:?}"
            );
        }
        let logo = brief
            .get("LogoUrl")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case}: every brief publishes a logo, got {brief}"));
        assert!(
            logo.contains("/connection-types/"),
            "case {case}: the logo is published on the endpoint the request arrived on, got \
             {logo:?}"
        );
    }
}

/// A request that names no `MaxResults` is answered with the whole discovery listing in one page
/// and no continuation token, while a request that names one is answered with at most that many
/// types — and whatever the page size, the types reported are the same listing in the same order.
///
/// The rows are no page size at all, each published bound of the member's range and a size
/// between them.
#[tokio::test]
async fn a_listing_that_names_no_page_size_answers_the_whole_catalogue() {
    let router = emulator();
    given_registration(&router).await;

    let whole = list(&router, &json!({})).await;
    let listed = types_in(&whole);
    assert!(
        whole.get("NextToken").is_none(),
        "a listing that names no page size is answered in one page, got {}",
        whole["NextToken"]
    );
    let published = CONNECTION_TYPE_VALUES
        .iter()
        .filter(|connection_type| publishes_own_listing_entry(connection_type))
        .count()
        + 1;
    assert_eq!(
        listed.len(),
        published,
        "the one page carries every type the catalogue publishes an entry for beside the \
         registered one, got {listed:?}"
    );
    // And that is more types than the largest page `MaxResults` admits, which is what makes the
    // rule observable: a bound the caller did not ask for would hide the rest of them.
    assert!(
        i64::try_from(listed.len()).unwrap_or(i64::MAX) > MAX_PAGE_SIZE,
        "the catalogue publishes more types than the largest page MaxResults admits, got {}",
        listed.len()
    );

    for page_size in [MIN_PAGE_SIZE, 7, MAX_PAGE_SIZE] {
        let case = format!("MaxResults {page_size}");
        let mut reported: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..(4 * CONNECTION_TYPE_VALUES.len() + 16) {
            let mut request = json!({ "MaxResults": page_size });
            if let Some(token) = token.as_deref() {
                request["NextToken"] = json!(token);
            }
            let page = list(&router, &request).await;
            let types = types_in(&page);
            assert!(
                i64::try_from(types.len()).unwrap_or(i64::MAX) <= page_size,
                "case {case}: a page holds at most that many types, got {}",
                types.len()
            );
            reported.extend(types);
            token = page["NextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            reported, listed,
            "case {case}: the pages must concatenate to the listing one page reports"
        );
    }
}
