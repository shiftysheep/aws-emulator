// SPDX-License-Identifier: CC0-1.0

//! What a read answers for a REST-reached application whose provider takes an ACCOUNT's own
//! credential, and for one that takes a key that provider issued.
//!
//! The rule under test: a read of a connection type the catalog publishes by the protocol its
//! connector speaks answers THAT connector's own published catalog — the authentication types its
//! provider's API takes, the credential keys and the key and template each is sent under, the
//! tenant, media type and account its requests address under keys of the provider's own, and the
//! base address its calls go to — rather than one document composed from the way such a source is
//! reached. So a connector whose provider's API takes an account's own user name and password is
//! published as created with BASIC, with the halves of that credential and with each half due of a
//! create exactly where that connector's catalog records it, and one reached with a provider-issued
//! key is published with THAT key, under the key the provider takes it in and in the template the
//! value is written into — never with a key the provider never issued.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: which kind of
//! credential the provider's API takes, whether a create carries both halves of an account's own
//! credential or only one, how the credential key is spelled (underscored, camel-cased) and the
//! scheme it is presented under (a bearer token, the authorization header with no template at
//! all), where in the request the value that addresses the account travels (a segment of the
//! address, one label of the host, a parameter of the query, a header the connector states for
//! itself), whether that header is defaulted or pinned by the service, and whether the catalog
//! publishes one base address or a choice of them.
//!
//! Every document is read back through the service's own `DescribeConnectionType` over the wire,
//! never out of the crate's own tables. The members read (`Property$KeyOverride`, `$Format`,
//! `$PropertyLocation`, `$PropertyType`, `$Required`, `$DefaultValue`, `$AllowedValues`,
//! `$DisplayName`, `AuthConfiguration$AuthenticationType`, `$BasicAuthenticationProperties`,
//! `$CustomAuthenticationProperties`, `Capabilities$SupportedAuthenticationTypes`,
//! `DescribeConnectionTypeResponse$ConnectorAuthenticationConfiguration`) are the modelled ones and
//! the overlay's additions beside them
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

/// The key a create of such a connection states the base address of the provider's API under.
const BASE_ADDRESS: &str = "URL";

/// Where in the request such a connector carries a value, as the modelled `PropertyLocation`
/// spells it.
const HEADER: &str = "HEADER";
const PATH: &str = "PATH";
const QUERY_PARAM: &str = "QUERY_PARAM";

/// Who supplies a value, as the modelled `PropertyType` spells it.
const SECRET: &str = "SECRET";
const USER_INPUT: &str = "USER_INPUT";
const READ_ONLY: &str = "READ_ONLY";

/// One create property the connector publishes beside its base address: the key a create states it
/// under, where the connector carries the value, who supplies it, the value it takes when a create
/// states none, the key the connector sends it under and whether a create has to carry it.
struct PublishedProperty {
    key: &'static str,
    location: &'static str,
    property_type: &'static str,
    default_value: Option<&'static str>,
    key_override: Option<&'static str>,
    required: bool,
}

/// A value the caller states that addresses the account whose records the connector reads.
const fn addressed_by(key: &'static str, location: &'static str) -> PublishedProperty {
    PublishedProperty {
        key,
        location,
        property_type: USER_INPUT,
        default_value: None,
        key_override: None,
        required: true,
    }
}

/// A header the connector states for itself, carrying the value it sends.
const fn published_header(
    key: &'static str,
    default_value: &'static str,
    required: bool,
) -> PublishedProperty {
    PublishedProperty {
        key,
        location: HEADER,
        property_type: READ_ONLY,
        default_value: Some(default_value),
        key_override: None,
        required,
    }
}

/// One connector's base address: the addresses the catalog publishes for it, the first being the
/// value a create that states none is served with, and who supplies the value.
struct BaseAddress {
    addresses: &'static [&'static str],
    property_type: &'static str,
}

/// One credential a provider's API takes: the key the connector's map is keyed by, the key that
/// provider takes the value under, and the template the value is written into.
struct Credential {
    key: &'static str,
    key_override: Option<&'static str>,
    format: Option<&'static str>,
}

/// One connector whose provider's API takes an ACCOUNT's own user name and password.
struct AccountCredentialed {
    /// What the row is a case of, named in every assertion it makes.
    case: &'static str,
    connection_type: &'static str,
    /// Whether a create carries the password half: a provider that takes the key it issued as the
    /// user name of the pair asks for no password at all.
    password_required: bool,
    properties: &'static [PublishedProperty],
    address: BaseAddress,
}

/// One connector reached with a key its provider issued.
struct ProviderKeyed {
    /// What the row is a case of, named in every assertion it makes.
    case: &'static str,
    connection_type: &'static str,
    credentials: &'static [Credential],
    properties: &'static [PublishedProperty],
    address: BaseAddress,
}

