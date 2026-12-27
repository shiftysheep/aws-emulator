// SPDX-License-Identifier: CC0-1.0

//! The connectors the catalog publishes as REST integrations and whose OWN published catalog
//! the service records.
//!
//! The rule under test: a read of a connection type answers the authentication, the credential
//! keys and the create properties THAT CONNECTOR'S provider defines, over the shared descriptors
//! of the way its source is reached — so a connector read with the key its provider issued
//! answers that key, where in the request the connector carries it, the key the provider takes
//! it under and the template its value is written into, and a connector authorized through the
//! provider's own authorization server is published as authorized that way, with that server's
//! endpoints and the access its token is asked for, rather than as one reached with a key.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the spelling of
//! the credential key (underscored, camel-cased, a word), the key the provider takes it under
//! (the one the bearer scheme names, a header of the provider's own naming, the descriptor's own
//! name), whether a template wraps the value, where in the request a create's own value travels
//! (a header, a path segment, the query), and whether the catalog publishes one base address or
//! a choice of them.
//!
//! The document is read back through the service's own read and never out of the crate's own
//! tables. The members read (`Property$KeyOverride`, `$Format`, `$PropertyLocation`,
//! `$PropertyType`, `$Required`, `$DefaultValue`, `$AllowedValues`, `$DataType`,
//! `AuthConfiguration$CustomAuthenticationProperties`, `$OAuth2Properties`,
//! `DescribeConnectionTypeResponse$ConnectorAuthenticationConfiguration`) are the modelled ones
//! and the overlay's additions beside them
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy-model/LOCAL-ADDITIONS.md` for the overlay).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, string_list};

/// A read of one connection type, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// One create property a connector publishes: the key a create states it under and where in the
/// request the connector carries the value, the empty string standing for a value the connector
/// carries nowhere in particular.
type PublishedProperty = (&'static str, &'static str);

/// One row of the token-keyed table: the connector, the key its credential map is keyed by, the
/// key the provider takes that credential under and the template it is written into where the
/// catalog records either, the create properties the connector publishes beside its base
/// address, and the addresses that base address admits — one for a provider serving its API at a
/// single address, several for one serving an environment or a region of its own.
struct TokenKeyedConnector {
    connection_type: &'static str,
    credential: &'static str,
    key_override: Option<&'static str>,
    format: Option<&'static str>,
    properties: &'static [PublishedProperty],
    addresses: &'static [&'static str],
}

/// The connectors read with the key their provider issues, one per way such a key is taken: as a
/// bearer token under the scheme's own header, under a header the provider names itself, with a
/// value the create writes into a path segment, and with values it writes into the query.
const TOKEN_KEYED_CONNECTORS: &[TokenKeyedConnector] = &[
    TokenKeyedConnector {
        connection_type: "SQUARE",
        credential: "access_token",
        key_override: Some("Authorization"),
        format: Some("Bearer {value}"),
        properties: &[("Square-Version", "HEADER")],
        addresses: &[
            "https://connect.squareup.com",
            "https://connect.squareupsandbox.com",
        ],
    },
    TokenKeyedConnector {
        connection_type: "TABLEAU",
        credential: "session_token",
        key_override: Some("X-Tableau-Auth"),
        format: None,
        properties: &[
            ("Accept", "HEADER"),
            ("SITE_ID", "PATH"),
            ("INSTANCE_HOST", "PATH"),
        ],
        addresses: &["https://{INSTANCE_HOST}"],
    },
    TokenKeyedConnector {
        connection_type: "TWENTY",
        credential: "api_token",
        key_override: Some("Authorization"),
        format: Some("Bearer {value}"),
        properties: &[],
        addresses: &["https://api.twenty.com/rest"],
    },
    TokenKeyedConnector {
        connection_type: "TYPEFORM",
        credential: "personalAccessToken",
        key_override: Some("Authorization"),
        format: Some("Bearer {value}"),
        properties: &[],
        addresses: &["https://api.typeform.com", "https://api.eu.typeform.com"],
    },
    TokenKeyedConnector {
        connection_type: "VERCEL",
        credential: "accessToken",
        key_override: Some("Authorization"),
        format: Some("Bearer {value}"),
        properties: &[("teamId", "QUERY_PARAM"), ("slug", "QUERY_PARAM")],
        addresses: &["https://api.vercel.com"],
    },
    TokenKeyedConnector {
        connection_type: "VWO",
        credential: "apiToken",
        key_override: Some("token"),
        format: None,
        properties: &[("accountId", "PATH")],
        addresses: &["https://app.vwo.com"],
    },
];

/// One row of the provider-authorized table: the connector, the endpoints of the provider's own
/// authorization server, the access its token is asked for, the create properties it publishes
/// beside its base address, and that address.
struct ProviderAuthorizedConnector {
    connection_type: &'static str,
    authorization_code_url: &'static str,
    token_url: &'static str,
    scope: &'static str,
    properties: &'static [PublishedProperty],
    base_address: &'static str,
}

/// The connectors authorized through their provider's own authorization server, one per way such
/// a connector addresses the account whose records it reads: under a header the provider names
/// itself, in the query of the request, and under a header named by the key itself.
const PROVIDER_AUTHORIZED_CONNECTORS: &[ProviderAuthorizedConnector] = &[
    ProviderAuthorizedConnector {
        connection_type: "XERO",
        authorization_code_url: "https://login.xero.com/identity/connect/authorize",
        token_url: "https://identity.xero.com/connect/token",
        scope: "offline_access accounting.settings.read accounting.contacts.read \
                accounting.transactions.read accounting.reports.read",
        properties: &[("Accept", "HEADER"), ("tenantId", "HEADER")],
        base_address: "https://api.xero.com",
    },
    ProviderAuthorizedConnector {
        connection_type: "ZOHOBOOKS",
        authorization_code_url: "https://accounts.zoho.com/oauth/v2/auth",
        token_url: "https://accounts.zoho.com/oauth/v2/token",
        scope: "ZohoBooks.fullaccess.READ",
        properties: &[("organization_id", "QUERY_PARAM")],
        base_address: "https://www.zohoapis.com/books/v3",
    },
    ProviderAuthorizedConnector {
        connection_type: "ZOHODESK",
        authorization_code_url: "https://accounts.zoho.com/oauth/v2/auth",
        token_url: "https://accounts.zoho.com/oauth/v2/token",
        scope: "Desk.basic.READ,Desk.tickets.READ,Desk.contacts.READ",
        properties: &[("orgId", "HEADER")],
        base_address: "https://desk.zoho.com/api/v1",
    },
    ProviderAuthorizedConnector {
        connection_type: "ZOHOINVOICE",
        authorization_code_url: "https://accounts.zoho.com/oauth/v2/auth",
        token_url: "https://accounts.zoho.com/oauth/v2/token",
        scope: "ZohoInvoice.fullaccess.READ",
        properties: &[("organization_id", "QUERY_PARAM")],
        base_address: "https://www.zohoapis.com/invoice/v3",
    },
];

/// The key a create of a REST-reached connection states the base address of the provider's API
/// under.
const BASE_ADDRESS: &str = "URL";

/// The values a property admits, as the answered descriptor lists them.
fn admitted(descriptor: &Value) -> Vec<String> {
    descriptor["AllowedValues"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value["Value"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// What a read answers for each create property the row records, and for the base address of the
/// provider's API.
fn assert_published_properties(
    case: &str,
    read: &Value,
    properties: &[PublishedProperty],
    addresses: &[&str],
) {
    let published = &read["ConnectionProperties"];
    for (key, location) in properties {
        let descriptor = &published[*key];
        assert!(
            descriptor.is_object(),
            "case {case}: expected the create property {key} the connector publishes, got \
             {published}"
        );
        assert_eq!(
            descriptor["PropertyLocation"].as_str(),
            Some(*location),
            "case {case}: expected {key} carried in the {location} of the connector's request, \
             got {descriptor}"
        );
        assert_eq!(
            descriptor["Required"].as_bool(),
            Some(true),
            "case {case}: a create of such a connection states {key}, got {descriptor}"
        );
        assert_eq!(
            descriptor["DisplayName"].as_str(),
            Some(*key),
            "case {case}: {key} is published under the provider's own key, got {descriptor}"
        );
    }

    let address = &published[BASE_ADDRESS];
    assert_eq!(
        address["DefaultValue"].as_str(),
        addresses.first().copied(),
        "case {case}: expected the address the connector reaches when a create states none, got \
         {address}"
    );
    let expected: Vec<String> = match addresses.len() {
        0 | 1 => Vec::new(),
        _ => addresses.iter().map(|value| (*value).to_string()).collect(),
    };
    assert_eq!(
        admitted(address),
        expected,
        "case {case}: expected the addresses the provider serves its API at, got {address}"
    );
    assert_eq!(
        address["Required"].as_bool(),
        Some(addresses.len() > 1),
        "case {case}: a create states which address it reaches only where the catalog publishes \
         a choice of them, got {address}"
    );
    assert_eq!(
        address["Validations"][0]["ValidationType"].as_str(),
        Some("REGEX"),
        "case {case}: the base address is published with the form such an address is written \
         in, got {address}"
    );
}

/// A read of a connector reached with the key its provider issues answers that key: the one
/// credential its map is keyed by, published as a credential sent in a request header, under the
/// key the provider takes it in and in the template the value is written into — and the
/// declaration those descriptors are composed from names the same key the same way.
#[tokio::test]
async fn a_read_of_a_token_keyed_connector_answers_its_own_credential_key() {
    let router = emulator();

    for row in TOKEN_KEYED_CONNECTORS {
        let case = row.connection_type;
        let read = describe(&router, case).await;
        assert_eq!(
            read["ConnectionType"].as_str(),
            Some(case),
            "case {case}: the answer names the type it was asked about, got {read}"
        );
        assert_eq!(
            string_list(&read["Capabilities"], "SupportedAuthenticationTypes"),
            vec!["CUSTOM".to_string()],
            "case {case}: such a connector is reached with the credential its own connector \
             defines the keys of, got {read}"
        );

        let authentication = &read["AuthenticationConfiguration"];
        let credentials = &authentication["CustomAuthenticationProperties"];
        let keys: Vec<String> = credentials
            .as_object()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        assert_eq!(
            keys,
            vec![row.credential.to_string()],
            "case {case}: expected the one key the provider issues its credential under, got \
             {credentials}"
        );
        let credential = &credentials[row.credential];
        assert_eq!(
            credential["PropertyType"].as_str(),
            Some("SECRET"),
            "case {case}: the provider's key is a credential, got {credential}"
        );
        assert_eq!(
            credential["Required"].as_bool(),
            Some(true),
            "case {case}: a connection of such a type is created with that key, got {credential}"
        );
        assert_eq!(
            credential["PropertyLocation"].as_str(),
            Some("HEADER"),
            "case {case}: the connector sends the key in a request header, got {credential}"
        );
        assert_eq!(
            credential["DisplayName"].as_str(),
            Some(row.credential),
            "case {case}: the credential is published under the provider's own key, got \
             {credential}"
        );
        assert_eq!(
            credential["KeyOverride"].as_str(),
            row.key_override,
            "case {case}: expected the key the provider takes the credential under, got \
             {credential}"
        );
        assert_eq!(
            credential["Format"].as_str(),
            row.format,
            "case {case}: expected the template the value is written into, got {credential}"
        );

        // The declaration the descriptors are composed from names the same key, in the same
        // place, under the same key and template.
        let declared = &read["ConnectorAuthenticationConfiguration"];
        assert_eq!(
            string_list(declared, "AuthenticationTypes"),
            vec!["CUSTOM".to_string()],
            "case {case}: the connector declares the credential kind it takes, got {declared}"
        );
        let parameters = declared["CustomAuthenticationProperties"]["AuthenticationParameters"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let named: Vec<&str> = parameters
            .iter()
            .filter_map(|parameter| parameter["Name"].as_str())
            .collect();
        assert_eq!(
            named,
            vec![row.credential],
            "case {case}: the declaration names the key the credential map is keyed by, got \
             {declared}"
        );
        let parameter = &parameters[0];
        assert_eq!(
            parameter["KeyOverride"].as_str(),
            row.key_override,
            "case {case}: the declaration states the key the provider takes it under, got \
             {declared}"
        );
        assert_eq!(
            parameter["Format"].as_str(),
            row.format,
            "case {case}: the declaration states the template the value is written into, got \
             {declared}"
        );

        assert_published_properties(case, &read, row.properties, row.addresses);
        assert!(
            authentication["OAuth2Properties"].is_null(),
            "case {case}: a connector reached with a provider-issued key is authorized through \
             no authorization server, got {authentication}"
        );
    }
}

/// A read of a connector authorized through its provider's own authorization server answers that
/// authentication: the one type a connection of it is created with, the endpoints of that
/// server, the access its token is asked for, and no credential map of a key the provider never
/// issued.
#[tokio::test]
async fn a_read_of_a_provider_authorized_connector_answers_its_authorization_server() {
    let router = emulator();

    for row in PROVIDER_AUTHORIZED_CONNECTORS {
        let case = row.connection_type;
        let read = describe(&router, case).await;
        assert_eq!(
            string_list(&read["Capabilities"], "SupportedAuthenticationTypes"),
            vec!["OAUTH2".to_string()],
            "case {case}: such a connector is authorized through the provider's own server, got \
             {read}"
        );

        let authentication = &read["AuthenticationConfiguration"];
        let kind = &authentication["AuthenticationType"];
        assert_eq!(
            admitted(kind),
            vec!["OAUTH2".to_string()],
            "case {case}: the one authentication type a create may state, got {kind}"
        );
        assert_eq!(
            kind["AllowedValues"][0]["Description"].as_str(),
            Some("OAUTH2 Authentication"),
            "case {case}: expected what the admitted type is, got {kind}"
        );
        assert_eq!(
            kind["DefaultValue"].as_str(),
            Some("OAUTH2"),
            "case {case}: a type published with one authentication type is created with it, got \
             {kind}"
        );
        assert!(
            authentication["CustomAuthenticationProperties"].is_null(),
            "case {case}: such a connector is keyed by no credential key of its own, got \
             {authentication}"
        );

        let oauth2 = &authentication["OAuth2Properties"];
        let authorization_code_url = &oauth2["AuthorizationCodeUrl"];
        assert_eq!(
            authorization_code_url["DefaultValue"].as_str(),
            Some(row.authorization_code_url),
            "case {case}: expected the endpoint the user is sent to, got {oauth2}"
        );
        let validations = authorization_code_url["Validations"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            validations
                .first()
                .and_then(|validation| validation["ValidationType"].as_str()),
            Some("REGEX"),
            "case {case}: the address the caller writes is published with the form it takes, got \
             {authorization_code_url}"
        );
        assert_eq!(
            oauth2["TokenUrl"]["DefaultValue"].as_str(),
            Some(row.token_url),
            "case {case}: expected the endpoint the token is obtained at, got {oauth2}"
        );
        assert_eq!(
            oauth2["Scope"]["DefaultValue"].as_str(),
            Some(row.scope),
            "case {case}: expected the access the connector's token is asked for, got {oauth2}"
        );
        // The choice between the client application this service registered and the caller's own
        // is published as the two-state value it is.
        assert_eq!(
            oauth2["UseAWSManagedClientApplication"]["DataType"].as_str(),
            Some("BOOLEAN"),
            "case {case}: expected the type the choice of client application is carried as, got \
             {oauth2}"
        );

        // The declaration the descriptors are composed from: the grant the connector's own flow
        // obtains its token by, and the endpoints that flow addresses.
        let declared = &read["ConnectorAuthenticationConfiguration"];
        assert_eq!(
            string_list(declared, "AuthenticationTypes"),
            vec!["OAUTH2".to_string()],
            "case {case}: the connector declares the authentication it takes, got {declared}"
        );
        let exchange = &declared["OAuth2Properties"];
        assert_eq!(
            exchange["OAuth2GrantType"].as_str(),
            Some("AUTHORIZATION_CODE"),
            "case {case}: expected the grant the provider's own flow obtains a token by, got \
             {exchange}"
        );
        let leg = &exchange["AuthorizationCodeProperties"];
        assert_eq!(
            leg["AuthorizationCodeUrl"]["DefaultValue"].as_str(),
            Some(row.authorization_code_url),
            "case {case}: the declaration states the endpoint the user is sent to, got {leg}"
        );
        assert_eq!(
            leg["TokenUrl"]["DefaultValue"].as_str(),
            Some(row.token_url),
            "case {case}: the declaration states the provider's token endpoint, got {leg}"
        );
        assert_eq!(
            leg["Scope"]["DefaultValue"].as_str(),
            Some(row.scope),
            "case {case}: the declaration states the access the token is asked for, got {leg}"
        );

        assert_published_properties(case, &read, row.properties, &[row.base_address]);
    }
}
