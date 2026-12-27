// SPDX-License-Identifier: CC0-1.0

//! The endpoint settings an engine publishes, which is what `DescribeEndpointSettings`
//! reports: "information about the possible endpoint settings available when you create an
//! endpoint for a specific database engine".
//!
//! This is a fact about the SERVICE rather than about an account — the same answer for every
//! account and every Region — so nothing here is stored per request, exactly as the endpoint
//! type catalog beside it is not ([`super::endpoint_types`]).
//!
//! A setting an engine publishes is a MEMBER of that engine's own settings structure in the
//! model (`MySQLSettings` for a MySQL endpoint, `PostgreSQLSettings` for a PostgreSQL one),
//! and that same set is the one [`super::connection_attributes`] holds an endpoint's
//! attribute bag to: both readings go through [`endpoint_settings_schema`], so the report and
//! the guard cannot drift from each other.
//!
//! Each setting is reported as the model declares it:
//!
//! * `Type` is the modelled type of the member, as one of the values
//!   `EndpointSettingTypeValue` publishes (`string`, `boolean`, `integer`, `enum`) — a
//!   member the model constrains to a value set is of type `enum` and carries that set in
//!   `EnumValues`. A member whose shape none of those four values names — a list of
//!   identifiers, say — carries no `Type` at all rather than one the model does not have for
//!   it.
//! * `Sensitive` is reported for EVERY setting — "a value that marks this endpoint setting as
//!   sensitive" (`EndpointSetting$Sensitive`) is a flag a reader redacts by, so a setting it
//!   does not hold for is reported as not sensitive rather than left unanswered. It holds for
//!   the members the model marks `@sensitive` (a password, a secret) and for the settings
//!   whose value is the customer's own connection identity ([`CONNECTION_IDENTITY_SETTINGS`]).
//! * `ServerlessObject` is reported for every setting as well: which object of DMS Serverless
//!   the setting may be configured on, out of the four this service names
//!   ([`SERVERLESS_DATA_PROVIDER`], [`SERVERLESS_MIGRATION_PROJECT`],
//!   [`SERVERLESS_REPLICATION_CONFIG`], [`SERVERLESS_NOT_SUPPORTED`]) — read from the model's
//!   own serverless shapes wherever they state it ([`serverless_object`]).
//! * `IntValueMin` and `IntValueMax` are the bounds the model publishes for an integer
//!   setting (`@range`), which is what those members are "of an endpoint setting that is of
//!   type int".
//! * `Applicability` is "the relevance or validity of an endpoint setting for an engine name
//!   and its endpoint type" (`EndpointSetting$Applicability`): a RESTRICTION, so it is
//!   reported only for a setting whose own documentation restricts it to one endpoint
//!   direction ([`EngineSettingsFamily::applicability`]). A setting valid on every endpoint
//!   its engine runs is restricted to nothing and carries no `Applicability` at all.
//!
//! `Units` and `DefaultValue` are reported for no setting: the model publishes a unit and a
//! default for none of these members in any form this report can read, and a value invented
//! here would be a claim about DMS the service makes nowhere.

use aws_smithy_schema::{Schema, ShapeType};
use aws_smithy_schema_server::constraints::{EnumTrait, RangeTrait};

use crate::ops::types::{
    DmsTransferSettings, DocDbDataProviderSettings, DocDbSettings, DynamoDbSettings,
    ElasticsearchSettings, EndpointSetting, GcpMySQLSettings, IBMDb2Settings,
    IbmDb2LuwDataProviderSettings, KafkaSettings, KinesisSettings,
    MicrosoftSQLServerSettings, MicrosoftSqlServerDataProviderSettings, MongoDbDataProviderSettings,
    MongoDbSettings, MySQLSettings, MySqlDataProviderSettings, NeptuneSettings,
    OracleDataProviderSettings, OracleSettings, PostgreSQLSettings, PostgreSqlDataProviderSettings,
    RedisSettings, RedshiftDataProviderSettings, RedshiftSettings, S3Settings,
    SybaseAseDataProviderSettings, SybaseSettings, TimestreamSettings,
};

/// A setting whose value is text, as `EndpointSettingTypeValue` models it.
pub const SETTING_TYPE_STRING: &str = "string";

/// A setting whose value is a flag, as `EndpointSettingTypeValue` models it.
pub const SETTING_TYPE_BOOLEAN: &str = "boolean";

/// A setting whose value is a whole number, as `EndpointSettingTypeValue` models it.
pub const SETTING_TYPE_INTEGER: &str = "integer";

/// A setting whose value comes from a closed set, as `EndpointSettingTypeValue` models it;
/// the set itself travels in `EndpointSetting$EnumValues`.
pub const SETTING_TYPE_ENUM: &str = "enum";

/// A setting that is valid only on an endpoint DMS migrates data OUT of.
pub const APPLICABILITY_SOURCE_ONLY: &str = "SOURCE_ONLY";

/// A setting that is valid only on an endpoint DMS migrates data INTO.
pub const APPLICABILITY_TARGET_ONLY: &str = "TARGET_ONLY";

/// A setting whose own documentation places it on an endpoint of either direction, which is
/// no restriction at all: such a setting is reported with no `Applicability`.
pub const APPLICABILITY_BOTH: &str = "BOTH";

/// A setting configured on the DMS Serverless DATA PROVIDER — the object that holds how DMS
/// reaches the data store (`CreateDataProvider`, `DataProviderSettings`).
pub const SERVERLESS_DATA_PROVIDER: &str = "DataProvider";

/// A setting configured on the DMS Serverless MIGRATION PROJECT — the object that names, per
/// data provider, the Secrets Manager secret the credentials are read from
/// (`DataProviderDescriptorDefinition`).
pub const SERVERLESS_MIGRATION_PROJECT: &str = "MigrationProject";

/// A setting configured on the DMS Serverless REPLICATION CONFIGURATION — the object that
/// holds how one replication moves the data (`CreateReplicationConfig`).
pub const SERVERLESS_REPLICATION_CONFIG: &str = "ReplicationConfig";

/// A setting DMS Serverless configures on no object of its own.
pub const SERVERLESS_NOT_SUPPORTED: &str = "NotSupported";

