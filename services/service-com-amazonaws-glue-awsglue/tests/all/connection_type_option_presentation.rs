// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW a `DescribeConnectionType` presents the options and the labels of
//! one connection type, and for what the key-value store's own connector publishes.
//!
//! The rules under test:
//!
//! * a COMPUTE ENVIRONMENT's configuration presents every option its own DRIVER takes at a
//!   position, the first of them at `1`, while an option addressed by a key of the vocabulary a
//!   create states a connection's own properties in is a setting of the connection itself and is
//!   presented at no position — and the options map a job writes into is addressed by key alone
//!   and presents nothing at all;
//! * a property is LABELLED with the words of its own key, each rendered as a word of a
//!   sentence, and a word the key spells as one of this surface's abbreviations is rendered in
//!   that abbreviation's capitals — which a key spelling the word in lower case throughout does
//!   not do;
//! * the type published for a value is the type of the VALUE, so a descriptor admitting the two
//!   boolean literals and nothing else publishes a boolean;
//! * a store queried through a FEDERATED CATALOG publishes that environment beside the Spark
//!   runtime, and what that environment is configured with is the spill a federated query is
//!   written to.
//!
//! The rows differ along what the rules generalise over: which connector is read (a document
//! store, a relational engine, a SaaS source, an Amazon Web Services service client, a VPC path
//! that takes no option at all), which map of the answer the descriptor lives in (the create
//! properties, the script options, a compute environment's configuration, the credential map,
//! the OAuth2 configuration), and how the key is spelled (camel-cased, upper-cased, dotted,
//! spelling an abbreviation in capitals and in lower case).
//!
//! The members read (`ConnectionOptions`, `ComputeEnvironmentConfigurations`,
//! `AthenaConnectionProperties`, `Capabilities`, `AuthenticationConfiguration`) and the
//! per-property fields (`Order`, `DisplayName`, `DataType`, `Required`, `DefaultValue`,
//! `AllowedValues`, `DataOperationScopes`, `Validations`) are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,ComputeEnvironmentConfiguration")`).

use std::collections::{BTreeMap, BTreeSet};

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

