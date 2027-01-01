// SPDX-License-Identifier: CC0-1.0

//! What a read of ONE connection type publishes that connector's own catalog, and the shared
//! members every such read states the same way.
//!
//! The rule under test: `DescribeConnectionType` answers each connection type with the catalog
//! recorded for THAT connector — the create properties and credential keys its own connector
//! publishes, the authentication types it is reached with — and states every member the catalog
//! publishes for all of them with the one wording and the one requirement it publishes: the
//! stored secret's form is the form of a Secrets Manager ARN, an admitted authentication type
//! describes itself as the catalog words that type, a type published with ONE authentication
//! type publishes it as the value a create defaults to, and the address of the provider's
//! authorization server is due of every create that makes that exchange.
//!
//! The rows of each table differ along what the rule generalises over: which connector is read,
//! how many properties and credential keys it publishes, which authentication types it is
//! reached with and how many of them, and whether the connector's catalog records a descriptor
//! of its own for a member of the OAuth2 configuration.
//!
//! The members read (`ConnectionProperties`, `AuthenticationConfiguration$AuthenticationType`,
//! `$SecretArn`, `$CustomAuthenticationProperties`, `$OAuth2Properties`) and the per-property
//! fields (`Required`, `DefaultValue`, `AllowedValues`, `Validations`, `Description`) are the
//! modelled ones (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration")`).

use fancy_regex::Regex;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, string_list};

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// One connector whose own published members this suite reads.
struct PublishedRow {
    case: &'static str,
    connection_type: &'static str,
    /// The create properties this connector publishes beside the ones the way it is reached
    /// states, each of which a create has to carry.
    connection_properties: &'static [&'static str],
    /// The keys this connector's own credential map is keyed by, where it defines any.
    credentials: &'static [&'static str],
}

/// The rows: an ads platform addressed by a developer token and a manager account, a
/// wide-column store reached through two servers of its cluster, an issue tracker and a CRM
/// addressed by the tenant's own domains, an identity provider reached either way, and three
/// connectors whose credential keys their own connectors define — one key, two keys, and a
/// service-account key.
const PUBLISHED_ROWS: &[PublishedRow] = &[
    PublishedRow {
        case: "an ads platform addressed by a developer token",
        connection_type: "GOOGLEADS",
        connection_properties: &["DEVELOPER_TOKEN"],
        credentials: &[],
    },
    PublishedRow {
        case: "a store reached through its master node and its ZooKeeper quorum",
        connection_type: "HBASE",
        connection_properties: &["HBASE_PORT", "ZOOKEEPER_PORT"],
        credentials: &[],
    },
    PublishedRow {
        case: "an issue tracker addressed by the tenant's own site",
        connection_type: "JIRACLOUD",
        connection_properties: &["DOMAIN_URL"],
        credentials: &[],
    },
    PublishedRow {
        case: "a CRM addressed by its tenant and its organization",
        connection_type: "MICROSOFTDYNAMICS365CRM",
        connection_properties: &["TENANT_URL", "INSTANCE_URL"],
        credentials: &[],
    },
    PublishedRow {
        case: "an identity provider reached either way, defining its own API token",
        connection_type: "OKTA",
        // The provider names its own keys, so this connector's create properties are the
        // provider's own names rather than the keyed names the catalog addresses a tenant by
        // elsewhere.
        connection_properties: &["yourOktaSubdomain", "oktaDomain"],
        credentials: &["OktaApiToken"],
    },
    PublishedRow {
        case: "a CRM reached with an account's own key pair",
        connection_type: "FRESHSALES",
        connection_properties: &[],
        credentials: &["apiKey", "apiSecretKey"],
    },
    PublishedRow {
        case: "a support platform reached with one API key",
        connection_type: "KUSTOMER",
        connection_properties: &[],
        credentials: &["apiKey"],
    },
    PublishedRow {
        case: "an object store reached with a service-account key",
        connection_type: "GOOGLECLOUDSTORAGE",
        connection_properties: &[],
        credentials: &["credentials"],
    },
];

