// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the OAuth2 half of the PER-CONNECTOR catalog a
//! `DescribeConnectionType` answers.
//!
//! The rule under test: the authentication configuration a read of one connection type answers
//! is composed from THAT connector's own catalog entry wherever the catalog records one — the
//! grant its authorization flow obtains a token by, which every conditional requirement of its
//! credentials names; the addresses of the provider's endpoints and who writes each of them;
//! and the form the catalog publishes for an address a caller writes — over the descriptors
//! every connector authorized the same way carries. So two OAuth2 connectors answer differently
//! wherever their own catalogs differ, and no connector is answered with another's grant, form
//! or address.
//!
//! The rows of each table differ along what the rule generalises over: which grant the
//! connector's provider authorizes by (the authorization-code leg, the client-credentials
//! exchange), who writes the address of its token endpoint (the service publishing it, the
//! caller writing the tenant's own), whether the catalog records a form for that address (the
//! connector's own, or the form every address of the document takes), and which credentials the
//! connector itself defines the keys of.
//!
//! The members read (`AuthenticationConfiguration$OAuth2Properties`,
//! `$CustomAuthenticationProperties`, `$AuthenticationType`, `Capabilities`,
//! `ConnectionProperties`) and the per-property fields (`Required`, `PropertyTypes`,
//! `DefaultValue`, `AllowedValues`, `Validations`, `ConditionallyRequired`) are the modelled
//! ones (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration")`).

use std::collections::BTreeSet;

use fancy_regex::Regex;
use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::types::CONNECTION_TYPE_VALUES;
use service_com_amazonaws_glue_awsglue::state::connector_profile;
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

/// The member of the OAuth2 configuration a condition names the grant under
/// (`OAuth2Properties$OAuth2GrantType`).
const GRANT_CONDITION: &str = "OAuth2GrantType";

/// The grant whose leg sends the user to the provider's authorization server.
const AUTHORIZATION_CODE: &str = "AUTHORIZATION_CODE";

/// The grant that obtains a token with the client application's own credentials.
const CLIENT_CREDENTIALS: &str = "CLIENT_CREDENTIALS";

/// The descriptors of the OAuth2 configuration whose requiredness is decided by the GRANT the
/// connection is authorized by: the authorization-code leg's own values, the scopes and the
/// prompt the provider shows, the client application a create presents, and the tokens the
/// provider's own token endpoint returns — each due of a create that states the connector's
/// grant and of no other.
const CONDITIONAL_ON_THE_GRANT: &[&str] = &[
    "AuthorizationCodeUrl",
    "AuthorizationCode",
    "Scope",
    "Prompt",
    "UseAWSManagedClientApplication",
    "UserManagedClientApplicationClientId",
    "UserManagedClientApplicationClientSecret",
    "USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET",
    "AWSManagedClientApplicationReference",
    "ACCESS_TOKEN",
    "REFRESH_TOKEN",
];

