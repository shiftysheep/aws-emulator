// SPDX-License-Identifier: CC0-1.0

//! `DescribeConnectionType`: the CREDENTIAL KIND, the grant and the API versions one connector's
//! own catalog row records.
//!
//! RULE: what a read of a connection type answers for each member of its authentication, its
//! create properties and its script options is the row the catalog records for THAT CONNECTOR —
//! which credential the provider's API takes, the keys that credential map is keyed by, the grant
//! the provider's authorization flow obtains a token by, the access its token is asked for, the
//! base address of its API and the releases of that API the connector reads through — and not the
//! descriptor every connector reached the same way shares. A connector whose row records nothing
//! of a member is answered with the shared descriptor, because that is all the catalog holds
//! about it.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the credential
//! kind the provider's API takes (a key it issued, an account's own user name and password, its
//! own authorization server), the spelling of the credential key (camel-cased, a word), whether
//! the key is wrapped in a scheme's template, who supplies the base address (the caller, the
//! service), how many releases of the provider's API the row records, and which data operations
//! those releases apply to.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so the document is
//! read back through the service's own read and never out of the crate's own tables. The members
//! read (`Property$PropertyType`, `$Required`, `$DefaultValue`, `$AllowedValues`,
//! `$DataOperationScopes`, `$PropertyLocation`, `$KeyOverride`, `$Format`, `$Validations`,
//! `AuthConfiguration$CustomAuthenticationProperties`, `$BasicAuthenticationProperties`,
//! `$OAuth2Properties`, `Capabilities$SupportedAuthenticationTypes`,
//! `DescribeConnectionTypeResponse$ConnectorAuthenticationConfiguration`) are the modelled ones
//! and the overlay's additions beside them
//! (`smithy_query(query="operation", operation="DescribeConnectionType")`).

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

/// One connector reached with a credential its own connector defines the key of: the connector,
/// the one authentication type its catalog publishes, the key its credential map is keyed by, the
/// key the provider takes that credential under and the template the value is written into where
/// its row records either.
struct ProviderKeyedRow {
    case: &'static str,
    connection_type: &'static str,
    credential: &'static str,
    key_override: Option<&'static str>,
    format: Option<&'static str>,
}

/// The rows: a connector whose provider issues an API key taken under the descriptor's own name,
/// one taking a pair of keys, and one presenting the token it issues under the bearer scheme.
const PROVIDER_KEYED_ROWS: &[ProviderKeyedRow] = &[
    ProviderKeyedRow {
        case: "a provider that issues one API key for the instance",
        connection_type: "FRESHDESK",
        credential: "apiKey",
        key_override: None,
        format: None,
    },
    ProviderKeyedRow {
        case: "a provider that issues a key pair for the store",
        connection_type: "WOOCOMMERCE",
        credential: "consumerKey",
        key_override: None,
        format: None,
    },
    ProviderKeyedRow {
        case: "a provider whose token is presented under the bearer scheme",
        connection_type: "SONARCLOUD",
        credential: "token",
        key_override: Some("Authorization"),
        format: Some("Bearer {value}"),
    },
];

