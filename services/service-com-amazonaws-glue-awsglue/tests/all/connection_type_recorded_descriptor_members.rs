// SPDX-License-Identifier: CC0-1.0

//! What the catalog records for ONE connector's own key is what a read of that connection type
//! answers for it.
//!
//! The rule under test: every property descriptor `DescribeConnectionType` publishes for a
//! connection type the service ships is that CONNECTOR's own recorded catalog entry for that key
//! — the wording, the label it is published under, the position it is presented at, the values it
//! admits with the one it takes when none is supplied, whether it has to be supplied at all, the
//! data operations it applies to, the form its value must take, the create property its value is
//! read from and whether a later update may still rewrite it — and not a descriptor derived from
//! the way the source is reached. So one key answers differently under two connection types, and
//! a key a row records nothing for still answers what every connector reached the same way
//! publishes.
//!
//! The rows differ along what the rule generalises over: which map of the answer the descriptor
//! lands in (the type's own options, a credential the connector defines the key of, a member of
//! the OAuth2 configuration, one compute environment's own option map, a create property), which
//! of a descriptor's published members the row records (a label, a set of admitted values with a
//! default, the operations it applies to, a position, a value form, the create property it is
//! read from, whether an update rewrites it), and which way the source is reached (a product read
//! over its provider's API, a store read over its own REST API, a table catalog reached through
//! its own token exchange, a warehouse addressed by its driver's own keys, a support platform
//! authorized at its tenant's own endpoints).
//!
//! The members read are the modelled ones and the overlay's additions beside them
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy-model/LOCAL-ADDITIONS.md` for `Property$DisplayName`, `$Order`, `$Validations`,
//! `$Reference` and `$Updatable`).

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

/// The descriptor a read publishes at `path`, walked member by member so a row names the map it
/// lands in rather than the suite hard-coding one.
fn descriptor_at<'a>(read: &'a Value, path: &[&str]) -> &'a Value {
    let mut at = read;
    for member in path {
        at = &at[*member];
    }
    at
}

/// One row of the recorded-descriptor table: the type read, where in the answer the descriptor
/// is published, and the published members the connector's own row records for it. A member the
/// row leaves as `None` is one this rule says nothing about for that key.
struct DescriptorRow {
    /// What the row is a case of, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The members walked to reach the descriptor, the key it is published under last.
    path: &'static [&'static str],
    /// What the catalog publishes the value IS.
    description: Option<&'static str>,
    /// The label it is published under.
    display_name: Option<&'static str>,
    /// Whether a create or a job has to supply the value.
    required: Option<bool>,
    /// The value it takes when none is supplied.
    default_value: Option<&'static str>,
    /// The values it admits, in the order the catalog lists them.
    admits: Option<&'static [&'static str]>,
    /// The data operations it applies to.
    scopes: Option<&'static [&'static str]>,
    /// The position it is presented at within the map it is published in.
    order: Option<i64>,
    /// What the form published for its value requires of the value.
    validation: Option<&'static str>,
    /// The create property its value is read from where the caller states none under this key.
    reference: Option<&'static str>,
    /// The template the value is written into.
    format: Option<&'static str>,
    /// Whether a later update may still rewrite the value.
    updatable: Option<bool>,
}

/// A row recording nothing yet, which every row below states only what its own case is about.
const fn row(
    case: &'static str,
    connection_type: &'static str,
    path: &'static [&'static str],
) -> DescriptorRow {
    DescriptorRow {
        case,
        connection_type,
        path,
        description: None,
        display_name: None,
        required: None,
        default_value: None,
        admits: None,
        scopes: None,
        order: None,
        validation: None,
        reference: None,
        format: None,
        updatable: None,
    }
}

/// The rows, one per kind of published member a connector's own entry records, read across five
/// ways of reaching a source.
const DESCRIPTOR_ROWS: &[DescriptorRow] = &[
    // A credential the connector itself defines the key of: the provider names the value it
    // issues, so the label is what that provider calls it and not the scheme it is presented in.
    DescriptorRow {
        description: Some("Enter your Stripe API key."),
        display_name: Some("API Key"),
        required: Some(true),
        ..row(
            "a credential the payment platform's own API issues",
            "STRIPE",
            &[
                "AuthenticationConfiguration",
                "CustomAuthenticationProperties",
                "bearerToken",
            ],
        )
    },
    DescriptorRow {
        description: Some("Your WooCommerce instance's REST API consumer key."),
        required: Some(true),
        ..row(
            "one half of the key pair a store's own REST API is called with",
            "WOOCOMMERCE",
            &[
                "AuthenticationConfiguration",
                "CustomAuthenticationProperties",
                "consumerKey",
            ],
        )
    },
    DescriptorRow {
        description: Some("Your WooCommerce instance's REST API consumer secret."),
        required: Some(true),
        ..row(
            "the other half of that key pair",
            "WOOCOMMERCE",
            &[
                "AuthenticationConfiguration",
                "CustomAuthenticationProperties",
                "consumerSecret",
            ],
        )
    },
    // An option whose row records the versions of the provider's API it reads through: the
    // values, the default, the requirement and the operations are all that row's.
    DescriptorRow {
        description: Some("Select the Stripe API version."),
        required: Some(true),
        default_value: Some("v1"),
        admits: Some(&["v1"]),
        scopes: Some(&["READ"]),
        ..row(
            "the API version of a product read over its provider's API",
            "STRIPE",
            &["ConnectionOptions", "API_VERSION"],
        )
    },
    DescriptorRow {
        required: Some(true),
        default_value: Some("v3"),
        admits: Some(&["v3"]),
        scopes: Some(&["READ", "WRITE"]),
        ..row(
            "the API version of a store read and written over its own REST API",
            "WOOCOMMERCE",
            &["ConnectionOptions", "API_VERSION"],
        )
    },
    // The entity option, whose prose and operations are the connector's own and whose value is
    // matched against the form such a name is written in — described by naming the product
    // whose entities it has to be one of.
    DescriptorRow {
        description: Some("Select your Stripe entity."),
        required: Some(true),
        scopes: Some(&["READ"]),
        validation: Some("Entity name must be a valid Stripe entity."),
        ..row(
            "the entity of that product a job reads",
            "STRIPE",
            &["ConnectionOptions", "ENTITY_NAME"],
        )
    },
    // A member of the OAuth2 configuration the SERVICE fills in for its own token exchange: a
    // value the caller only reads, carrying the stand-in the catalog records for it, due in the
    // exchange rather than at the create, and not rewritten by a later update.
    DescriptorRow {
        description: Some("Authorization header for Polaris token endpoint"),
        required: Some(false),
        default_value: Some("PLACE_HOLDER_FOR_NOW"),
        updatable: Some(false),
        ..row(
            "the credential header a table catalog's own token exchange is called with",
            "WORKDAYICEBERGRESTCATALOG",
            &[
                "AuthenticationConfiguration",
                "OAuth2Properties",
                "Authorization",
            ],
        )
    },
    DescriptorRow {
        description: Some("Polaris realm header for Polaris token endpoint"),
        default_value: Some("PLACE_HOLDER_FOR_NOW"),
        updatable: Some(false),
        ..row(
            "the realm header that same exchange is addressed in",
            "WORKDAYICEBERGRESTCATALOG",
            &[
                "AuthenticationConfiguration",
                "OAuth2Properties",
                "Polaris-Realm",
            ],
        )
    },
    // The caller's own client secret, published under the label that catalog records for it and
    // at the position it presents the pair of caller-filled credentials at.
    DescriptorRow {
        display_name: Some("User Managed Client Application Client Secret"),
        order: Some(1),
        ..row(
            "the client secret the caller fills in for that same catalog",
            "WORKDAYICEBERGRESTCATALOG",
            &[
                "AuthenticationConfiguration",
                "OAuth2Properties",
                "USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET",
            ],
        )
    },
    // An endpoint whose address is the TENANT's own: the caller picks which of the provider's
    // endpoints the connection is authorized at, and the value is matched against the form that
    // provider writes its own token endpoint in.
    DescriptorRow {
        description: Some("Select a token URL to access Zendesk Production (default option)."),
        required: Some(true),
        validation: Some("entry must be in valid zendesk token url"),
        ..row(
            "the token endpoint of a support platform served on its tenant's own host",
            "ZENDESK",
            &["AuthenticationConfiguration", "OAuth2Properties", "TokenUrl"],
        )
    },
    // One compute environment's own option map: the driver's option for the database a statement
    // runs in is due of every job, presented at the position the catalog records, and read from
    // the create property that names it.
    DescriptorRow {
        display_name: Some("Database"),
        required: Some(true),
        order: Some(3),
        reference: Some("DATABASE"),
        format: Some("{DATABASE}"),
        scopes: Some(&["READ", "WRITE"]),
        ..row(
            "the database option of the warehouse's own Spark driver",
            "SNOWFLAKE",
            &[
                "ComputeEnvironmentConfigurations",
                "SPARK",
                "ConnectionOptions",
                "sfDatabase",
            ],
        )
    },
    DescriptorRow {
        display_name: Some("Schema"),
        required: Some(true),
        order: Some(4),
        reference: Some("SCHEMA"),
        format: Some("{SCHEMA}"),
        scopes: Some(&["READ", "WRITE"]),
        ..row(
            "the schema option of that same driver",
            "SNOWFLAKE",
            &[
                "ComputeEnvironmentConfigurations",
                "SPARK",
                "ConnectionOptions",
                "sfSchema",
            ],
        )
    },
    DescriptorRow {
        display_name: Some("Auto Pushdown"),
        required: Some(true),
        default_value: Some("on"),
        admits: Some(&["on", "off"]),
        order: Some(5),
        scopes: Some(&["READ"]),
        ..row(
            "the pushdown switch of that same driver, named as its own driver writes the states",
            "SNOWFLAKE",
            &[
                "ComputeEnvironmentConfigurations",
                "SPARK",
                "ConnectionOptions",
                "autopushdown",
            ],
        )
    },
    // A create property whose row records that the value is a count rather than a name: how deep
    // the warehouse's own namespace a table is addressed through is one of the warehouse's own
    // properties, published with the connector's prose and documented on its own page.
    DescriptorRow {
        description: Some(
            "Enter the number of levels of the warehouse's own namespace the tables a job reads \
             are addressed through.",
        ),
        required: Some(false),
        ..row(
            "the namespace depth a warehouse publishes its tables through",
            "SNOWFLAKE",
            &["ConnectionProperties", "TABLE_DEPTH"],
        )
    },
    // And the warehouse a statement runs on is a property a create may leave unset, because a
    // job states the warehouse its own statements run on just the same.
    DescriptorRow {
        required: Some(false),
        ..row(
            "the warehouse a statement runs on",
            "SNOWFLAKE",
            &["ConnectionProperties", "WAREHOUSE"],
        )
    },
];

/// Every published member a connector's own entry records is answered for that connector's key,
/// whichever map of the answer the descriptor lands in.
#[tokio::test]
async fn each_published_member_is_answered_from_its_own_connectors_entry() {
    let router = emulator();

    for expected in DESCRIPTOR_ROWS {
        let case = expected.case;
        let read = describe(&router, expected.connection_type).await;
        let descriptor = descriptor_at(&read, expected.path);
        assert!(
            descriptor.is_object(),
            "case {case:?}: {} publishes a descriptor at {:?}, got {descriptor}",
            expected.connection_type,
            expected.path
        );
        if let Some(description) = expected.description {
            assert_eq!(
                descriptor["Description"].as_str(),
                Some(description),
                "case {case:?}: expected the recorded wording {description:?}, got {descriptor}"
            );
        }
        if let Some(display_name) = expected.display_name {
            assert_eq!(
                descriptor["DisplayName"].as_str(),
                Some(display_name),
                "case {case:?}: expected the recorded label {display_name:?}, got {descriptor}"
            );
        }
        if let Some(required) = expected.required {
            assert_eq!(
                descriptor["Required"].as_bool(),
                Some(required),
                "case {case:?}: expected Required {required}, got {descriptor}"
            );
        }
        if let Some(default_value) = expected.default_value {
            assert_eq!(
                descriptor["DefaultValue"].as_str(),
                Some(default_value),
                "case {case:?}: expected the recorded default {default_value:?}, got {descriptor}"
            );
        }
        if let Some(admits) = expected.admits {
            let published: Vec<String> = descriptor["AllowedValues"]
                .as_array()
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|value| value["Value"].as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                published,
                admits
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected the recorded values {admits:?}, got {descriptor}"
            );
        }
        if let Some(scopes) = expected.scopes {
            assert_eq!(
                string_list(descriptor, "DataOperationScopes"),
                scopes
                    .iter()
                    .map(|scope| (*scope).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected the recorded operations {scopes:?}, got {descriptor}"
            );
        }
        if let Some(order) = expected.order {
            assert_eq!(
                descriptor["Order"].as_i64(),
                Some(order),
                "case {case:?}: expected the recorded position {order}, got {descriptor}"
            );
        }
        if let Some(validation) = expected.validation {
            assert_eq!(
                descriptor["Validations"][0]["Description"].as_str(),
                Some(validation),
                "case {case:?}: expected the recorded form {validation:?}, got {descriptor}"
            );
            assert!(
                descriptor["Validations"][0]["Patterns"][0].is_string(),
                "case {case:?}: a published form carries the pattern the value is matched \
                 against, got {descriptor}"
            );
        }
        assert_eq!(
            descriptor["Reference"].as_str(),
            expected.reference,
            "case {case:?}: expected the referenced create property {:?}, got {descriptor}",
            expected.reference
        );
        if let Some(format) = expected.format {
            assert_eq!(
                descriptor["Format"].as_str(),
                Some(format),
                "case {case:?}: expected the recorded template {format:?}, got {descriptor}"
            );
        }
        assert_eq!(
            descriptor["Updatable"].as_bool(),
            expected.updatable,
            "case {case:?}: expected Updatable {:?}, got {descriptor}",
            expected.updatable
        );
    }
}

/// What one connector's row publishes for the shared API-version key, as the suite below reads
/// it back: the connector read, the versions it admits, the one it takes when a job states none,
/// and the data operations the version applies to.
#[derive(Debug)]
struct PublishedApiVersion {
    /// The type read.
    connection_type: &'static str,
    /// The versions the row records.
    admitted: Vec<String>,
    /// The version a job that states none reads through.
    default_value: Option<String>,
    /// The operations the version applies to.
    scopes: Vec<String>,
}

/// One key, three connectors: the version of a provider's API is answered from each connector's
/// own row, so the values admitted, the default and the operations it applies to differ under
/// each of them — which is the same rule the table above reads one row at a time.
#[tokio::test]
async fn one_key_answers_differently_under_each_connectors_row() {
    let router = emulator();

    let mut published: Vec<PublishedApiVersion> = Vec::new();
    for connection_type in ["STRIPE", "WOOCOMMERCE", "ZENDESK"] {
        let read = describe(&router, connection_type).await;
        let descriptor = &read["ConnectionOptions"]["API_VERSION"];
        let admitted: Vec<String> = descriptor["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value["Value"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            !admitted.is_empty(),
            "case {connection_type}: a connector whose row records the versions it reads \
             through publishes them, got {descriptor}"
        );
        assert_eq!(
            descriptor["Required"].as_bool(),
            Some(true),
            "case {connection_type}: a version the row records is due of every job, got \
             {descriptor}"
        );
        published.push(PublishedApiVersion {
            connection_type,
            admitted,
            default_value: descriptor["DefaultValue"].as_str().map(str::to_string),
            scopes: string_list(descriptor, "DataOperationScopes"),
        });
    }
    // The rule is that the answer is the ROW's: each of these three records a different release
    // of its provider's API, and the store's applies to a write as well as a read.
    let defaults: Vec<Option<String>> = published
        .iter()
        .map(|version| version.default_value.clone())
        .collect();
    assert_eq!(
        defaults,
        vec![
            Some("v1".to_string()),
            Some("v3".to_string()),
            Some("v2".to_string())
        ],
        "case the version of each provider's API: each is its own row's, got {published:?}"
    );
    assert_eq!(
        published[1].scopes,
        vec!["READ".to_string(), "WRITE".to_string()],
        "case {}: its version applies to a write as well as a read, got {published:?}",
        published[1].connection_type
    );
    assert_eq!(
        published[0].admitted,
        vec!["v1".to_string()],
        "case {}: it admits the one release its row records, got {published:?}",
        published[0].connection_type
    );
}

/// A driver's own option that stands for a create property names that property, and the property
/// it names is one the same read publishes — so a client holding the option finds the create
/// field that fills it.
#[tokio::test]
async fn a_drivers_option_names_the_create_property_it_is_read_from() {
    let router = emulator();
    let read = describe(&router, "SNOWFLAKE").await;
    let configuration = &read["ComputeEnvironmentConfigurations"]["SPARK"];

    for option in ["sfDatabase", "sfSchema"] {
        let descriptor = &configuration["ConnectionOptions"][option];
        let referenced = descriptor["Reference"].as_str().unwrap_or_default();
        assert!(
            !referenced.is_empty(),
            "case {option}: the option names the create property it is read from, got \
             {descriptor}"
        );
        assert_eq!(
            read["ConnectionProperties"][referenced]["Name"].as_str(),
            Some(referenced),
            "case {option}: the create property it names is published by the same read, got {}",
            read["ConnectionProperties"]
        );
        // And the driver addresses that same create property under this option's own key, which
        // is what the environment's override map reports.
        assert_eq!(
            configuration["ConnectionPropertyNameOverrides"][option].as_str(),
            Some(referenced),
            "case {option}: the driver is handed {referenced} under {option}, got {}",
            configuration["ConnectionPropertyNameOverrides"]
        );
    }
}
