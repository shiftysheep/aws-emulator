// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PER-CONNECTOR, PER-COMPUTE-ENVIRONMENT catalog a
//! `DescribeConnectionType` answers, and for the port a connector publishes for its own
//! server.
//!
//! The rule under test: a read of one connection type answers each compute environment from
//! THAT connector's own published configuration — the options the driver that environment
//! loads for it takes, the keys that driver addresses the create's properties by, the create
//! properties it takes under no key at all, and the properties it takes under keys of its own
//! — over the configuration every connector reached the same way carries; and a connector
//! that publishes the port its own server listens on reports that port as the create's
//! default, which is what makes the create's port a property it may leave unset. A connector
//! the catalog records nothing of its own for in some environment is configured there with
//! its family's descriptors alone.
//!
//! The suites are tables whose rows differ along what the rule generalises over: which
//! connector is read (an engine whose Spark connector stages a bulk load, one that is also
//! queried through a federated catalog, engines the catalog records no environment row for),
//! which member of the environment's configuration the connector's own data lands in (the
//! options, the key overrides, the exclusions, the environment's own property map), how many
//! environments it supports, and which port the engine listens on (six engines, two that
//! publish none).
//!
//! The members read (`ComputeEnvironmentConfigurations` with its `ConnectionOptions`,
//! `ConnectionPropertyNameOverrides`, `ConnectionPropertyExclusions` and `__type`,
//! `AthenaConnectionProperties`, `SparkConnectionProperties`, `ConnectionProperties`,
//! `ConnectionOptions` and `AuthenticationConfiguration$CustomAuthenticationProperties`) and
//! the per-property fields (`Name`, `Required`, `DefaultValue`, `Validations`,
//! `DataOperationScopes`) are the modelled ones
//! (`smithy_query(query="shape", shape="ComputeEnvironmentConfiguration,Property")`, with the
//! two members `smithy-model/LOCAL-ADDITIONS.md` records for the first).

use std::collections::BTreeSet;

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

/// The keys of a map member, or the empty set where the member is absent.
fn keys_of(body: &Value, member: &str) -> BTreeSet<String> {
    body.get(member)
        .and_then(Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

/// The named keys as a set, for comparing with one a read answers.
fn set_of(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|key| (*key).to_string()).collect()
}

/// The entries of a list member, or the empty list where the member is absent — which is what
/// an environment that excludes no create property answers.
fn list_of(body: &Value, member: &str) -> Vec<String> {
    body.get(member)
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One row of the environment table: a connector, one compute environment of it, and what
/// that environment's own configuration must carry.
struct EnvironmentRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The environment whose configuration is read.
    environment: &'static str,
    /// Options the environment's driver takes that the type's own option set does not state.
    own_options: &'static [&'static str],
    /// The (create property, driver key) pairs the environment addresses the create's
    /// properties by.
    renamed: &'static [(&'static str, &'static str)],
    /// The create properties the environment takes under no key of its own.
    excluded: &'static [&'static str],
    /// The keys the environment's own property map is keyed by, or the empty list where the
    /// read reports no such map for it.
    own_properties: &'static [&'static str],
}