/// A read of such a connector answers the credential its provider issues, keyed as that provider
/// keys it — and publishes CUSTOM as the one authentication type a connection of it is created
/// with, rather than an account's user name and password it never takes.
#[tokio::test]
async fn a_read_answers_the_credential_key_its_own_provider_issues() {
    let router = emulator();

    for row in PROVIDER_KEYED_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        assert_eq!(
            string_list(&read["Capabilities"], "SupportedAuthenticationTypes"),
            vec!["CUSTOM".to_string()],
            "case {case:?}: {} is reached with the credential its own connector defines the keys \
             of, got {read}",
            row.connection_type
        );
        let authentication = &read["AuthenticationConfiguration"];
        assert_eq!(
            admitted(&authentication["AuthenticationType"]),
            vec!["CUSTOM".to_string()],
            "case {case:?}: the one authentication type a create may state, got {authentication}"
        );
        assert!(
            authentication["BasicAuthenticationProperties"].is_null(),
            "case {case:?}: such a connector takes no account credential, got {authentication}"
        );

        let credential = &authentication["CustomAuthenticationProperties"][row.credential];
        assert!(
            credential.is_object(),
            "case {case:?}: expected the key {} the provider issues, got {}",
            row.credential,
            authentication["CustomAuthenticationProperties"]
        );
        assert_eq!(
            credential["PropertyType"].as_str(),
            Some("SECRET"),
            "case {case:?}: the provider's key is a credential, got {credential}"
        );
        assert_eq!(
            credential["Required"].as_bool(),
            Some(true),
            "case {case:?}: a connection of such a type is created with it, got {credential}"
        );
        assert_eq!(
            credential["KeyOverride"].as_str(),
            row.key_override,
            "case {case:?}: expected the key the provider takes the credential under, got \
             {credential}"
        );
        assert_eq!(
            credential["Format"].as_str(),
            row.format,
            "case {case:?}: expected the template the value is written into, got {credential}"
        );
    }
}

/// A connector whose provider's API takes an ACCOUNT's own user name and password is published as
/// reached that way: the halves of that one credential, carried in the request header the
/// connector writes, and the same pair in the declaration those descriptors are composed from —
/// where a connector reached with a provider-issued key declares that key instead.
#[tokio::test]
async fn a_rest_connector_taking_account_credentials_publishes_that_pair() {
    let router = emulator();

    let read = describe(&router, "CRISP").await;
    assert_eq!(
        string_list(&read["Capabilities"], "SupportedAuthenticationTypes"),
        vec!["BASIC".to_string()],
        "case \"an account's own user name and password\": expected the credential kind the \
         provider's API takes, got {read}"
    );
    let authentication = &read["AuthenticationConfiguration"];
    assert!(
        authentication["CustomAuthenticationProperties"].is_null(),
        "case \"an account's own user name and password\": such a connector is keyed by no \
         credential key of its own, got {authentication}"
    );
    let pair = &authentication["BasicAuthenticationProperties"];
    for half in ["USERNAME", "PASSWORD"] {
        let credential = &pair[half];
        assert_eq!(
            credential["PropertyType"].as_str(),
            Some("SECRET"),
            "case {half:?}: a half of an account's credential is a credential, got {credential}"
        );
        assert_eq!(
            credential["Required"].as_bool(),
            Some(true),
            "case {half:?}: a create of such a connection carries it, got {credential}"
        );
        assert_eq!(
            credential["PropertyLocation"].as_str(),
            Some("HEADER"),
            "case {half:?}: the connector sends it in a request header, got {credential}"
        );
    }

    // The declaration the descriptors are composed from names the same pair the same way.
    let declared = &read["ConnectorAuthenticationConfiguration"];
    assert_eq!(
        string_list(declared, "AuthenticationTypes"),
        vec!["BASIC".to_string()],
        "case \"the connector's own declaration\": it declares the credential kind it takes, got \
         {declared}"
    );
    assert!(
        declared["CustomAuthenticationProperties"].is_null(),
        "case \"the connector's own declaration\": it declares no provider-issued key, got \
         {declared}"
    );
    let declared_pair = &declared["BasicAuthenticationProperties"];
    for (member, key) in [("Username", "USERNAME"), ("Password", "PASSWORD")] {
        let parameter = &declared_pair[member];
        assert_eq!(
            parameter["Name"].as_str(),
            Some(key),
            "case {member:?}: the declaration names the key a create states the half under, got \
             {declared_pair}"
        );
        assert_eq!(
            parameter["PropertyType"].as_str(),
            Some("SECRET"),
            "case {member:?}: the declared half is a credential, got {parameter}"
        );
        assert_eq!(
            parameter["PropertyLocation"].as_str(),
            Some("HEADER"),
            "case {member:?}: the declaration states where the request carries it, got {parameter}"
        );
    }
    // Only a connector read over its PROVIDER's own API declares an account credential: one
    // reached with a key the provider issued declares that key.
    let keyed = describe(&router, "SQUARE").await;
    assert!(
        keyed["ConnectorAuthenticationConfiguration"]["BasicAuthenticationProperties"].is_null(),
        "case \"a connector reached with a provider-issued key\": it declares no account \
         credential, got {}",
        keyed["ConnectorAuthenticationConfiguration"]
    );
}

