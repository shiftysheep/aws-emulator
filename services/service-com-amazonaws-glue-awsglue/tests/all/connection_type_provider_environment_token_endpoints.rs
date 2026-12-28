// SPDX-License-Identifier: CC0-1.0

//! The TOKEN endpoint a `DescribeConnectionType` publishes for a connector whose provider runs
//! one per environment of its product.
//!
//! The rule under test: the addresses of a provider's token endpoint are published the way the
//! addresses of its authorization server are — one entry per environment of the product an
//! account may live on, each under the label of that environment and with the account the
//! catalog records of it — because the token of a connection is obtained from the environment
//! that authorized it. A read that collapsed a provider's environments to one entry would offer
//! a client the endpoint of an environment its own account does not live on, and a create
//! written against it would be authorized nowhere.
//!
//! The rows differ along what the rule generalises over: how many environments the connector's
//! row records (two, and one), which grant its provider authorizes by (the authorization-code
//! leg, the client-credentials exchange) and who supplies the address (the caller picking
//! between the published environments, or the service where the provider runs one endpoint for
//! every account). One row is a connector the recordings these rows come from do not cite.
//!
//! The members read (`AuthenticationConfiguration$OAuth2Properties`, its `TokenUrl` descriptor
//! and that descriptor's `AllowedValues`, `DefaultValue` and `PropertyType`) are the modelled
//! ones (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AllowedValue")`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// One connector's published token endpoint: every address its row records, the environment each
/// of them is published under, and who supplies the value.
struct TokenEndpointRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The addresses the catalog publishes, in the order it lists them, each with the label of
    /// the environment it issues tokens for.
    addresses: &'static [(&'static str, &'static str)],
    /// Who supplies the value: the caller picking between the published environments, or the
    /// service where the provider runs one endpoint for every account.
    property_type: &'static str,
}

/// The caller, picking which of the published environments the connection is created against.
const USER_INPUT: &str = "USER_INPUT";

/// The service, where the provider runs one endpoint for every account.
const READ_ONLY: &str = "READ_ONLY";

/// The rows: an e-signature monitor and a payments platform, each of whose providers runs a token
/// endpoint per environment of the product — one authorized through its authorization server and
/// one authorizing the client application itself — beside a platform whose provider runs a single
/// endpoint, so a connector that publishes one address is not read as publishing a list.
const TOKEN_ENDPOINT_ROWS: &[TokenEndpointRow] = &[
    TokenEndpointRow {
        case: "a provider that issues tokens from either of two environments of its product",
        connection_type: "DOCUSIGNMONITOR",
        addresses: &[
            ("https://account.docusign.com/oauth/token", "Production"),
            ("https://account-d.docusign.com/oauth/token", "Developer"),
        ],
        property_type: USER_INPUT,
    },
    TokenEndpointRow {
        case: "a second such provider, which the recordings these rows come from do not cite",
        connection_type: "PAYPAL",
        addresses: &[
            ("https://api-m.paypal.com/v1/oauth2/token", "Production"),
            (
                "https://api-m.sandbox.paypal.com/v1/oauth2/token",
                "Sandbox",
            ),
        ],
        property_type: USER_INPUT,
    },
    TokenEndpointRow {
        case: "a provider that issues the tokens of every account at one endpoint",
        connection_type: "DOMO",
        addresses: &[("https://api.domo.com/oauth/token", "")],
        property_type: READ_ONLY,
    },
];

/// Every environment a provider issues tokens from is published as a value the token endpoint
/// admits, under that environment's own label, and the first of them is the address a create that
/// states none is authorized against.
#[tokio::test]
async fn a_providers_token_endpoint_is_published_once_per_environment_of_its_product() {
    let router = emulator();

    for row in TOKEN_ENDPOINT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let endpoint = &read["AuthenticationConfiguration"]["OAuth2Properties"]["TokenUrl"];
        let published: Vec<String> = endpoint["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .map(|value| value["Value"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<String> = row
            .addresses
            .iter()
            .map(|(address, _)| (*address).to_string())
            .collect();
        assert_eq!(
            published, expected,
            "case {case:?}: expected the addresses {expected:?}, in the order the catalog lists \
             them, got {endpoint}"
        );
        // Each address is published under the label of the environment it issues tokens for,
        // where the catalog records one: a client renders that environment and not the address
        // repeated back at it. The account beside it is that address's own — the provider's
        // wording for the environment — so no two of a provider's endpoints share one.
        let mut accounts: Vec<String> = Vec::new();
        for (position, (address, environment)) in row.addresses.iter().enumerate() {
            if environment.is_empty() {
                continue;
            }
            let value = &endpoint["AllowedValues"][position];
            assert_eq!(
                value["DisplayName"].as_str(),
                Some(*environment),
                "case {case:?}: expected {address:?} published under the label {environment:?}, \
                 got {value}"
            );
            let account = value["Description"].as_str().unwrap_or_default().to_string();
            assert!(
                !account.is_empty(),
                "case {case:?}: the catalog publishes its account of {address:?} beside it, got \
                 {value}"
            );
            assert!(
                !accounts.contains(&account),
                "case {case:?}: each environment's endpoint carries its own account, got \
                 {account:?} twice in {endpoint}"
            );
            accounts.push(account);
        }
        assert_eq!(
            endpoint["DefaultValue"].as_str(),
            Some(row.addresses[0].0),
            "case {case:?}: expected the first published address as the one a create that states \
             none is authorized against, got {endpoint}"
        );
        assert_eq!(
            endpoint["PropertyType"].as_str(),
            Some(row.property_type),
            "case {case:?}: expected the address supplied as {}, got {endpoint}",
            row.property_type
        );
    }
}