/// One row per shape of per-environment configuration the catalog records: a Spark connector
/// that stages a bulk load, a Spark connector that addresses the engine by its driver's own
/// address keys, the federated catalog of that same connector, and the two runtimes of an
/// engine this service reaches through its own JDBC driver.
const ENVIRONMENT_ROWS: &[EnvironmentRow] = &[
    EnvironmentRow {
        case: "a Spark connector that stages a bulk load",
        connection_type: "TERADATA",
        environment: "SPARK",
        own_options: &[
            "create_table_script",
            "pre_actions",
            "post_actions",
            "truncate",
            "staging_fs_url",
            "clean_staging_s3_dir",
            "partition_size_in_mb",
        ],
        renamed: &[("JDBC_ENFORCE_SSL", "ssl")],
        excluded: &[],
        own_properties: &["ssl"],
    },
    EnvironmentRow {
        case: "a Spark connector addressing the engine by its driver's own keys",
        connection_type: "VERTICA",
        environment: "SPARK",
        own_options: &["db", "dbSchema", "table", "staging_fs_url"],
        renamed: &[("HOST", "host"), ("PORT", "port"), ("DATABASE", "db")],
        excluded: &["JDBC_ENFORCE_SSL"],
        own_properties: &["host", "port", "db"],
    },
    EnvironmentRow {
        case: "the federated catalog of that same engine",
        connection_type: "VERTICA",
        environment: "ATHENA",
        own_options: &[],
        renamed: &[],
        excluded: &[],
        // Beside the export location and the framework's spill, the connector that query reads
        // a DATABASE through takes the engine's own version and the scale of a decimal value.
        own_properties: &[
            "export_bucket",
            "spill_bucket",
            "spill_prefix",
            "spill_kms_key_id",
            "disable_spill_encryption",
            "database_version",
            "default_scale",
        ],
    },
    EnvironmentRow {
        case: "the Spark runtime of an engine reached through this service's own JDBC driver",
        connection_type: "MYSQL",
        environment: "SPARK",
        own_options: &[],
        renamed: &[("HOST", "JDBC_CONNECTION_URL"), ("ENFORCE_SSL", "JDBC_ENFORCE_SSL")],
        // That driver connects by the URL alone, so the port and the database travel inside it
        // and it takes neither under a key of its own.
        excluded: &["PORT", "DATABASE"],
        own_properties: &["JDBC_CONNECTION_URL", "JDBC_ENFORCE_SSL"],
    },
    EnvironmentRow {
        case: "the federated catalog of that same engine",
        connection_type: "MYSQL",
        environment: "ATHENA",
        own_options: &[],
        renamed: &[],
        excluded: &[],
        // The connector that query reads a DATABASE through takes its own parameters beside
        // the framework's spill: the engine's version, the scale of a decimal value and
        // whether the services it calls are reached on their FIPS endpoints.
        own_properties: &[
            "spill_bucket",
            "spill_prefix",
            "spill_kms_key_id",
            "disable_spill_encryption",
            "database_version",
            "default_scale",
            "is_fips_enabled",
        ],
    },
    EnvironmentRow {
        case: "a second engine reached the same way",
        connection_type: "ORACLE",
        environment: "SPARK",
        own_options: &[],
        renamed: &[("HOST", "JDBC_CONNECTION_URL"), ("ENFORCE_SSL", "JDBC_ENFORCE_SSL")],
        excluded: &["PORT", "DATABASE"],
        own_properties: &["JDBC_CONNECTION_URL", "JDBC_ENFORCE_SSL"],
    },
];

/// The member of the answer an environment's own property map is reported in.
fn environment_property_member(environment: &str) -> &'static str {
    match environment {
        "ATHENA" => "AthenaConnectionProperties",
        "PYTHON" => "PythonConnectionProperties",
        _ => "SparkConnectionProperties",
    }
}

/// Each compute environment of a connection type is configured from THAT connector's own
/// catalog: the options its driver takes there, the keys it addresses the create's properties
/// by, the create properties it does not take, and the properties it takes under keys of its
/// own.
#[tokio::test]
async fn each_compute_environment_is_configured_from_the_connectors_own_catalog() {
    let router = emulator();

    for row in ENVIRONMENT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let configuration = &read["ComputeEnvironmentConfigurations"][row.environment];
        assert_eq!(
            configuration.get("ComputeEnvironment").and_then(Value::as_str),
            Some(row.environment),
            "case {case:?}: {} must be configured for {}, got {}",
            row.connection_type,
            row.environment,
            read["ComputeEnvironmentConfigurations"]
        );
        assert_eq!(
            configuration.get("__type").and_then(Value::as_str),
            Some("ComputeEnvironmentConfiguration"),
            "case {case:?}: the configuration carries its own shape tag, got {configuration}"
        );

        // The options the environment's driver takes are the type's own option set and the
        // ones this connector publishes for that environment beside them.
        let configured = keys_of(configuration, "ConnectionOptions");
        let published = keys_of(&read, "ConnectionOptions");
        assert!(
            published.is_subset(&configured),
            "case {case:?}: the configuration carries the type's own options, got \
             {configuration}"
        );
        for option in row.own_options {
            assert!(
                configured.contains(*option),
                "case {case:?}: the {} driver takes the option {option}, got {configuration}",
                row.environment
            );
            assert!(
                !published.contains(*option),
                "case {case:?}: {option} is an option of the {} driver alone, so the type's own \
                 option set does not state it, got {}",
                row.environment,
                read["ConnectionOptions"]
            );
        }

        // The keys it addresses the create's properties by — keyed by the driver's own key,
        // each naming the create property it stands for — and the create properties it takes
        // under no key at all.
        let overrides = &configuration["ConnectionPropertyNameOverrides"];
        assert_eq!(
            keys_of(configuration, "ConnectionPropertyNameOverrides"),
            set_of(
                &row.renamed
                    .iter()
                    .map(|(_, key)| *key)
                    .collect::<Vec<&str>>()
            ),
            "case {case:?}: the {} driver renames the keys this connector publishes for it, \
             got {overrides}",
            row.environment
        );
        for (property, key) in row.renamed {
            assert_eq!(
                overrides.get(key).and_then(Value::as_str),
                Some(*property),
                "case {case:?}: the {} driver addresses {property} as {key}, got {overrides}",
                row.environment
            );
        }
        let excluded = list_of(configuration, "ConnectionPropertyExclusions");
        assert_eq!(
            excluded,
            row.excluded
                .iter()
                .map(|property| (*property).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: the create properties the {} driver takes under no key of its own, \
             got {configuration}",
            row.environment
        );
        if row.excluded.is_empty() {
            assert!(
                configuration.get("ConnectionPropertyExclusions").is_none(),
                "case {case:?}: an environment that takes every create property states no \
                 exclusion at all, got {configuration}"
            );
        }

        // The properties the environment takes under keys of its OWN are reported as the
        // properties specific to it.
        let member = environment_property_member(row.environment);
        assert_eq!(
            keys_of(&read, member),
            set_of(row.own_properties),
            "case {case:?}: {member} reports the properties the {} driver takes under its own \
             keys, got {read}",
            row.environment
        );
    }
}

