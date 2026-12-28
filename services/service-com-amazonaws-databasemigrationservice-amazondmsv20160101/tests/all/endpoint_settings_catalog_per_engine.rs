// SPDX-License-Identifier: CC0-1.0

//! Which settings `DescribeEndpointSettings` publishes PER ENGINE, and the defaults it
//! publishes with them, over the real wire path (`POST /` with
//! `X-Amz-Target: AmazonDMSv20160101.DescribeEndpointSettings`).
//!
//! The rules under test:
//!
//! 1. An engine publishes the settings of the structure DMS CONNECTS TO IT WITH — an engine
//!    that answers on another database's wire protocol publishes that protocol's settings
//!    structure, not the one of the server it is built on — so the engines reached by one
//!    client publish one set, and a name only another client's structure declares is published
//!    by neither the report nor the attribute guard that reads it.
//! 2. `EndpointSetting$DefaultValue` — "the default value of the endpoint setting if no value
//!    is specified using CreateEndpoint or ModifyEndpoint" — is carried per engine and per
//!    setting, for each setting the engine's catalog publishes a default for and for no other,
//!    and a default of a setting constrained to a value set is one of those values.
//!
//! The rows span what the rules generalise over: which engine the question is about (a
//! compatibility front end, the engines it shares a client with, the engines of its own
//! server's family, and a second spelling of one data store), which kind of value the default
//! carries (an enum value, a number), and the settings that carry no default at all.

use serde_json::{json, Value};

// The report's own readers — the 200-asserting call, the entry lookup and the name list —
// and the refusal code, written once for the suites of this operation rather than copied
// into each.
use crate::endpoint_settings_report::{
    names, setting_named, settings_of, INVALID_PARAMETER_VALUE,
};
use crate::migration_task_slice::{error_code, text, Emulator};