/// One connector whose base address the catalog publishes: the connector, the address, whether
/// the SERVICE supplies it and whether a create of such a connection carries it.
struct BaseAddressRow {
    case: &'static str,
    connection_type: &'static str,
    address: Option<&'static str>,
    property_type: &'static str,
    required: bool,
}

/// The rows: a provider serving its API at the one address no account overrides, one whose
/// address a create of a connection may override, and one the catalog records no address of at
/// all, whose address the caller writes.
const BASE_ADDRESS_ROWS: &[BaseAddressRow] = &[
    BaseAddressRow {
        case: "one address the service itself supplies",
        connection_type: "SONARCLOUD",
        address: Some("https://sonarcloud.io"),
        property_type: "READ_ONLY",
        required: true,
    },
    BaseAddressRow {
        case: "an address a create may override",
        connection_type: "KLAVIYO",
        address: Some("https://a.klaviyo.com"),
        property_type: "USER_INPUT",
        required: false,
    },
    BaseAddressRow {
        case: "the one address a connector read with an account's own credential reaches",
        connection_type: "CRISP",
        address: Some("https://api.crisp.chat"),
        property_type: "READ_ONLY",
        required: true,
    },
    BaseAddressRow {
        case: "a connector the catalog records no address of",
        connection_type: "ATTIO",
        address: None,
        property_type: "USER_INPUT",
        required: true,
    },
];

/// The base address of the provider's API is published under the key a create states it under,
/// with the address the connector reaches when a create states none and the form such an address
/// is written in — by whoever that connector's row records as supplying it, and by the caller
/// where the catalog records no address at all.
#[tokio::test]
async fn a_rest_connectors_base_address_is_published_as_its_row_records_it() {
    let router = emulator();

    for row in BASE_ADDRESS_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let address = &read["ConnectionProperties"]["URL"];
        assert_eq!(
            address["DefaultValue"].as_str(),
            row.address,
            "case {case:?}: expected the address the connector reaches when a create states \
             none, got {address}"
        );
        assert_eq!(
            address["PropertyType"].as_str(),
            Some(row.property_type),
            "case {case:?}: expected the supplier of the address, got {address}"
        );
        assert_eq!(
            address["Required"].as_bool(),
            Some(row.required),
            "case {case:?}: expected whether a create carries the address, got {address}"
        );
        assert_eq!(
            address["Validations"][0]["ValidationType"].as_str(),
            Some("REGEX"),
            "case {case:?}: the address is published with the form it is written in, got {address}"
        );
    }
}

/// One connector whose row records the releases of its provider's API: the connector, the
/// releases, the one a job reads through when it states none, and the data operations they apply
/// to.
struct ApiVersionRow {
    case: &'static str,
    connection_type: &'static str,
    admits: &'static [&'static str],
    default_value: &'static str,
    scopes: &'static [&'static str],
}