/// The federated catalog of an exporting engine publishes the location it exports a result set
/// to in the form such a location is written in, and leaves it to the query to state: a query
/// that names none is exported through the connector's own location — and the engine's Spark
/// runtime publishes no such property, because the export is the federation's.
#[tokio::test]
async fn a_federated_catalogs_own_properties_carry_their_published_form() {
    let router = emulator();
    let read = describe(&router, "VERTICA").await;

    let export = &read["AthenaConnectionProperties"]["export_bucket"];
    assert_eq!(
        export.get("Required").and_then(Value::as_bool),
        Some(false),
        "case the export bucket: a federated query may leave the export location unstated, got \
         {export}"
    );
    let validation = &export["Validations"][0];
    assert_eq!(
        validation.get("ValidationType").and_then(Value::as_str),
        Some("REGEX"),
        "case the export bucket: the value is matched against a published form, got {export}"
    );
    let pattern = validation["Patterns"][0].as_str().unwrap_or_default();
    assert!(
        !pattern.is_empty(),
        "case the export bucket: the published form must state a pattern, got {validation}"
    );
    // The location is a bucket, or a bucket and the path within it the result set is written
    // under, so the published form admits both and refuses what is neither.
    let form = regex::Regex::new(pattern).expect("the published form must compile");
    for (case, value, admitted) in [
        ("a bucket name", "warehouse-exports", true),
        ("a bucket and a prefix", "warehouse-exports/results/2026", true),
        ("no location at all", "", false),
        ("an address rather than a location", "s3://bucket/path", false),
    ] {
        assert_eq!(
            form.is_match(value),
            admitted,
            "case {case:?}: expected the form {pattern} to admit {value:?}: {admitted}, got \
             {}",
            !admitted
        );
    }
    assert!(
        read["SparkConnectionProperties"].get("export_bucket").is_none(),
        "case the export bucket: the export belongs to the federation, so the Spark runtime \
         publishes no such property, got {}",
        read["SparkConnectionProperties"]
    );
}

/// One row of the port table: an engine and the port its own server listens on, or `None`
/// for one the catalog publishes no port for.
struct PortRow {
    /// The type read.
    connection_type: &'static str,
    /// The port the catalog publishes, or `None` where it publishes none.
    port: Option<&'static str>,
}

/// One row per engine whose own default port the catalog records, plus two the catalog
/// records none for — the engines the issue did not cite included.
const PORT_ROWS: &[PortRow] = &[
    PortRow {
        connection_type: "MYSQL",
        port: Some("3306"),
    },
    PortRow {
        connection_type: "POSTGRESQL",
        port: Some("5432"),
    },
    PortRow {
        connection_type: "SQLSERVER",
        port: Some("1433"),
    },
    PortRow {
        connection_type: "SAPHANA",
        port: Some("30015"),
    },
    PortRow {
        connection_type: "TERADATA",
        port: Some("1025"),
    },
    PortRow {
        connection_type: "VERTICA",
        port: Some("5433"),
    },
    PortRow {
        connection_type: "HBASE",
        port: None,
    },
    PortRow {
        connection_type: "TPCDS",
        port: None,
    },
];

/// An engine whose own default port the catalog publishes reports it as the value the create's
/// port takes when none is stated; an engine the catalog publishes no port for reports none.
#[tokio::test]
async fn an_engine_publishes_the_port_its_own_server_listens_on() {
    let router = emulator();

    for row in PORT_ROWS {
        let case = row.connection_type;
        let read = describe(&router, case).await;
        let port = &read["ConnectionProperties"]["PORT"];
        assert_eq!(
            port.get("Name").and_then(Value::as_str),
            Some("PORT"),
            "case {case}: a relational engine is reached on a port the create states, got {}",
            read["ConnectionProperties"]
        );
        assert_eq!(
            port.get("DefaultValue").and_then(Value::as_str),
            row.port,
            "case {case}: expected the published port {:?}, got {port}",
            row.port
        );
    }
}

