// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the OAuth2 configuration a `DescribeConnectionType` answers for a
//! connector authorized through an OAuth2 authorization server.
//!
//! The rule under test: every part of that configuration is published from the CATALOG ROW
//! recorded for the connector being read — the grant its own flow obtains a token by and the
//! cases each credential is due in, the addresses it publishes for each endpoint of its provider
//! with that row's own account of each of them, who supplies an address and whether a create has
//! to carry it, the form it is matched against, and the parameters its authorization exchange
//! fills in (the access it asks for, the prompt the user is shown) — so what a read states about
//! a member names the connector whose provider serves it rather than restating one template every
//! OAuth2 connector shares. Where a row records nothing of its own for a member, the shared
//! account of that member is published, which is why the grant property's own sentence is
//! composed from the name the catalog publishes the connector under.
//!
//! The rows differ along what the rule generalises over: how many addresses a row publishes for
//! an endpoint (one, one per environment of the product, one per release of the provider's API),
//! who supplies that address, which grant the provider authorizes by (the authorization-code leg,
//! the client-credentials exchange), whether the row records a requirement, a form, an access
//! type or a prompt of its own, and whether the connector reads a SaaS product or a table catalog
//! served over the Iceberg REST protocol.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.
//!
//! The members read (`AuthenticationConfiguration$OAuth2Properties`, `ConnectionProperties`) and
//! the per-property fields (`Name`, `Description`, `DisplayName`, `Required`, `DefaultValue`,
//! `AllowedValues`, `PropertyType`, `PropertyTypes`, `Validations`, `ConditionallyRequired`) are
//! the modelled ones (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration,AllowedValue,Validation")`).

use fancy_regex::Regex;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, provider_named_by, string_list};

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// The OAuth2 configuration of the type read.
fn oauth2(read: &Value) -> &Value {
    &read["AuthenticationConfiguration"]["OAuth2Properties"]
}

/// The grant whose leg sends the user to the provider's authorization server.
const AUTHORIZATION_CODE: &str = "AUTHORIZATION_CODE";

/// The grant that obtains a token with the client application's own credentials.
const CLIENT_CREDENTIALS: &str = "CLIENT_CREDENTIALS";

/// The caller, who writes the value.
const USER_INPUT: &str = "USER_INPUT";

/// The service, which fills the value into the exchange for the caller to read.
const READ_ONLY: &str = "READ_ONLY";

/// The connection types whose grant property this invariant is read for: connectors reached
/// through six different providers, authorized by three different grants, spanning a SaaS product
/// read over its vendor's API and a table catalog read over the Iceberg REST protocol.
///
/// Each row's catalog records no account of its own for the client application the caller
/// registered, which is what the provider the grant's sentence names is read off
/// ([`provider_named_by`]): a row that records one states the provider in its own words instead,
/// so the sentence composed from the published name is read for the rows that record none.
const GRANT_DESCRIBED_CONNECTORS: &[&str] = &[
    "DOCUSIGNMONITOR",
    "DOMO",
    "FACEBOOKADS",
    "GOOGLEADS",
    "SALESFORCE",
    "DATABRICKSICEBERGRESTCATALOG",
];

/// What the grant property of an OAuth2 connection type IS names the PROVIDER whose data the
/// token it obtains reaches: the sentence is composed from the one name that connector's
/// configuration states its provider under — the same name the descriptors of the caller's own
/// connected app carry — so no two connectors are answered with one account of the member.
#[tokio::test]
async fn the_grant_property_of_each_connector_names_the_connector_it_authorizes() {
    let router = emulator();

    for connection_type in GRANT_DESCRIBED_CONNECTORS {
        let read = describe(&router, connection_type).await;
        let oauth2 = oauth2(&read);
        let published_as = provider_named_by(oauth2);
        assert!(
            !published_as.is_empty(),
            "case {connection_type}: expected the name this configuration states its provider \
             under, got {oauth2}"
        );
        let grant = &oauth2["OAuth2GrantType"];
        let expected = format!(
            "The authorization grant type used when requesting access to your {published_as} \
             data."
        );
        assert_eq!(
            grant.get("Description").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {connection_type}: expected the grant described as {expected:?}, got {grant}"
        );
    }
}

