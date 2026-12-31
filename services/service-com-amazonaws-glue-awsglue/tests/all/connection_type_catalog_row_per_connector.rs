// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the catalog ROW a `DescribeConnectionType` answers one connector from.
//!
//! The rule under test: what a read publishes about a property of a connection type — the label
//! it is presented under, what the value is, whether a create has to supply it, the values it
//! admits, the value it takes when none is supplied, the form it is matched against, the
//! position it is presented at and the cases it is required in — is the entry the catalog
//! records for THAT connector and for that property, and never a value composed from the
//! property's name or carried over from a template shared across connectors. Where the catalog
//! records no entry of its own for a member, the member is published under the label composed
//! from its own name; and where the connector publishes the VALUE itself and the caller only
//! reads it, the descriptor carries neither a requirement of the create nor a form a caller's
//! value would be matched against, because the caller supplies none.
//!
//! The rows differ along what the rule generalises over: the kind of member read (a create
//! property, a script option, a credential key, a member of the OAuth2 configuration, a value
//! an option admits), the field of the descriptor the catalog records (its label, prose,
//! requiredness, default, admitted values, form, position and documentation page), the way the
//! connector is reached (a vendor's REST API, a wide-column store reached through its own
//! cluster), who supplies the value (the caller, the caller as a credential, the service) and
//! the grant the connector's provider authorizes by (the authorization-code leg, the
//! client-credentials exchange).
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The members read (`AuthenticationConfiguration$OAuth2Properties`,
//! `$CustomAuthenticationProperties`, `$AuthenticationType`, `ConnectionProperties`,
//! `ConnectionOptions`, `AthenaConnectionProperties`, `PythonConnectionProperties`) and the
//! per-property fields (`Name`, `Description`, `Required`, `DefaultValue`, `AllowedValues`,
//! `PropertyTypes`, `Validations`, `ConditionallyRequired`) are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration,PropertiesMap")`).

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

/// The grant whose leg sends the user to the provider's authorization server.
const AUTHORIZATION_CODE: &str = "AUTHORIZATION_CODE";

/// The grant that obtains a token with the client application's own credentials.
const CLIENT_CREDENTIALS: &str = "CLIENT_CREDENTIALS";

/// One descriptor the catalog records for one connector: where in the answer it lives, the key
/// it is addressed by, and the parts of the entry this row reads.
struct DescriptorRow {
    /// What the row is about.
    case: &'static str,
    /// The connection type whose catalog row is read.
    connection_type: &'static str,
    /// The member of the answer the descriptor lives in.
    member: &'static str,
    /// The key the descriptor is addressed by within that member.
    key: &'static str,
    /// What the catalog publishes the value as, where this row reads it.
    description: Option<&'static str>,
    /// The label it is published under, where this row reads it.
    display_name: Option<&'static str>,
    /// Whether a create has to supply the value.
    required: Option<bool>,
    /// The value it takes when a create states none, where this row reads it.
    default_value: Option<&'static str>,
    /// The values it admits, where this row reads them.
    allowed_values: &'static [&'static str],
    /// What the catalog publishes the first address it admits AS, where the connector
    /// publishes the addresses of a provider's endpoint rather than a descriptor of its own.
    published_account: Option<&'static str>,
    /// Whether the descriptor publishes a form the value is matched against.
    validated: Option<bool>,
}

/// A row reading nothing yet, which each row below states the fields it reads over.
const fn row(
    case: &'static str,
    connection_type: &'static str,
    member: &'static str,
    key: &'static str,
) -> DescriptorRow {
    DescriptorRow {
        case,
        connection_type,
        member,
        key,
        description: None,
        display_name: None,
        required: None,
        default_value: None,
        allowed_values: &[],
        published_account: None,
        validated: None,
    }
}