/// The rows: a provider whose catalog records one release read-only, one whose release applies to
/// a read and to a write alike, and one whose releases the caller picks between.
const API_VERSION_ROWS: &[ApiVersionRow] = &[
    ApiVersionRow {
        case: "one release, applying to a read",
        connection_type: "FRESHDESK",
        admits: &["v2"],
        default_value: "v2",
        scopes: &["READ"],
    },
    ApiVersionRow {
        case: "one release, applying to a read and to a write",
        connection_type: "WOOCOMMERCE",
        admits: &["v3"],
        default_value: "v3",
        scopes: &["READ", "WRITE"],
    },
    ApiVersionRow {
        case: "several releases the caller picks between",
        connection_type: "SALESFORCE",
        admits: &[
            "v52.0", "v53.0", "v54.0", "v55.0", "v56.0", "v57.0", "v58.0", "v59.0", "v60.0",
            "v61.0", "v62.0",
        ],
        default_value: "v60.0",
        scopes: &["READ"],
    },
];

/// The releases of a provider's API a job may read through are the ones that connector's own row
/// records — not every release the provider has ever shipped — with the one it reads through when
/// a job states none and the operations they apply to.
#[tokio::test]
async fn the_api_releases_published_are_the_ones_the_connectors_row_records() {
    let router = emulator();

    for row in API_VERSION_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let option = &read["ConnectionOptions"]["API_VERSION"];
        let expected: Vec<String> = row.admits.iter().map(|value| (*value).to_string()).collect();
        assert_eq!(
            admitted(option),
            expected,
            "case {case:?}: expected the releases {expected:?} the row records, got {option}"
        );
        assert_eq!(
            option["DefaultValue"].as_str(),
            Some(row.default_value),
            "case {case:?}: expected the release read through when a job states none, got {option}"
        );
        assert_eq!(
            option["Required"].as_bool(),
            Some(true),
            "case {case:?}: a job of such a connection states the release, got {option}"
        );
        assert_eq!(
            string_list(option, "DataOperationScopes"),
            expected_scopes(row.scopes),
            "case {case:?}: expected the operations the release applies to, got {option}"
        );
    }
}

/// The data operations a row records, as the answered list carries them.
fn expected_scopes(scopes: &[&str]) -> Vec<String> {
    scopes.iter().map(|scope| (*scope).to_string()).collect()
}

/// A connector whose catalog records the parameters of the CONNECTOR each runtime loads
/// publishes them under every runtime's own property map — the one connector is what the
/// federated engine, the Python shell and the Spark runtime all load, so each is configured with
/// the same parameters — and its credential map is keyed by the members of the key document its
/// provider issues rather than by one opaque credential.
#[tokio::test]
async fn a_connectors_own_runtime_parameters_and_key_members_are_published() {
    let router = emulator();

    let read = describe(&router, "BIGQUERY").await;
    for member in [
        "AthenaConnectionProperties",
        "PythonConnectionProperties",
        "SparkConnectionProperties",
    ] {
        let properties = &read[member];
        assert!(
            properties.is_object(),
            "case {member:?}: the runtime loading this connector is configured with its \
             parameters, got {read}"
        );
        let endpoint = &properties["big_query_endpoint"];
        assert_eq!(
            endpoint["Name"].as_str(),
            Some("big_query_endpoint"),
            "case {member:?}: expected the endpoint parameter the connector calls, got \
             {properties}"
        );
        assert_eq!(
            properties["spill_bucket"]["Required"].as_bool(),
            Some(true),
            "case {member:?}: the bucket a query spills through is due of such a create, got \
             {properties}"
        );
        assert_eq!(
            properties["disable_spill_encryption"]["DefaultValue"].as_str(),
            Some("false"),
            "case {member:?}: the spill is encrypted unless a create turns that off, got \
             {properties}"
        );
        assert_eq!(
            properties["spill_kms_key_id"]["Validations"][0]["ValidationType"].as_str(),
            Some("REGEX"),
            "case {member:?}: the key the spill is encrypted with has a form, got {properties}"
        );
    }

    // Every runtime that reads a table, a view or a query through this connector takes its
    // driver's own options.
    for environment in ["ATHENA", "SPARK"] {
        let options = &read["ComputeEnvironmentConfigurations"][environment]["ConnectionOptions"];
        for option in [
            "parentProject",
            "materializationDataset",
            "query",
            "table",
            "temporaryGcsBucket",
            "viewsEnabled",
            "writeMethod",
        ] {
            assert!(
                options[option].is_object(),
                "case {environment:?}: expected the driver's own option {option}, got {options}"
            );
        }
    }

    // The credential map is keyed by the members of the key document the provider issues.
    let credentials = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"];
    for member in [
        "project_id",
        "private_key",
        "private_key_id",
        "client_email",
        "client_id",
        "auth_uri",
        "token_uri",
        "auth_provider_x509_cert_url",
        "client_x509_cert_url",
        "universe_domain",
        "type",
        "credentials",
    ] {
        let credential = &credentials[member];
        assert_eq!(
            credential["PropertyType"].as_str(),
            Some("SECRET"),
            "case {member:?}: a member of the key document is a credential, got {credentials}"
        );
    }
    // The project the warehouse's data lives in is a property of the create, not a credential.
    assert_eq!(
        read["ConnectionProperties"]["PROJECT_ID"]["Required"].as_bool(),
        Some(true),
        "case \"the project a connection reads\": a create of such a connection names it, got {}",
        read["ConnectionProperties"]
    );
}