/// A read of one connection type answers that connector's own create properties and the keys
/// its own credential map is keyed by — so a client collecting a create's values is asked for
/// what THAT connector needs, and no two connectors are answered with one template.
#[tokio::test]
async fn a_connector_is_answered_with_its_own_properties_and_credential_keys() {
    let router = emulator();

    for row in PUBLISHED_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;

        for key in row.connection_properties {
            let descriptor = &read["ConnectionProperties"][*key];
            assert_eq!(
                descriptor.get("Name").and_then(Value::as_str),
                Some(*key),
                "case {case:?}: {} publishes the create property {key}, got {}",
                row.connection_type,
                read["ConnectionProperties"]
            );
            assert_eq!(
                descriptor.get("Required").and_then(Value::as_bool),
                Some(true),
                "case {case:?}: a create of {} cannot reach its source without {key}, got \
                 {descriptor}",
                row.connection_type
            );
            assert!(
                descriptor
                    .get("Description")
                    .and_then(Value::as_str)
                    .is_some_and(|prose| !prose.is_empty()),
                "case {case:?}: {key} is published with what its value is, got {descriptor}"
            );
        }

        for key in row.credentials {
            let descriptor =
                &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"][*key];
            assert_eq!(
                descriptor.get("Name").and_then(Value::as_str),
                Some(*key),
                "case {case:?}: {} defines the credential key {key}, got {}",
                row.connection_type,
                read["AuthenticationConfiguration"]["CustomAuthenticationProperties"]
            );
            assert_eq!(
                string_list(descriptor, "PropertyTypes"),
                vec!["SECRET".to_string()],
                "case {case:?}: a credential is published as a secret and as nothing else, got \
                 {descriptor}"
            );
            assert_eq!(
                descriptor.get("Required").and_then(Value::as_bool),
                Some(true),
                "case {case:?}: the credential {key} is required of such a create, got \
                 {descriptor}"
            );
        }
    }

    // And a property one connector publishes is published for THAT connector: a connector the
    // catalog records no such key for answers none.
    let ads = describe(&router, "GOOGLEADS").await;
    let sheets = describe(&router, "GOOGLESHEETS").await;
    for key in ["DEVELOPER_TOKEN", "MANAGER_ID"] {
        assert!(
            ads["ConnectionProperties"].get(key).is_some(),
            "case the connector that publishes {key}: it must be answered, got {}",
            ads["ConnectionProperties"]
        );
        assert!(
            sheets["ConnectionProperties"].get(key).is_none(),
            "case a connector of the same vendor that publishes no {key}: it must not be \
             answered, got {}",
            sheets["ConnectionProperties"]
        );
    }
}

/// One connector whose published authentication types this suite reads, and what the catalog
/// states about them.
struct AuthenticationRow {
    case: &'static str,
    connection_type: &'static str,
    /// The authentication types published for it, in the order the catalog publishes them.
    types: &'static [&'static str],
    /// The value a create defaults to, which a type published with a CHOICE of several has
    /// none of.
    default_value: Option<&'static str>,
}

/// The rows: a connector published with one OAuth2 type, one with one custom type, one with
/// one basic type, one reached with the caller's own identity alone, and two published with a
/// choice of several.
const AUTHENTICATION_ROWS: &[AuthenticationRow] = &[
    AuthenticationRow {
        case: "a connector authorized through its vendor's authorization server",
        connection_type: "INSTAGRAMADS",
        types: &["OAUTH2"],
        default_value: Some("OAUTH2"),
    },
    AuthenticationRow {
        case: "a connector reached with a credential its own connector defines",
        connection_type: "KUSTOMER",
        types: &["CUSTOM"],
        default_value: Some("CUSTOM"),
    },
    AuthenticationRow {
        case: "a connector reached with an account's user name and password",
        connection_type: "MIXPANEL",
        types: &["BASIC"],
        default_value: Some("BASIC"),
    },
    AuthenticationRow {
        case: "a service reached with the caller's own identity",
        connection_type: "CLOUDWATCH",
        types: &["IAM"],
        default_value: Some("IAM"),
    },
    AuthenticationRow {
        case: "a connector reached either way",
        connection_type: "OKTA",
        types: &["OAUTH2", "CUSTOM"],
        default_value: None,
    },
    AuthenticationRow {
        case: "a store reached by a driver configured three ways",
        connection_type: "KAFKA",
        types: &["BASIC", "CUSTOM", "IAM"],
        default_value: None,
    },
];