/// The rows: one per connector whose own entry the catalog records for a member another
/// connector is published a different entry for.
const DESCRIPTOR_ROWS: &[DescriptorRow] = &[
    // The analytics suite whose authorization server the catalog publishes the address of: the
    // caller picks it rather than writing one, so the descriptor states no requirement of the
    // create and no form of a value the caller would send.
    DescriptorRow {
        description: Some("Adobe Analytics auth code URL."),
        required: Some(false),
        default_value: Some("https://ims-na1.adobelogin.com/ims/authorize/v2"),
        validated: Some(false),
        ..row(
            "an authorization endpoint the service publishes",
            "ADOBEANALYTICS",
            "OAuth2Properties",
            "AuthorizationCodeUrl",
        )
    },
    DescriptorRow {
        default_value: Some(
            "openid,read_organizations,additional_info.projectedProductContext,\
             additional_info.job_function",
        ),
        // The catalog publishes the scopes of the OAuth2 structure under the member's own
        // name, which is the name the model binds the value under.
        display_name: Some("Scope"),
        required: Some(false),
        ..row(
            "the scopes one provider's token is asked for",
            "ADOBEANALYTICS",
            "OAuth2Properties",
            "Scope",
        )
    },
    // The work-management platform whose credential is the personal access token its provider
    // issues: the key the provider names it by, published as a credential under the provider's
    // own label.
    DescriptorRow {
        description: Some("Your Asana PAT Token."),
        display_name: Some("PAT Token"),
        required: Some(true),
        ..row(
            "a credential key the connector itself defines",
            "ASANA",
            "CustomAuthenticationProperties",
            "patToken",
        )
    },
    DescriptorRow {
        required: Some(true),
        validated: Some(true),
        ..row(
            "the address of the tenant's own instance of that product",
            "ASANA",
            "ConnectionProperties",
            "INSTANCE_URL",
        )
    },
    // The fundraising platform, whose own subscription key a create carries and whose token
    // endpoint the catalog publishes the address of.
    DescriptorRow {
        published_account: Some("Blackbaud's token URL."),
        default_value: Some("https://oauth2.sky.blackbaud.com/token"),
        allowed_values: &["https://oauth2.sky.blackbaud.com/token"],
        ..row(
            "a token endpoint published with that product's own account of it",
            "BLACKBAUD",
            "OAuth2Properties",
            "TokenUrl",
        )
    },
    DescriptorRow {
        required: Some(true),
        default_value: Some("v1"),
        allowed_values: &["v1"],
        ..row(
            "the version of that product's own API a job reads through",
            "BLACKBAUD",
            "ConnectionOptions",
            "API_VERSION",
        )
    },
    // The agreement monitor, whose provider runs one authorization server per environment of
    // the product: the CALLER writes which of the two its own account lives on, picked from the
    // published pair.
    DescriptorRow {
        description: Some("Select an authentication code URL to access DocusignMonitor instance."),
        default_value: Some("https://account.docusign.com/oauth/auth"),
        allowed_values: &[
            "https://account.docusign.com/oauth/auth",
            "https://account-d.docusign.com/oauth/auth",
        ],
        ..row(
            "an authorization endpoint the caller picks per environment",
            "DOCUSIGNMONITOR",
            "OAuth2Properties",
            "AuthorizationCodeUrl",
        )
    },
    DescriptorRow {
        default_value: Some("extended"),
        ..row(
            "the scopes that same provider's token is asked for",
            "DOCUSIGNMONITOR",
            "OAuth2Properties",
            "Scope",
        )
    },
    // The business-intelligence platform whose provider authorizes the client application
    // rather than a user: its token endpoint is the one address the provider issues tokens at,
    // published by the service, so no form of a caller's value is published beside it.
    DescriptorRow {
        // The recorded account of that address, which the entry publishes as what the value is
        // (the replayed answer for this connector words it this way).
        description: Some("The Token URL used to access Domo instance."),
        default_value: Some("https://api.domo.com/oauth/token"),
        validated: Some(false),
        ..row(
            "a token endpoint the service publishes for every account",
            "DOMO",
            "OAuth2Properties",
            "TokenUrl",
        )
    },
    DescriptorRow {
        default_value: Some("consent"),
        ..row(
            "what that provider's authorization server asks the user for",
            "DOMO",
            "OAuth2Properties",
            "Prompt",
        )
    },
    // The ads platform of a social network: the access its token is asked for, and the releases
    // of the provider's API a job may read through, each described as the release it names.
    DescriptorRow {
        default_value: Some("ads_management,ads_read,read_insights,business_management"),
        ..row(
            "the access an ads platform's token is asked for",
            "FACEBOOKADS",
            "OAuth2Properties",
            "Scope",
        )
    },
    DescriptorRow {
        required: Some(true),
        default_value: Some("v21.0"),
        allowed_values: &["v17.0", "v18.0", "v19.0", "v20.0", "v21.0"],
        ..row(
            "the releases of that provider's API a job may read through",
            "FACEBOOKADS",
            "ConnectionOptions",
            "API_VERSION",
        )
    },
    // The ads platform of a search vendor, addressed by a developer token and, where the calls
    // are made for a manager account, that account's own customer id — which a connection
    // reading its own account's data leaves unset.
    DescriptorRow {
        required: Some(true),
        validated: Some(true),
        ..row(
            "the developer token an ads API's access is granted under",
            "GOOGLEADS",
            "ConnectionProperties",
            "DEVELOPER_TOKEN",
        )
    },
    DescriptorRow {
        display_name: Some("Manager Account ID"),
        required: Some(false),
        validated: Some(true),
        ..row(
            "the manager account those calls are made on behalf of",
            "GOOGLEADS",
            "ConnectionProperties",
            "MANAGER_ID",
        )
    },
    DescriptorRow {
        published_account: Some("Google Ads Production auth code URL."),
        default_value: Some("https://accounts.google.com/o/oauth2/v2/auth"),
        ..row(
            "one vendor's authorization server, as its ads connector publishes it",
            "GOOGLEADS",
            "OAuth2Properties",
            "AuthorizationCodeUrl",
        )
    },
    DescriptorRow {
        published_account: Some("Google Search Console Production auth code URL."),
        default_value: Some("https://accounts.google.com/o/oauth2/v2/auth"),
        ..row(
            "the same address, as another connector of that vendor publishes it",
            "GOOGLESEARCHCONSOLE",
            "OAuth2Properties",
            "AuthorizationCodeUrl",
        )
    },
    // The spreadsheet connector of that same vendor, whose own account of the token a create
    // carries and of the access that token is asked for the catalog records.
    DescriptorRow {
        description: Some("OAuth2 access token for authenticating with Google Sheets."),
        required: Some(false),
        ..row(
            "the access token a create of that connection carries",
            "GOOGLESHEETS",
            "OAuth2Properties",
            "ACCESS_TOKEN",
        )
    },
    DescriptorRow {
        default_value: Some("https://www.googleapis.com/auth/spreadsheets.readonly"),
        ..row(
            "the access that same token is asked for",
            "GOOGLESHEETS",
            "OAuth2Properties",
            "Scope",
        )
    },
    // The wide-column store reached through two servers of its cluster, each published under
    // the label its own key composes — and with no form of a value the caller would match,
    // which is what the catalog records for these two ports.
    DescriptorRow {
        display_name: Some("Hbase Port"),
        required: Some(true),
        validated: Some(false),
        ..row(
            "the port a store's master node serves on",
            "HBASE",
            "ConnectionProperties",
            "HBASE_PORT",
        )
    },
    DescriptorRow {
        display_name: Some("Zookeeper Port"),
        required: Some(true),
        validated: Some(false),
        ..row(
            "the port that cluster's quorum serves on",
            "HBASE",
            "ConnectionProperties",
            "ZOOKEEPER_PORT",
        )
    },
];