/// The settings whose value is the customer's OWN connection identity — the host the data
/// store answers on, the database held on it, or the name it is logged in to with — which the
/// report marks sensitive beside the members the model itself marks `@sensitive`.
///
/// A handle to an Amazon Web Services resource is not one of them: a stream, a bucket or a
/// role ARN names a resource of the account the caller is already authorized in, and the
/// report marks none of those sensitive.
pub const CONNECTION_IDENTITY_SETTINGS: &[&str] = &[
    // "The host name of the endpoint database" (`MySQLSettings$ServerName`), and the ASM
    // server of an Oracle source beside it.
    "ServerName",
    "AsmServer",
    // "broker locations in your Kafka cluster that host your Kafka instance"
    // (`KafkaSettings$Broker`).
    "Broker",
    // "The endpoint for the OpenSearch cluster" (`ElasticsearchSettings$EndpointUri`).
    "EndpointUri",
    // "Database name for the endpoint" (`MySQLSettings$DatabaseName`).
    "DatabaseName",
    // "Endpoint connection user name" (`MySQLSettings$Username`) and the per-engine user
    // names beside it: the ASM user of an Oracle source, the SASL user of a Kafka target and
    // the Redis auth user.
    "Username",
    "AsmUser",
    "SaslUsername",
    "AuthUserName",
];

/// The settings that configure the CONNECTION to the data store rather than the migration of
/// it — the store's own address, the transport security used to reach it, and how DMS
/// authenticates to it.
///
/// A data provider is where the connection to the store is configured, so these are read off
/// it exactly as the members of a modelled data provider settings shape are
/// ([`EngineSettingsFamily::data_provider`]), which is what each entry mirrors: an address
/// stands where `ServerName` and `Port` stand, and the certificate and protocol settings where
/// `SslMode` and `CertificateArn` do.
pub const CONNECTION_SETTINGS: &[&str] = &[
    // "The host name of the endpoint database" and "Endpoint TCP port"
    // (`MySQLSettings$ServerName`, `$Port`), which a modelled data provider declares as its
    // own first two members.
    "ServerName",
    "Port",
    // "The endpoint for the OpenSearch cluster" (`ElasticsearchSettings$EndpointUri`),
    // "broker locations in your Kafka cluster that host your Kafka instance"
    // (`KafkaSettings$Broker`) and "The topic to which you migrate the data"
    // (`KafkaSettings$Topic`) — each the address the store is reached at, where `ServerName`
    // and `Port` stand for a database.
    "EndpointUri",
    "Broker",
    "Topic",
    // "The Amazon Resource Name (ARN) for the Amazon Kinesis Data Streams endpoint"
    // (`KinesisSettings$StreamArn`) — the address of the stream the data is written to.
    "StreamArn",
    // "The name of the Amazon S3 bucket where DMS can temporarily store migrated graph data"
    // and the folder in it (`NeptuneSettings$S3BucketName`, `$S3BucketFolder`), and "The name
    // of the S3 bucket" with its folder for an Amazon S3 store itself
    // (`S3Settings$BucketName`, `$BucketFolder`).
    "S3BucketName",
    "S3BucketFolder",
    "BucketName",
    "BucketFolder",
    // "If you want Identity and Access Management (IAM) authorization enabled for this
    // endpoint" (`NeptuneSettings$IamAuthEnabled`) — how DMS authenticates to the store.
    "IamAuthEnabled",
    // "The Amazon Resource Name (ARN) used by the service access IAM role" — the role DMS
    // reaches the store with, which every engine that needs one publishes.
    "ServiceAccessRoleArn",
    // The transport security of a connection to a Kafka or Redis target: the certificates,
    // the private key, the protocol and the host verification, which stand where a modelled
    // data provider's `SslMode` and `CertificateArn` stand.
    "SslCaCertificateArn",
    "SslClientCertificateArn",
    "SslClientKeyArn",
    "SslEndpointIdentificationAlgorithm",
    "SslSecurityProtocol",
    "SecurityProtocol",
    "SaslMechanism",
    "AuthType",
];

/// The settings that carry the CREDENTIALS an endpoint logs in to the data store with, in
/// clear text.
///
/// Where the engine publishes the Secrets Manager pair ([`MIGRATION_PROJECT_SETTINGS`]), a
/// serverless replication reads the credentials from that secret instead — "You can specify
/// the values for this setting and SecretsManagerSecretId. Or you can specify clear-text
/// values for UserName, Password, ServerName, and Port" — so the clear-text login is
/// configured on no serverless object at all. Where the engine publishes no such secret, the
/// login is part of the connection the data provider holds, exactly as the SSL material beside
/// it is.
pub const CREDENTIAL_SETTINGS: &[&str] = &[
    "Username",
    "Password",
    "AsmUser",
    "AsmPassword",
    "AuthUserName",
    "AuthPassword",
    "SaslUsername",
    "SaslPassword",
    "SslClientKeyPassword",
    "SecurityDbEncryption",
];

/// The setting that names which DATABASE of the store a connection is opened onto.
///
/// It is a data provider's wherever DMS Serverless has a data provider for the engine
/// ([`EngineSettingsFamily::data_provider`]) — it is the object that holds it
/// (`DocDbDataProviderSettings$DatabaseName`). A store DMS Serverless reaches without a data
/// provider has no such object to carry it, so the database a replication writes into is read
/// with the rest of that replication's own configuration.
pub const DATA_STORE_DATABASE_SETTING: &str = "DatabaseName";

/// The settings that name the Secrets Manager secret an endpoint's credentials are read from,
/// which is what a migration project holds per data provider
/// (`DataProviderDescriptorDefinition$SecretsManagerSecretId`,
/// `$SecretsManagerAccessRoleArn`).
pub const MIGRATION_PROJECT_SETTINGS: &[&str] =
    &["SecretsManagerSecretId", "SecretsManagerAccessRoleArn"];

