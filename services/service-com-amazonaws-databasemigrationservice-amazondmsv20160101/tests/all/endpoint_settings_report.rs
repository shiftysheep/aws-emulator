// SPDX-License-Identifier: CC0-1.0

//! `DescribeEndpointSettings` over the real wire path (`POST /` with
//! `X-Amz-Target: AmazonDMSv20160101.DescribeEndpointSettings`).
//!
//! The rules under test:
//!
//! 1. The report publishes one entry per SETTING the named engine has — the members of that
//!    engine's own settings structure in the model — each carrying the setting's name, its
//!    modelled type as one of the values `EndpointSettingTypeValue` publishes, the value set
//!    the model constrains it to when it constrains it to one, whether its value is sensitive,
//!    and which object of DMS Serverless it may be configured on.
//! 2. That published set is the one `ExtraConnectionAttributes` is held to: a name the report
//!    carries is accepted on a create, and a name it does not is refused.
//! 3. A setting the report publishes a value set for is one the create accepts exactly those
//!    values for.
//! 4. `Applicability` reports a RESTRICTION: it is carried only for a setting whose own
//!    documentation places it on ONE endpoint direction, and a setting restricted to no
//!    direction carries no `Applicability` member at all.
//! 5. `Sensitive` is reported for every setting, true for the ones whose value is a secret or
//!    the customer's own connection identity and false for the rest; `ServerlessObject` is
//!    reported for every setting, as the serverless object the setting is configured on.
//! 6. `ServerlessObject`, `Applicability`, `IntValueMin`, `IntValueMax` and `DefaultValue` are
//!    facts about ONE setting of ONE engine: two settings of one engine carry different ones,
//!    one setting name carries different ones on two engines, and a member the engine's catalog
//!    states nothing for is not serialized at all.
//! 7. An engine the service runs no endpoint for publishes nothing, and the report refuses
//!    only a `MaxRecords` that could not page at all; a `Marker` walks the catalog once.
//! 8. The report is a read: two calls in a row answer the same thing.
//!
//! The rows span what the rules generalise over: which engine the question is about (one per
//! settings family, engines DMS runs in both directions and in one, and a second spelling of
//! one data store), which type a setting carries, which direction it is valid in, whether its
//! value is sensitive, which serverless object holds it, and which page size a request asks
//! for.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::migration_task_slice::{error_code, text, Emulator};

/// The error code a value this service will not accept is refused with.
pub(crate) const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The value set of `EndpointSettingTypeValue`, as
/// `smithy_query(query="shape",shape="EndpointSettingTypeValue")` publishes it.
const SETTING_TYPES: &[&str] = &["string", "boolean", "integer", "enum"];

/// The directions an endpoint runs in, which `EndpointSetting$Applicability` names a setting's
/// relevance "for an engine name and its endpoint type" by.
const APPLICABILITIES: &[&str] = &["SOURCE_ONLY", "TARGET_ONLY"];

/// The objects of DMS Serverless a setting can be configured on, as the service's own
/// serverless shapes name them: the data provider that holds the connection to the store, the
/// migration project that names the secret its credentials are read from, the replication
/// configuration that holds how one replication moves the data, and none of them.
const SERVERLESS_OBJECTS: &[&str] = &[
    "DataProvider",
    "MigrationProject",
    "ReplicationConfig",
    "NotSupported",
];