/// The media type a connector states for the responses it asks its provider's API for.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The rows: a connector addressing its account through a segment of the address beside a
/// defaulted media type, one addressing it as a label of the host whose password half a create may
/// leave unstated, one addressing nothing at all whose media type the service pins to the version
/// of the API it reads through, and a fourth addressed as a host label, so the table spans the
/// class rather than one row of it.
const ACCOUNT_CREDENTIALED: &[AccountCredentialed] = &[
    AccountCredentialed {
        case: "an account's own credential, the company addressed in a path segment",
        connection_type: "BAMBOOHR",
        password_required: true,
        properties: &[
            addressed_by("SUBDOMAIN", PATH),
            published_header("Accept", JSON_MEDIA_TYPE, false),
        ],
        address: BaseAddress {
            addresses: &["https://api.bamboohr.com/api/gateway.php/{SUBDOMAIN}/v1"],
            property_type: READ_ONLY,
        },
    },
    AccountCredentialed {
        case: "an account's own credential whose password half a create may leave unstated",
        connection_type: "CHARGEBEE",
        password_required: false,
        properties: &[addressed_by("SUBDOMAIN", PATH)],
        address: BaseAddress {
            addresses: &["https://{SUBDOMAIN}.chargebee.com/api/v2"],
            property_type: READ_ONLY,
        },
    },
    AccountCredentialed {
        case: "an account's own credential and a media type pinned to the API version",
        connection_type: "RECURLY",
        password_required: true,
        properties: &[published_header(
            "Accept",
            "application/vnd.recurly.v2021-02-25",
            true,
        )],
        address: BaseAddress {
            addresses: &["https://v3.recurly.com"],
            property_type: READ_ONLY,
        },
    },
    AccountCredentialed {
        case: "an account's own credential, the instance addressed as a label of the host",
        connection_type: "TESTRAIL",
        password_required: true,
        properties: &[addressed_by("SUBDOMAIN", PATH)],
        address: BaseAddress {
            addresses: &["https://{SUBDOMAIN}.testrail.io"],
            property_type: READ_ONLY,
        },
    },
];

/// The rows: a camel-cased key taken as a bearer token beside a subdomain the address is written
/// over, an underscored token taken in the authorization header with no template at all, a token
/// taken as a bearer token with a CHOICE of environment addresses, and one whose provider addresses
/// the organization in the query of the request.
const PROVIDER_KEYED: &[ProviderKeyed] = &[
    ProviderKeyed {
        case: "a personal access token taken as a bearer token, the organization in the query",
        connection_type: "CALENDLY",
        credentials: &[Credential {
            key: "personalAccessToken",
            key_override: Some("Authorization"),
            format: Some("Bearer {value}"),
        }],
        properties: &[PublishedProperty {
            key: "organization",
            location: QUERY_PARAM,
            property_type: USER_INPUT,
            default_value: None,
            key_override: Some("organization"),
            required: true,
        }],
        address: BaseAddress {
            addresses: &["https://api.calendly.com"],
            property_type: READ_ONLY,
        },
    },
    ProviderKeyed {
        case: "a token taken in the authorization header, written into no template",
        connection_type: "CLICKUP",
        credentials: &[Credential {
            key: "api_token",
            key_override: Some("Authorization"),
            format: None,
        }],
        properties: &[],
        address: BaseAddress {
            addresses: &["https://api.clickup.com/api/v2"],
            property_type: READ_ONLY,
        },
    },
    ProviderKeyed {
        case: "a token taken as a bearer token, with a choice of environment addresses",
        connection_type: "BREX",
        credentials: &[Credential {
            key: "api_token",
            key_override: Some("Authorization"),
            format: Some("Bearer {value}"),
        }],
        properties: &[],
        address: BaseAddress {
            addresses: &[
                "https://platform.brexapis.com",
                "https://platform.staging.brexapis.com",
            ],
            property_type: USER_INPUT,
        },
    },
    ProviderKeyed {
        case: "a camel-cased key taken as a bearer token, the address written over a subdomain",
        connection_type: "CHECKOUT",
        credentials: &[Credential {
            key: "apiKey",
            key_override: Some("Authorization"),
            format: Some("Bearer {value}"),
        }],
        properties: &[addressed_by("SUBDOMAIN", PATH)],
        address: BaseAddress {
            addresses: &["https://{SUBDOMAIN}.api.checkout.com"],
            property_type: READ_ONLY,
        },
    },
];

/// The halves of an account's own credential, keyed as a create states them, beside the member the
/// connector's own DECLARATION reports each half under (`BasicAuthenticationProperties` as the
/// model declares it).
const ACCOUNT_CREDENTIAL_HALVES: &[(&str, &str)] =
    &[("USERNAME", "Username"), ("PASSWORD", "Password")];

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