/// One row of the connector table: a connector and the keys its own product publishes beside
/// the ones every connector reached the same way does.
struct ConnectorRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The create properties the connector publishes.
    properties: &'static [&'static str],
    /// The script options it publishes.
    options: &'static [&'static str],
    /// The keys its own credential map is keyed by.
    credentials: &'static [&'static str],
}

/// One row per shape of product catalog: an application server addressed by a tenant, a path
/// and a client, an accounting product addressed by a company id, and a messaging product
/// whose credentials are an account id and a token.
const CONNECTOR_ROWS: &[ConnectorRow] = &[
    ConnectorRow {
        case: "an application server addressed by host, path, port and client",
        connection_type: "SAPODATA",
        properties: &[
            "INSTANCE_URL",
            "SERVICE_PATH",
            "PORT_NUMBER",
            "CLIENT_NUMBER",
            "LOGON_LANGUAGE",
        ],
        options: &["PAGE_SIZE"],
        credentials: &[
            "basicAuthUsername",
            "basicAuthPassword",
            "basicAuthDisableSSO",
            "customAuthenticationType",
        ],
    },
    ConnectorRow {
        case: "an accounting product addressed by a company id",
        connection_type: "QUICKBOOKS",
        properties: &["REALM_ID", "INSTANCE_URL"],
        options: &[],
        credentials: &[],
    },
    ConnectorRow {
        case: "a messaging product reached through an edge of its network",
        connection_type: "TWILIO",
        properties: &["EDGE_LOCATION"],
        options: &[],
        credentials: &["accountSID", "authToken"],
    },
];

/// A connector publishes the create properties, script options and credential keys ITS OWN
/// product defines, and no other connector is answered with them.
#[tokio::test]
async fn a_connector_publishes_the_keys_its_own_product_defines() {
    let router = emulator();
    // A connector of the same family whose catalog records none of these keys.
    let other = describe(&router, "HUBSPOT").await;

    for row in CONNECTOR_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        for property in row.properties {
            let descriptor = &read["ConnectionProperties"][property];
            assert_eq!(
                descriptor.get("Name").and_then(Value::as_str),
                Some(*property),
                "case {case:?}: {} must publish {property}, got {}",
                row.connection_type,
                read["ConnectionProperties"]
            );
            assert!(
                other["ConnectionProperties"].get(property).is_none(),
                "case {case:?}: {property} belongs to {}, so no other connector is answered \
                 with it, got {}",
                row.connection_type,
                other["ConnectionProperties"]
            );
        }
        for option in row.options {
            let descriptor = &read["ConnectionOptions"][option];
            assert_eq!(
                descriptor.get("Name").and_then(Value::as_str),
                Some(*option),
                "case {case:?}: {} must publish the option {option}, got {}",
                row.connection_type,
                read["ConnectionOptions"]
            );
            assert!(
                other["ConnectionOptions"].get(option).is_none(),
                "case {case:?}: {option} belongs to {}, got {}",
                row.connection_type,
                other["ConnectionOptions"]
            );
        }
        if row.credentials.is_empty() {
            continue;
        }
        let configuration = &read["AuthenticationConfiguration"];
        assert_eq!(
            keys_of(configuration, "CustomAuthenticationProperties"),
            set_of(row.credentials),
            "case {case:?}: {} publishes the credential keys its own connector defines, got \
             {configuration}",
            row.connection_type
        );
        for key in row.credentials {
            let descriptor = &configuration["CustomAuthenticationProperties"][key];
            assert_eq!(
                string_list(descriptor, "PropertyTypes").first().map(String::as_str),
                Some("SECRET"),
                "case {case:?}: {key} is a credential, got {descriptor}"
            );
        }
    }
}

/// A credential whose value the connector publishes a FORM for carries that form, so a client
/// validates the value before creating a connection with it.
#[tokio::test]
async fn a_published_credential_carries_the_form_its_value_takes() {
    let router = emulator();
    let read = describe(&router, "SAPODATA").await;

    let credential =
        &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"]["basicAuthDisableSSO"];
    let validation = &credential["Validations"][0];
    assert_eq!(
        validation.get("ValidationType").and_then(Value::as_str),
        Some("REGEX"),
        "case the single sign-on switch: the value is matched against a published form, got \
         {credential}"
    );
    assert!(
        validation["Patterns"][0]
            .as_str()
            .is_some_and(|pattern| pattern.contains("true") && pattern.contains("false")),
        "case the single sign-on switch: the form admits either boolean literal, got \
         {validation}"
    );
    // And a credential the connector publishes no form for carries none.
    let user = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"]
        ["basicAuthUsername"];
    assert_eq!(
        user["Validations"].as_array().map(Vec::len),
        Some(0),
        "case the logon user: a value with no published form carries no validation, got {user}"
    );
}