/// The settings DMS Serverless configures on none of its objects, whichever engine publishes
/// them.
pub const SERVERLESS_UNSUPPORTED_SETTINGS: &[&str] = &[
    // "The KMS key identifier that is used to encrypt the content on the replication
    // instance" (`DocDbSettings$KmsKeyId`) and "Cleans and recreates table metadata
    // information on the replication instance when a mismatch occurs"
    // (`MySQLSettings$CleanSourceMetadataOnMismatch`): a serverless replication runs on no
    // replication instance of the account's own, so a setting of one is configured nowhere.
    "KmsKeyId",
    "CleanSourceMetadataOnMismatch",
    // "This attribute allows you to specify the authentication method as 'iam auth'"
    // (`MySQLSettings$AuthenticationMethod`): a serverless replication authenticates with
    // what its migration project names, so the endpoint's own choice is configured nowhere.
    "AuthenticationMethod",
    // "DMS only uses this setting if the target endpoint is a DocumentDB elastic cluster"
    // (`DocDbSettings$ReplicateShardCollections`), "DMS retrieves the entire document from the
    // DocumentDB source during migration" (`$UseUpdateLookUp`) and "OpenSearch and an
    // Elasticsearch cluster only support the _doc documentation type in versions 7. x and
    // later" (`ElasticsearchSettings$UseNewMappingType`): engine features serverless
    // configures nowhere.
    "ReplicateShardCollections",
    "UseUpdateLookUp",
    "UseNewMappingType",
    // "Sets the client statement timeout (in seconds) for a MySQL source endpoint"
    // (`MySQLSettings$ExecuteTimeout`): the timeout of the client DMS opens the connection
    // with, which a serverless replication does not configure.
    "ExecuteTimeout",
];

/// One family of engines and the settings structure they share.
///
/// `Endpoint` models one settings member per engine family, so the engines of one family
/// publish one set of settings: the MySQL-compatible engines read `MySQLSettings`, the
/// PostgreSQL-compatible ones `PostgreSQLSettings`, and the two spellings DMS publishes for
/// one data store (`docdb` and `documentdb`, `elasticsearch` and `opensearch`) read the same
/// shape as each other.
pub struct EngineSettingsFamily {
    /// The engine names of this family, as `CreateEndpoint$EngineName` publishes them.
    pub engines: &'static [&'static str],
    /// The settings structure whose members are the settings these engines publish.
    pub settings: &'static Schema,
    /// The settings structure of the DMS Serverless DATA PROVIDER for this data store, as
    /// `DataProviderSettings` declares one, or `None` for a store that union names no data
    /// provider for.
    ///
    /// A setting this shape declares a member of the same name is one DMS Serverless
    /// configures on a data provider, which is what makes that reading the model's own rather
    /// than a list written out here.
    pub data_provider: Option<&'static Schema>,
    /// The settings of this family DMS Serverless places on another object than the shared
    /// reading of what the setting configures does, each paired with that object.
    ///
    /// A family publishes one only where the data store makes the setting mean something else
    /// than its name does elsewhere, and the reason is written beside each entry.
    pub serverless: &'static [(&'static str, &'static str)],
    /// Whether DMS Serverless runs a replication for this data store at all.
    ///
    /// A store it runs none for has no object of its own to configure: every setting such an
    /// engine publishes is reported as configured on none ([`SERVERLESS_NOT_SUPPORTED`]).
    pub serverless_replication: bool,
    /// The settings of this family whose own documentation places them on ONE endpoint
    /// direction, each paired with that direction.
    ///
    /// A setting absent from this list, and one paired with [`APPLICABILITY_BOTH`], is
    /// restricted to no direction and is reported with no `Applicability`: the list carries
    /// only what the model's own member documentation states, and the quote grounding each
    /// entry is written beside it.
    pub applicability: &'static [(&'static str, &'static str)],
}