#[tokio::test]
async fn an_engine_publishes_the_settings_of_the_client_dms_reaches_it_with() {
    let emulator = Emulator::new();

    // Each row is an engine, settings the structure DMS connects to it with declares, and
    // settings declared only by the structure of another engine — the server it is built on,
    // or a database of the same shape as its own.
    let cases: &[(&str, &[&str], &[&str])] = &[
        // Babelfish answers on the SQL Server wire protocol over a PostgreSQL server, so DMS
        // reaches it with its SQL Server client.
        (
            "babelfish",
            &[
                "BcpPacketSize",
                "ControlTablesFileGroup",
                "ForceLobLookup",
                "QuerySingleAlwaysOnNode",
                "ReadBackupOnly",
                "SafeguardPolicy",
                "TlogAccessMode",
                "UseBcpFullLoad",
                "UseThirdPartyBackupDevice",
            ],
            &[
                "AfterConnectScript",
                "BabelfishDatabaseName",
                "CaptureDdls",
                "DatabaseMode",
                "HeartbeatEnable",
                "MapJsonbAsClob",
                "PluginName",
                "SlotName",
            ],
        ),
        // The other engines DMS reaches with that same client.
        (
            "sqlserver",
            &["BcpPacketSize", "TlogAccessMode"],
            &["SlotName", "ServerTimezone"],
        ),
        (
            "azure-sql-managed-instance",
            &["BcpPacketSize", "SafeguardPolicy"],
            &["BabelfishDatabaseName"],
        ),
        // The PostgreSQL server Babelfish runs on is reached with the PostgreSQL client, which
        // is the structure that declares the Babelfish database name.
        (
            "postgres",
            &["BabelfishDatabaseName", "DatabaseMode", "SlotName"],
            &["BcpPacketSize", "TlogAccessMode"],
        ),
        (
            "aurora-postgresql",
            &["SlotName", "CaptureDdls"],
            &["BcpPacketSize"],
        ),
        // Aurora MySQL answers on the MySQL protocol.
        (
            "aurora",
            &["ServerTimezone", "TargetDbType"],
            &["SlotName", "BcpPacketSize"],
        ),
        // Amazon DocumentDB is MongoDB-compatible and DMS reaches it with its own client.
        (
            "docdb",
            &["ReplicateShardCollections", "NestingLevel"],
            &["AuthSource"],
        ),
    ];

    for (engine_name, published, foreign) in cases {
        let carried = names(&settings_of(&emulator, engine_name, engine_name).await);
        for setting in *published {
            assert!(
                carried.iter().any(|name| name == setting),
                "case {engine_name:?}/{setting:?}: expected the engine's own setting to be \
                 published, got {carried:?}"
            );
        }
        for setting in *foreign {
            assert!(
                !carried.iter().any(|name| name == setting),
                "case {engine_name:?}/{setting:?}: expected a setting of another engine's \
                 client to be absent, got {carried:?}"
            );
        }
    }

    // The engines reached with one client publish one set, in one order.
    let sqlserver = names(&settings_of(&emulator, "sqlserver", "sqlserver").await);
    for engine_name in ["babelfish", "azuredb", "azure-sql-managed-instance"] {
        let carried = names(&settings_of(&emulator, engine_name, engine_name).await);
        assert_eq!(
            carried, sqlserver,
            "case {engine_name:?}: expected the set of the client DMS reaches it with"
        );
    }

    // And the value set published for the authentication method is the one that client offers:
    // `SqlServerAuthenticationMethod` and `PostgreSQLAuthenticationMethod` as
    // `smithy_query(query="shape",shape="SqlServerAuthenticationMethod")` publishes them.
    let authentication: &[(&str, &[&str])] = &[
        ("babelfish", &["password", "kerberos"]),
        ("sqlserver", &["password", "kerberos"]),
        ("postgres", &["password", "iam"]),
        ("oracle", &["password", "kerberos"]),
        ("mysql", &["password", "iam"]),
    ];
    for (engine_name, expected) in authentication {
        let settings = settings_of(&emulator, engine_name, engine_name).await;
        let entry = setting_named(&settings, "AuthenticationMethod").unwrap_or_else(|| {
            panic!("case {engine_name:?}: expected the authentication method to be published")
        });
        let values: Vec<String> = entry
            .pointer("/EnumValues")
            .and_then(Value::as_array)
            .map(|values| values.iter().map(|value| text(value, "")).collect())
            .unwrap_or_default();
        assert_eq!(
            values,
            expected
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<String>>(),
            "case {engine_name:?}: expected the client's own authentication values, got {entry}"
        );
    }
}