/// One connector whose provider authorizes the CLIENT APPLICATION rather than sending a user to
/// an authorization server: the grant every conditional requirement of its credentials names, and
/// the access its token is asked for.
struct ClientCredentialsRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The access that connector's own row records for its token.
    scope: &'static str,
    /// The account its row records of the grant it admits.
    grant_account: &'static str,
}

/// One row per kind of connector authorized that way: a SaaS product read over its vendor's API,
/// and a table catalog served by a catalog server of the Polaris kind.
const CLIENT_CREDENTIALS_ROWS: &[ClientCredentialsRow] = &[
    ClientCredentialsRow {
        case: "a business-intelligence platform whose provider authorizes its client application",
        connection_type: "DOMO",
        scope: "data",
        grant_account: "Client Credentials.",
    },
    ClientCredentialsRow {
        case: "a table catalog whose token exchange authorizes the client application",
        connection_type: "SNOWFLAKEICEBERGRESTCATALOG",
        scope: "PRINCIPAL_ROLE:ALL",
        grant_account: "Client Credentials",
    },
];

/// A connector whose provider authorizes the client application publishes THAT grant as the one
/// its flow uses: the grant property admits it alone and takes it when a create states none, and
/// every value only that exchange calls for — the scopes it asks for, the credential of the
/// caller's own client application — states that grant as the case it is due in, rather than the
/// authorization-code leg no create of such a connection can state.
#[tokio::test]
async fn a_connector_authorized_by_its_client_application_states_that_grant_everywhere() {
    let router = emulator();

    for row in CLIENT_CREDENTIALS_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let oauth2 = oauth2(&read);
        let grant = &oauth2["OAuth2GrantType"];
        let admitted: Vec<String> = grant["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value["Value"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            admitted,
            vec![CLIENT_CREDENTIALS.to_string()],
            "case {case:?}: expected the one grant this connector's flow uses, got {grant}"
        );
        assert_eq!(
            grant["AllowedValues"][0]["Description"].as_str(),
            Some(row.grant_account),
            "case {case:?}: expected the account this row records of that grant, got {grant}"
        );
        assert_eq!(
            grant.get("DefaultValue").and_then(Value::as_str),
            Some(CLIENT_CREDENTIALS),
            "case {case:?}: expected the grant a create that states none takes, got {grant}"
        );
        let scope = &oauth2["Scope"];
        assert_eq!(
            scope["ConditionallyRequired"][0]["OAuth2GrantType"].as_str(),
            Some(CLIENT_CREDENTIALS),
            "case {case:?}: the access is asked for in that exchange, got {scope}"
        );
        assert_eq!(
            scope.get("DefaultValue").and_then(Value::as_str),
            Some(row.scope),
            "case {case:?}: expected the access this row records, got {scope}"
        );
        let secret = &oauth2["USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET"];
        assert_eq!(
            secret["ConditionallyRequired"][0]["OAuth2GrantType"].as_str(),
            Some(CLIENT_CREDENTIALS),
            "case {case:?}: the credential of the caller's own application is presented in that \
             exchange, got {secret}"
        );
    }
}

/// What the access an authorization exchange asks for IS, as the catalog publishes the descriptor
/// of that parameter.
const ACCESS_TYPE_DESCRIPTION: &str = "Access type for generating refresh token";

/// The access a provider is asked for when the token it issues has to outlive the user's session.
const OFFLINE_ACCESS: &str = "offline";

/// One address the form the rows of the Google products record admits or rejects.
const GOOGLE_TOKEN_URLS: &[(&str, bool)] = &[
    ("https://oauth2.googleapis.com/token", true),
    ("https://oauth2.googleapis.com/token/v2", false),
    ("http://oauth2.googleapis.com/token", false),
    ("https://accounts.google.com/o/oauth2/token", false),
];

/// The connectors authorized through ONE vendor's authorization server, each reading a different
/// product of that vendor: what the rows record is recorded for the authorization server, so every
/// one of them publishes it.
const GOOGLE_AUTHORIZED_CONNECTORS: &[&str] = &[
    "GOOGLEADS",
    "GOOGLEANALYTICS4",
    "GOOGLESEARCHCONSOLE",
    "GOOGLESHEETS",
];