/// The settings `DescribeEndpointSettings` publishes for `engine_name`, asserting a 200.
pub(crate) async fn settings_of(emulator: &Emulator, case: &str, engine_name: &str) -> Vec<Value> {
    emulator
        .ok(
            case,
            "DescribeEndpointSettings",
            &json!({ "EngineName": engine_name }),
        )
        .await
        .pointer("/EndpointSettings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The entry named `name` among `settings`, or `None` where the report carries no such
/// setting.
pub(crate) fn setting_named(settings: &[Value], name: &str) -> Option<Value> {
    settings
        .iter()
        .find(|entry| text(entry, "/Name") == name)
        .cloned()
}

/// The `Name` of every entry, in report order.
pub(crate) fn names(settings: &[Value]) -> Vec<String> {
    settings
        .iter()
        .map(|entry| text(entry, "/Name"))
        .collect()
}

/// A value the setting `entry` publishes admits: the first of its own value set where the
/// report publishes one, and otherwise any value at all — a setting bounded to no set takes
/// whatever the caller writes.
pub(crate) fn admitted_value(entry: &Value) -> String {
    entry
        .pointer("/EnumValues")
        .and_then(Value::as_array)
        .and_then(|values| values.first())
        .map_or_else(|| "1".to_string(), |value| text(value, ""))
}

#[tokio::test]
async fn the_report_publishes_the_settings_of_the_named_engines_own_settings_structure() {
    let emulator = Emulator::new();

    // One engine per settings family the model carries, so every settings structure is read:
    // the MySQL- and PostgreSQL-compatible families, the one-direction engines, the
    // non-database data stores, and a second spelling of one data store (`documentdb`).
    let engines = [
        "mysql",
        "mariadb",
        "aurora",
        "gcp-mysql",
        "postgres",
        "aurora-postgresql",
        "babelfish",
        "oracle",
        "sqlserver",
        "azuredb",
        "sybase",
        "db2",
        "db2-zos",
        "mongodb",
        "docdb",
        "documentdb",
        "s3",
        "dynamodb",
        "kinesis",
        "kafka",
        "elasticsearch",
        "opensearch",
        "neptune",
        "redshift",
        "redis",
        "timestream",
        "dms-transfer",
    ];

    for engine_name in engines {
        let settings = settings_of(&emulator, engine_name, engine_name).await;
        assert!(
            !settings.is_empty(),
            "case {engine_name:?}: expected the engine's settings to be published, got none"
        );

        let mut seen: BTreeSet<String> = BTreeSet::new();
        for entry in &settings {
            let name = text(entry, "/Name");
            assert!(
                !name.is_empty() && name != "<missing>",
                "case {engine_name:?}: expected every entry to name its setting, got {entry}"
            );
            assert!(
                seen.insert(name.clone()),
                "case {engine_name:?}: expected each setting once, got {name:?} twice"
            );

            // A member whose shape none of the four modelled types names — a list of
            // identifiers — carries no type rather than one the model does not have for it.
            let setting_type = entry.get("Type").and_then(Value::as_str);
            assert!(
                setting_type.is_none_or(|value| SETTING_TYPES.contains(&value)),
                "case {engine_name:?}/{name:?}: expected a modelled setting type, got {entry}"
            );

            // `Applicability` reports a restriction, so it is carried only where the setting's
            // own documentation places it on one direction.
            let applicability = entry.get("Applicability").and_then(Value::as_str);
            assert!(
                applicability.is_none_or(|value| APPLICABILITIES.contains(&value)),
                "case {engine_name:?}/{name:?}: expected an endpoint direction, got {entry}"
            );

            // Both flags a reader groups and redacts settings by are answered for EVERY
            // setting: a missing member answers for none.
            assert!(
                entry.get("Sensitive").and_then(Value::as_bool).is_some(),
                "case {engine_name:?}/{name:?}: expected the sensitivity to be reported, got \
                 {entry}"
            );
            let serverless = entry.get("ServerlessObject").and_then(Value::as_str);
            assert!(
                serverless.is_some_and(|value| SERVERLESS_OBJECTS.contains(&value)),
                "case {engine_name:?}/{name:?}: expected a serverless object, got {entry}"
            );

            // A value set and the `enum` type travel together: the set is what makes the
            // setting one a caller chooses a value from.
            let has_values = entry.get("EnumValues").is_some();
            assert_eq!(
                has_values,
                setting_type == Some("enum"),
                "case {engine_name:?}/{name:?}: expected the value set exactly where the type \
                 is enum, got {entry}"
            );
        }
    }

    // Each row is a setting and the modelled type the report publishes it under, spanning the
    // four values `EndpointSettingTypeValue` carries plus the shape none of them names.
    let typed: &[(&str, &str, Option<&str>)] = &[
        ("postgres", "ServerName", Some("string")),
        ("postgres", "Port", Some("integer")),
        ("postgres", "HeartbeatEnable", Some("boolean")),
        ("postgres", "PluginName", Some("enum")),
        ("s3", "DataFormat", Some("enum")),
        ("mysql", "EventsPollInterval", Some("integer")),
        // `OracleSettings$ExtraArchivedLogDestIds` is a list of destination ids, which none
        // of the four modelled types names.
        ("oracle", "ExtraArchivedLogDestIds", None),
    ];
    for (engine_name, setting, expected) in typed {
        let settings = settings_of(&emulator, engine_name, engine_name).await;
        let entry = setting_named(&settings, setting).unwrap_or_else(|| {
            panic!("case {engine_name:?}/{setting:?}: expected the setting to be published")
        });
        assert_eq!(
            entry.get("Type").and_then(Value::as_str),
            *expected,
            "case {engine_name:?}/{setting:?}: expected {expected:?}, got {entry}"
        );
    }

    // The two spellings of one data store publish one set of settings.
    let docdb = names(&settings_of(&emulator, "docdb", "docdb").await);
    let documentdb = names(&settings_of(&emulator, "documentdb", "documentdb").await);
    assert_eq!(
        docdb, documentdb,
        "case \"the two spellings of one data store\": expected one published set"
    );

    // Asking twice answers the same thing: the report reads a catalog and writes nothing.
    let again = names(&settings_of(&emulator, "a second reading", "docdb").await);
    assert_eq!(
        docdb, again,
        "case \"a second reading\": expected the report to answer the same twice"
    );
}

#[tokio::test]
async fn an_engine_the_service_runs_no_endpoint_for_publishes_no_setting() {
    let emulator = Emulator::new();

    // A value that names no engine DMS runs an endpoint for: a database the service does not
    // migrate, and a near-miss spelling of one it does.
    for engine_name in ["sqlite", "my-sql", "POSTGRESQL"] {
        let settings = settings_of(&emulator, engine_name, engine_name).await;
        assert!(
            settings.is_empty(),
            "case {engine_name:?}: expected no settings at all, got {settings:?}"
        );
    }
}

#[tokio::test]
async fn the_published_set_is_the_one_a_connection_attribute_bag_is_held_to() {
    let emulator = Emulator::new();

    // One row per settings family whose engine a create can name, with the direction the
    // endpoint is created in.
    let rows: &[(&str, &str)] = &[
        ("mysql", "source"),
        ("postgres", "source"),
        ("oracle", "source"),
        ("sqlserver", "target"),
        ("s3", "target"),
        ("kafka", "target"),
        ("redshift", "target"),
        ("mongodb", "source"),
    ];

    for (index, (engine_name, endpoint_type)) in rows.iter().enumerate() {
        let report = settings_of(&emulator, engine_name, engine_name).await;
        let published = names(&report);

        // A bag built out of the report's own first three settings is accepted, and the created
        // endpoint carries it. Each attribute is GIVEN a value its setting admits: a setting
        // the report publishes a value set for takes one of those values and nothing else
        // (`a_setting_published_with_a_value_set_takes_exactly_those_values`), whatever the
        // name beside it would take.
        let bag = report
            .iter()
            .take(3)
            .map(|entry| format!("{}={}", text(entry, "/Name"), admitted_value(entry)))
            .collect::<Vec<String>>()
            .join(";");
        let identifier = format!("settings-report-{index}");
        let created = emulator
            .ok(
                engine_name,
                "CreateEndpoint",
                &json!({
                    "EndpointIdentifier": identifier,
                    "EndpointType": endpoint_type,
                    "EngineName": engine_name,
                    "ExtraConnectionAttributes": bag,
                }),
            )
            .await;
        assert_eq!(
            text(&created, "/Endpoint/ExtraConnectionAttributes"),
            bag,
            "case {engine_name:?}: expected the advertised settings to be accepted as \
             attributes, got {created}"
        );

        // And a name the report does not carry is refused, with DMS's own sentence.
        let absent = "noSuchSettingName";
        assert!(
            !published.iter().any(|name| name.eq_ignore_ascii_case(absent)),
            "case {engine_name:?}: expected the report to publish no setting called \
             {absent:?}, got {published:?}"
        );
        let (status, response) = emulator
            .call(
                "CreateEndpoint",
                &json!({
                    "EndpointIdentifier": format!("settings-report-absent-{index}"),
                    "EndpointType": endpoint_type,
                    "EngineName": engine_name,
                    "ExtraConnectionAttributes": format!("{absent}=1"),
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, INVALID_PARAMETER_VALUE),
            "case {engine_name:?}: expected an unadvertised attribute to refuse the create, \
             got {status} {response}"
        );
        assert_eq!(
            text(&response, "/message"),
            format!("Unsupported value '{absent}' for extra connection attributes"),
            "case {engine_name:?}: expected DMS's unsupported-value sentence, got {response}"
        );
    }
}

#[tokio::test]
async fn a_setting_published_with_a_value_set_takes_exactly_those_values() {
    let emulator = Emulator::new();

    let settings = settings_of(&emulator, "postgres", "postgres").await;
    let plugin_name = setting_named(&settings, "PluginName")
        .unwrap_or_else(|| panic!("case \"PluginName\": expected the setting, got {settings:?}"));

    // The values `PluginNameValue` publishes, as
    // `smithy_query(query="shape",shape="PluginNameValue")` carries them.
    let published: BTreeSet<String> = plugin_name
        .pointer("/EnumValues")
        .and_then(Value::as_array)
        .map(|values| values.iter().map(|value| text(value, "")).collect())
        .unwrap_or_default();
    assert_eq!(
        published,
        ["no-preference", "pglogical", "test-decoding"]
            .iter()
            .map(|value| (*value).to_string())
            .collect::<BTreeSet<String>>(),
        "case \"PluginName\": expected the modelled value set, got {plugin_name}"
    );

    // Every advertised value is one the create takes.
    for (index, value) in published.iter().enumerate() {
        let created = emulator
            .ok(
                value,
                "CreateEndpoint",
                &json!({
                    "EndpointIdentifier": format!("plugin-name-{index}"),
                    "EndpointType": "source",
                    "EngineName": "postgres",
                    "PostgreSQLSettings": { "PluginName": value },
                }),
            )
            .await;
        assert_eq!(
            text(&created, "/Endpoint/PostgreSQLSettings/PluginName"),
            *value,
            "case {value:?}: expected the advertised plugin to be accepted, got {created}"
        );
    }

    // A value the set carries in another spelling is the same value: DMS reads these values
    // without regard to case or the characters separating their words — its own documentation
    // writes them in more than one spelling — and the endpoint holds the spelling the model
    // publishes.
    let created = emulator
        .ok(
            "PGLOGICAL",
            "CreateEndpoint",
            &json!({
                "EndpointIdentifier": "plugin-name-spelling",
                "EndpointType": "source",
                "EngineName": "postgres",
                "PostgreSQLSettings": { "PluginName": "PGLOGICAL" },
            }),
        )
        .await;
    assert_eq!(
        text(&created, "/Endpoint/PostgreSQLSettings/PluginName"),
        "pglogical",
        "case \"PGLOGICAL\": expected the endpoint to hold the modelled spelling, got {created}"
    );

    // And a value NO spelling of the advertised set names is refused rather than stored.
    for value in ["wal2json", "pg-logical-2", ""] {
        let (status, response) = emulator
            .call(
                "CreateEndpoint",
                &json!({
                    "EndpointIdentifier": "plugin-name-outside",
                    "EndpointType": "source",
                    "EngineName": "postgres",
                    "PostgreSQLSettings": { "PluginName": value },
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {value:?}: expected a value outside the advertised set to be refused, got \
             {status} {response}"
        );
        assert!(
            text(&response, "/message")
                .to_ascii_lowercase()
                .contains("pluginname"),
            "case {value:?}: expected the refusal to name the setting, got {response}"
        );
    }
}

#[tokio::test]
async fn applicability_is_carried_only_where_the_setting_is_restricted_to_one_direction() {
    let emulator = Emulator::new();

    // Each row is one setting and the restriction its own model documentation states: the ones
    // placed on the source, the ones placed on the target, and the ones placed on neither —
    // which carry no `Applicability` member at all.
    let rows: &[(&str, &str, Option<&str>)] = &[
        // "storage full situations on the source" (`PostgreSQLSettings$HeartbeatEnable`).
        ("postgres", "HeartbeatEnable", Some("SOURCE_ONLY")),
        // "a change data capture (CDC) load of the PostgreSQL source instance".
        ("postgres", "SlotName", Some("SOURCE_ONLY")),
        // "used to transfer data to PostgreSQL" — the data goes to the target.
        ("postgres", "MaxFileSize", Some("TARGET_ONLY")),
        // "When true, lets PostgreSQL migrate the boolean type as boolean" — how DMS reads a
        // column of the SOURCE.
        ("postgres", "MapBooleanAsBoolean", Some("SOURCE_ONLY")),
        // A connection parameter, which an endpoint of either direction carries.
        ("postgres", "ServerName", None),
        // "the time zone for the source MySQL database" (`MySQLSettings$ServerTimezone`).
        ("mysql", "ServerTimezone", Some("SOURCE_ONLY")),
        // "loading data into the MySQL-compatible target database".
        ("mysql", "ParallelLoadThreads", Some("TARGET_ONLY")),
        // "Specifies a script to run immediately after DMS connects to the endpoint" — which
        // names no direction (`MySQLSettings$AfterConnectScript`).
        ("mysql", "AfterConnectScript", None),
        // "For an Oracle source endpoint, your ASM user name".
        ("oracle", "AsmUser", Some("SOURCE_ONLY")),
        // "increase the commit rate on the Oracle target database".
        ("oracle", "DirectPathNoLog", Some("TARGET_ONLY")),
        // "Specifies how tables are defined in the S3 source files only".
        ("s3", "ExternalTableDefinition", Some("SOURCE_ONLY")),
        // "An optional parameter to use GZIP to compress the target files".
        ("s3", "CompressionType", Some("TARGET_ONLY")),
        // "for both source and target" (`S3Settings$CsvDelimiter`).
        ("s3", "CsvDelimiter", None),
        // "Use the TrimSpaceInChar source endpoint setting" (SQL Server's own wording).
        ("sqlserver", "TrimSpaceInChar", Some("SOURCE_ONLY")),
        // "DMS retrieves the entire document from the MongoDB source during migration", and
        // "DMS only uses this setting if the target endpoint is a DocumentDB elastic cluster":
        // two settings of ONE engine restricted to opposite directions.
        ("mongodb", "UseUpdateLookUp", Some("SOURCE_ONLY")),
        ("mongodb", "ReplicateShardCollections", Some("TARGET_ONLY")),
        // A connection parameter of that same engine, restricted to neither.
        ("mongodb", "ServerName", None),
    ];

    for (engine_name, setting, expected) in rows {
        let settings = settings_of(&emulator, engine_name, engine_name).await;
        let entry = setting_named(&settings, setting).unwrap_or_else(|| {
            panic!("case {engine_name:?}/{setting:?}: expected the setting to be published")
        });
        assert_eq!(
            entry.get("Applicability").and_then(Value::as_str),
            *expected,
            "case {engine_name:?}/{setting:?}: expected {expected:?}, got {entry}"
        );
    }

    // An engine whose published settings their own documentation restricts nowhere carries no
    // `Applicability` on any entry, whichever directions DMS runs it in: one row per
    // direction.
    for engine_name in ["dynamodb", "kinesis", "redis", "timestream", "sybase"] {
        for entry in settings_of(&emulator, engine_name, engine_name).await {
            assert_eq!(
                entry.get("Applicability"),
                None,
                "case {engine_name:?}: expected an unrestricted setting to carry no \
                 applicability, got {entry}"
            );
        }
    }
}

#[tokio::test]
async fn every_setting_reports_its_sensitivity() {
    let emulator = Emulator::new();

    // Each row is a setting of one engine and whether its value is one a reader redacts: the
    // passwords and secrets the model marks `@sensitive`, the connection identities beside
    // them (the host, the database and the login name), and the plain settings that are
    // neither — including the handles to resources of the caller's own account.
    let rows: &[(&str, &str, bool)] = &[
        ("postgres", "Password", true),
        ("postgres", "ServerName", true),
        ("postgres", "DatabaseName", true),
        ("postgres", "Username", true),
        ("postgres", "Port", false),
        // "The MongoDB database name" (`MongoDbSettings$AuthSource`) and "The Babelfish for
        // Aurora PostgreSQL database name for the endpoint": a database of the customer's own
        // store, under whichever name the engine publishes it.
        ("mongodb", "AuthSource", true),
        ("postgres", "BabelfishDatabaseName", true),
        ("mongodb", "AuthMechanism", false),
        ("oracle", "AsmPassword", true),
        ("oracle", "SecurityDbEncryption", true),
        ("oracle", "SecretsManagerSecretId", false),
        ("mysql", "Password", true),
        ("mysql", "Username", true),
        ("mysql", "ServerTimezone", false),
        ("kafka", "Broker", true),
        ("kafka", "Topic", false),
        ("kafka", "SaslPassword", true),
        ("elasticsearch", "EndpointUri", true),
        ("elasticsearch", "ErrorRetryDuration", false),
        ("timestream", "DatabaseName", true),
        ("timestream", "MagneticDuration", false),
        ("kinesis", "StreamArn", false),
        ("neptune", "S3BucketName", false),
        ("s3", "BucketName", false),
    ];

    for (engine_name, setting, sensitive) in rows {
        let settings = settings_of(&emulator, engine_name, engine_name).await;
        let entry = setting_named(&settings, setting).unwrap_or_else(|| {
            panic!("case {engine_name:?}/{setting:?}: expected the setting to be published")
        });
        assert_eq!(
            entry.get("Sensitive").and_then(Value::as_bool),
            Some(*sensitive),
            "case {engine_name:?}/{setting:?}: expected the sensitivity to be reported as \
             {sensitive}, got {entry}"
        );
    }
}

#[tokio::test]
async fn every_setting_reports_the_serverless_object_it_is_configured_on() {
    let emulator = Emulator::new();

    // Each row is a setting and the DMS Serverless object it is configured on: the connection
    // to the data store belongs to a data provider — which for a database engine is exactly
    // what that engine's own data provider settings shape declares — the secret the
    // credentials are read from to a migration project, a knob that tunes how the data moves
    // to a replication configuration, and the settings serverless offers nowhere to none of
    // them.
    let rows: &[(&str, &str, &str)] = &[
        // `DocDbDataProviderSettings` declares ServerName, Port and DatabaseName.
        ("docdb", "ServerName", "DataProvider"),
        ("docdb", "Port", "DataProvider"),
        ("docdb", "DatabaseName", "DataProvider"),
        ("docdb", "SecretsManagerSecretId", "MigrationProject"),
        ("docdb", "SecretsManagerAccessRoleArn", "MigrationProject"),
        ("docdb", "DocsToInvestigate", "ReplicationConfig"),
        ("docdb", "NestingLevel", "ReplicationConfig"),
        ("docdb", "Password", "NotSupported"),
        ("docdb", "KmsKeyId", "NotSupported"),
        ("docdb", "ReplicateShardCollections", "NotSupported"),
        // `SybaseAseDataProviderSettings` declares the same three connection members.
        ("sybase", "ServerName", "DataProvider"),
        ("sybase", "DatabaseName", "DataProvider"),
        ("sybase", "Username", "NotSupported"),
        // A connection coordinate is a data provider's wherever DMS Serverless has one for the
        // engine, whether or not that provider's own shape declares the coordinate.
        ("mysql", "ServerName", "DataProvider"),
        ("mysql", "DatabaseName", "DataProvider"),
        ("mysql", "AfterConnectScript", "ReplicationConfig"),
        ("mysql", "AuthenticationMethod", "NotSupported"),
        // DMS publishes the catalog per engine name, so two engines reading ONE settings
        // structure still place a shared setting as their own catalogs state it.
        ("mysql", "CleanSourceMetadataOnMismatch", "ReplicationConfig"),
        ("mariadb", "CleanSourceMetadataOnMismatch", "NotSupported"),
        ("aurora", "CleanSourceMetadataOnMismatch", "NotSupported"),
        // `DataProviderSettings` names no data provider for these stores, so the connection to
        // each is read off what the setting configures.
        ("elasticsearch", "EndpointUri", "DataProvider"),
        ("elasticsearch", "ServiceAccessRoleArn", "DataProvider"),
        ("elasticsearch", "ErrorRetryDuration", "ReplicationConfig"),
        ("elasticsearch", "UseNewMappingType", "NotSupported"),
        ("kinesis", "StreamArn", "DataProvider"),
        ("kinesis", "IncludeControlDetails", "ReplicationConfig"),
        ("kafka", "Broker", "DataProvider"),
        ("kafka", "MessageMaxBytes", "ReplicationConfig"),
        // Kafka publishes no Secrets Manager secret to read its login from, so the login and
        // the SSL material it connects with stay with the connection.
        ("kafka", "SaslUsername", "DataProvider"),
        ("kafka", "SaslPassword", "DataProvider"),
        ("kafka", "SslClientKeyArn", "DataProvider"),
        // The bucket of an Amazon S3 endpoint IS the store, while the staging bucket of a DMS
        // transfer endpoint is not.
        ("s3", "BucketName", "DataProvider"),
        ("s3", "CompressionType", "ReplicationConfig"),
        // MongoDB publishes the Secrets Manager pair, so its clear-text login is configured
        // nowhere, and neither is how it authenticates — even though a MongoDB data provider
        // declares members of those names.
        ("mongodb", "Username", "NotSupported"),
        ("mongodb", "NestingLevel", "NotSupported"),
        ("mongodb", "AuthSource", "NotSupported"),
        ("mongodb", "AuthMechanism", "NotSupported"),
        ("mongodb", "AuthType", "NotSupported"),
        // The connection coordinates of that same engine are still the data provider's: the
        // placement is per SETTING, not per engine.
        ("mongodb", "ServerName", "DataProvider"),
        ("mongodb", "Port", "DataProvider"),
        // One setting of one name is placed differently by the catalogs of two engines.
        ("kafka", "UseLargeIntegerValue", "DataProvider"),
        ("kinesis", "UseLargeIntegerValue", "ReplicationConfig"),
        ("mysql", "MaxFileSize", "ReplicationConfig"),
        ("db2", "MaxFileSize", "NotSupported"),
        ("postgres", "ExecuteTimeout", "ReplicationConfig"),
        ("mysql", "ExecuteTimeout", "NotSupported"),
        // The service access role is placed by what it IS for the engine: the endpoint's own
        // way of authenticating to a database ("The IAM role you can use to authenticate when
        // connecting to your endpoint") is configured on no serverless object, while the role
        // DMS reaches a service through is the connection itself.
        ("mysql", "ServiceAccessRoleArn", "NotSupported"),
        ("postgres", "ServiceAccessRoleArn", "NotSupported"),
        ("redshift", "ServiceAccessRoleArn", "DataProvider"),
        ("s3", "ServiceAccessRoleArn", "DataProvider"),
        ("neptune", "IamAuthEnabled", "DataProvider"),
        ("neptune", "S3BucketFolder", "DataProvider"),
        ("neptune", "MaxRetryCount", "ReplicationConfig"),
        // Amazon Timestream has no data provider at all, so even its database name is held by
        // the replication configuration.
        ("timestream", "DatabaseName", "ReplicationConfig"),
        ("timestream", "MagneticDuration", "ReplicationConfig"),
        ("dynamodb", "ServiceAccessRoleArn", "DataProvider"),
        ("dms-transfer", "ServiceAccessRoleArn", "DataProvider"),
        ("dms-transfer", "BucketName", "NotSupported"),
    ];

    for (engine_name, setting, expected) in rows {
        let settings = settings_of(&emulator, engine_name, engine_name).await;
        let entry = setting_named(&settings, setting).unwrap_or_else(|| {
            panic!("case {engine_name:?}/{setting:?}: expected the setting to be published")
        });
        assert_eq!(
            text(&entry, "/ServerlessObject"),
            *expected,
            "case {engine_name:?}/{setting:?}: expected {expected:?}, got {entry}"
        );
    }

    // An engine DMS Serverless runs no replication for has no object of its own to configure,
    // so every setting it publishes is placed on none.
    for entry in settings_of(&emulator, "redis", "redis").await {
        assert_eq!(
            text(&entry, "/ServerlessObject"),
            "NotSupported",
            "case \"redis\": expected every setting of a store serverless runs no replication \
             for to be placed on no object, got {entry}"
        );
    }
}

#[tokio::test]
async fn every_setting_reports_the_bounds_and_the_default_its_engines_catalog_publishes() {
    let emulator = Emulator::new();

    // Each row is a setting of one engine with the least and the greatest value that engine's
    // catalog admits for it and the value DMS applies when a request names none. The rows span
    // a setting bounded at both ends, one bounded from below only, one carrying a default
    // beside its bounds, ones carrying a default and no bound, settings the catalog bounds and
    // defaults nowhere, and one setting name bounded by one engine's catalog and not by
    // another's — so none of the three members can be answered from the engine alone.
    #[allow(clippy::type_complexity)]
    let rows: &[(&str, &str, Option<i64>, Option<i64>, Option<&str>)] = &[
        ("mysql", "EventsPollInterval", Some(1), Some(60), None),
        ("mysql", "MaxFileSize", Some(1), Some(100_000_000), None),
        ("mysql", "ParallelLoadThreads", Some(1), Some(5), Some("1")),
        ("mariadb", "ParallelLoadThreads", Some(1), Some(5), Some("1")),
        ("gcp-mysql", "EventsPollInterval", Some(1), Some(60), None),
        ("postgres", "HeartbeatFrequency", Some(1), None, None),
        ("postgres", "MaxFileSize", None, None, None),
        ("db2", "MaxKBytesPerRead", Some(8), None, None),
        ("mongodb", "AuthType", None, None, Some("password")),
        ("mongodb", "AuthMechanism", None, None, Some("default")),
        (
            "redis",
            "SslSecurityProtocol",
            None,
            None,
            Some("ssl-encryption"),
        ),
        ("mysql", "AfterConnectScript", None, None, None),
        ("db2", "WriteBufferSize", None, None, None),
    ];

    for (engine_name, setting, min, max, default_value) in rows {
        let settings = settings_of(&emulator, engine_name, engine_name).await;
        let entry = setting_named(&settings, setting).unwrap_or_else(|| {
            panic!("case {engine_name:?}/{setting:?}: expected the setting to be published")
        });
        assert_eq!(
            entry.get("IntValueMin").and_then(Value::as_i64),
            *min,
            "case {engine_name:?}/{setting:?}: expected the least value {min:?}, got {entry}"
        );
        assert_eq!(
            entry.get("IntValueMax").and_then(Value::as_i64),
            *max,
            "case {engine_name:?}/{setting:?}: expected the greatest value {max:?}, got {entry}"
        );
        assert_eq!(
            entry.get("DefaultValue").and_then(Value::as_str),
            *default_value,
            "case {engine_name:?}/{setting:?}: expected the default {default_value:?}, got \
             {entry}"
        );
    }
}

#[tokio::test]
async fn a_marker_walks_the_published_settings_once() {
    let emulator = Emulator::new();

    let whole = names(&settings_of(&emulator, "the whole report", "postgres").await);

    // Each page size is a reading of the catalog the whole report has to agree with: one
    // setting per page, a few, and more than the catalog holds.
    for size in [1, 5, whole.len() + 10] {
        let mut walked: Vec<String> = Vec::new();
        let mut marker: Option<String> = None;
        loop {
            let mut request = json!({ "EngineName": "postgres", "MaxRecords": size });
            if let Some(marker) = &marker {
                request["Marker"] = json!(marker);
            }
            let page = emulator
                .ok(&format!("page size {size}"), "DescribeEndpointSettings", &request)
                .await;
            let entries = page
                .pointer("/EndpointSettings")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            assert!(
                entries.len() <= size,
                "case {size}: expected at most one page of settings, got {}",
                entries.len()
            );
            walked.extend(names(&entries));
            marker = page
                .pointer("/Marker")
                .and_then(Value::as_str)
                .map(str::to_string);
            if marker.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, whole,
            "case {size}: expected the pages to walk the catalog once, in order"
        );
    }

    // A size that could not hold a setting is refused rather than served as an empty page.
    for size in [0, -1] {
        let (status, response) = emulator
            .call(
                "DescribeEndpointSettings",
                &json!({ "EngineName": "postgres", "MaxRecords": size }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {size}: expected a page size that cannot page to be refused, got {status} \
             {response}"
        );
    }

    // A marker this emulator did not mint resumes nothing.
    let (status, response) = emulator
        .call(
            "DescribeEndpointSettings",
            &json!({ "EngineName": "postgres", "Marker": "not-a-marker" }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"a marker no response minted\": expected a refusal, got {status} {response}"
    );
}