#[tokio::test]
async fn the_attribute_guard_holds_an_endpoint_to_the_set_its_engine_publishes() {
    let emulator = Emulator::new();

    // Each row is an engine, an attribute its own client's structure declares, and one only
    // another client's structure declares — which the guard refuses however valid it is
    // elsewhere.
    let cases: &[(&str, &str, &str, &str)] = &[
        ("babelfish", "target", "bcpPacketSize=16384", "slotName"),
        ("sqlserver", "target", "tlogAccessMode=PreferTlog", "pluginName"),
        ("postgres", "source", "slotName=dms_slot", "bcpPacketSize"),
    ];

    for (index, (engine_name, endpoint_type, accepted, refused)) in cases.iter().enumerate() {
        let created = emulator
            .ok(
                engine_name,
                "CreateEndpoint",
                &json!({
                    "EndpointIdentifier": format!("settings-client-{index}"),
                    "EndpointType": endpoint_type,
                    "EngineName": engine_name,
                    "ExtraConnectionAttributes": accepted,
                }),
            )
            .await;
        assert_eq!(
            text(&created, "/Endpoint/ExtraConnectionAttributes"),
            *accepted,
            "case {engine_name:?}/{accepted:?}: expected a published setting to be accepted as \
             an attribute, got {created}"
        );

        let (status, response) = emulator
            .call(
                "CreateEndpoint",
                &json!({
                    "EndpointIdentifier": format!("settings-client-refused-{index}"),
                    "EndpointType": endpoint_type,
                    "EngineName": engine_name,
                    "ExtraConnectionAttributes": format!("{refused}=1"),
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, INVALID_PARAMETER_VALUE),
            "case {engine_name:?}/{refused:?}: expected an attribute of another engine's client \
             to refuse the create, got {status} {response}"
        );
        assert_eq!(
            text(&response, "/message"),
            format!("Unsupported value '{refused}' for extra connection attributes"),
            "case {engine_name:?}/{refused:?}: expected DMS's unsupported-value sentence, got \
             {response}"
        );
    }
}

#[tokio::test]
async fn a_setting_the_engines_catalog_states_a_default_for_reports_it() {
    let emulator = Emulator::new();

    // Each row is an engine, one of its settings, and the default the catalog publishes for
    // it: an enum value, a number, and the settings DMS applies no value of its own to, which
    // carry no `DefaultValue` member at all.
    let cases: &[(&str, &str, Option<&str>)] = &[
        // "The default is ssl-encryption" (`RedisSettings$SslSecurityProtocol`), and the login
        // `RedisAuthTypeValue` names for the endpoint's own user name and password.
        ("redis", "SslSecurityProtocol", Some("ssl-encryption")),
        ("redis", "AuthType", Some("auth-role")),
        ("redis", "Port", None),
        ("redis", "AuthUserName", None),
        // "For the default value... \"default\" is \"scram_sha_1\""
        // (`MongoDbSettings$AuthMechanism`), and the login `AuthTypeValue` names for the user
        // name and password an endpoint carries.
        ("mongodb", "AuthMechanism", Some("default")),
        ("mongodb", "AuthType", Some("password")),
        ("mongodb", "ServerName", None),
        // "Specifies how many threads to use to load the data into the MySQL-compatible target
        // database... The default is one" — published by every engine reached with that client
        // and by the Google Cloud SQL one beside it.
        ("mysql", "ParallelLoadThreads", Some("1")),
        ("aurora", "ParallelLoadThreads", Some("1")),
        ("gcp-mysql", "ParallelLoadThreads", Some("1")),
        ("mysql", "MaxFileSize", None),
        // A setting of an engine whose catalog states no default at all.
        ("postgres", "PluginName", None),
        ("babelfish", "TlogAccessMode", None),
        ("sqlserver", "BcpPacketSize", None),
    ];

    for (engine_name, setting, expected) in cases {
        let settings = settings_of(&emulator, engine_name, engine_name).await;
        let entry = setting_named(&settings, setting).unwrap_or_else(|| {
            panic!("case {engine_name:?}/{setting:?}: expected the setting to be published")
        });
        assert_eq!(
            entry.get("DefaultValue").and_then(Value::as_str),
            *expected,
            "case {engine_name:?}/{setting:?}: expected {expected:?}, got {entry}"
        );
    }

    // Wherever a default is published for a setting the model constrains to a value set, it is
    // one of those values: a default a caller could not have sent is no default of the
    // setting. The rows span one engine per settings family.
    let engines = [
        "mysql",
        "gcp-mysql",
        "postgres",
        "oracle",
        "sqlserver",
        "babelfish",
        "sybase",
        "db2",
        "mongodb",
        "docdb",
        "s3",
        "dynamodb",
        "kinesis",
        "kafka",
        "elasticsearch",
        "neptune",
        "redshift",
        "redis",
        "timestream",
        "dms-transfer",
    ];
    for engine_name in engines {
        for entry in settings_of(&emulator, engine_name, engine_name).await {
            let Some(default_value) = entry.get("DefaultValue").and_then(Value::as_str) else {
                continue;
            };
            let Some(values) = entry.pointer("/EnumValues").and_then(Value::as_array) else {
                continue;
            };
            let published: Vec<String> = values.iter().map(|value| text(value, "")).collect();
            assert!(
                published.iter().any(|value| value == default_value),
                "case {engine_name:?}/{:?}: expected a default the setting admits, got \
                 {default_value:?} outside {published:?}",
                text(&entry, "/Name")
            );
        }
    }
}