/// The descriptors of one map member of a read, keyed by the key each is addressed under.
fn descriptors(map: &Value) -> BTreeMap<String, Value> {
    map.as_object()
        .map(|map| {
            map.iter()
                .map(|(key, descriptor)| (key.clone(), descriptor.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The same descriptor without the position it is presented at, beside that position: what the
/// two option maps of a read are compared by, since the position is the one thing a compute
/// environment's configuration adds.
fn without_position(descriptor: &Value) -> (Value, Option<i64>) {
    let mut stripped = descriptor.clone();
    let order = stripped
        .as_object_mut()
        .and_then(|descriptor| descriptor.remove("Order"))
        .and_then(|order| order.as_i64());
    (stripped, order)
}

/// Whether `key` is a key the compute environment's own DRIVER names rather than one of the
/// vocabulary a create states a connection's own properties in, which is written in upper case
/// with underscores between its words
/// (`smithy_query(query="shape", shape="ConnectionPropertyKey")`).
///
/// Stated once for the whole test target: the suite that reads one connector's own catalog
/// asks the same question of the options it reads
/// ([`crate::connection_type_connector_catalog`]).
pub(crate) fn the_drivers_own_key(key: &str) -> bool {
    !key.chars().all(|character| {
        character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_'
    })
}

/// The connection types the presentation rule is checked on: one per kind of connector, from a
/// store whose driver takes several options to a VPC path that takes none.
const PRESENTED_TYPES: &[&str] = &[
    "MONGODB",
    "MYSQL",
    "SALESFORCE",
    "DYNAMODB",
    "VERTICA",
    "NETWORK",
];

/// A compute environment's configuration presents every option its own DRIVER takes at a
/// POSITION, the first at `1` and each exactly once, presents the connection's own settings at
/// none, and carries the very descriptors the read publishes — the options map a job writes
/// into carrying no position at all.
#[tokio::test]
async fn every_option_a_compute_environments_driver_takes_is_presented_at_a_position() {
    let router = emulator();

    for connection_type in PRESENTED_TYPES {
        let case = *connection_type;
        let read = describe(&router, connection_type).await;
        let script_options = descriptors(&read["ConnectionOptions"]);
        for (key, descriptor) in &script_options {
            assert!(
                descriptor.get("Order").is_none(),
                "case {case}/{key}: the options map a job writes is addressed by key and \
                 presents nothing, got {descriptor}"
            );
        }

        for environment in string_list(&read["Capabilities"], "SupportedComputeEnvironments") {
            let configured = descriptors(
                &read["ComputeEnvironmentConfigurations"][&environment]["ConnectionOptions"],
            );
            let mut positions: BTreeSet<i64> = BTreeSet::new();
            let mut presented = 0;
            for (key, descriptor) in &configured {
                let (stripped, order) = without_position(descriptor);
                if let Some(published) = script_options.get(key) {
                    assert_eq!(
                        &stripped, published,
                        "case {case}/{environment}/{key}: the configuration carries the option \
                         the read publishes, which differs only in its position, got {descriptor}"
                    );
                }
                if !the_drivers_own_key(key) {
                    assert_eq!(
                        order, None,
                        "case {case}/{environment}/{key}: a setting of the connection itself is \
                         presented at no position of one environment's own, got {descriptor}"
                    );
                    continue;
                }
                presented += 1;
                let order = order.unwrap_or_else(|| {
                    panic!(
                        "case {case}/{environment}/{key}: an option the driver takes is presented \
                         at a position, got {descriptor}"
                    )
                });
                assert!(
                    positions.insert(order),
                    "case {case}/{environment}/{key}: two options cannot be presented at the \
                     position {order}, got {configured:?}"
                );
            }
            let expected: BTreeSet<i64> = (1..=i64::from(presented)).collect();
            assert_eq!(
                positions, expected,
                "case {case}/{environment}: the options its driver takes are presented at the \
                 positions the catalog lists them at, got {positions:?}"
            );
        }
    }
}

/// One row of the label table: where a descriptor lives, the key it is addressed by, and the
/// label the catalog publishes for that key.
struct LabelRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The map the descriptor lives in, under `AuthenticationConfiguration` where
    /// `authentication` says so.
    member: &'static str,
    /// Whether that map is a member of the authentication configuration rather than of the
    /// answer itself.
    authentication: bool,
    /// The key the descriptor is addressed by.
    key: &'static str,
    /// The label the catalog publishes.
    display_name: &'static str,
}

/// One row per way a key spells its words: a credential key that camel-cases a word in lower
/// case, a second one spelled the same way, the same credential spelled in capitals, a
/// camel-cased key ending in an abbreviation, a single upper-case word, a lower-case option
/// key, two dotted option keys, an option whose first word is an abbreviation, and a
/// snake-cased key spelling its abbreviations in lower case.
const LABEL_ROWS: &[LabelRow] = &[
    LabelRow {
        case: "a credential key that spells a word in lower case",
        connection_type: "DYNATRACE",
        member: "CustomAuthenticationProperties",
        authentication: true,
        key: "apiToken",
        display_name: "Api Token",
    },
    LabelRow {
        case: "a second credential key spelled the same way",
        connection_type: "FRESHSALES",
        member: "CustomAuthenticationProperties",
        authentication: true,
        key: "apiKey",
        display_name: "Api Key",
    },
    LabelRow {
        case: "the same credential with its abbreviation spelled in capitals",
        connection_type: "DATADOG",
        member: "CustomAuthenticationProperties",
        authentication: true,
        key: "API_KEY",
        display_name: "API Key",
    },
    LabelRow {
        case: "a camel-cased key ending in an abbreviation",
        connection_type: "SALESFORCE",
        member: "OAuth2Properties",
        authentication: true,
        key: "AuthorizationCodeUrl",
        display_name: "Authorization Code URL",
    },
    LabelRow {
        case: "a create property written as one upper-case word",
        connection_type: "MYSQL",
        member: "ConnectionProperties",
        authentication: false,
        key: "HOST",
        display_name: "Host",
    },
    LabelRow {
        case: "a script option written as one lower-case word",
        connection_type: "MONGODB",
        member: "ConnectionOptions",
        authentication: false,
        key: "collection",
        display_name: "Collection",
    },
    LabelRow {
        case: "a dotted script option of a document store's driver",
        connection_type: "MONGODB",
        member: "ConnectionOptions",
        authentication: false,
        key: "partitionerOptions.partitionKey",
        display_name: "Partitioner Options Partition Key",
    },
    LabelRow {
        case: "a dotted script option of an Amazon Web Services service client",
        connection_type: "DYNAMODB",
        member: "ConnectionOptions",
        authentication: false,
        key: "dynamodb.input.tableName",
        display_name: "Dynamodb Input Table Name",
    },
    LabelRow {
        case: "an option whose first word is spelled as an abbreviation",
        connection_type: "DATADOG",
        member: "ConnectionOptions",
        authentication: false,
        key: "API_VERSION",
        display_name: "API Version",
    },
    LabelRow {
        case: "a snake-cased property spelling two abbreviations in lower case",
        connection_type: "HBASE",
        member: "AthenaConnectionProperties",
        authentication: false,
        key: "hbase_rpc_protection",
        display_name: "Hbase Rpc Protection",
    },
];

/// A property the catalog publishes no label of its own for is LABELLED with the words of its
/// key, each rendered as a word of a sentence — and a word the key spells as an abbreviation of
/// this surface is rendered in that abbreviation's own capitals.
#[tokio::test]
async fn a_published_label_renders_every_word_of_the_key() {
    let router = emulator();

    for row in LABEL_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let map = if row.authentication {
            &read["AuthenticationConfiguration"][row.member]
        } else {
            &read[row.member]
        };
        let descriptor = &map[row.key];
        assert_eq!(
            descriptor.get("Name").and_then(Value::as_str),
            Some(row.key),
            "case {case:?}: {} must publish {}, got {map}",
            row.connection_type,
            row.key
        );
        assert_eq!(
            descriptor.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: expected the label {:?}, got {descriptor}",
            row.display_name
        );
    }
}

/// One row of the transfer-option table: an option the key-value store's own connector takes,
/// and everything the catalog publishes about it.
struct TransferOptionRow {
    /// The option read, which is also what the row is about.
    option: &'static str,
    /// The position the Spark runtime's configuration presents it at.
    position: i64,
    /// Whether a job must state it.
    required: bool,
    /// The value it takes when a job states none.
    default_value: Option<&'static str>,
    /// The data operations it applies to.
    scopes: &'static [&'static str],
    /// The type of its value.
    data_type: &'static str,
    /// The values it admits, or the empty list for one admitting any value.
    admitted: &'static [&'static str],
}

/// One row per option the store's connector documents, in the order its documentation lists
/// them: the table a read reads, the capacity that read consumes, how it is split and the frame
/// it is loaded into, then the table a write writes and the capacity it consumes.
const TRANSFER_OPTION_ROWS: &[TransferOptionRow] = &[
    TransferOptionRow {
        option: "dynamodb.input.tableName",
        position: 1,
        required: true,
        default_value: None,
        scopes: &["READ"],
        data_type: "STRING",
        admitted: &[],
    },
    TransferOptionRow {
        option: "dynamodb.throughput.read.percent",
        position: 2,
        required: false,
        default_value: Some("0.5"),
        scopes: &["READ"],
        data_type: "STRING",
        admitted: &[],
    },
    TransferOptionRow {
        option: "dynamodb.splits",
        position: 3,
        required: false,
        default_value: Some("1"),
        scopes: &["READ"],
        data_type: "STRING",
        admitted: &[],
    },
    TransferOptionRow {
        option: "dynamodb.use.dataframe",
        position: 4,
        required: false,
        default_value: Some("false"),
        scopes: &["READ", "WRITE"],
        data_type: "STRING",
        admitted: &["true", "false"],
    },
    TransferOptionRow {
        option: "dynamodb.output.tableName",
        position: 5,
        required: true,
        default_value: None,
        scopes: &["WRITE"],
        data_type: "STRING",
        admitted: &[],
    },
    TransferOptionRow {
        option: "dynamodb.throughput.write.percent",
        position: 6,
        required: false,
        default_value: Some("0.5"),
        scopes: &["WRITE"],
        data_type: "STRING",
        admitted: &[],
    },
];

/// The key-value store's connector publishes the transfer options it documents: the table each
/// side of a transfer names and has to name, the defaults the connector applies when a job
/// states none, the operation each option belongs to, and the text type every one of them
/// carries its value as, the one admitting the two literals included.
#[tokio::test]
async fn the_key_value_store_publishes_the_transfer_options_its_connector_documents() {
    let router = emulator();
    let read = describe(&router, "DYNAMODB").await;

    for row in TRANSFER_OPTION_ROWS {
        let case = row.option;
        let descriptor = &read["ConnectionOptions"][row.option];
        assert_eq!(
            descriptor.get("Name").and_then(Value::as_str),
            Some(row.option),
            "case {case}: the store publishes the option, got {}",
            read["ConnectionOptions"]
        );
        assert_eq!(
            descriptor.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case}: expected Required {}, got {descriptor}",
            row.required
        );
        assert_eq!(
            descriptor.get("DefaultValue").and_then(Value::as_str),
            row.default_value,
            "case {case}: expected the default {:?}, got {descriptor}",
            row.default_value
        );
        assert_eq!(
            string_list(descriptor, "DataOperationScopes"),
            row.scopes
                .iter()
                .map(|scope| (*scope).to_string())
                .collect::<Vec<String>>(),
            "case {case}: expected the operations {:?}, got {descriptor}",
            row.scopes
        );
        assert_eq!(
            descriptor.get("DataType").and_then(Value::as_str),
            Some(row.data_type),
            "case {case}: expected the type {}, got {descriptor}",
            row.data_type
        );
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
            row.admitted
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<String>>(),
            "case {case}: expected the values {:?}, got {descriptor}",
            row.admitted
        );
        // And the Spark runtime presents it at the position the connector's documentation
        // lists it at.
        let presented = &read["ComputeEnvironmentConfigurations"]["SPARK"]["ConnectionOptions"]
            [row.option];
        assert_eq!(
            presented.get("Order").and_then(Value::as_i64),
            Some(row.position),
            "case {case}: expected the position {}, got {presented}",
            row.position
        );
    }
}

