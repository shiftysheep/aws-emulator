// SPDX-License-Identifier: CC0-1.0

//! What a connector publishes when its DRIVER names the connection's properties and options
//! itself, what the type of a published value is, and when the secret a connection's
//! credentials are held in is due of every create.
//!
//! The rules under test, all three of them rules about the catalog a `DescribeConnectionType`
//! is a read of:
//!
//! 1. The type of a published value is the type that value is CARRIED as, and a value of this
//!    document is carried as text — a create and a job state their values in a map of strings —
//!    so a descriptor that admits the two boolean literals publishes those literals as the text
//!    it admits and the text type beside them, exactly as one admitting values of any other kind
//!    does. The exception is a value the catalog records a type of its OWN for, recorded per
//!    property as everything else of a descriptor is: the choice between the two client
//!    applications an OAuth2 connection is authorized through, which is published as the
//!    two-state value it is.
//! 2. A compute environment reaches a source through the driver that environment loads for it,
//!    and a driver names its own settings: the keys it takes the connection's properties under
//!    and the keys it takes the type's options under are published per connector and per
//!    environment, keyed in the answer by the DRIVER's own key and naming the key a create or a
//!    job states the value under.
//! 3. Whether a create of a connection MUST name the Secrets Manager secret its credentials
//!    are held in is published PER CONNECTOR, like everything else of that connector's catalog
//!    row: it follows neither the authentication types the type admits nor the way its source
//!    is reached, so two connectors reached with credentials their own connectors define the
//!    keys of are answered with whatever each of their rows records — and wherever the secret
//!    is published at all, it is published with the form a Secrets Manager ARN is written in.
//!
//! Each suite is a TABLE whose rows differ along what its rule generalises over: which part of
//! the document the descriptor lands in (a create property, a script option, a credential, an
//! environment's own property map), which way the source is reached (a warehouse addressed by
//! its driver's own keys, an engine reached through this service's JDBC driver, a SaaS source
//! reached over its vendor's API), which credentials the type admits and how many of them.
//!
//! The members read (`Property$DataType`, `$Required`, `$DefaultValue`, `$Validations`,
//! `ComputeEnvironmentConfiguration$ConnectionPropertyNameOverrides`,
//! `$ConnectionOptionNameOverrides`, `$ConnectionOptions`, `AuthConfiguration$SecretArn`) are
//! the modelled ones and the overlay's additions beside them
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy-model/LOCAL-ADDITIONS.md` for the overlay).

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::types::CONNECTION_TYPE_VALUES;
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

/// The maps of one answer a published property descriptor lands in, each with the member it is
/// reported under.
fn descriptor_maps(read: &Value) -> Vec<(String, Value)> {
    let authentication = &read["AuthenticationConfiguration"];
    let mut maps: Vec<(String, Value)> = [
        "ConnectionProperties",
        "ConnectionOptions",
        "PhysicalConnectionRequirements",
        "AthenaConnectionProperties",
        "PythonConnectionProperties",
        "SparkConnectionProperties",
    ]
    .iter()
    .map(|member| ((*member).to_string(), read[*member].clone()))
    .chain(
        [
            "OAuth2Properties",
            "BasicAuthenticationProperties",
            "CustomAuthenticationProperties",
        ]
        .iter()
        .map(|member| ((*member).to_string(), authentication[*member].clone())),
    )
    .collect();
    let environments: Vec<(&String, &Value)> = read["ComputeEnvironmentConfigurations"]
        .as_object()
        .map(|map| map.iter().collect())
        .unwrap_or_default();
    for (environment, configuration) in environments {
        maps.push((
            format!("ComputeEnvironmentConfigurations.{environment}.ConnectionOptions"),
            configuration["ConnectionOptions"].clone(),
        ));
    }
    maps
}

/// The one member the catalog records a value type of its own for: the choice between the
/// client application this service registered with the provider and the caller's own, which a
/// create states as one of two states rather than as text.
const CLIENT_APPLICATION_CHOICE: &str = "UseAWSManagedClientApplication";

/// Rule 1, over the WHOLE catalog: every descriptor a read of any connection type publishes —
/// in any map of the answer, whichever values it admits — carries the text type, because that
/// is the type the value is carried as; the one member the catalog records a two-state value
/// for carries that type instead.
#[tokio::test]
async fn every_published_value_is_carried_as_text() {
    let router = emulator();

    // The descriptors that admit the two boolean literals are the ones the rule is about, so
    // the run is only meaningful if the catalog publishes some — and so is the exception, so
    // the member recording its own type has to be published too.
    let mut boolean_valued = 0_usize;
    let mut two_state_valued = 0_usize;
    for connection_type in CONNECTION_TYPE_VALUES {
        let read = describe(&router, connection_type).await;
        // The authentication type's own descriptor, which sits beside the maps rather than in
        // one of them.
        let authentication_type = &read["AuthenticationConfiguration"]["AuthenticationType"];
        if authentication_type.is_object() {
            assert_eq!(
                authentication_type["DataType"].as_str(),
                Some("STRING"),
                "case {connection_type}/AuthenticationType: every published value is carried as \
                 text, got {authentication_type}"
            );
        }
        for (member, map) in descriptor_maps(&read) {
            for (key, descriptor) in map
                .as_object()
                .map(|map| map.iter().collect())
                .unwrap_or(Vec::<(&String, &Value)>::new())
            {
                let case = format!("{connection_type}/{member}/{key}");
                let Some(descriptor) = descriptor.as_object() else {
                    continue;
                };
                let descriptor = Value::Object(descriptor.clone());
                let admitted: Vec<String> = descriptor["AllowedValues"]
                    .as_array()
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(|value| value["Value"].as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                if admitted == vec!["true".to_string(), "false".to_string()] {
                    boolean_valued += 1;
                }
                let carried = match key.as_str() {
                    CLIENT_APPLICATION_CHOICE => {
                        two_state_valued += 1;
                        "BOOLEAN"
                    }
                    _ => "STRING",
                };
                assert_eq!(
                    descriptor["DataType"].as_str(),
                    Some(carried),
                    "case {case:?}: expected the type the value is carried as, got {descriptor}"
                );
            }
        }
    }
    assert!(
        boolean_valued > 0,
        "the catalog must publish descriptors admitting the two boolean literals for this rule \
         to be about anything, got {boolean_valued}"
    );
    assert!(
        two_state_valued > 0,
        "the catalog must publish the member it records a two-state value for, got \
         {two_state_valued}"
    );
}

/// One row of the driver-keyed table: the connector read, the environment its driver is loaded
/// in, the keys that driver takes the connection's properties under, the keys it takes the
/// type's options under, and the options it takes beside the ones the type publishes for every
/// environment.
struct DriverRow {
    /// What the row is a case of.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The environment whose configuration is read.
    environment: &'static str,
    /// The driver's own key for a create property, and the property it stands for.
    property_keys: &'static [(&'static str, &'static str)],
    /// The driver's own key for one of the type's options, and the option it stands for.
    option_keys: &'static [(&'static str, &'static str)],
    /// The options the driver takes of its own.
    own_options: &'static [&'static str],
}

/// One row per way a driver names what it is handed: a warehouse whose connector addresses the
/// account, the database, the schema and the warehouse by its own keys and renames one of the
/// type's options too; an engine this service reaches through its own JDBC driver, which
/// renames properties and no option; and a document store, whose driver takes the one
/// connection string it connects with.
const DRIVER_ROWS: &[DriverRow] = &[
    DriverRow {
        case: "a warehouse addressed by its connector's own keys",
        connection_type: "SNOWFLAKE",
        environment: "SPARK",
        property_keys: &[
            ("sfUrl", "HOST"),
            ("sfDatabase", "DATABASE"),
            ("sfSchema", "SCHEMA"),
            ("sfWarehouse", "WAREHOUSE"),
        ],
        option_keys: &[("sfTimezone", "TIMEZONE")],
        own_options: &["sfDatabase", "sfSchema", "autopushdown"],
    },
    DriverRow {
        case: "an engine reached through this service's own JDBC driver",
        connection_type: "MYSQL",
        environment: "SPARK",
        property_keys: &[
            ("JDBC_CONNECTION_URL", "HOST"),
            ("JDBC_ENFORCE_SSL", "ENFORCE_SSL"),
        ],
        option_keys: &[],
        own_options: &[],
    },
    DriverRow {
        case: "a document store reached by the one connection string its driver connects with",
        connection_type: "MONGODB",
        environment: "SPARK",
        property_keys: &[("connection.uri", "CONNECTION_URL")],
        option_keys: &[],
        own_options: &[],
    },
];

/// Rule 2: each environment's configuration reports the keys THAT driver takes the connection's
/// properties and the type's options under, keyed by the driver's own key, and the options the
/// driver takes of its own beside the ones the type publishes for every environment.
#[tokio::test]
async fn a_driver_is_handed_each_value_under_the_key_it_names() {
    let router = emulator();

    for row in DRIVER_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let configuration = &read["ComputeEnvironmentConfigurations"][row.environment];
        for (key, property) in row.property_keys {
            assert_eq!(
                configuration["ConnectionPropertyNameOverrides"][*key].as_str(),
                Some(*property),
                "case {case:?}: the {} driver takes {property} under {key}, got {}",
                row.environment,
                configuration["ConnectionPropertyNameOverrides"]
            );
        }
        for (key, option) in row.option_keys {
            assert_eq!(
                configuration["ConnectionOptionNameOverrides"][*key].as_str(),
                Some(*option),
                "case {case:?}: the {} driver takes the {option} option under {key}, got {}",
                row.environment,
                configuration["ConnectionOptionNameOverrides"]
            );
        }
        // A driver that renames no option reports an empty map rather than a key of its own,
        // which is what "nothing is renamed here" says.
        if row.option_keys.is_empty() {
            assert_eq!(
                configuration["ConnectionOptionNameOverrides"]
                    .as_object()
                    .map(serde_json::Map::len),
                Some(0),
                "case {case:?}: a driver that renames no option renames none, got {}",
                configuration["ConnectionOptionNameOverrides"]
            );
        }
        for option in row.own_options {
            let descriptor = &configuration["ConnectionOptions"][*option];
            assert_eq!(
                descriptor["Name"].as_str(),
                Some(*option),
                "case {case:?}: the {} driver takes the {option} option, got {}",
                row.environment,
                configuration["ConnectionOptions"]
            );
        }
    }
}

/// Rule 2, read the other way round: the warehouse addressed by its connector's own keys
/// publishes the create properties those keys stand for, and the federated catalog of the same
/// warehouse is configured with the location a queried result set is exported to.
#[tokio::test]
async fn the_driver_keyed_warehouse_publishes_what_its_keys_stand_for() {
    let router = emulator();
    let read = describe(&router, "SNOWFLAKE").await;

    for (property, required) in [
        ("WAREHOUSE", false),
        ("SCHEMA", false),
        ("TABLE_DEPTH", false),
    ] {
        let descriptor = &read["ConnectionProperties"][property];
        assert_eq!(
            descriptor["Name"].as_str(),
            Some(property),
            "case {property}: the warehouse publishes the property its driver's key stands for, \
             got {}",
            read["ConnectionProperties"]
        );
        assert_eq!(
            descriptor["Required"].as_bool(),
            Some(required),
            "case {property}: expected Required {required}, got {descriptor}"
        );
    }
    // The time zone is a value a JOB states, so it is published as an option of the type and
    // not as a property of the connection.
    assert_eq!(
        read["ConnectionOptions"]["TIMEZONE"]["Name"].as_str(),
        Some("TIMEZONE"),
        "case the time zone of a transfer: it is one of the type's options, got {}",
        read["ConnectionOptions"]
    );
    // And a federated catalog queries the warehouse by exporting a result set, which is what
    // that environment's own property map is configured with.
    assert!(
        string_list(&read["Capabilities"], "SupportedComputeEnvironments")
            .iter()
            .any(|environment| environment == "ATHENA"),
        "case the federated catalog of the warehouse: it is published as queryable from one, \
         got {}",
        read["Capabilities"]
    );
    assert_eq!(
        read["AthenaConnectionProperties"]["export_bucket"]["Name"].as_str(),
        Some("export_bucket"),
        "case the federated catalog of the warehouse: it is handed the export location, got {}",
        read["AthenaConnectionProperties"]
    );
    // Its own authorization names the warehouse USER a statement runs as and the key pair that
    // user authenticates with, beside the credentials of the provider's authorization server —
    // the two the caller fills in, at the positions the catalog presents them at.
    let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
    for (key, property_type, required) in [
        ("USERNAME", "USER_INPUT", true),
        ("PRIVATE_KEY_PEM", "SECRET", false),
    ] {
        let descriptor = &oauth2[key];
        assert_eq!(
            descriptor["PropertyType"].as_str(),
            Some(property_type),
            "case {key}: expected the warehouse to publish it as {property_type}, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor["Required"].as_bool(),
            Some(required),
            "case {key}: expected Required {required}, got {descriptor}"
        );
    }
    // The two credentials the CALLER fills in are each published at a position of its own, so a
    // client renders them as an ordered pair rather than in whatever order a map iterates. The
    // positions themselves are this connector's own catalog data, so what the rule fixes is
    // that each carries one and that they differ.
    let positions: Vec<i64> = [
        "USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET",
        "REFRESH_TOKEN",
    ]
    .iter()
    .map(|key| {
        oauth2[*key]["Order"].as_i64().unwrap_or_else(|| {
            panic!(
                "case {key}: a credential the caller fills in is presented at a position, got {}",
                oauth2[*key]
            )
        })
    })
    .collect();
    assert_ne!(
        positions[0], positions[1],
        "case the credentials of the warehouse's own authorization: the pair is presented at two \
         positions, got {positions:?}"
    );
}

/// One row of the stored-credential table: a type, the credentials it admits, and whether the
/// secret that holds them is due of every create of it.
struct StoredCredentialRow {
    /// What the row is a case of.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// Whether the secret is due of every create.
    required: bool,
}

/// One row per kind of credential a connection may carry: four types reached with credentials
/// the connector itself defines the keys of — two whose rows record that a create names the
/// secret, and two whose rows do not, so the requirement is read as the connector's own data
/// and not as a consequence of how it authenticates — beside types that admit an authorization
/// server's token, an account's own credentials, both, or an account of the engine's own.
const STORED_CREDENTIAL_ROWS: &[StoredCredentialRow] = &[
    StoredCredentialRow {
        case: "a product whose row records that a create names the secret",
        connection_type: "STRIPE",
        required: true,
    },
    StoredCredentialRow {
        case: "a store reached with the key pair of its own REST API",
        connection_type: "WOOCOMMERCE",
        required: false,
    },
    StoredCredentialRow {
        case: "a product whose row records that a create names the secret for its own credentials",
        connection_type: "DATADOG",
        required: true,
    },
    StoredCredentialRow {
        case: "a product reached with the personal access token its own connector defines the \
               key of",
        connection_type: "ASANA",
        required: false,
    },
    StoredCredentialRow {
        case: "a product reached through its vendor's authorization server",
        connection_type: "SALESFORCE",
        required: false,
    },
    StoredCredentialRow {
        case: "a product reached with an account's own credentials",
        connection_type: "MIXPANEL",
        required: false,
    },
    StoredCredentialRow {
        case: "a product reached either way",
        connection_type: "SERVICENOW",
        required: false,
    },
    StoredCredentialRow {
        case: "an engine reached with an account of its own",
        connection_type: "MYSQL",
        required: false,
    },
];

/// Rule 3: the secret is due of every create of a connector whose own catalog row records it
/// and of no other, whichever credentials the type admits — and wherever it is published it is
/// published with the form an ARN of this cloud is written in.
#[tokio::test]
async fn the_secret_is_due_of_every_create_of_the_connector_whose_row_records_it() {
    let router = emulator();

    for row in STORED_CREDENTIAL_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let secret = &read["AuthenticationConfiguration"]["SecretArn"];
        assert_eq!(
            secret["Required"].as_bool(),
            Some(row.required),
            "case {case:?}: expected the secret of {} to be due of every create: {}, got \
             {secret}",
            row.connection_type,
            row.required
        );
        assert_eq!(
            secret["Validations"][0]["Description"].as_str(),
            Some("Entry must be in SecretsManager ARN format"),
            "case {case:?}: the secret states the form of a secret's own ARN, got {secret}"
        );
    }

    // A type reached with credentials the connector defines publishes the KEYS of that
    // credential map beside the secret, because those keys are what a create states its
    // credentials under.
    for (connection_type, keys) in [
        ("STRIPE", &["bearerToken"][..]),
        ("WOOCOMMERCE", &["consumerKey", "consumerSecret"][..]),
    ] {
        let read = describe(&router, connection_type).await;
        let credentials = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"];
        for key in keys {
            assert_eq!(
                credentials[*key]["PropertyType"].as_str(),
                Some("SECRET"),
                "case {connection_type}: {key} is published as a credential, got {credentials}"
            );
        }
    }
}

/// One row of the token-endpoint table: a connector, the address its provider issues tokens at
/// where the catalog publishes one for the connection to default to, and a part the published
/// form of that address requires of the value.
struct TokenEndpointRow {
    /// What the row is a case of.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The address the catalog publishes as the value the create takes when it states none —
    /// with the tenant's own part of it left as the key the create fills in, where the provider
    /// runs one endpoint per tenant — or `None` where the catalog publishes no address at all.
    default_value: Option<&'static str>,
    /// Text the published form of the address requires, which is what makes the form the
    /// PROVIDER's own endpoint rather than an address in general.
    required_text: &'static str,
}

/// One row per shape of a provider's token endpoint: one address for every realm of the
/// product, one per tenant of it, one per workspace, and one per subscription — so the rule is
/// read across connectors whose endpoints differ in what part of the address the caller fills
/// in.
const TOKEN_ENDPOINT_ROWS: &[TokenEndpointRow] = &[
    TokenEndpointRow {
        case: "one endpoint for every realm of the product",
        connection_type: "SALESFORCECOMMERCECLOUD",
        default_value: Some("https://account.demandware.com/dwsso/oauth2/access_token"),
        required_text: "demandware",
    },
    TokenEndpointRow {
        case: "one endpoint per tenant of the product",
        connection_type: "SALESFORCEMARKETINGCLOUD",
        default_value: Some("https://{SUBDOMAIN}.auth.marketingcloudapis.com/v2/token"),
        required_text: "marketingcloudapis",
    },
    TokenEndpointRow {
        case: "one endpoint per workspace",
        connection_type: "DATABRICKS",
        default_value: None,
        required_text: "databricks",
    },
    TokenEndpointRow {
        case: "one endpoint per subscription",
        connection_type: "MARKETO",
        default_value: Some("https://{MUNCHKIN_ID}.mktorest.com/identity/oauth/token"),
        required_text: "mktorest",
    },
];

/// A token endpoint the CALLER writes is published required, stated when the connection is
/// created, and matched against the form that provider's own endpoint is written in — with the
/// address itself published as the value a create that writes none takes, where the catalog
/// publishes one address for the whole product.
#[tokio::test]
async fn a_caller_written_token_endpoint_publishes_the_form_that_provider_writes_it_in() {
    let router = emulator();

    for row in TOKEN_ENDPOINT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["OAuth2Properties"]["TokenUrl"];
        assert_eq!(
            string_list(descriptor, "PropertyTypes"),
            vec!["USER_INPUT".to_string()],
            "case {case:?}: an endpoint the caller writes is published as the caller's, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor["Required"].as_bool(),
            Some(true),
            "case {case:?}: no token can be obtained without the endpoint, got {descriptor}"
        );
        assert_eq!(
            descriptor["Phase"].as_str(),
            Some("CONNECTION_CREATION"),
            "case {case:?}: the connection carries the endpoint from its creation, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor["DefaultValue"].as_str(),
            row.default_value,
            "case {case:?}: expected the published address {:?}, got {descriptor}",
            row.default_value
        );
        let pattern = descriptor["Validations"][0]["Patterns"][0]
            .as_str()
            .unwrap_or_default();
        assert!(
            pattern.contains(row.required_text),
            "case {case:?}: the published form is that provider's own endpoint, so it requires \
             {:?}, got {descriptor}",
            row.required_text
        );
    }
}