/// A connector whose provider issues a refresh token only when the authorization exchange asks for
/// access that outlives the user's session publishes that access: a value the SERVICE fills into
/// the exchange, due of the creates that state the grant whose leg that exchange is, taking the
/// offline access the row records. The prompt that server shows, the token endpoint the caller
/// writes and the form it is matched against are published from the same row, and the credential
/// of the caller's own client application is not due of a create that presents one, because this
/// provider authorizes a caller that registers no application of its own.
#[tokio::test]
async fn a_connector_whose_exchange_asks_for_offline_access_publishes_it_from_its_own_row() {
    let router = emulator();

    for connection_type in GOOGLE_AUTHORIZED_CONNECTORS {
        let read = describe(&router, connection_type).await;
        let oauth2 = oauth2(&read);

        let access_type = &oauth2["AccessType"];
        assert_eq!(
            access_type.get("Description").and_then(Value::as_str),
            Some(ACCESS_TYPE_DESCRIPTION),
            "case {connection_type}: expected what asking for that access yields, got \
             {access_type}"
        );
        assert_eq!(
            access_type.get("DefaultValue").and_then(Value::as_str),
            Some(OFFLINE_ACCESS),
            "case {connection_type}: expected the access this row records, got {access_type}"
        );
        assert_eq!(
            access_type.get("PropertyType").and_then(Value::as_str),
            Some(READ_ONLY),
            "case {connection_type}: the exchange fills the value in and the caller reads it, got \
             {access_type}"
        );
        assert_eq!(
            string_list(access_type, "PropertyTypes"),
            vec![READ_ONLY.to_string()],
            "case {connection_type}: the descriptor states the one type it is supplied as, got \
             {access_type}"
        );
        assert_eq!(
            access_type["ConditionallyRequired"][0]["OAuth2GrantType"].as_str(),
            Some(AUTHORIZATION_CODE),
            "case {connection_type}: the access is asked for in the leg that sends the user to \
             the provider, got {access_type}"
        );

        let prompt = &oauth2["Prompt"];
        assert_eq!(
            prompt.get("DefaultValue").and_then(Value::as_str),
            Some("consent"),
            "case {connection_type}: expected what that server asks the user for, got {prompt}"
        );

        let token_url = &oauth2["TokenUrl"];
        assert_eq!(
            token_url.get("PropertyType").and_then(Value::as_str),
            Some(USER_INPUT),
            "case {connection_type}: the address this row records as the caller's is published \
             as the caller's, got {token_url}"
        );
        assert_eq!(
            token_url.get("Required").and_then(Value::as_bool),
            Some(true),
            "case {connection_type}: every create of such a connection carries the address, got \
             {token_url}"
        );
        let form = &token_url["Validations"][0];
        assert_eq!(
            form.get("Description").and_then(Value::as_str),
            Some("entry must be a valid Google token url"),
            "case {connection_type}: expected what this row's published form requires of the \
             value, got {token_url}"
        );
        let patterns = string_list(form, "Patterns");
        let published = Regex::new(&patterns[0]).unwrap_or_else(|error| {
            panic!("case {connection_type}: expected a pattern, got {patterns:?} ({error})")
        });
        for (address, admitted) in GOOGLE_TOKEN_URLS {
            assert_eq!(
                published.is_match(address).unwrap_or(false),
                *admitted,
                "case {connection_type}: the published form must {} {address:?}, got {:?}",
                if *admitted { "admit" } else { "reject" },
                patterns[0]
            );
        }

        let secret = &oauth2["USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET"];
        assert_eq!(
            secret.get("Required").and_then(Value::as_bool),
            Some(false),
            "case {connection_type}: this provider authorizes a caller that registers no \
             application of its own, got {secret}"
        );
    }
}

/// One published endpoint of a provider, as one connector's row records it: the member read, each
/// address it publishes with the label and the account the row records for it, and who supplies
/// the value.
struct PublishedEndpointRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The member whose endpoint is read.
    member: &'static str,
    /// Each address the row publishes, with the label it is published under — the address itself
    /// where the row records no other — and the account the row records of it.
    addresses: &'static [(&'static str, &'static str, &'static str)],
    /// Who supplies the value, which the row records.
    property_type: &'static str,
}

