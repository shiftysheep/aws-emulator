// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two publication rules a connection-type brief answers under: the
//! capabilities of a FEDERATED-CATALOG connector, and the form of the documentation address.
//!
//! RULE under test, over the whole catalogue rather than one connector:
//!
//! 1. A connection type the catalog publishes as queryable through a federated catalog is
//!    published with the federated-catalog compute environment, and a type usable from that
//!    environment ALONE is published with the read data operation alone — what queries such a
//!    source is a catalog federation, which reads it. The flag and the environment say one
//!    thing: a brief publishes `SupportsCatalogFederation` true exactly when its
//!    `SupportedComputeEnvironments` carry `ATHENA`.
//! 2. Every documentation address a brief publishes is the PATH of the page on this service's
//!    own documentation site and carries no host: the catalogue publishes the address as a
//!    host-relative path, so a client resolves it against the origin it was served from rather
//!    than against a host this service does not answer on.
//!
//! Both rules are asserted over EVERY type the catalogue publishes an entry for, with a table of
//! named rows spanning the classes the rules distinguish: a connector published for the Spark
//! runtime, one published for the federated catalog alone, one published for both, one usable
//! from no Glue environment at all, and a connector the source's own vendor publishes (which
//! carries no documentation address of this service's own).
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.
//!
//! Members read: `ConnectionTypeBrief$Capabilities` and the `SupportsCatalogFederation` flag and
//! `DocumentationUrl` this crate's overlay model declares beside it
//! (`smithy_query shape=ConnectionTypeBrief,Capabilities`, `smithy-model/LOCAL-ADDITIONS.md`),
//! whose compute environments are the values of the modelled `ComputeEnvironment` enum
//! (`SPARK`, `ATHENA`, `PYTHON`) and whose data operations are the values of `DataOperation`
//! (`READ`, `WRITE`).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, string_list};

/// The compute environment a source queried through a federated catalog is reached from, as the
/// modelled `ComputeEnvironment` enum declares it.
const COMPUTE_ENVIRONMENT_ATHENA: &str = "ATHENA";

/// The data operation a federated catalog runs against the source it queries.
const DATA_OPERATION_READ: &str = "READ";

/// The page the catalogue documents the configuration of every type it maintains on, as the
/// path every published documentation address starts with. Source:
/// `crate::state::connection_properties_section_path`, the one place the catalogue composes it.
const CONNECTION_PROPERTIES_PAGE: &str = "/glue/latest/dg/connection-properties.html";

/// One row of the table: a connection type and the class of publication it stands for.
struct Row {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type published.
    connection_type: &'static str,
    /// The compute environments the catalogue publishes it for.
    compute_environments: &'static [&'static str],
    /// The data operations a job may run against its source.
    data_operations: &'static [&'static str],
    /// Whether a federated catalog can query it.
    catalog_federation: bool,
    /// Whether the brief publishes an address in this service's own documentation.
    publishes_documentation: bool,
}

/// One row per class the two rules distinguish. `CLOUDERAHIVE`, `CLOUDERAIMPALA`, `AZURESQL` and
/// `BIGQUERY` are types the recorded listing discloses the publication of; `HBASE` and
/// `ZENDESK` are types it did not cite, carried here so the rules are read over a type the
/// issue did not name.
const ROWS: &[Row] = &[
    Row {
        case: "a relational engine published as a federated-catalog connector",
        connection_type: "CLOUDERAHIVE",
        compute_environments: &[COMPUTE_ENVIRONMENT_ATHENA],
        data_operations: &[DATA_OPERATION_READ],
        catalog_federation: true,
        publishes_documentation: true,
    },
    Row {
        case: "the other federated-catalog connector the recorded listing discloses",
        connection_type: "CLOUDERAIMPALA",
        compute_environments: &[COMPUTE_ENVIRONMENT_ATHENA],
        data_operations: &[DATA_OPERATION_READ],
        catalog_federation: true,
        publishes_documentation: true,
    },
    Row {
        case: "a relational engine published for the Spark runtime, federating nothing",
        connection_type: "AZURESQL",
        compute_environments: &["SPARK"],
        data_operations: &["READ", "WRITE"],
        catalog_federation: false,
        publishes_documentation: true,
    },
    Row {
        case: "a source published for the Spark runtime AND for a federated catalog",
        connection_type: "BIGQUERY",
        compute_environments: &["SPARK", COMPUTE_ENVIRONMENT_ATHENA],
        data_operations: &["READ", "WRITE"],
        catalog_federation: true,
        publishes_documentation: true,
    },
    Row {
        case: "a store the recorded listing does not cite, published for the Spark runtime",
        connection_type: "HBASE",
        compute_environments: &["SPARK"],
        data_operations: &["READ", "WRITE"],
        catalog_federation: false,
        publishes_documentation: true,
    },
    Row {
        case: "the engine a view's Athena dialect is validated against, usable from that one \
               environment",
        connection_type: "VIEW_VALIDATION_ATHENA",
        compute_environments: &[COMPUTE_ENVIRONMENT_ATHENA],
        data_operations: &[DATA_OPERATION_READ],
        catalog_federation: true,
        publishes_documentation: true,
    },
    Row {
        case: "an engine no Glue compute environment runs, federating nothing",
        connection_type: "VIEW_VALIDATION_REDSHIFT",
        compute_environments: &[],
        data_operations: &[DATA_OPERATION_READ],
        catalog_federation: false,
        publishes_documentation: true,
    },
    Row {
        case: "a connector the source's own vendor publishes and documents",
        connection_type: "ZENDESK",
        compute_environments: &["SPARK"],
        data_operations: &[DATA_OPERATION_READ],
        catalog_federation: false,
        publishes_documentation: false,
    },
];