/// The grants a descriptor states it is required for, as the answer carries them.
fn grants_required_for(descriptor: &Value) -> Vec<String> {
    descriptor
        .get("ConditionallyRequired")
        .and_then(Value::as_array)
        .map(|conditions| {
            conditions
                .iter()
                .filter_map(|condition| {
                    condition
                        .get(GRANT_CONDITION)
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The grant the catalog records for `connection_type`'s own connector, which is the
/// authorization-code grant for a connector it records none for.
fn recorded_grant(connection_type: &str) -> &'static str {
    connector_profile(connection_type)
        .and_then(|profile| profile.grant)
        .unwrap_or(AUTHORIZATION_CODE)
}

/// One connector whose grant the suite reads, and the grant its catalog records.
struct GrantRow {
    case: &'static str,
    connection_type: &'static str,
    grant: &'static str,
}

/// The rows: three connectors whose provider authorizes the client APPLICATION rather than a
/// user — the last of them picking between the provider's environments — and two authorized
/// through the authorization-code leg, one whose provider's endpoints the catalog publishes and
/// one it publishes an authorization endpoint alone for.
const GRANT_ROWS: &[GrantRow] = &[
    GrantRow {
        case: "a connector whose provider authorizes its client application",
        connection_type: "DOMO",
        grant: CLIENT_CREDENTIALS,
    },
    GrantRow {
        case: "a second such connector, reached the same way",
        connection_type: "MARKETO",
        grant: CLIENT_CREDENTIALS,
    },
    GrantRow {
        case: "a connector whose provider sends the user to an authorization server",
        connection_type: "ADOBEANALYTICS",
        grant: AUTHORIZATION_CODE,
    },
    GrantRow {
        case: "a connector whose provider publishes both of its endpoints",
        connection_type: "SALESFORCE",
        grant: AUTHORIZATION_CODE,
    },
    GrantRow {
        case: "a connector whose token endpoint the caller picks between environments",
        connection_type: "PAYPAL",
        grant: CLIENT_CREDENTIALS,
    },
];

/// A credential only one grant calls for names THAT connector's grant: the grant its own
/// authorization flow obtains a token by, and not the authorization-code grant for every
/// connector alike.
#[tokio::test]
async fn a_conditional_oauth2_credential_names_the_connectors_own_grant() {
    let router = emulator();

    for row in GRANT_ROWS {
        let case = row.case;
        let grant = row.grant;
        let read = describe(&router, row.connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        for key in CONDITIONAL_ON_THE_GRANT {
            let descriptor = &oauth2[*key];
            assert_eq!(
                grants_required_for(descriptor),
                vec![grant.to_string()],
                "case {case:?}: {key} of {} is due of a create that states {grant} and of no \
                 other grant, got {descriptor}",
                row.connection_type
            );
        }
        // The refresh token comes back from the SAME exchange the access token does, so it is
        // due of the creates that state the grant that exchange uses — this connector's own
        // grant. A token the CALLER presents instead of running that exchange is due of the
        // grant that presents it, whichever connector carries it.
        assert_eq!(
            grants_required_for(&oauth2["REFRESH_TOKEN"]),
            vec![grant.to_string()],
            "case {case:?}: REFRESH_TOKEN is due of a create that states {grant}, got {}",
            oauth2["REFRESH_TOKEN"]
        );
        assert_eq!(
            grants_required_for(&oauth2["JWT_TOKEN"]),
            vec!["JWT_BEARER".to_string()],
            "case {case:?}: JWT_TOKEN is due of the JWT_BEARER grant, got {}",
            oauth2["JWT_TOKEN"]
        );
        // And the provider's token endpoint is addressed by every grant the type admits, which
        // for a connector whose catalog records its own grant is that grant alone.
        let admitted_grants: Vec<String> = oauth2["OAuth2GrantType"]["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value["Value"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            grants_required_for(&oauth2["TokenUrl"]),
            admitted_grants,
            "case {case:?}: the token endpoint is addressed by every grant the type admits, got \
             {oauth2}"
        );
    }
}

/// Across the WHOLE catalog, no connection type is answered with another connector's grant:
/// every condition of its OAuth2 configuration that names a grant names the one its own
/// catalog entry records.
#[tokio::test]
async fn no_connection_type_is_answered_with_another_connectors_grant() {
    let router = emulator();
    let mut read_with_oauth2 = 0_usize;

    for connection_type in CONNECTION_TYPE_VALUES {
        let read = describe(&router, connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        if !oauth2.is_object() {
            continue;
        }
        read_with_oauth2 += 1;
        let grant = recorded_grant(connection_type);
        for key in CONDITIONAL_ON_THE_GRANT {
            let descriptor = &oauth2[*key];
            assert_eq!(
                grants_required_for(descriptor),
                vec![grant.to_string()],
                "case {connection_type}: {key} must name the grant the catalog records for this \
                 connector, got {descriptor}"
            );
        }
    }

    assert!(
        read_with_oauth2 > 1,
        "the catalog must serve more than one OAuth2 connection type for this to say anything, \
         got {read_with_oauth2}"
    );
}

/// One token endpoint descriptor the suite reads: what the catalog publishes about the form
/// its address takes, and the addresses that form admits and rejects.
struct FormRow {
    case: &'static str,
    connection_type: &'static str,
    /// What the published form requires of the value: the wording the catalog publishes for
    /// this connector's own form, or the one it publishes for an address in general.
    requires: &'static str,
    /// Addresses the published form must admit.
    admits: &'static [&'static str],
    /// Addresses it must reject.
    rejects: &'static [&'static str],
}

/// The rows: three connectors whose own token-endpoint form the catalog publishes — one per
/// subscription, one per workspace and one per environment of the product — and one matched
/// against the form every address of this document takes. Each of them is an endpoint the
/// CREATE writes: an endpoint the catalog publishes the address of is the service's own to
/// supply, so it carries no form for a caller to match.
const FORM_ROWS: &[FormRow] = &[
    FormRow {
        case: "a provider with one token endpoint per subscription",
        connection_type: "MARKETO",
        requires: "entry must be in valid marketo token url",
        admits: &["https://123-ABC-456.mktorest.com/identity/oauth/token"],
        rejects: &[
            "https://api.domo.com/oauth/token",
            "https://example.com/identity/oauth/token",
        ],
    },
    FormRow {
        case: "a provider with one token endpoint per workspace",
        connection_type: "DATABRICKS",
        requires: "Entry must be the /oidc/v1/token endpoint of a Databricks workspace.",
        admits: &["https://my-workspace.cloud.databricks.com/oidc/v1/token"],
        rejects: &[
            "https://123-ABC-456.mktorest.com/identity/oauth/token",
            "https://my-workspace.cloud.databricks.com/oidc/v2/token",
        ],
    },
    FormRow {
        case: "a provider with one token endpoint per environment of the product",
        connection_type: "PAYPAL",
        requires: "Entry must be a valid PayPal token URL.",
        admits: &[
            "https://api-m.paypal.com/v1/oauth2/token",
            "https://api-m.sandbox.paypal.com/v1/oauth2/token",
        ],
        rejects: &[
            "https://api-m.paypal.com/v2/oauth2/token",
            "https://example.com/v1/oauth2/token",
        ],
    },
    FormRow {
        case: "a connector with no form of its own, matched against the generic address form",
        connection_type: "WORKDAYLDQ",
        requires: "Entry must be in valid url format",
        admits: &[
            "https://wd2-impl-services1.workday.com/ccx/oauth2/token",
            "https://example.com/token",
        ],
        rejects: &["not-an-address"],
    },
];

/// The form a token endpoint's address is matched against is the one the catalog publishes for
/// THAT connector: its own pattern where it records one, and the form every address of this
/// document takes where it records none.
#[tokio::test]
async fn a_connectors_own_token_endpoint_form_is_published_for_it() {
    let router = emulator();

    for row in FORM_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["OAuth2Properties"]["TokenUrl"];
        let validations = descriptor
            .get("Validations")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            validations.len(),
            1,
            "case {case:?}: the address has one form to satisfy, got {descriptor}"
        );
        let validation = &validations[0];
        assert_eq!(
            validation.get("ValidationType").and_then(Value::as_str),
            Some("REGEX"),
            "case {case:?}: the address is matched against a pattern, got {validation}"
        );
        assert_eq!(
            validation.get("Description").and_then(Value::as_str),
            Some(row.requires),
            "case {case:?}: the form must state what it requires of the address, got {validation}"
        );
        let patterns = string_list(validation, "Patterns");
        assert_eq!(
            patterns.len(),
            1,
            "case {case:?}: the form is one pattern, got {validation}"
        );
        let pattern = Regex::new(&patterns[0]).unwrap_or_else(|error| {
            panic!("case {case:?}: the published pattern must be a pattern, got {patterns:?} ({error})")
        });
        for (address, admitted) in row
            .admits
            .iter()
            .map(|address| (address, true))
            .chain(row.rejects.iter().map(|address| (address, false)))
        {
            let matched = pattern.is_match(address).unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: the published pattern {:?} must be matchable against \
                     {address:?} ({error})",
                    patterns[0]
                )
            });
            assert_eq!(
                matched,
                admitted,
                "case {case:?}: the published pattern {:?} must {} {address:?}",
                patterns[0],
                if admitted { "admit" } else { "reject" }
            );
        }
    }

    // And two connectors whose own forms the catalog records are matched against different
    // patterns, so neither is answered with the other's.
    let marketo = describe(&router, "MARKETO").await;
    let workspace = describe(&router, "DATABRICKS").await;
    let form = |read: &Value| {
        read["AuthenticationConfiguration"]["OAuth2Properties"]["TokenUrl"]["Validations"].clone()
    };
    assert_ne!(
        form(&marketo),
        form(&workspace),
        "two connectors the catalog records a token-endpoint form of its own for publish their \
         own form, got {} and {}",
        form(&marketo),
        form(&workspace)
    );
}