/// One row per shape of published endpoint: a provider that runs one authorization server and one
/// token endpoint per ENVIRONMENT of its product, each published under that environment's label
/// with the vendor's own account of it, and a provider that runs one per RELEASE of its API, each
/// published under the address itself with that release's account of it.
const PUBLISHED_ENDPOINT_ROWS: &[PublishedEndpointRow] = &[
    PublishedEndpointRow {
        case: "the authorization servers of a product served per environment",
        connection_type: "DOCUSIGNMONITOR",
        member: "AuthorizationCodeUrl",
        addresses: &[
            (
                "https://account.docusign.com/oauth/auth",
                "Production",
                "DocuSign Production auth code URL",
            ),
            (
                "https://account-d.docusign.com/oauth/auth",
                "Developer",
                "DocuSign Developer auth code URL",
            ),
        ],
        property_type: USER_INPUT,
    },
    PublishedEndpointRow {
        case: "the token endpoints of that same product",
        connection_type: "DOCUSIGNMONITOR",
        member: "TokenUrl",
        addresses: &[
            (
                "https://account.docusign.com/oauth/token",
                "Production",
                "DocuSign Production token URL",
            ),
            (
                "https://account-d.docusign.com/oauth/token",
                "Developer",
                "DocuSign Developer token URL",
            ),
        ],
        property_type: USER_INPUT,
    },
    PublishedEndpointRow {
        case: "the authorization servers of a page-metrics connector, one per API release",
        connection_type: "FACEBOOKPAGEINSIGHTS",
        member: "AuthorizationCodeUrl",
        addresses: &[
            (
                "https://www.facebook.com/v17.0/dialog/oauth",
                "https://www.facebook.com/v17.0/dialog/oauth",
                "FacebookPageInsights v17.0 auth code URL.",
            ),
            (
                "https://www.facebook.com/v18.0/dialog/oauth",
                "https://www.facebook.com/v18.0/dialog/oauth",
                "FacebookPageInsights v18.0 auth code URL.",
            ),
            (
                "https://www.facebook.com/v19.0/dialog/oauth",
                "https://www.facebook.com/v19.0/dialog/oauth",
                "FacebookPageInsights v19.0 auth code URL.",
            ),
            (
                "https://www.facebook.com/v20.0/dialog/oauth",
                "https://www.facebook.com/v20.0/dialog/oauth",
                "FacebookPageInsights v20.0 auth code URL.",
            ),
            (
                "https://www.facebook.com/v21.0/dialog/oauth",
                "https://www.facebook.com/v21.0/dialog/oauth",
                "FacebookPageInsights v21.0 auth code URL.",
            ),
        ],
        property_type: READ_ONLY,
    },
];

/// Every address a connector's row publishes for an endpoint of its provider is a value that
/// endpoint admits, under the label and with the account the row records for it, and who supplies
/// the value is what the row records — so a client is offered every environment and every release
/// the connector supports rather than the one the catalog happens to list first.
#[tokio::test]
async fn every_address_a_row_publishes_for_an_endpoint_is_published_as_that_row_records_it() {
    let router = emulator();

    for row in PUBLISHED_ENDPOINT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let endpoint = &oauth2(&read)[row.member];
        let admitted = endpoint["AllowedValues"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            admitted.len(),
            row.addresses.len(),
            "case {case:?}: expected the {} addresses this row publishes, got {endpoint}",
            row.addresses.len()
        );
        for (position, (address, label, account)) in row.addresses.iter().enumerate() {
            let published = &admitted[position];
            assert_eq!(
                published["Value"].as_str(),
                Some(*address),
                "case {case:?}: expected {address:?} at position {position}, got {published}"
            );
            assert_eq!(
                published["DisplayName"].as_str(),
                Some(*label),
                "case {case:?}: expected {address:?} published under {label:?}, got {published}"
            );
            assert_eq!(
                published["Description"].as_str(),
                Some(*account),
                "case {case:?}: expected the account this row records of {address:?}, got \
                 {published}"
            );
        }
        assert_eq!(
            endpoint.get("DefaultValue").and_then(Value::as_str),
            row.addresses.first().map(|(address, _, _)| *address),
            "case {case:?}: expected the first published address as the one a create that states \
             none reaches, got {endpoint}"
        );
        assert_eq!(
            endpoint.get("PropertyType").and_then(Value::as_str),
            Some(row.property_type),
            "case {case:?}: expected the address supplied as {:?}, got {endpoint}",
            row.property_type
        );
        assert_eq!(
            string_list(endpoint, "PropertyTypes"),
            vec![row.property_type.to_string()],
            "case {case:?}: the descriptor states the one type it is supplied as, got {endpoint}"
        );
    }
}