/// How the catalog words what each authentication type IS, in the `AllowedValues` of the
/// `AuthenticationType` property of `connection_type`.
///
/// A mechanism is named by the VALUE it is written as, followed by what it is: one mechanism
/// is named one way wherever this document names it, whether the type is published by the
/// protocol its connector speaks or under a vendor id of its own.
///
/// A connector whose OWN catalog records an account of a mechanism publishes that account —
/// a provider that names the credential it issues names the mechanism after it — so the
/// wording is read per connection type and not per kind alone.
///
/// ONE copy, shared: `crate::connection_type_authentication_descriptor` walks every entry of
/// the catalog against the same wording, so neither suite can expect a different one.
pub fn published_wording(connection_type: &str, authentication_type: &str) -> &'static str {
    match (connection_type, authentication_type) {
        // The work-tracking and work-management platforms name the mechanism after the
        // personal access token their accounts issue, the identity provider after the API token
        // its organizations issue and the product-management platform after the signed token it
        // takes; the business-intelligence platform ends its own account of the OAuth2
        // mechanism with a full stop.
        ("ASANA", "CUSTOM") => "PAT Authentication",
        ("MONDAY", "CUSTOM") => "PAT Authentication",
        ("OKTA", "CUSTOM") => "Okta API Token Authentication",
        ("PRODUCTBOARD", "CUSTOM") => "JWT Authentication",
        ("DOMO", "OAUTH2") => "OAUTH2 Authentication.",
        // The warehouse whose users authenticate with a KEY PAIR names the mechanism after that
        // key pair, and the table catalogs read over the Iceberg REST protocol name the
        // credentials their own connector defines as a sentence words them.
        ("SNOWFLAKE", "CUSTOM") => "KEY_PAIR Authentication",
        ("DATABRICKSICEBERGRESTCATALOG", "CUSTOM")
        | ("ICEBERGRESTCATALOG", "CUSTOM")
        | ("SNOWFLAKEICEBERGRESTCATALOG", "CUSTOM") => "Custom Authentication",
        // The engines reached by a JDBC driver word an account of the engine as a sentence
        // words it rather than as the modelled value is spelled.
        ("ORACLE", "BASIC") | ("POSTGRESQL", "BASIC") => "Basic Authentication",
        (_, "CUSTOM") => "CUSTOM Authentication",
        (_, "OAUTH2") => "OAUTH2 Authentication",
        (_, "BASIC") => "BASIC Authentication",
        (_, "IAM") => "IAM Authentication",
        (_, other) => {
            panic!("the catalog publishes no other authentication type, got {other}")
        }
    }
}

/// The label the catalog publishes one authentication type under: the value as written, unless
/// the connector's own row records the name its PROVIDER gives the mechanism.
///
/// The label and the ACCOUNT of a mechanism are published together, so a mechanism a row words
/// itself is labelled as that row names it and every other is named as the value spells it.
pub fn published_label(connection_type: &str, authentication_type: &str) -> String {
    match (connection_type, authentication_type) {
        ("SNOWFLAKE", "CUSTOM") => "KEY_PAIR".to_string(),
        ("ORACLE", "BASIC") | ("POSTGRESQL", "BASIC") => "Basic".to_string(),
        _ => authentication_type.to_string(),
    }
}