/// Every engine an endpoint can be created for, paired with the settings structure whose
/// members are the settings that engine publishes.
///
/// The engine names are the ones `CreateEndpoint$EngineName` publishes (the same catalog
/// [`super::ENDPOINT_ENGINES`] carries), and each is paired with the settings shape whose own
/// doc names that data store.
const ENGINE_ENDPOINT_SETTINGS: &[EngineSettingsFamily] = &[
    EngineSettingsFamily {
        engines: &["mysql", "mariadb", "aurora", "aurora-serverless"],
        settings: &MySQLSettings::SCHEMA,
        // `MariaDbDataProviderSettings` declares the same members as the MySQL one, so one
        // shape reads the whole family.
        data_provider: Some(&MySqlDataProviderSettings::SCHEMA),
        serverless: &[],
        serverless_replication: true,
        applicability: &[
            // "Specifies the time zone for the source MySQL database."
            ("ServerTimezone", APPLICABILITY_SOURCE_ONLY),
            // "Sets the client statement timeout (in seconds) for a MySQL source endpoint."
            ("ExecuteTimeout", APPLICABILITY_SOURCE_ONLY),
            // "Specifies how often to check the binary log for new changes/events when the
            // database is idle" — the binary log DMS reads is the SOURCE's.
            ("EventsPollInterval", APPLICABILITY_SOURCE_ONLY),
            // "Specifies the maximum size (in KB) of any .csv file used to transfer data to a
            // MySQL-compatible database" — the data is transferred to the TARGET.
            ("MaxFileSize", APPLICABILITY_TARGET_ONLY),
            // "Improves performance when loading data into the MySQL-compatible target
            // database."
            ("ParallelLoadThreads", APPLICABILITY_TARGET_ONLY),
            // "Specifies where to migrate source tables on the target".
            ("TargetDbType", APPLICABILITY_TARGET_ONLY),
        ],
    },
    EngineSettingsFamily {
        engines: &["gcp-mysql"],
        settings: &GcpMySQLSettings::SCHEMA,
        // A MySQL data provider is a MySQL-compatible server wherever it runs.
        data_provider: Some(&MySqlDataProviderSettings::SCHEMA),
        serverless: &[],
        serverless_replication: true,
        applicability: &[
            // "Specifies how often to check the binary log for new changes/events when the
            // database is idle" — the binary log DMS reads is the SOURCE's.
            ("EventsPollInterval", APPLICABILITY_SOURCE_ONLY),
            // "Specifies the time zone for the source MySQL database."
            ("ServerTimezone", APPLICABILITY_SOURCE_ONLY),
            // "Specifies the maximum size (in KB) of any .csv file used to transfer data to a
            // MySQL-compatible database" — the data is transferred to the TARGET.
            ("MaxFileSize", APPLICABILITY_TARGET_ONLY),
            // "Improves performance when loading data into the MySQL-compatible target
            // database."
            ("ParallelLoadThreads", APPLICABILITY_TARGET_ONLY),
            // "Specifies where to migrate source tables on the target".
            ("TargetDbType", APPLICABILITY_TARGET_ONLY),
        ],
    },
    EngineSettingsFamily {
        engines: &[
            "postgres",
            "aurora-postgresql",
            "aurora-postgresql-serverless",
            "babelfish",
        ],
        settings: &PostgreSQLSettings::SCHEMA,
        data_provider: Some(&PostgreSqlDataProviderSettings::SCHEMA),
        serverless: &[],
        serverless_replication: true,
        applicability: &[
            // "If this value is set to N, you don't have to create tables or triggers on the
            // source database."
            ("CaptureDdls", APPLICABILITY_SOURCE_ONLY),
            // "prevents idle logical replication slots from holding onto old WAL logs, which
            // can result in storage full situations on the source" — and the schema and the
            // frequency configure that same heartbeat.
            ("HeartbeatEnable", APPLICABILITY_SOURCE_ONLY),
            ("HeartbeatSchema", APPLICABILITY_SOURCE_ONLY),
            ("HeartbeatFrequency", APPLICABILITY_SOURCE_ONLY),
            // "Sets the name of a previously created logical replication slot for a change
            // data capture (CDC) load of the PostgreSQL source instance" — and the plugin is
            // the one "to use to create a replication slot".
            ("SlotName", APPLICABILITY_SOURCE_ONLY),
            ("PluginName", APPLICABILITY_SOURCE_ONLY),
            // "Use the TrimSpaceInChar source endpoint setting to trim data on CHAR and NCHAR
            // data types during migration."
            ("TrimSpaceInChar", APPLICABILITY_SOURCE_ONLY),
            // "Disables the Unicode source filter with PostgreSQL, for values passed into the
            // Selection rule filter on Source Endpoint column values."
            ("DisableUnicodeSourceFilter", APPLICABILITY_SOURCE_ONLY),
            // "Specifies the maximum size (in KB) of any .csv file used to transfer data to
            // PostgreSQL" — the data is transferred to the TARGET.
            ("MaxFileSize", APPLICABILITY_TARGET_ONLY),
            // "You must set this setting on both the source and target endpoints for it to
            // take effect."
            ("MapBooleanAsBoolean", APPLICABILITY_BOTH),
        ],
    },
    EngineSettingsFamily {
        engines: &["oracle"],
        settings: &OracleSettings::SCHEMA,
        data_provider: Some(&OracleDataProviderSettings::SCHEMA),
        serverless: &[],
        serverless_replication: true,
        applicability: &[
            // "in order to use the Binary Reader to capture change data for an Amazon RDS for
            // Oracle as the source", on each of the five attributes that reading takes.
            ("AccessAlternateDirectly", APPLICABILITY_SOURCE_ONLY),
            ("UseAlternateFolderForOnline", APPLICABILITY_SOURCE_ONLY),
            ("OraclePathPrefix", APPLICABILITY_SOURCE_ONLY),
            ("UsePathPrefix", APPLICABILITY_SOURCE_ONLY),
            ("ReplacePathPrefix", APPLICABILITY_SOURCE_ONLY),
            // "For an Oracle source endpoint, your Oracle Automatic Storage Management (ASM)
            // password" — and the server and the user name of that same source reading.
            ("AsmPassword", APPLICABILITY_SOURCE_ONLY),
            ("AsmServer", APPLICABILITY_SOURCE_ONLY),
            ("AsmUser", APPLICABILITY_SOURCE_ONLY),
            // "For an Oracle source endpoint, the transparent data encryption (TDE) password
            // required by DMS to access Oracle redo logs", and the name of that key.
            ("SecurityDbEncryption", APPLICABILITY_SOURCE_ONLY),
            ("SecurityDbEncryptionName", APPLICABILITY_SOURCE_ONLY),
            // "Use the TrimSpaceInChar source endpoint setting to trim data on CHAR and NCHAR
            // data types during migration."
            ("TrimSpaceInChar", APPLICABILITY_SOURCE_ONLY),
            // "If the source is an Oracle Active Data Guard standby database, use this
            // attribute to specify the time..."
            ("StandbyDelayTime", APPLICABILITY_SOURCE_ONLY),
            // "This setting is useful in a switchover when you use an Oracle Data Guard
            // database as a source."
            ("ExtraArchivedLogDestIds", APPLICABILITY_SOURCE_ONLY),
            // "this attribute helps to increase the commit rate on the Oracle target
            // database".
            ("DirectPathNoLog", APPLICABILITY_TARGET_ONLY),
            // "create existing tables or indexes under the same tablespace on the target".
            ("EnableHomogenousTablespace", APPLICABILITY_TARGET_ONLY),
            // "Note that the target table cannot have any constraints or indexes."
            ("DirectPathParallelLoad", APPLICABILITY_TARGET_ONLY),
        ],
    },
    EngineSettingsFamily {
        engines: &["sqlserver", "azuredb", "azure-sql-managed-instance"],
        settings: &MicrosoftSQLServerSettings::SCHEMA,
        data_provider: Some(&MicrosoftSqlServerDataProviderSettings::SCHEMA),
        serverless: &[],
        serverless_replication: true,
        applicability: &[
            // "Use the TrimSpaceInChar source endpoint setting to right-trim data on CHAR and
            // NCHAR data types during migration."
            ("TrimSpaceInChar", APPLICABILITY_SOURCE_ONLY),
            // "DMS only reads changes from transaction log backups and doesn't read from the
            // active transaction log file... it can add some source latency to ongoing
            // replication."
            ("ReadBackupOnly", APPLICABILITY_SOURCE_ONLY),
        ],
    },
    EngineSettingsFamily {
        engines: &["sybase"],
        settings: &SybaseSettings::SCHEMA,
        data_provider: Some(&SybaseAseDataProviderSettings::SCHEMA),
        serverless: &[],
        serverless_replication: true,
        // Every member of `SybaseSettings` is a connection parameter, which SAP ASE takes in
        // either direction; none of their docs names a direction.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["db2", "db2-zos"],
        settings: &IBMDb2Settings::SCHEMA,
        // `IbmDb2zOsDataProviderSettings` declares the same connection members as the LUW one
        // beside the two Db2 LUW adds, so one shape reads both spellings.
        data_provider: Some(&IbmDb2LuwDataProviderSettings::SCHEMA),
        serverless: &[],
        serverless_replication: true,
        applicability: &[
            // "Enables ongoing replication (CDC) as a BOOLEAN value", and "For ongoing
            // replication (CDC), use CurrentLSN to specify a log sequence number (LSN) where
            // you want the replication to start" — the log DMS reads is the source's.
            ("SetDataCaptureChanges", APPLICABILITY_SOURCE_ONLY),
            ("CurrentLsn", APPLICABILITY_SOURCE_ONLY),
            // "before DMS times out operations performed by DMS on the Db2 target".
            ("LoadTimeout", APPLICABILITY_TARGET_ONLY),
            // "DMS saves any .csv files to the Db2 LUW target that were used to replicate
            // data."
            ("KeepCsvFiles", APPLICABILITY_TARGET_ONLY),
            // "Specifies the maximum size (in KB) of .csv files used to transfer data to Db2
            // LUW" — the data is transferred to the TARGET.
            ("MaxFileSize", APPLICABILITY_TARGET_ONLY),
        ],
    },
    EngineSettingsFamily {
        engines: &["mongodb"],
        settings: &MongoDbSettings::SCHEMA,
        data_provider: Some(&MongoDbDataProviderSettings::SCHEMA),
        serverless: &[
            // The document-reading settings of a MongoDB source: DMS Serverless configures
            // how it reads a MongoDB source's documents on none of its objects, unlike the
            // DocumentDB source beside it, whose same-named settings a replication carries.
            ("NestingLevel", SERVERLESS_NOT_SUPPORTED),
            ("ExtractDocId", SERVERLESS_NOT_SUPPORTED),
            ("DocsToInvestigate", SERVERLESS_NOT_SUPPORTED),
        ],
        serverless_replication: true,
        // MongoDB is a source only, so every setting of it is already published for that one
        // direction.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["docdb", "documentdb"],
        settings: &DocDbSettings::SCHEMA,
        data_provider: Some(&DocDbDataProviderSettings::SCHEMA),
        serverless: &[],
        serverless_replication: true,
        applicability: &[
            // "DMS retrieves the entire document from the DocumentDB source during
            // migration."
            ("UseUpdateLookUp", APPLICABILITY_SOURCE_ONLY),
            // "Specifies whether the document ID is added to the target table."
            ("ExtractDocId", APPLICABILITY_TARGET_ONLY),
            // "DMS only uses this setting if the target endpoint is a DocumentDB elastic
            // cluster."
            ("ReplicateShardCollections", APPLICABILITY_TARGET_ONLY),
        ],
    },
    EngineSettingsFamily {
        engines: &["s3"],
        settings: &S3Settings::SCHEMA,
        // `DataProviderSettings` names no data provider for Amazon S3.
        data_provider: None,
        serverless: &[],
        serverless_replication: true,
        applicability: &[
            // "Specifies how tables are defined in the S3 source files only."
            ("ExternalTableDefinition", APPLICABILITY_SOURCE_ONLY),
            // "The delimiter used to separate rows in the .csv file for both source and
            // target", and the column delimiter alongside it.
            ("CsvRowDelimiter", APPLICABILITY_BOTH),
            ("CsvDelimiter", APPLICABILITY_BOTH),
            // "For an S3 source, when this value is set to true... For an S3 target, an
            // optional parameter used to set behavior to comply with RFC 4180", and the CDC
            // path, whose doc reads both ways as well.
            ("Rfc4180", APPLICABILITY_BOTH),
            ("CdcPath", APPLICABILITY_BOTH),
            // "An optional parameter to use GZIP to compress the target files."
            ("CompressionType", APPLICABILITY_TARGET_ONLY),
            // "causes DMS to add a column with timestamp information to the endpoint data
            // for an Amazon S3 target".
            ("TimestampColumnName", APPLICABILITY_TARGET_ONLY),
            // "DMS saves the transaction order for a change data capture (CDC) load on the
            // Amazon S3 target specified by CdcPath."
            ("PreserveTransactions", APPLICABILITY_TARGET_ONLY),
            // "the maximum size (in KB) of any .csv file to be created while migrating to an
            // S3 target during full load".
            ("MaxFileSize", APPLICABILITY_TARGET_ONLY),
            // "When creating an S3 target endpoint, set DatePartitionTimezone to convert the
            // current UTC time into a specified time zone."
            ("DatePartitionTimezone", APPLICABILITY_TARGET_ONLY),
            // "Use the S3 target endpoint setting AddTrailingPaddingCharacter to add padding
            // on string data."
            ("AddTrailingPaddingCharacter", APPLICABILITY_TARGET_ONLY),
            // "this parameter uses the task start time as the timestamp column value instead
            // of the time data is written to target".
            (
                "UseTaskStartTimeForFullLoadTimestamp",
                APPLICABILITY_TARGET_ONLY,
            ),
        ],
    },
    EngineSettingsFamily {
        engines: &["dynamodb"],
        settings: &DynamoDbSettings::SCHEMA,
        data_provider: None,
        serverless: &[],
        serverless_replication: true,
        // Amazon DynamoDB is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["kinesis"],
        settings: &KinesisSettings::SCHEMA,
        data_provider: None,
        serverless: &[],
        serverless_replication: true,
        // Amazon Kinesis is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["kafka"],
        settings: &KafkaSettings::SCHEMA,
        data_provider: None,
        serverless: &[],
        serverless_replication: true,
        // Kafka is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["elasticsearch", "opensearch"],
        settings: &ElasticsearchSettings::SCHEMA,
        data_provider: None,
        serverless: &[],
        serverless_replication: true,
        // The search services are targets only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["neptune"],
        settings: &NeptuneSettings::SCHEMA,
        data_provider: None,
        serverless: &[],
        serverless_replication: true,
        // Amazon Neptune is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["redshift", "redshift-serverless"],
        settings: &RedshiftSettings::SCHEMA,
        data_provider: Some(&RedshiftDataProviderSettings::SCHEMA),
        serverless: &[],
        serverless_replication: true,
        // Amazon Redshift is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["redis"],
        settings: &RedisSettings::SCHEMA,
        data_provider: None,
        serverless: &[],
        // DMS Serverless runs no replication to a Redis target, so every setting a Redis
        // endpoint takes is configured on none of its objects.
        serverless_replication: false,
        // Redis is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["timestream"],
        settings: &TimestreamSettings::SCHEMA,
        data_provider: None,
        serverless: &[],
        serverless_replication: true,
        // Amazon Timestream is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["dms-transfer"],
        settings: &DmsTransferSettings::SCHEMA,
        data_provider: None,
        serverless: &[
            // "The name of the S3 bucket to use" of a DMS transfer endpoint, which moves a
            // database's own files rather than opening a connection to a store: DMS
            // Serverless runs no transfer, so the bucket is configured on none of its
            // objects — unlike the bucket of an Amazon S3 endpoint, which IS the store.
            ("BucketName", SERVERLESS_NOT_SUPPORTED),
        ],
        serverless_replication: true,
        // The transfer endpoint is a source only.
        applicability: &[],
    },
];