/// One address the form the table catalog's own row records admits or rejects: the token exchange
/// of an account of that vendor, and addresses of another host, another path and another scheme.
const POLARIS_TOKEN_URLS: &[(&str, bool)] = &[
    (
        "https://account.snowflakecomputing.com/polaris/api/catalog/v1/oauth/tokens",
        true,
    ),
    (
        "https://another-account.eu-west-1.snowflakecomputing.com/polaris/api/catalog/v1/oauth/tokens",
        true,
    ),
    (
        "https://account.snowflakecomputing.com/polaris/api/catalog/v1/oauth/token",
        false,
    ),
    ("https://account.example.invalid/polaris/api/catalog/v1/oauth/tokens", false),
    (
        "http://account.snowflakecomputing.com/polaris/api/catalog/v1/oauth/tokens",
        false,
    ),
];

/// The create properties every table catalog read over the Iceberg REST protocol publishes beside
/// the catalog it serves: how the connection vends credentials, the certificate its server
/// presents, the casing a federation matches its names by, the catalogs a job reads and the proxy
/// the connector's traffic is routed through.
const REST_CATALOG_PROPERTIES: &[&str] = &[
    "CREDENTIAL_VENDING_MODE",
    "CUSTOM_CERT_S3_LOCATION",
    "CATALOG_CASING_FILTER",
    "SOURCE_CATALOG_LIST",
    "PROXY_HOST",
    "PROXY_PORT",
    "PROXY_MODE",
    "PROXY_PROTOCOL",
];

/// A table catalog served by a catalog server of the Polaris kind publishes the endpoint that
/// server's token exchange is served at as a value the CALLER writes, matched against the form an
/// address of that vendor's own catalog is written in — so an address of another host or another
/// path is rejected before a connection is created with it — beside the create properties every
/// catalog read over that protocol publishes.
#[tokio::test]
async fn a_polaris_table_catalog_publishes_its_vendors_token_endpoint_and_catalog_properties() {
    let router = emulator();

    let read = describe(&router, "SNOWFLAKEICEBERGRESTCATALOG").await;
    let token_url = &oauth2(&read)["TokenUrl"];
    assert_eq!(
        token_url.get("Required").and_then(Value::as_bool),
        Some(true),
        "case SNOWFLAKEICEBERGRESTCATALOG: every create of such a connection carries the address, \
         got {token_url}"
    );
    let form = &token_url["Validations"][0];
    assert_eq!(
        form.get("Description").and_then(Value::as_str),
        Some("Entry must match the regular expression."),
        "case SNOWFLAKEICEBERGRESTCATALOG: expected what this row's published form requires of \
         the value, got {token_url}"
    );
    let patterns = string_list(form, "Patterns");
    let published = Regex::new(&patterns[0])
        .unwrap_or_else(|error| panic!("expected a pattern, got {patterns:?} ({error})"));
    for (address, admitted) in POLARIS_TOKEN_URLS {
        assert_eq!(
            published.is_match(address).unwrap_or(false),
            *admitted,
            "case SNOWFLAKEICEBERGRESTCATALOG: the published form must {} {address:?}, got {:?}",
            if *admitted { "admit" } else { "reject" },
            patterns[0]
        );
    }

    let properties = &read["ConnectionProperties"];
    for key in REST_CATALOG_PROPERTIES {
        assert!(
            properties.get(*key).is_some(),
            "case SNOWFLAKEICEBERGRESTCATALOG: expected the create property {key} every catalog \
             read over this protocol publishes, got {properties}"
        );
    }
}