/// What a read answers for every create property the connector's row records, and for the base
/// address of the provider's API.
fn assert_published_properties(
    case: &str,
    read: &Value,
    properties: &[PublishedProperty],
    address: &BaseAddress,
) {
    let published = &read["ConnectionProperties"];
    for property in properties {
        let key = property.key;
        let descriptor = &published[key];
        assert!(
            descriptor.is_object(),
            "case {case:?}: expected the create property {key} this connector publishes, got \
             {published}"
        );
        assert_eq!(
            descriptor["PropertyLocation"].as_str(),
            Some(property.location),
            "case {case:?}: expected {key} carried in the {} of the connector's request, got \
             {descriptor}",
            property.location
        );
        assert_eq!(
            descriptor["PropertyType"].as_str(),
            Some(property.property_type),
            "case {case:?}: expected who supplies {key}, got {descriptor}"
        );
        assert_eq!(
            descriptor["Required"].as_bool(),
            Some(property.required),
            "case {case:?}: expected whether a create carries {key}, got {descriptor}"
        );
        assert_eq!(
            descriptor["DefaultValue"].as_str(),
            property.default_value,
            "case {case:?}: expected the value {key} takes when a create states none, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor["KeyOverride"].as_str(),
            property.key_override,
            "case {case:?}: expected the key the connector sends {key} under, got {descriptor}"
        );
        assert_eq!(
            descriptor["DisplayName"].as_str(),
            Some(key),
            "case {case:?}: {key} is published under the provider's own key, got {descriptor}"
        );
    }

    let published_address = &published[BASE_ADDRESS];
    assert_eq!(
        published_address["DefaultValue"].as_str(),
        address.addresses.first().copied(),
        "case {case:?}: expected the address the connector reaches when a create states none, got \
         {published_address}"
    );
    assert_eq!(
        admitted(published_address),
        match address.addresses.len() {
            0 | 1 => Vec::new(),
            _ => address
                .addresses
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
        },
        "case {case:?}: expected the addresses the provider serves its API at, got \
         {published_address}"
    );
    assert_eq!(
        published_address["PropertyType"].as_str(),
        Some(address.property_type),
        "case {case:?}: expected who supplies the base address, got {published_address}"
    );
}

/// A read of a connector whose provider's API takes an ACCOUNT's own user name and password answers
/// that authentication: BASIC as the one type a connection of it is created with, the halves of
/// that credential with each half due of a create exactly where the connector's catalog records it,
/// the create properties its own row records — and no credential map of a key the provider never
/// issued.
#[tokio::test]
async fn a_read_of_an_account_credentialed_connector_answers_that_accounts_own_credential() {
    let router = emulator();

    for row in ACCOUNT_CREDENTIALED {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        assert_eq!(
            read["ConnectionType"].as_str(),
            Some(row.connection_type),
            "case {case:?}: the answer names the type it was asked about, got {read}"
        );
        assert_eq!(
            string_list(&read["Capabilities"], "SupportedAuthenticationTypes"),
            vec!["BASIC".to_string()],
            "case {case:?}: such a connector is created with an account's own credential, got \
             {read}"
        );

        let authentication = &read["AuthenticationConfiguration"];
        let kind = &authentication["AuthenticationType"];
        assert_eq!(
            admitted(kind),
            vec!["BASIC".to_string()],
            "case {case:?}: the one authentication type a create may state, got {kind}"
        );
        assert_eq!(
            kind["AllowedValues"][0]["Description"].as_str(),
            Some("BASIC Authentication"),
            "case {case:?}: expected what the admitted type is, got {kind}"
        );

        let credentials = &authentication["BasicAuthenticationProperties"];
        for (half, _) in ACCOUNT_CREDENTIAL_HALVES {
            let credential = &credentials[*half];
            assert_eq!(
                credential["PropertyType"].as_str(),
                Some(SECRET),
                "case {case:?}: {half} is a credential, got {credential}"
            );
            assert_eq!(
                credential["PropertyLocation"].as_str(),
                Some(HEADER),
                "case {case:?}: the connector sends {half} in a request header, got {credential}"
            );
            assert_eq!(
                credential["DisplayName"].as_str(),
                Some(*half),
                "case {case:?}: such a document writes {half} as the key spells it, got \
                 {credential}"
            );
            assert!(
                credential["Description"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty()),
                "case {case:?}: {half} says what the value is, got {credential}"
            );
            let due = *half == "USERNAME" || row.password_required;
            assert_eq!(
                credential["Required"].as_bool(),
                Some(due),
                "case {case:?}: expected whether a create of such a connection carries {half}, got \
                 {credential}"
            );
        }
        assert!(
            authentication["CustomAuthenticationProperties"].is_null(),
            "case {case:?}: such a connector is keyed by no credential key of its own, got \
             {authentication}"
        );

        // The declaration those descriptors are composed from names the same halves, each due of a
        // create exactly where the descriptor says it is.
        let declared = &read["ConnectorAuthenticationConfiguration"];
        assert_eq!(
            string_list(declared, "AuthenticationTypes"),
            vec!["BASIC".to_string()],
            "case {case:?}: the connector declares the credential kind it takes, got {declared}"
        );
        let declaration = &declared["BasicAuthenticationProperties"];
        for (half, member) in ACCOUNT_CREDENTIAL_HALVES {
            let parameter = &declaration[*member];
            assert_eq!(
                parameter["Name"].as_str(),
                Some(*half),
                "case {case:?}: the declaration names {half} under {member}, got {declaration}"
            );
            assert_eq!(
                parameter["Required"].as_bool(),
                Some(*half == "USERNAME" || row.password_required),
                "case {case:?}: the declaration states whether a create carries {half}, got \
                 {parameter}"
            );
        }
        assert!(
            declared["CustomAuthenticationProperties"].is_null(),
            "case {case:?}: the declaration states no key the provider never issued, got {declared}"
        );

        assert_published_properties(case, &read, row.properties, &row.address);
    }
}