/// The descriptor a row addresses, read out of the answer.
fn descriptor<'a>(read: &'a Value, row: &DescriptorRow) -> &'a Value {
    match row.member {
        "ConnectionProperties" | "ConnectionOptions" => &read[row.member][row.key],
        member => &read["AuthenticationConfiguration"][member][row.key],
    }
}

/// Every field a row reads is the one the catalog records for THAT connector and that
/// property, so no connector is answered from another's entry or from a template.
#[tokio::test]
async fn a_connectors_own_catalog_entry_is_published_for_each_of_its_properties() {
    let router = emulator();

    for row in DESCRIPTOR_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = descriptor(&read, row);
        assert_eq!(
            descriptor.get("Name").and_then(Value::as_str),
            Some(row.key),
            "case {case:?}: {} publishes {} in {}, got {}",
            row.connection_type,
            row.key,
            row.member,
            read[row.member]
        );
        if let Some(description) = row.description {
            assert_eq!(
                descriptor.get("Description").and_then(Value::as_str),
                Some(description),
                "case {case:?}: expected the recorded account of the value, got {descriptor}"
            );
        }
        if let Some(display_name) = row.display_name {
            assert_eq!(
                descriptor.get("DisplayName").and_then(Value::as_str),
                Some(display_name),
                "case {case:?}: expected the recorded label, got {descriptor}"
            );
        }
        if let Some(required) = row.required {
            assert_eq!(
                descriptor.get("Required").and_then(Value::as_bool),
                Some(required),
                "case {case:?}: expected the recorded requirement {required}, got {descriptor}"
            );
        }
        if let Some(default_value) = row.default_value {
            assert_eq!(
                descriptor.get("DefaultValue").and_then(Value::as_str),
                Some(default_value),
                "case {case:?}: expected the recorded default, got {descriptor}"
            );
        }
        if !row.allowed_values.is_empty() {
            let admitted: Vec<String> = descriptor["AllowedValues"]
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
                row.allowed_values
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<String>>(),
                "case {case:?}: expected the recorded values, got {descriptor}"
            );
            for value in descriptor["AllowedValues"].as_array().unwrap_or(&Vec::new()) {
                assert!(
                    value
                        .get("Description")
                        .and_then(Value::as_str)
                        .is_some_and(|prose| !prose.is_empty()),
                    "case {case:?}: each admitted value is published with what it is, got {value}"
                );
            }
        }
        if let Some(published_account) = row.published_account {
            assert_eq!(
                descriptor["AllowedValues"][0]
                    .get("Description")
                    .and_then(Value::as_str),
                Some(published_account),
                "case {case:?}: the address this connector publishes is published with its own \
                 account of it, got {descriptor}"
            );
        }
        if let Some(validated) = row.validated {
            let forms = descriptor
                .get("Validations")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                !forms.is_empty(),
                validated,
                "case {case:?}: a form is published for a value the caller writes and for no \
                 other, got {descriptor}"
            );
        }
    }
}

