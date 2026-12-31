// SPDX-License-Identifier: CC0-1.0

//! `DescribeConnectionType`: the per-connector catalog data a read publishes over the
//! descriptors every connector reached the same way carries.
//!
//! RULE: what the catalog publishes about one connector — the label and the account of a
//! credential key its provider defines, the account the catalog gives an admitted
//! authentication mechanism, the versions and entities of the provider's API, the form of an
//! endpoint of that provider's authorization server, and the form of the secret a connection's
//! credentials may be held in — is recorded PER CONNECTOR, and a connector whose row records
//! none of a thing is published with what every connector reached the same way carries. The
//! parameters the engine running a FEDERATED QUERY hands the connector it queries a source
//! through are the other half of the same rule: they are the connector framework's own, so
//! every source queried that way publishes them identically.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what each rule generalises over: the shape of a recorded label (the
//! provider's own key, a name for what the credential is, none at all), the two vocabularies a
//! mechanism is named in, a connector recording its own entity set against one recording none,
//! an endpoint recording its own form against one recording none, a secret form recorded
//! against one not recorded, and — for the framework's spill parameters — every connection type
//! the service serves.
//!
//! The members read here are the ones the model declares for them
//! (`smithy_query(query="shape", shape="Property,AllowedValue,Validation,AuthConfiguration")`);
//! the VALUES are recorded catalog data, which the model fixes none of.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::CONNECTION_TYPE_CATALOG;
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

/// One credential key a connector's provider defines, and the label the catalog publishes it
/// under.
struct CredentialLabelRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The key that connector defines.
    key: &'static str,
    /// The label the catalog publishes it under.
    display_name: &'static str,
}

/// One row per shape of recorded label: two keys published as the PROVIDER writes them, a key
/// published under a name for what the credential is, the key every connector published by the
/// protocol it speaks is reached with, and a key whose row records no label at all, whose label
/// is composed from the key's own words.
const CREDENTIAL_LABEL_ROWS: &[CredentialLabelRow] = &[
    CredentialLabelRow {
        case: "a key published as its provider writes it",
        connection_type: "FRESHSALES",
        key: "apiKey",
        display_name: "apiKey",
    },
    CredentialLabelRow {
        case: "the second key of that same provider",
        connection_type: "FRESHSALES",
        key: "apiSecretKey",
        display_name: "apiSecretKey",
    },
    CredentialLabelRow {
        case: "a key published under a name for what the credential is",
        connection_type: "SENDGRID",
        key: "apiKey",
        display_name: "API Key",
    },
    CredentialLabelRow {
        case: "a key published under the token its provider issues",
        connection_type: "ASANA",
        key: "patToken",
        display_name: "PAT Token",
    },
    CredentialLabelRow {
        case: "the key a connector published by the protocol it speaks is reached with",
        connection_type: "ATTIO",
        key: "api_key",
        display_name: "api_key",
    },
    CredentialLabelRow {
        case: "a key whose row records no label of its own",
        connection_type: "DYNATRACE",
        key: "apiToken",
        display_name: "Api Token",
    },
];

/// A credential key the connector itself defines is published under the label THAT connector's
/// row records, and a key whose row records none is published under the label composed from the
/// key's own words.
#[tokio::test]
async fn a_credential_key_is_published_under_the_label_its_row_records() {
    let router = emulator();

    for row in CREDENTIAL_LABEL_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let credential =
            &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"][row.key];
        assert_eq!(
            credential.get("Name").and_then(Value::as_str),
            Some(row.key),
            "case {case:?}: {} publishes the key its connector defines, got {}",
            row.connection_type,
            read["AuthenticationConfiguration"]["CustomAuthenticationProperties"]
        );
        assert_eq!(
            credential.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: expected the label {:?}, got {credential}",
            row.display_name
        );
    }
}

/// One admitted authentication mechanism, and the vocabulary the catalog publishes it in.
struct MechanismRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The label the mechanism is published under.
    display_name: &'static str,
    /// What the catalog publishes the mechanism as.
    description: &'static str,
}