/// One connector whose own create properties and credential keys the suite reads.
struct ConnectorRow {
    case: &'static str,
    connection_type: &'static str,
    /// The create properties this connector publishes beside the ones the way it is reached
    /// states.
    connection_properties: &'static [&'static str],
    /// The keys the connector itself defines its credential map by, where it defines any.
    credentials: &'static [&'static str],
    /// The addresses of the provider's endpoints this connector publishes, keyed by the
    /// descriptor that reports each.
    endpoint_defaults: &'static [(&'static str, &'static str)],
}

/// The rows: the connectors whose own tenant keys, subscription keys, account ids, API keys
/// and vendor tokens the catalog records, over the keys every connector read over a vendor's
/// REST API is configured with.
const CONNECTOR_ROWS: &[ConnectorRow] = &[
    ConnectorRow {
        case: "a connector addressed by the tenant's own endpoint and an API key",
        connection_type: "ADOBEANALYTICS",
        connection_properties: &["INSTANCE_URL", "X_API_KEY"],
        credentials: &[],
        endpoint_defaults: &[(
            "AuthorizationCodeUrl",
            "https://ims-na1.adobelogin.com/ims/authorize/v2",
        )],
    },
    ConnectorRow {
        case: "a connector addressed by a subscription key",
        connection_type: "BLACKBAUD",
        connection_properties: &["SUBSCRIPTION_KEY"],
        credentials: &[],
        endpoint_defaults: &[(
            "AuthorizationCodeUrl",
            "https://app.blackbaud.com/oauth/authorize",
        )],
    },
    ConnectorRow {
        case: "a connector addressed by a subscription id and its REST endpoint",
        connection_type: "MARKETO",
        connection_properties: &["MUNCHKIN_ID", "INSTANCE_URL"],
        credentials: &[],
        endpoint_defaults: &[(
            "TokenUrl",
            "https://{MUNCHKIN_ID}.mktorest.com/identity/oauth/token",
        )],
    },
    ConnectorRow {
        case: "a connector addressed by an account id and its REST endpoint",
        connection_type: "NETSUITEERP",
        connection_properties: &["ACCOUNT_ID", "INSTANCE_URL"],
        credentials: &[],
        endpoint_defaults: &[
            (
                "AuthorizationCodeUrl",
                "https://{ACCOUNT_ID}.app.netsuite.com/app/login/oauth2/authorize.nl",
            ),
            (
                "TokenUrl",
                "https://{ACCOUNT_ID}.suitetalk.api.netsuite.com/services/rest/auth/oauth2/v1/token",
            ),
        ],
    },
    ConnectorRow {
        case: "a connector reached either by OAuth2 or by a personal token it defines",
        connection_type: "MONDAY",
        connection_properties: &[],
        credentials: &["personalAccessToken"],
        endpoint_defaults: &[
            (
                "AuthorizationCodeUrl",
                "https://auth.monday.com/oauth2/authorize",
            ),
            ("TokenUrl", "https://auth.monday.com/oauth2/token"),
        ],
    },
    ConnectorRow {
        case: "a second connector reached either way, defining an access token of its own",
        connection_type: "PRODUCTBOARD",
        connection_properties: &[],
        credentials: &["access_token"],
        endpoint_defaults: &[
            (
                "AuthorizationCodeUrl",
                "https://app.productboard.com/oauth2/authorize",
            ),
            ("TokenUrl", "https://app.productboard.com/oauth2/token"),
        ],
    },
];