/// A read of a connector reached with a key its provider ISSUED answers that key: the key the
/// connector's own map is keyed by, sent in a request header under the key the provider takes it in
/// and written into the template that provider's scheme states — with no half of an account's own
/// credential, and with the create properties the connector's own row records.
#[tokio::test]
async fn a_read_of_a_provider_keyed_connector_answers_the_key_that_provider_issued() {
    let router = emulator();

    for row in PROVIDER_KEYED {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let authentication = &read["AuthenticationConfiguration"];
        let credentials = &authentication["CustomAuthenticationProperties"];
        let mut keys: Vec<String> = credentials
            .as_object()
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        keys.sort();
        let mut expected: Vec<String> = row
            .credentials
            .iter()
            .map(|credential| credential.key.to_string())
            .collect();
        expected.sort();
        assert_eq!(
            keys, expected,
            "case {case:?}: expected every key the provider issues its credentials under, got \
             {credentials}"
        );

        for credential in row.credentials {
            let key = credential.key;
            let descriptor = &credentials[key];
            assert_eq!(
                descriptor["PropertyType"].as_str(),
                Some(SECRET),
                "case {case:?}: {key} is a credential, got {descriptor}"
            );
            assert_eq!(
                descriptor["Required"].as_bool(),
                Some(true),
                "case {case:?}: a connection of such a type is created with {key}, got {descriptor}"
            );
            assert_eq!(
                descriptor["PropertyLocation"].as_str(),
                Some(HEADER),
                "case {case:?}: the connector sends {key} in a request header, got {descriptor}"
            );
            assert_eq!(
                descriptor["DisplayName"].as_str(),
                Some(key),
                "case {case:?}: {key} is published as the connector writes it, got {descriptor}"
            );
            assert_eq!(
                descriptor["KeyOverride"].as_str(),
                credential.key_override,
                "case {case:?}: expected the key the provider takes {key} under, got {descriptor}"
            );
            assert_eq!(
                descriptor["Format"].as_str(),
                credential.format,
                "case {case:?}: expected the template {key} is written into, got {descriptor}"
            );
        }
        assert!(
            authentication["BasicAuthenticationProperties"].is_null(),
            "case {case:?}: a connector reached with a provider-issued key takes no account's own \
             credential, got {authentication}"
        );

        // The declaration those descriptors are composed from names the same keys the same way.
        let parameters = read["ConnectorAuthenticationConfiguration"]
            ["CustomAuthenticationProperties"]["AuthenticationParameters"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            parameters
                .iter()
                .filter_map(|parameter| parameter["Name"].as_str())
                .collect::<Vec<&str>>(),
            row.credentials
                .iter()
                .map(|credential| credential.key)
                .collect::<Vec<&str>>(),
            "case {case:?}: the declaration names the keys the credential map is keyed by, got \
             {parameters:?}"
        );
        for (parameter, credential) in parameters.iter().zip(row.credentials) {
            assert_eq!(
                parameter["KeyOverride"].as_str(),
                credential.key_override,
                "case {case:?}: the declaration states the key {} is sent under, got {parameter}",
                credential.key
            );
            assert_eq!(
                parameter["Format"].as_str(),
                credential.format,
                "case {case:?}: the declaration states the template {} is written into, got \
                 {parameter}",
                credential.key
            );
        }

        assert_published_properties(case, &read, row.properties, &row.address);
    }
}