/// The authentication types a read publishes are the ones that connector is reached with, each
/// described as the catalog words that type, and a type published with exactly one of them
/// publishes it as the value a create defaults to.
#[tokio::test]
async fn the_published_authentication_types_are_the_connectors_own() {
    let router = emulator();

    for row in AUTHENTICATION_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["AuthenticationType"];
        let admitted = descriptor["AllowedValues"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let values: Vec<String> = admitted
            .iter()
            .filter_map(|value| value["Value"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            values,
            row.types
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<String>>(),
            "case {case:?}: {} admits the types it is reached with, in the order the catalog \
             publishes them, got {descriptor}",
            row.connection_type
        );
        for value in &admitted {
            let published = value["Value"].as_str().unwrap_or_default();
            assert_eq!(
                value.get("Description").and_then(Value::as_str),
                Some(published_wording(row.connection_type, published)),
                "case {case:?}: {published} describes itself as the catalog words it, got {value}"
            );
            assert_eq!(
                value.get("DisplayName").and_then(Value::as_str),
                Some(published_label(row.connection_type, published).as_str()),
                "case {case:?}: {published} is labelled as the catalog publishes it, got {value}"
            );
        }
        assert_eq!(
            descriptor.get("DefaultValue").and_then(Value::as_str),
            row.default_value,
            "case {case:?}: the default is the one published type, and none where a create \
             chooses, got {descriptor}"
        );
        // What the capability document publishes is the same set, so the two surfaces of one
        // read cannot disagree.
        assert_eq!(
            string_list(&read["Capabilities"], "SupportedAuthenticationTypes"),
            values,
            "case {case:?}: the capabilities publish the same types, got {}",
            read["Capabilities"]
        );
    }
}

/// The partitions the published form of a stored secret's ARN admits on a connector the
/// catalog CATALOGUES: the four that form names, and two it does not.
const SECRET_PARTITIONS: &[(&str, bool)] = &[
    ("aws", true),
    ("aws-cn", true),
    ("aws-us-gov", true),
    ("aws-eusc", true),
    ("aws-iso-e", false),
    ("aws-not-a-partition", false),
];

/// The stored secret is published with the form of an ARN of this cloud — what that form
/// requires, and the partitions it admits — for every connector that may hold its credentials
/// in one, and the address of the provider's authorization server is due of every create that
/// makes the authorization exchange.
#[tokio::test]
async fn the_shared_credential_members_carry_the_published_wording_and_requirement() {
    let router = emulator();

    for connection_type in ["GOOGLESHEETS", "JIRACLOUD", "KUSTOMER", "MIXPANEL"] {
        let read = describe(&router, connection_type).await;
        let secret = &read["AuthenticationConfiguration"]["SecretArn"];
        let validation = &secret["Validations"][0];
        assert_eq!(
            validation.get("Description").and_then(Value::as_str),
            Some("Entry must be in SecretsManager ARN format"),
            "case {connection_type}: the stored secret states the form of a secret's own ARN, \
             got {secret}"
        );
        let patterns = string_list(validation, "Patterns");
        let pattern = Regex::new(&patterns[0]).unwrap_or_else(|error| {
            panic!(
                "case {connection_type}: the published form must be a pattern, got {patterns:?} \
                 ({error})"
            )
        });
        for (partition, admitted) in SECRET_PARTITIONS {
            let arn =
                format!("arn:{partition}:secretsmanager:us-east-1:000000000000:secret:warehouse");
            assert_eq!(
                pattern.is_match(&arn).unwrap_or(false),
                *admitted,
                "case {connection_type}: the published form must {} {arn:?}, got {:?}",
                if *admitted { "admit" } else { "reject" },
                patterns[0]
            );
        }
    }

    for connection_type in ["GOOGLESHEETS", "ZOOM", "MICROSOFTDYNAMICS365CRM"] {
        let read = describe(&router, connection_type).await;
        let endpoint =
            &read["AuthenticationConfiguration"]["OAuth2Properties"]["AuthorizationCodeUrl"];
        assert_eq!(
            endpoint.get("Required").and_then(Value::as_bool),
            Some(false),
            "case {connection_type}: the address the user is sent to is stated within the \
             authorization exchange rather than required of every create, got {endpoint}"
        );
        assert_eq!(
            endpoint["ConditionallyRequired"][0]["OAuth2GrantType"].as_str(),
            Some("AUTHORIZATION_CODE"),
            "case {connection_type}: the address is due of the grant whose leg sends the user to \
             it, got {endpoint}"
        );
    }
}

/// A member of the OAuth2 configuration the catalog records a connector's OWN account of is
/// published from that account, over the one every connector authorized the same way carries —
/// so two connectors are not answered with one description of the same member.
#[tokio::test]
async fn a_connectors_own_oauth2_descriptor_is_published_for_it() {
    let router = emulator();

    let rows: &[(&str, &str)] = &[
        (
            "GOOGLESHEETS",
            "The OAuth2 authorization code that can be exchanged for an access token or refresh \
             token.",
        ),
        ("HUBSPOT", "Authorization Code."),
        // A connector whose catalog records no account of its own keeps the one every
        // authorization-code connector carries.
        ("SMARTSHEET", "Authorization Code"),
    ];

    for (connection_type, published) in rows {
        let read = describe(&router, connection_type).await;
        let descriptor =
            &read["AuthenticationConfiguration"]["OAuth2Properties"]["AuthorizationCode"];
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(*published),
            "case {connection_type}: the code is published with that connector's own account of \
             it, got {descriptor}"
        );
    }
}