/// The family `engine_name` belongs to, or `None` for a value that names no engine this
/// service runs an endpoint for.
fn family_of(engine_name: &str) -> Option<&'static EngineSettingsFamily> {
    ENGINE_ENDPOINT_SETTINGS.iter().find(|family| {
        family
            .engines
            .iter()
            .any(|engine| engine.eq_ignore_ascii_case(engine_name))
    })
}

/// The settings structure whose members are the settings `engine_name` publishes, or `None`
/// for a value that names no engine this service runs an endpoint for.
///
/// The ONE lookup of that structure: both readings of the published set — the names
/// [`super::connection_attributes`] holds an attribute bag to, and the settings this report
/// publishes — go through it, so neither can read an engine's settings off a shape the other
/// does not.
pub fn endpoint_settings_schema(engine_name: &str) -> Option<&'static Schema> {
    family_of(engine_name).map(|family| family.settings)
}

/// One setting of one engine: a member of that engine's settings structure, read as the
/// report publishes it.
#[derive(Debug, Clone)]
pub struct EndpointSettingRecord {
    /// The setting's name, which is the member's own name in the model — and what a
    /// `Marker` resumes the report at, since an engine publishes each setting once.
    pub name: &'static str,
    /// The setting's type as one of the values `EndpointSettingTypeValue` publishes, or
    /// `None` for a member whose shape none of them names.
    pub setting_type: Option<&'static str>,
    /// The values the model constrains this setting to, for a setting of type `enum`.
    pub enum_values: Option<&'static [&'static str]>,
    /// Whether the value of this setting is one a reader redacts: a member the model marks
    /// `@sensitive`, or one whose value is the customer's own connection identity.
    pub sensitive: bool,
    /// Which object of DMS Serverless this setting may be configured on.
    pub serverless_object: &'static str,
    /// The ONE endpoint direction this setting's own documentation restricts it to, or `None`
    /// for a setting restricted to no direction.
    pub applicability: Option<&'static str>,
    /// The least value the model admits for an integer setting.
    pub int_value_min: Option<i32>,
    /// The greatest value the model admits for an integer setting.
    pub int_value_max: Option<i32>,
}