/// Every brief the listing publishes, keyed by the type it is about: the listing pages, so the
/// pages are walked to exhaustion rather than one page being asked for and trusted.
///
/// The walk is BOUNDED: a listing that handed back a continuation token for ever would fail the
/// suite instead of hanging it, so it takes a fixed number of calls at most.
async fn briefs_of(router: &MultiServiceRouter) -> BTreeMap<String, Value> {
    let mut briefs: BTreeMap<String, Value> = BTreeMap::new();
    let mut token: Option<String> = None;
    let mut calls_allowed = 256;
    loop {
        let request = match token {
            Some(ref next) => json!({ "NextToken": next }),
            None => json!({}),
        };
        let page = ok(router, "ListConnectionTypes", &request).await;
        for brief in page["ConnectionTypes"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let Some(connection_type) = brief["ConnectionType"].as_str() else {
                continue;
            };
            briefs.insert(connection_type.to_string(), brief.clone());
        }
        token = page
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            return briefs;
        }
        calls_allowed -= 1;
        assert!(
            calls_allowed > 0,
            "the listing must come to an end: it handed back a continuation token on every one \
             of the calls this walk allows, after {} brief(s)",
            briefs.len()
        );
    }
}

/// Each row is published with the capabilities its class carries, on BOTH surfaces: the brief
/// the listing publishes and the read of that one type.
#[tokio::test]
async fn a_federated_catalog_connector_is_published_for_that_catalog_and_read_only() {
    let router = emulator();
    let briefs = briefs_of(&router).await;

    for row in ROWS {
        let case = row.case;
        let brief = briefs.get(row.connection_type).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a brief for {}, got {:?}",
                row.connection_type,
                briefs.keys().collect::<Vec<&String>>()
            )
        });
        let read = ok(
            &router,
            "DescribeConnectionType",
            &json!({ "ConnectionType": row.connection_type }),
        )
        .await;
        for (surface, body) in [("the listing", brief), ("the read", &read)] {
            let capabilities = body.get("Capabilities").unwrap_or_else(|| {
                panic!("case {case:?}: {surface} must publish the capabilities, got {body}")
            });
            assert_eq!(
                string_list(capabilities, "SupportedComputeEnvironments"),
                expected_list(row.compute_environments),
                "case {case:?}: {surface} must publish the compute environments {:?} for {}, got \
                 {capabilities}",
                row.compute_environments,
                row.connection_type
            );
            assert_eq!(
                string_list(capabilities, "SupportedDataOperations"),
                expected_list(row.data_operations),
                "case {case:?}: {surface} must publish the data operations {:?} for {}, got \
                 {capabilities}",
                row.data_operations,
                row.connection_type
            );
            assert_eq!(
                capabilities
                    .get("SupportsCatalogFederation")
                    .and_then(Value::as_bool),
                Some(row.catalog_federation),
                "case {case:?}: {surface} must publish SupportsCatalogFederation as {} for {}, \
                 got {capabilities}",
                row.catalog_federation,
                row.connection_type
            );
        }
        let documentation = brief.get("DocumentationUrl").and_then(Value::as_str);
        assert_eq!(
            documentation.is_some(),
            row.publishes_documentation,
            "case {case:?}: the brief of {} must publish a documentation address: {}, got \
             {brief}",
            row.connection_type,
            row.publishes_documentation,
        );
    }
}

/// And the two rules hold for EVERY type the catalogue publishes an entry for: the flag and the
/// federated-catalog environment say one thing, a type usable from that environment alone is
/// published read-only, and every documentation address published is the host-free path of the
/// page that documents the type.
#[tokio::test]
async fn every_published_brief_follows_the_federation_and_documentation_rules() {
    let router = emulator();
    let briefs = briefs_of(&router).await;
    assert!(
        briefs.len() > 1,
        "expected the catalogue to publish a brief per connection type, got {:?}",
        briefs.keys().collect::<Vec<&String>>()
    );

    for (connection_type, brief) in &briefs {
        let case = connection_type;
        let capabilities = brief.get("Capabilities").unwrap_or_else(|| {
            panic!("case {case}: expected the published capabilities, got {brief}")
        });
        let environments = string_list(capabilities, "SupportedComputeEnvironments");
        let operations = string_list(capabilities, "SupportedDataOperations");
        let federates = capabilities
            .get("SupportsCatalogFederation")
            .and_then(Value::as_bool)
            .unwrap_or_default();
        assert_eq!(
            federates,
            environments
                .iter()
                .any(|environment| environment == COMPUTE_ENVIRONMENT_ATHENA),
            "case {case}: a type is published as federating exactly when it is published for the \
             federated-catalog environment, got {capabilities}"
        );
        if environments == vec![COMPUTE_ENVIRONMENT_ATHENA.to_string()] {
            assert_eq!(
                operations,
                vec![DATA_OPERATION_READ.to_string()],
                "case {case}: a type usable from the federated catalog alone is published \
                 read-only, got {capabilities}"
            );
        }
        let Some(documentation) = brief.get("DocumentationUrl").and_then(Value::as_str) else {
            continue;
        };
        assert_eq!(
            documentation,
            format!(
                "{CONNECTION_PROPERTIES_PAGE}#connection-properties-{}",
                connection_type.to_ascii_lowercase()
            ),
            "case {case}: the documentation address must be the host-free path of the section \
             that documents the type, got {documentation:?}"
        );
    }
}

/// The published values of one expected list, as a reported document carries them.
fn expected_list(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}