/// One connector whose OAuth2 configuration states the cases its values are due in: the grant
/// its own authorization flow obtains a token by, and the values that grant admits.
struct GrantRow {
    case: &'static str,
    connection_type: &'static str,
    /// The grant the connector's own flow obtains its token by.
    grant: &'static str,
    /// Whether a create that presents the caller's own client application has to carry that
    /// application's credential, which this connector's own entry records: one provider issues
    /// an application the connection cannot be authorized without, another authorizes a caller
    /// that registers none.
    client_secret_required: bool,
}

/// The rows: a connector authorized through the user's own authorization leg, one whose
/// provider authorizes the client application instead, and a third authorized the first way
/// through another provider.
const GRANT_ROWS: &[GrantRow] = &[
    GrantRow {
        case: "a connector whose provider authorizes a user",
        connection_type: "ADOBEANALYTICS",
        grant: AUTHORIZATION_CODE,
        client_secret_required: true,
    },
    GrantRow {
        case: "a connector whose provider authorizes the client application",
        connection_type: "DOMO",
        grant: CLIENT_CREDENTIALS,
        client_secret_required: false,
    },
    GrantRow {
        case: "a second connector whose provider authorizes a user",
        connection_type: "GOOGLESHEETS",
        grant: AUTHORIZATION_CODE,
        client_secret_required: false,
    },
];