impl EndpointSettingRecord {
    /// This setting as the modelled `EndpointSetting` shape — the ONE projection the catalog
    /// is reported through, so every reader of it sees the same member set.
    pub fn to_shape(&self) -> EndpointSetting {
        EndpointSetting {
            name: Some(self.name.to_string()),
            r#type: self.setting_type.map(str::to_string),
            enum_values: self
                .enum_values
                .map(|values| values.iter().map(|value| (*value).to_string()).collect()),
            // Reported for every setting, true or false: the member is the flag a reader
            // redacts a value by, which an absent member answers for no setting.
            sensitive: Some(self.sensitive),
            units: None,
            serverless_object: Some(self.serverless_object.to_string()),
            // Carried only where the setting's own documentation restricts it to one
            // direction: the member reports a restriction, and a setting valid on every
            // endpoint its engine runs is restricted to none.
            applicability: self.applicability.map(str::to_string),
            int_value_min: self.int_value_min,
            int_value_max: self.int_value_max,
            default_value: None,
        }
    }
}

/// The settings `engine_name` publishes, in the order the model declares them, or an empty
/// catalog for a value that names no engine this service runs an endpoint for.
///
/// An engine the service knows no settings structure for publishes no setting to report, and
/// this report models no error at all, so the answer there is an empty list rather than a
/// refusal — the same reading the endpoint type catalog beside it makes of a question asked
/// about engines it does not carry.
pub fn endpoint_setting_catalog(engine_name: &str) -> Vec<EndpointSettingRecord> {
    let Some(family) = family_of(engine_name) else {
        return Vec::new();
    };
    family
        .settings
        .members()
        .iter()
        .filter_map(|member| setting_of(member, family))
        .collect()
}

/// Which object of DMS Serverless a setting of `family` may be configured on, out of the four
/// values this report publishes.
///
/// The reading is the model's own wherever the model states it: the secret an endpoint's
/// credentials are read from is what a migration project holds per data provider
/// ([`MIGRATION_PROJECT_SETTINGS`]), and a setting the engine's own data provider settings
/// shape declares, or the database it opens a connection onto
/// ([`DATA_STORE_DATABASE_SETTING`]), is one a data provider holds
/// ([`EngineSettingsFamily::data_provider`]). What the model does not state is read off what
/// the setting CONFIGURES: the connection to the store ([`CONNECTION_SETTINGS`]) and the login
/// an engine publishes no secret for ([`CREDENTIAL_SETTINGS`]) are a data provider's, a setting
/// serverless offers on no object at all ([`SERVERLESS_UNSUPPORTED_SETTINGS`]) is on none, and
/// everything else tunes how one replication moves the data, which is the replication
/// configuration's. A family that places one of its settings elsewhere than this reading does
/// says so itself ([`EngineSettingsFamily::serverless`]), and one DMS Serverless runs no
/// replication for at all places every setting on none
/// ([`EngineSettingsFamily::serverless_replication`]).
fn serverless_object(name: &str, family: &'static EngineSettingsFamily) -> &'static str {
    if !family.serverless_replication {
        return SERVERLESS_NOT_SUPPORTED;
    }
    if let Some((_, object)) = family
        .serverless
        .iter()
        .find(|(setting, _)| *setting == name)
    {
        return object;
    }
    if MIGRATION_PROJECT_SETTINGS.contains(&name) {
        return SERVERLESS_MIGRATION_PROJECT;
    }
    if CREDENTIAL_SETTINGS.contains(&name) {
        // Read from the secret where the engine publishes one, and part of the connection
        // where it publishes none.
        return if publishes_a_secret(family) {
            SERVERLESS_NOT_SUPPORTED
        } else {
            SERVERLESS_DATA_PROVIDER
        };
    }
    if CONNECTION_SETTINGS.contains(&name) {
        return SERVERLESS_DATA_PROVIDER;
    }
    let on_data_provider = family.data_provider.is_some_and(|settings| {
        name == DATA_STORE_DATABASE_SETTING
            || settings
                .members()
                .iter()
                .any(|member| member.member_name() == Some(name))
    });
    if on_data_provider {
        return SERVERLESS_DATA_PROVIDER;
    }
    if SERVERLESS_UNSUPPORTED_SETTINGS.contains(&name) {
        return SERVERLESS_NOT_SUPPORTED;
    }
    SERVERLESS_REPLICATION_CONFIG
}

/// Whether this family publishes the Secrets Manager pair, which is what makes a serverless
/// replication read the endpoint's credentials from a secret rather than from the endpoint.
fn publishes_a_secret(family: &'static EngineSettingsFamily) -> bool {
    family.settings.members().iter().any(|member| {
        member
            .member_name()
            .is_some_and(|name| MIGRATION_PROJECT_SETTINGS.contains(&name))
    })
}

/// One member of a settings structure, read as a setting of the engine, or `None` for a
/// member carrying no name to publish it under.
fn setting_of(
    member: &'static Schema,
    family: &'static EngineSettingsFamily,
) -> Option<EndpointSettingRecord> {
    let name = member.member_name()?;
    let enum_values = enum_values_of(member);
    let (int_value_min, int_value_max) = integer_bounds_of(member);
    let marked_sensitive = member
        .traits()
        .and_then(|traits| traits.get(&aws_smithy_schema::traits::SensitiveTrait::TRAIT_ID))
        .is_some();
    Some(EndpointSettingRecord {
        name,
        setting_type: setting_type_of(member, enum_values.is_some()),
        enum_values,
        sensitive: marked_sensitive || CONNECTION_IDENTITY_SETTINGS.contains(&name),
        serverless_object: serverless_object(name, family),
        applicability: family
            .applicability
            .iter()
            .find(|(setting, _)| *setting == name)
            .map(|(_, applicability)| *applicability)
            .filter(|applicability| *applicability != APPLICABILITY_BOTH),
        int_value_min,
        int_value_max,
    })
}

/// The values the model constrains a member to, for a member it constrains to a set at all.
///
/// An `enum` shape and a `string` carrying the older value-set trait are both captured on the
/// member's schema as the one value set, which is what makes this reading cover each spelling
/// the model writes a closed set in.
fn enum_values_of(member: &Schema) -> Option<&'static [&'static str]> {
    let captured = member.traits()?.get(&EnumTrait::TRAIT_ID)?;
    let values = captured.as_any().downcast_ref::<EnumTrait>()?.values;
    (!values.is_empty()).then_some(values)
}