/// One row per kind of connector the one mechanism is published for: a product whose
/// provider's own API names the mechanism, and three stores this service reaches with a driver
/// of its own — a document store, a relational engine and the store reached by a JDBC URL the
/// caller writes out. Every one of them publishes the mechanism as the VALUE spells it.
const MECHANISM_ROWS: &[MechanismRow] = &[
    MechanismRow {
        case: "a product whose provider's API names the mechanism itself",
        connection_type: "MIXPANEL",
        display_name: "BASIC",
        description: "BASIC Authentication",
    },
    MechanismRow {
        case: "a document store reached by one URL",
        connection_type: "MONGODB",
        display_name: "BASIC",
        description: "BASIC Authentication",
    },
    MechanismRow {
        case: "a relational engine reached over JDBC",
        connection_type: "DB2",
        display_name: "BASIC",
        description: "BASIC Authentication",
    },
    MechanismRow {
        case: "a store reached by a JDBC URL the caller writes out",
        connection_type: "JDBC",
        display_name: "BASIC",
        description: "BASIC Authentication",
    },
];

/// The label an admitted mechanism is published under and the account the catalog gives it are
/// published TOGETHER: one mechanism is named by the VALUE it is written as, followed by what it
/// is, whichever kind of connector admits it — and a connector whose own row records its
/// provider's account of a mechanism publishes that account instead.
#[tokio::test]
async fn a_mechanism_is_published_in_the_vocabulary_its_row_records() {
    let router = emulator();

    for row in MECHANISM_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["AuthenticationType"];
        let admitted = descriptor["AllowedValues"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let published = admitted
            .iter()
            .find(|value| value["Value"].as_str() == Some("BASIC"))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {} admits an account's own credentials, got {descriptor}",
                    row.connection_type
                )
            });
        assert_eq!(
            published.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: expected the mechanism published as {:?}, got {published}",
            row.display_name
        );
        assert_eq!(
            published.get("Description").and_then(Value::as_str),
            Some(row.description),
            "case {case:?}: expected {:?}, got {published}",
            row.description
        );
    }
}