/// A connector whose provider authorizes the client APPLICATION rather than a user is published
/// with that grant: its grant property admits that grant alone and takes it when a create states
/// none, every credential only one grant calls for names it, and the access its token is asked
/// for is the one its own row records.
#[tokio::test]
async fn a_client_authorized_connector_publishes_its_own_grant_and_scope() {
    let router = emulator();

    let read = describe(&router, "PAYPAL").await;
    let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
    let grant_type = &oauth2["OAuth2GrantType"];
    assert_eq!(
        admitted(grant_type),
        vec!["CLIENT_CREDENTIALS".to_string()],
        "case \"the grant the provider's own flow uses\": expected the one grant a create may \
         state, got {grant_type}"
    );
    assert_eq!(
        grant_type["DefaultValue"].as_str(),
        Some("CLIENT_CREDENTIALS"),
        "case \"the grant the provider's own flow uses\": a connector admitting one grant is \
         created with it, got {grant_type}"
    );
    for key in ["Prompt", "Scope", "UserManagedClientApplicationClientId"] {
        let descriptor = &oauth2[key];
        let grants: Vec<String> = descriptor["ConditionallyRequired"]
            .as_array()
            .map(|cases| {
                cases
                    .iter()
                    .filter_map(|case| case["OAuth2GrantType"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            grants,
            vec!["CLIENT_CREDENTIALS".to_string()],
            "case {key:?}: a value only one grant calls for names that grant, got {descriptor}"
        );
    }
    assert_eq!(
        oauth2["Scope"]["DefaultValue"].as_str(),
        Some("https://uri.paypal.com/services/reporting/search/read"),
        "case \"the access the connector's token is asked for\": expected the scope its row \
         records, got {oauth2}"
    );

    // The addresses of the provider's token endpoint, each with the catalog's own account of the
    // environment it issues tokens for, and the form the caller's value is matched against.
    let token_url = &oauth2["TokenUrl"];
    let described: Vec<(&str, &str)> = token_url["AllowedValues"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| {
                    Some((value["Value"].as_str()?, value["Description"].as_str()?))
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        described,
        vec![
            (
                "https://api-m.paypal.com/v1/oauth2/token",
                "PayPal Token URL (Live)."
            ),
            (
                "https://api-m.sandbox.paypal.com/v1/oauth2/token",
                "PayPal Token URL (SANDBOX)."
            ),
        ],
        "case \"the provider's token endpoints\": expected the addresses its row records with the \
         account of each, got {token_url}"
    );
    assert_eq!(
        token_url["Validations"][0]["Description"].as_str(),
        Some("Entry must be a valid PayPal token URL."),
        "case \"the form the token endpoint is written in\": expected what the connector's own \
         form requires, got {token_url}"
    );
}