/// A read of one connection type answers that connector's own create properties, the keys its
/// own credential map is keyed by and the addresses of its provider's endpoints — so a client
/// collecting a create's values is asked for what THAT connector needs.
#[tokio::test]
async fn a_connector_publishes_its_own_properties_credentials_and_endpoints() {
    let router = emulator();

    for row in CONNECTOR_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let configuration = &read["AuthenticationConfiguration"];

        for key in row.connection_properties {
            let descriptor = &read["ConnectionProperties"][*key];
            assert_eq!(
                descriptor.get("Name").and_then(Value::as_str),
                Some(*key),
                "case {case:?}: {} publishes the create property {key}, got {read}",
                row.connection_type
            );
            assert_eq!(
                descriptor.get("Required").and_then(Value::as_bool),
                Some(true),
                "case {case:?}: a create of {} cannot reach its source without {key}, got \
                 {descriptor}",
                row.connection_type
            );
        }

        for key in row.credentials {
            let descriptor = &configuration["CustomAuthenticationProperties"][*key];
            assert_eq!(
                descriptor.get("Name").and_then(Value::as_str),
                Some(*key),
                "case {case:?}: {} defines the credential key {key}, got {configuration}",
                row.connection_type
            );
            assert_eq!(
                string_list(descriptor, "PropertyTypes"),
                vec!["SECRET".to_string()],
                "case {case:?}: a credential is published as a secret and as nothing else, got \
                 {descriptor}"
            );
            // A connector taking a credential of its own is published as one a connection may
            // be created with that credential, on both surfaces that state it.
            let admitted: BTreeSet<String> = configuration["AuthenticationType"]["AllowedValues"]
                .as_array()
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|value| value["Value"].as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                admitted.contains("CUSTOM"),
                "case {case:?}: a connector defining its own credential keys admits CUSTOM \
                 authentication, got {configuration}"
            );
            assert!(
                string_list(&read["Capabilities"], "SupportedAuthenticationTypes")
                    .contains(&"CUSTOM".to_string()),
                "case {case:?}: and publishes that it supports it, got {}",
                read["Capabilities"]
            );
        }

        for (key, default_value) in row.endpoint_defaults {
            let descriptor = &configuration["OAuth2Properties"][*key];
            assert_eq!(
                descriptor.get("DefaultValue").and_then(Value::as_str),
                Some(*default_value),
                "case {case:?}: {} publishes its provider's own {key}, got {descriptor}",
                row.connection_type
            );
        }
    }
}