/// A connector's own row publishes the versions of its provider's API a job may read through,
/// the version a job that states none reads through and the entities that provider publishes —
/// so the entity option is matched against the entities of THAT product, where a connector whose
/// row records none is matched against the form an entity name is written in.
#[tokio::test]
async fn a_connector_publishes_its_own_api_versions_and_entities() {
    let router = emulator();

    let read = describe(&router, "FRESHSALES").await;
    let version = &read["ConnectionOptions"]["API_VERSION"];
    assert_eq!(
        version.get("Required").and_then(Value::as_bool),
        Some(true),
        "case FRESHSALES/API_VERSION: expected the version stated by every job, got {version}"
    );
    assert_eq!(
        version.get("DefaultValue").and_then(Value::as_str),
        Some("v1.0"),
        "case FRESHSALES/API_VERSION: expected the version a job that states none reads \
         through, got {version}"
    );
    assert_eq!(
        string_list(version, "DataOperationScopes"),
        vec!["READ".to_string()],
        "case FRESHSALES/API_VERSION: expected the operations the option applies to, got \
         {version}"
    );
    let admitted: Vec<(String, String)> = version["AllowedValues"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|value| {
            (
                value["Value"].as_str().unwrap_or_default().to_string(),
                value["DisplayName"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    assert_eq!(
        admitted,
        vec![("v1.0".to_string(), "v1.0".to_string())],
        "case FRESHSALES/API_VERSION: expected the versions that provider's API publishes, got \
         {admitted:?}"
    );
    let entity = &read["ConnectionOptions"]["ENTITY_NAME"];
    assert_eq!(
        string_list(&entity["Validations"][0], "Patterns"),
        vec!["^(sales_accounts|contacts)$".to_string()],
        "case FRESHSALES/ENTITY_NAME: expected the entities that provider's API publishes, got \
         {entity}"
    );
    // A connector reached the same way whose row records no entities of its own is matched
    // against the form every entity name is written in, so the row above is that connector's and
    // not every connector's.
    let shared = describe(&router, "PENDO").await;
    let any_entity = &shared["ConnectionOptions"]["ENTITY_NAME"];
    assert_eq!(
        string_list(&any_entity["Validations"][0], "Patterns"),
        vec![r"^[A-Za-z0-9_][A-Za-z0-9_./-]*$".to_string()],
        "case PENDO/ENTITY_NAME: expected the shared entity-name form, got {any_entity}"
    );
}

/// The form the catalog publishes for an endpoint of a provider's authorization server is that
/// provider's own, recorded per connector — and an endpoint whose row records no form publishes
/// none, because a value the service itself supplies leaves the caller nothing to match.
#[tokio::test]
async fn a_published_authorization_endpoint_carries_the_form_its_row_records() {
    let router = emulator();

    let read = describe(&router, "MICROSOFTTEAMS").await;
    let endpoint = &read["AuthenticationConfiguration"]["OAuth2Properties"]["AuthorizationCodeUrl"];
    let form = &endpoint["Validations"][0];
    assert_eq!(
        string_list(form, "Patterns"),
        vec![
            r"^https:\/\/login\.microsoftonline\.com\/([-0-9a-zA-Z]+)\/oauth2\/v2.0\/authorize"
                .to_string()
        ],
        "case MICROSOFTTEAMS/AuthorizationCodeUrl: expected that provider's own form, got \
         {endpoint}"
    );
    assert_eq!(
        form.get("Description").and_then(Value::as_str),
        Some("Entry must be in valid Microsoft Teams Authorization Code URL format."),
        "case MICROSOFTTEAMS/AuthorizationCodeUrl: expected what that form requires of the \
         value, got {form}"
    );
    assert_eq!(
        endpoint.get("Required").and_then(Value::as_bool),
        Some(false),
        "case MICROSOFTTEAMS/AuthorizationCodeUrl: the endpoint is due of the creates stating \
         the grant whose leg sends the user to it and not of every create, got {endpoint}"
    );
    let other = describe(&router, "LINKEDIN").await;
    let records_no_form =
        &other["AuthenticationConfiguration"]["OAuth2Properties"]["AuthorizationCodeUrl"];
    assert_eq!(
        records_no_form["Validations"].as_array().map(Vec::len),
        Some(0),
        "case LINKEDIN/AuthorizationCodeUrl: a row recording no form publishes none, got \
         {records_no_form}"
    );
}

/// One parameter the engine running a federated query hands its connector: the key it is
/// addressed by, the label it is published under, what the value is and the position it is
/// presented at.
struct SpillRow {
    /// The key the environment's own driver takes the value under, which is what the row is
    /// about.
    key: &'static str,
    /// The label the catalog publishes it under.
    display_name: &'static str,
    /// What the catalog publishes the value as.
    description: &'static str,
    /// The position the environment's configuration presents it at.
    order: i64,
}

/// The four parameters of the connector framework's own spill, in the order it presents them.
const SPILL_ROWS: &[SpillRow] = &[
    SpillRow {
        key: "spill_kms_key_id",
        display_name: "KMS Key ID",
        description: "KMS Key ID.",
        order: 1,
    },
    SpillRow {
        key: "disable_spill_encryption",
        display_name: "Disable Spill Encrpyiton",
        description: "Disable spill encryption.",
        order: 2,
    },
    SpillRow {
        key: "spill_bucket",
        display_name: "Spill Bucket",
        description: "Spill bucket.",
        order: 3,
    },
    SpillRow {
        key: "spill_prefix",
        display_name: "Spill Prefix",
        description: "Spill prefix.",
        order: 4,
    },
];

/// The parameters a federated query's own connector is handed are the connector FRAMEWORK's, so
/// every connection type that publishes any of them publishes it the same way — one label, one
/// account, one position and one form each — whichever connector the read answers.
///
/// Walked over EVERY connection type the service serves, so a connector recorded later is held to
/// the same rule without this suite naming it.
#[tokio::test]
async fn every_connector_publishes_the_frameworks_spill_parameters_the_same_way() {
    let router = emulator();

    let mut parameters_read = 0;
    for entry in CONNECTION_TYPE_CATALOG {
        let read = describe(&router, entry.connection_type).await;
        for environment in [
            "AthenaConnectionProperties",
            "PythonConnectionProperties",
            "SparkConnectionProperties",
        ] {
            let Some(published) = read.get(environment) else {
                continue;
            };
            for row in SPILL_ROWS {
                let Some(descriptor) = published.get(row.key) else {
                    continue;
                };
                parameters_read += 1;
                let case = format!("{}/{environment}/{}", entry.connection_type, row.key);
                assert_eq!(
                    descriptor.get("DisplayName").and_then(Value::as_str),
                    Some(row.display_name),
                    "case {case}: expected the label {:?}, got {descriptor}",
                    row.display_name
                );
                assert_eq!(
                    descriptor.get("Description").and_then(Value::as_str),
                    Some(row.description),
                    "case {case}: expected {:?}, got {descriptor}",
                    row.description
                );
                assert_eq!(
                    descriptor.get("Order").and_then(Value::as_i64),
                    Some(row.order),
                    "case {case}: expected position {}, got {descriptor}",
                    row.order
                );
                // Every value of this document is carried as TEXT, the two literals a switch
                // admits included.
                assert_eq!(
                    descriptor.get("DataType").and_then(Value::as_str),
                    Some("STRING"),
                    "case {case}: expected the value carried as text, got {descriptor}"
                );
            }
            if let Some(key) = published.get("spill_kms_key_id") {
                let case = format!("{}/{environment}/spill_kms_key_id", entry.connection_type);
                let form = &key["Validations"][0];
                assert_eq!(
                    form.get("Description").and_then(Value::as_str),
                    Some("Entry must be a valid KMS key ID"),
                    "case {case}: expected what the key's form requires of the value, got {key}"
                );
                assert_eq!(
                    string_list(form, "Patterns"),
                    vec![
                        r"^[a-zA-Z0-9-]*$|^arn:aws[a-z0-9-]*:kms:[a-z0-9-]+:\d{12}:key\/[a-zA-Z0-9-]+$"
                            .to_string()
                    ],
                    "case {case}: expected the form a KMS key is written in, got {key}"
                );
            }
            if let Some(switch) = published.get("disable_spill_encryption") {
                let case = format!(
                    "{}/{environment}/disable_spill_encryption",
                    entry.connection_type
                );
                let settings: Vec<(String, String)> = switch["AllowedValues"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|value| {
                        (
                            value["Value"].as_str().unwrap_or_default().to_string(),
                            value["Description"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect();
                assert_eq!(
                    settings,
                    vec![
                        (
                            "true".to_string(),
                            "If set to 'true', spill encryption is disabled".to_string(),
                        ),
                        (
                            "false".to_string(),
                            "If set to 'false' data spilled to S3 is encrypted with AES GCM"
                                .to_string(),
                        ),
                    ],
                    "case {case}: expected what each setting does to the spilled rows, got \
                     {settings:?}"
                );
            }
        }
    }
    assert!(
        parameters_read > 0,
        "the catalog publishes the framework's spill parameters for at least one connection \
         type, and this walk read none"
    );
}

/// One stored secret, and what the form the catalog publishes for it requires of the value.
struct SecretFormRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// What the published form requires of the value.
    validation: &'static str,
}

/// One row per shape of recorded form: a connector whose row records the form of the secret, and
/// two reached the same way and over JDBC whose rows record none.
const SECRET_FORM_ROWS: &[SecretFormRow] = &[
    SecretFormRow {
        case: "a document store whose row records the form of the secret",
        connection_type: "MONGODB",
        validation: "Entry must be in IAM ARN format",
    },
    SecretFormRow {
        case: "the other document store, whose row records the same form",
        connection_type: "DOCUMENTDB",
        validation: "Entry must be in IAM ARN format",
    },
    SecretFormRow {
        case: "a relational engine whose row records none",
        connection_type: "MYSQL",
        validation: "Entry must be in SecretsManager ARN format",
    },
];

/// What the catalog publishes of the secret a connection's credentials may be held in is
/// recorded per connector, so a row recording the form of that value is published with it and a
/// row recording none is published with the form every such secret carries.
#[tokio::test]
async fn the_form_of_the_stored_secret_is_the_one_the_row_records() {
    let router = emulator();

    for row in SECRET_FORM_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let secret = &read["AuthenticationConfiguration"]["SecretArn"];
        assert_eq!(
            secret["Validations"][0]
                .get("Description")
                .and_then(Value::as_str),
            Some(row.validation),
            "case {case:?}: expected the form stated as {:?}, got {secret}",
            row.validation
        );
    }
}