/// The properties the spill of a federated query is configured with, each with whether a query
/// must state it.
const SPILL_PROPERTIES: &[(&str, bool)] = &[
    ("spill_bucket", true),
    ("spill_prefix", false),
    ("spill_kms_key_id", false),
    ("disable_spill_encryption", false),
];

/// A store a FEDERATED CATALOG queries publishes that environment beside the Spark runtime,
/// and the properties specific to it are the spill a federated query is written to — while a
/// service reached the same way that the catalog publishes for the Spark runtime alone
/// publishes neither.
#[tokio::test]
async fn a_store_queried_through_a_federated_catalog_publishes_its_querys_spill() {
    let router = emulator();

    let federated = describe(&router, "DYNAMODB").await;
    assert_eq!(
        string_list(&federated["Capabilities"], "SupportedComputeEnvironments"),
        vec!["SPARK".to_string(), "ATHENA".to_string()],
        "case a store queried through a federated catalog: it is published for the Spark \
         runtime and for that catalog, got {}",
        federated["Capabilities"]
    );
    assert_eq!(
        federated["Capabilities"]
            .get("SupportsCatalogFederation")
            .and_then(Value::as_bool),
        Some(true),
        "case a store queried through a federated catalog: it is published as federating, got {}",
        federated["Capabilities"]
    );
    assert_eq!(
        federated["ComputeEnvironmentConfigurations"]["ATHENA"]
            .get("ComputeEnvironment")
            .and_then(Value::as_str),
        Some("ATHENA"),
        "case a store queried through a federated catalog: that environment is configured, got {}",
        federated["ComputeEnvironmentConfigurations"]
    );
    let spill = &federated["AthenaConnectionProperties"];
    assert_eq!(
        descriptors(spill).keys().cloned().collect::<BTreeSet<String>>(),
        SPILL_PROPERTIES
            .iter()
            .map(|(property, _)| (*property).to_string())
            .collect::<BTreeSet<String>>(),
        "case a store queried through a federated catalog: the properties specific to that \
         environment are the query's own spill, got {spill}"
    );
    for (property, required) in SPILL_PROPERTIES {
        let descriptor = &spill[*property];
        assert_eq!(
            descriptor.get("Required").and_then(Value::as_bool),
            Some(*required),
            "case {property}: expected Required {required}, got {descriptor}"
        );
    }
    let switch = &spill["disable_spill_encryption"];
    assert_eq!(
        switch.get("DataType").and_then(Value::as_str),
        Some("STRING"),
        "case the encryption of a spill: a switch between the two literals carries its value as \
         text, got {switch}"
    );
    assert_eq!(
        switch.get("DefaultValue").and_then(Value::as_str),
        Some("false"),
        "case the encryption of a spill: a query that states nothing spills encrypted, got \
         {switch}"
    );

    // A store reached by a driver of this service's own that no federated catalog queries
    // publishes neither the environment nor the spill.
    let spark_only = describe(&router, "MONGODB").await;
    assert_eq!(
        string_list(&spark_only["Capabilities"], "SupportedComputeEnvironments"),
        vec!["SPARK".to_string()],
        "case a store published for the Spark runtime alone: it names that runtime only, got {}",
        spark_only["Capabilities"]
    );
    assert!(
        spark_only.get("AthenaConnectionProperties").is_none(),
        "case a store published for the Spark runtime alone: it publishes no federated \
         query's spill, got {spark_only}"
    );
}