/// The type the report publishes a member under, as one of the values
/// `EndpointSettingTypeValue` carries, or `None` for a member whose shape none of them names.
///
/// A member constrained to a value set is of type `enum` whatever it encodes as, since the
/// set is what a caller has to choose from.
fn setting_type_of(member: &Schema, constrained_to_a_set: bool) -> Option<&'static str> {
    if constrained_to_a_set {
        return Some(SETTING_TYPE_ENUM);
    }
    match member.shape_type() {
        ShapeType::Boolean => Some(SETTING_TYPE_BOOLEAN),
        ShapeType::Byte | ShapeType::Short | ShapeType::Integer | ShapeType::Long => {
            Some(SETTING_TYPE_INTEGER)
        }
        ShapeType::String => Some(SETTING_TYPE_STRING),
        _ => None,
    }
}

/// The bounds the model publishes for an integer member, each as far as the model states it.
///
/// A bound is reported only for a member the report can call an integer setting: the two
/// members are "of an endpoint setting that is of type int", so a bound on anything else has
/// no member to travel in. A bound the model states outside the range an `IntegerOptional`
/// can carry is left absent rather than reported clamped.
fn integer_bounds_of(member: &Schema) -> (Option<i32>, Option<i32>) {
    if setting_type_of(member, false) != Some(SETTING_TYPE_INTEGER) {
        return (None, None);
    }
    let bounds = member
        .traits()
        .and_then(|traits| traits.get(&RangeTrait::TRAIT_ID))
        .and_then(|captured| captured.as_any().downcast_ref::<RangeTrait>());
    let Some(bounds) = bounds else {
        return (None, None);
    };
    (as_integer_bound(bounds.min), as_integer_bound(bounds.max))
}

/// A `@range` bound as the `IntegerOptional` the report carries it in, or `None` for one that
/// does not fit in it.
fn as_integer_bound(bound: Option<f64>) -> Option<i32> {
    let bound = bound?;
    (bound.fract() == 0.0 && bound >= f64::from(i32::MIN) && bound <= f64::from(i32::MAX))
        .then_some(bound as i32)
}