/// The grant property of a connector admits the grant that connector's own flow obtains a token
/// by, takes it when a create states none, and is the grant every conditional requirement of
/// the connection's credentials names — the access token among them.
#[tokio::test]
async fn the_grants_a_connector_admits_are_the_ones_its_own_flow_obtains_a_token_by() {
    let router = emulator();

    for row in GRANT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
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
        assert!(
            admitted.contains(&row.grant.to_string()),
            "case {case:?}: the grant its own flow uses is one a create may state, got {grant}"
        );
        if row.grant == CLIENT_CREDENTIALS {
            assert_eq!(
                admitted,
                vec![CLIENT_CREDENTIALS.to_string()],
                "case {case:?}: a connector authorized by one grant admits that grant alone, got \
                 {grant}"
            );
            assert_eq!(
                grant.get("DefaultValue").and_then(Value::as_str),
                Some(CLIENT_CREDENTIALS),
                "case {case:?}: and takes it when a create states none, got {grant}"
            );
        }
        for key in ["ACCESS_TOKEN", "AuthorizationCodeUrl"] {
            let descriptor = &oauth2[key];
            assert_eq!(
                descriptor["ConditionallyRequired"][0]["OAuth2GrantType"].as_str(),
                Some(row.grant),
                "case {case:?}: {key} is due of the creates that state this connector's own \
                 grant, got {descriptor}"
            );
            assert_eq!(
                descriptor.get("Required").and_then(Value::as_bool),
                Some(false),
                "case {case:?}: {key} is stated in that exchange rather than required of every \
                 create, got {descriptor}"
            );
        }
        // The credential the CALLER's own client application is presented with is one the
        // service holds none of, so whether a create that presents the application has to carry
        // it is this connector's own record.
        let secret = &oauth2["USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET"];
        assert_eq!(
            secret.get("Required").and_then(Value::as_bool),
            Some(row.client_secret_required),
            "case {case:?}: expected the requirement this entry records for the caller's own \
             client secret, got {secret}"
        );
        assert_eq!(
            secret["ConditionallyRequired"][0]["UseAWSManagedClientApplication"].as_str(),
            Some("false"),
            "case {case:?}: and is due of the create that authorizes through that application, \
             got {secret}"
        );
    }
}

/// The create properties the connector reaching a wide-column store is configured with in the
/// environments that load it: the bucket a federated query spills through and the Kerberos
/// configuration the cluster authenticates its callers with. One set per environment, because
/// the keys are the CONNECTOR's own parameters rather than one engine's.
#[tokio::test]
async fn a_federated_connectors_own_parameters_are_published_per_environment() {
    let router = emulator();
    let read = describe(&router, "HBASE").await;

    for member in ["AthenaConnectionProperties", "PythonConnectionProperties"] {
        let published = &read[member];
        for key in [
            "spill_bucket",
            "spill_prefix",
            "spill_kms_key_id",
            "disable_spill_encryption",
            "kerberos_auth_enabled",
            "principal_name",
            "kerberos_config_files_s3_reference",
            "hbase_rpc_protection",
        ] {
            assert_eq!(
                published[key].get("Name").and_then(Value::as_str),
                Some(key),
                "case {member}: the connector is configured with {key}, got {published}"
            );
            assert!(
                published[key]
                    .get("Description")
                    .and_then(Value::as_str)
                    .is_some_and(|prose| !prose.is_empty()),
                "case {member}: {key} is published with what its value is, got {}",
                published[key]
            );
        }
        assert_eq!(
            string_list(&published["kerberos_auth_enabled"], "PropertyTypes"),
            vec!["USER_INPUT".to_string()],
            "case {member}: a switch the caller sets is published as a value it supplies, got {}",
            published["kerberos_auth_enabled"]
        );
    }

    // And the store's own servers are published as create properties of the connection itself,
    // documented on the page the catalog documents that type's configuration on.
    for key in ["HOST", "HBASE_PORT", "ZOOKEEPER_PORT"] {
        let descriptor = &read["ConnectionProperties"][key];
        assert!(
            descriptor
                .get("DocumentationUrl")
                .and_then(Value::as_str)
                .is_some_and(|page| page.starts_with("https://docs.aws.amazon.com/")),
            "case {key}: the property is documented where the catalog documents the type, got \
             {descriptor}"
        );
    }
}