/// One row of the Region table: a value and whether the published form admits it.
const REGION_VALUES: &[(&str, bool)] = &[
    ("us-east-1", true),
    ("ap-southeast-4", true),
    ("us-gov-west-1", true),
    ("us-iso-east-1", true),
    ("US-EAST-1", false),
    ("useast1", false),
    ("us-east", false),
    ("us-east-1 ", false),
];

/// The Region an Amazon Web Services service is reached in applies to a read and to a write
/// alike, and its value is published with the form this cloud names its Regions in — the same
/// descriptor for every service client the catalog publishes that option for.
#[tokio::test]
async fn the_region_an_aws_service_is_reached_in_is_published_with_its_form_and_operations() {
    let router = emulator();

    for connection_type in ["DYNAMODB", "CLOUDWATCH", "CLOUDWATCHMETRICS", "TIMESTREAM"] {
        let case = connection_type;
        let read = describe(&router, connection_type).await;
        let descriptor = &read["ConnectionOptions"]["REGION"];
        assert_eq!(
            string_list(descriptor, "DataOperationScopes"),
            vec!["READ".to_string(), "WRITE".to_string()],
            "case {case}: where the service is reached applies to a read and a write alike, got \
             {descriptor}"
        );
        let validation = &descriptor["Validations"][0];
        assert_eq!(
            validation.get("ValidationType").and_then(Value::as_str),
            Some("REGEX"),
            "case {case}: the Region is matched against a published pattern, got {descriptor}"
        );
        let patterns = string_list(validation, "Patterns");
        assert_eq!(
            patterns.len(),
            1,
            "case {case}: the form is one pattern, got {validation}"
        );
        let pattern = Regex::new(&patterns[0]).unwrap_or_else(|error| {
            panic!("case {case}: the published pattern must be a pattern, got {patterns:?} ({error})")
        });
        for (value, admitted) in REGION_VALUES {
            let matched = pattern.is_match(value).unwrap_or_else(|error| {
                panic!(
                    "case {case}/{value:?}: the published pattern {:?} must be matchable \
                     ({error})",
                    patterns[0]
                )
            });
            assert_eq!(
                matched,
                *admitted,
                "case {case}/{value:?}: the published pattern {:?} must {} it",
                patterns[0],
                if *admitted { "admit" } else { "reject" }
            );
        }
    }
}