/// The page size `DescribeEndpointSettings` uses for `max_records`, or the reason the request
/// is refused.
///
/// This report's own member doc publishes neither a default nor a range — unlike the describes
/// whose docs publish "Default: 100" and "Constraints: Minimum 20, maximum 100" — so the only
/// value refused is one that could not page at all: a page holds at least one setting. A
/// request that names no size is served the default every DMS report shares
/// ([`super::DEFAULT_MAX_RECORDS`]).
pub fn endpoint_setting_page_size(max_records: Option<i32>) -> Result<usize, String> {
    let requested = max_records.unwrap_or(super::DEFAULT_MAX_RECORDS);
    usize::try_from(requested)
        .ok()
        .filter(|size| *size > 0)
        .ok_or_else(|| format!("MaxRecords {requested} must be at least 1"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every engine an endpoint can be created for publishes the settings of its own
    /// settings structure, and the report and the attribute guard read ONE set.
    #[test]
    fn every_engine_publishes_its_own_settings_structure() {
        for engine in super::super::ENDPOINT_ENGINES {
            let catalog = endpoint_setting_catalog(engine.engine_name);
            assert!(
                !catalog.is_empty(),
                "case {:?}: expected the engine to publish its settings, got none",
                engine.engine_name
            );
            let names = super::super::endpoint_setting_names(engine.engine_name);
            let published: Vec<&str> = catalog.iter().map(|record| record.name).collect();
            assert_eq!(
                names.as_deref(),
                Some(published.as_slice()),
                "case {:?}: expected the report and the attribute guard to read one set",
                engine.engine_name
            );
        }
    }

    /// The type of every reported setting is one of the four the model publishes.
    #[test]
    fn every_reported_type_is_one_the_model_publishes() {
        // The value set of `EndpointSettingTypeValue`, as `smithy_query(query="shape",
        // shape="EndpointSettingTypeValue")` publishes it.
        const SETTING_TYPES: &[&str] = &[
            SETTING_TYPE_STRING,
            SETTING_TYPE_BOOLEAN,
            SETTING_TYPE_INTEGER,
            SETTING_TYPE_ENUM,
        ];
        for engine in super::super::ENDPOINT_ENGINES {
            for record in endpoint_setting_catalog(engine.engine_name) {
                if let Some(setting_type) = record.setting_type {
                    assert!(
                        SETTING_TYPES.contains(&setting_type),
                        "case {:?}/{:?}: expected a modelled setting type, got {setting_type:?}",
                        engine.engine_name,
                        record.name
                    );
                }
            }
        }
    }

    /// A setting of type `enum` carries its value set, and a setting of any other type
    /// carries none.
    #[test]
    fn a_value_set_is_carried_exactly_where_the_type_is_enum() {
        for engine in super::super::ENDPOINT_ENGINES {
            for record in endpoint_setting_catalog(engine.engine_name) {
                assert_eq!(
                    record.setting_type == Some(SETTING_TYPE_ENUM),
                    record.enum_values.is_some(),
                    "case {:?}/{:?}: expected the value set and the enum type together, got \
                     {record:?}",
                    engine.engine_name,
                    record.name
                );
            }
        }
    }

    /// `Applicability` is a RESTRICTION: it is reported exactly for a setting whose own
    /// documentation places it on ONE endpoint direction, and for no other setting.
    #[test]
    fn applicability_is_reported_only_where_the_setting_is_restricted_to_one_direction() {
        for engine in super::super::ENDPOINT_ENGINES {
            let family = family_of(engine.engine_name).expect("the engine's settings family");
            for record in endpoint_setting_catalog(engine.engine_name) {
                let restricted = family
                    .applicability
                    .iter()
                    .find(|(setting, _)| *setting == record.name)
                    .map(|(_, applicability)| *applicability)
                    .filter(|applicability| *applicability != APPLICABILITY_BOTH);
                assert_eq!(
                    record.applicability, restricted,
                    "case {:?}/{:?}: expected the restriction the setting's own documentation \
                     states, got {:?}",
                    engine.engine_name, record.name, record.applicability
                );
                assert!(
                    record.applicability.is_none_or(|applicability| {
                        [APPLICABILITY_SOURCE_ONLY, APPLICABILITY_TARGET_ONLY]
                            .contains(&applicability)
                    }),
                    "case {:?}/{:?}: expected one endpoint direction, got {:?}",
                    engine.engine_name,
                    record.name,
                    record.applicability
                );
            }
        }
    }

    /// Every setting a family restricts is one that family publishes: a name no settings
    /// structure of the family carries would restrict nothing.
    #[test]
    fn every_restricted_setting_is_one_the_family_publishes() {
        for family in ENGINE_ENDPOINT_SETTINGS {
            let published: Vec<&str> = family
                .settings
                .members()
                .iter()
                .filter_map(|member| member.member_name())
                .collect();
            for (setting, _) in family.applicability {
                assert!(
                    published.contains(setting),
                    "case {:?}/{setting:?}: expected a setting the family publishes, got \
                     {published:?}",
                    family.engines
                );
            }
        }
    }

    /// A setting no documentation restricts to one direction carries no `Applicability` at
    /// all, whichever directions DMS runs the engine in.
    #[test]
    fn an_unrestricted_setting_carries_no_applicability() {
        // One row per engine whose published settings their own documentation restricts
        // nowhere, spanning engines DMS runs as a target only, as a source only, and in both
        // directions.
        for engine_name in ["dynamodb", "kinesis", "neptune", "redshift", "mongodb", "sybase"] {
            for record in endpoint_setting_catalog(engine_name) {
                assert_eq!(
                    record.applicability, None,
                    "case {engine_name:?}/{:?}: expected no restriction, got {:?}",
                    record.name, record.applicability
                );
            }
        }
    }

    /// Every setting reports which DMS Serverless object it is configured on, and that is one
    /// of the four values the report publishes.
    #[test]
    fn every_setting_is_placed_on_one_serverless_object() {
        for engine in super::super::ENDPOINT_ENGINES {
            for record in endpoint_setting_catalog(engine.engine_name) {
                assert!(
                    [
                        SERVERLESS_DATA_PROVIDER,
                        SERVERLESS_MIGRATION_PROJECT,
                        SERVERLESS_REPLICATION_CONFIG,
                        SERVERLESS_NOT_SUPPORTED
                    ]
                    .contains(&record.serverless_object),
                    "case {:?}/{:?}: expected a serverless object, got {:?}",
                    engine.engine_name,
                    record.name,
                    record.serverless_object
                );
            }
        }
    }

    /// A setting the engine's own data provider settings shape declares is placed on a data
    /// provider, whatever its name: the placement is read off the model rather than off a
    /// list of names.
    #[test]
    fn a_setting_the_engines_data_provider_declares_is_placed_on_one() {
        for family in ENGINE_ENDPOINT_SETTINGS {
            let Some(data_provider) = family.data_provider else {
                continue;
            };
            let declared: Vec<&str> = data_provider
                .members()
                .iter()
                .filter_map(|member| member.member_name())
                .collect();
            let engine_name = family.engines[0];
            for record in endpoint_setting_catalog(engine_name) {
                if !declared.contains(&record.name) {
                    continue;
                }
                assert_eq!(
                    record.serverless_object, SERVERLESS_DATA_PROVIDER,
                    "case {engine_name:?}/{:?}: expected a setting the data provider declares \
                     to be placed on it, got {:?}",
                    record.name, record.serverless_object
                );
            }
        }
    }

    #[test]
    fn an_engine_the_service_runs_no_endpoint_for_publishes_nothing() {
        for engine_name in ["sqlite", "", "MYSQL-UNKNOWN"] {
            let catalog = endpoint_setting_catalog(engine_name);
            assert!(
                catalog.is_empty(),
                "case {engine_name:?}: expected no settings at all, got {catalog:?}"
            );
        }
    }

    #[test]
    fn only_a_size_that_cannot_page_is_refused() {
        // The rows span the forms of the member: absent, each bound of a page that holds
        // something, and the values that could not page at all.
        let cases: &[(Option<i32>, Option<usize>)] = &[
            (None, Some(super::super::DEFAULT_MAX_RECORDS as usize)),
            (Some(1), Some(1)),
            (Some(7), Some(7)),
            (Some(1000), Some(1000)),
            (Some(0), None),
            (Some(-1), None),
        ];
        for (max_records, expected) in cases {
            let size = endpoint_setting_page_size(*max_records).ok();
            assert_eq!(
                size, *expected,
                "case {max_records:?}: expected {expected:?}, got {size:?}"
            );
        }
    }
}
