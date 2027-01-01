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
//!   [`SERVERLESS_REPLICATION_CONFIG`], [`SERVERLESS_NOT_SUPPORTED`]).
//! * `IntValueMin` and `IntValueMax` are the bounds published for an integer setting, which is
//!   what those members are "of an endpoint setting that is of type int": the `@range` the
//!   model states for the member, and the bounds the engine's own catalog publishes where the
//!   model states none.
//! * `Applicability` is "the relevance or validity of an endpoint setting for an engine name
//!   and its endpoint type" (`EndpointSetting$Applicability`): a RESTRICTION, so it is
//!   reported only for a setting the catalog restricts to one endpoint direction. A setting
//!   valid on every endpoint its engine runs is restricted to nothing and carries no
//!   `Applicability` at all.
//!
//! * `DefaultValue` is "the default value of the endpoint setting if no value is specified
//!   using CreateEndpoint or ModifyEndpoint", which the catalog publishes for the settings it
//!   states one for and for no other setting.
//!
//! Each of those four is a fact about ONE setting of ONE engine rather than about the engine:
//! two settings an engine publishes side by side are configured on different serverless
//! objects, restricted to different endpoint directions and bounded differently. So the engine
//! family carries a ROW per setting ([`PublishedSetting`], reached through
//! [`EngineSettingsFamily::published`]) and the report serializes exactly what that row
//! states, leaving a member the row states nothing for absent. DMS publishes the catalog per
//! `EngineName`, so an engine whose catalog differs from that of the family it shares a
//! settings structure with states its own rows ([`ENGINE_OWN_SETTINGS`]). Where a row states
//! no serverless object, the placement falls back to the shared reading of what the setting
//! configures ([`serverless_object`]), which is itself read per setting name.
//!
//! `Units` is reported for no setting: the model publishes a unit of measure for none of these
//! members in any form this report can read, and a value invented here would be a claim about
//! DMS the service makes nowhere.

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
    // "The MongoDB database name" (`MongoDbSettings$AuthSource`) and "The Babelfish for Aurora
    // PostgreSQL database name for the endpoint" (`PostgreSQLSettings$BabelfishDatabaseName`):
    // a database of the customer's own store, which the report marks sensitive wherever the
    // setting names one.
    "AuthSource",
    "BabelfishDatabaseName",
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
    // "The Amazon Resource Name (ARN) of the IAM role that has access to the Amazon Redshift
    // service" (`RedshiftSettings$ServiceAccessRoleArn`) and the same role for every store DMS
    // reaches through one — the role IS how DMS reaches such a store, so it stands where
    // `ServerName` and `Port` stand for a database. Where the role is instead the endpoint's
    // own way of authenticating to a database ("The IAM role you can use to authenticate when
    // connecting to your endpoint"), that engine's catalog states its placement itself.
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
    /// Whether DMS Serverless runs a replication for this data store at all.
    ///
    /// A store it runs none for has no object of its own to configure: every setting such an
    /// engine publishes is reported as configured on none ([`SERVERLESS_NOT_SUPPORTED`]).
    pub serverless_replication: bool,
    /// What this family's catalog states PER SETTING, one row per setting it states anything
    /// about.
    ///
    /// Each row carries the facts that belong to the setting itself rather than to the engine:
    /// the serverless object the setting is configured on, the endpoint direction it is
    /// restricted to, the bounds its value is admitted between and the value DMS applies when a
    /// create or a modify names none. A setting with no row here, and a row that states nothing
    /// for one of those members, is reported with that member absent — except the serverless
    /// object, which every setting carries and which falls back to the shared reading of what
    /// the setting configures ([`serverless_object`]). The ground of each row is written beside
    /// it: the member's own model documentation where it states the fact, and the catalog DMS
    /// publishes for the engine where the model does not.
    pub published: &'static [PublishedSetting],
}

/// What one engine's catalog states about ONE of the settings it publishes.
///
/// Built from [`setting`] and read by the report through
/// [`EngineSettingsFamily::published`]; every member is stated separately, so a row that
/// states a bound and no direction is reported with the bound and no `Applicability`.
#[derive(Debug)]
pub struct PublishedSetting {
    /// The setting this row is about, as the member is named in the settings structure.
    pub name: &'static str,
    /// The object of DMS Serverless this setting is configured on, where the catalog places it
    /// elsewhere than the shared reading of what the setting configures does.
    pub serverless_object: Option<&'static str>,
    /// The ONE endpoint direction this setting is restricted to, or [`APPLICABILITY_BOTH`] for
    /// a setting the catalog states is valid in either direction — which is no restriction, so
    /// it is reported as no `Applicability` at all.
    pub applicability: Option<&'static str>,
    /// The least value admitted for this setting.
    pub int_value_min: Option<i32>,
    /// The greatest value admitted for this setting.
    pub int_value_max: Option<i32>,
    /// The value DMS applies when a create or a modify names none.
    pub default_value: Option<&'static str>,
}

/// The row for one setting, stating nothing yet: what the catalog publishes is added to it by
/// the builders below, so a row reads as the facts it carries and no others.
pub const fn setting(name: &'static str) -> PublishedSetting {
    PublishedSetting {
        name,
        serverless_object: None,
        applicability: None,
        int_value_min: None,
        int_value_max: None,
        default_value: None,
    }
}

impl PublishedSetting {
    /// The setting as configured on `serverless_object`.
    const fn on(mut self, serverless_object: &'static str) -> Self {
        self.serverless_object = Some(serverless_object);
        self
    }

    /// The setting as restricted to one endpoint direction, or stated valid in either.
    const fn applicable(mut self, applicability: &'static str) -> Self {
        self.applicability = Some(applicability);
        self
    }

    /// The setting as admitted between two bounds.
    const fn bounded(mut self, min: i32, max: i32) -> Self {
        self.int_value_min = Some(min);
        self.int_value_max = Some(max);
        self
    }

    /// The setting as admitted from one bound up, with no published ceiling.
    const fn at_least(mut self, min: i32) -> Self {
        self.int_value_min = Some(min);
        self
    }

    /// The setting as defaulting to the value DMS applies when a request names none.
    const fn defaulting_to(mut self, default_value: &'static str) -> Self {
        self.default_value = Some(default_value);
        self
    }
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
        serverless_replication: true,
        published: &[
            // "Specifies the time zone for the source MySQL database."
            setting("ServerTimezone").applicable(APPLICABILITY_SOURCE_ONLY),
            // "Sets the client statement timeout (in seconds) for a MySQL source endpoint."
            setting("ExecuteTimeout").applicable(APPLICABILITY_SOURCE_ONLY),
            // "Specifies how often to check the binary log for new changes/events when the
            // database is idle" — the binary log DMS reads is the SOURCE's, and the catalog
            // admits a poll interval of one second up to a minute.
            setting("EventsPollInterval")
                .applicable(APPLICABILITY_SOURCE_ONLY)
                .bounded(1, 60),
            // "Specifies the maximum size (in KB) of any .csv file used to transfer data to a
            // MySQL-compatible database" — the data is transferred to the TARGET, and the
            // catalog admits a file of one KB up to the published ceiling.
            setting("MaxFileSize")
                .applicable(APPLICABILITY_TARGET_ONLY)
                .bounded(1, 100_000_000),
            // "Improves performance when loading data into the MySQL-compatible target
            // database... The default is one", and the catalog admits up to five threads.
            setting("ParallelLoadThreads")
                .applicable(APPLICABILITY_TARGET_ONLY)
                .bounded(1, 5)
                .defaulting_to("1"),
            // "Specifies where to migrate source tables on the target".
            setting("TargetDbType").applicable(APPLICABILITY_TARGET_ONLY),
            // "The IAM role you can use to authenticate when connecting to your endpoint": the
            // endpoint's own way of authenticating to the database, which a serverless
            // replication does not use — it authenticates with the secret its migration
            // project names — so the role is configured on no serverless object. The role of
            // a store DMS reaches THROUGH one instead is the connection itself and stays with
            // the data provider, as the shared reading of the connection settings has it.
            setting("ServiceAccessRoleArn").on(SERVERLESS_NOT_SUPPORTED),
        ],
    },
    EngineSettingsFamily {
        engines: &["gcp-mysql"],
        settings: &GcpMySQLSettings::SCHEMA,
        // A MySQL data provider is a MySQL-compatible server wherever it runs.
        data_provider: Some(&MySqlDataProviderSettings::SCHEMA),
        serverless_replication: true,
        published: &[
            // The MySQL-compatible catalog, which this engine reads the same rows of: the poll
            // interval and the time zone are the SOURCE's, the file size and the load threads
            // the TARGET's, and the bounds and the default are the ones the catalog publishes
            // for a MySQL-compatible store.
            setting("EventsPollInterval")
                .applicable(APPLICABILITY_SOURCE_ONLY)
                .bounded(1, 60),
            setting("ServerTimezone").applicable(APPLICABILITY_SOURCE_ONLY),
            setting("MaxFileSize")
                .applicable(APPLICABILITY_TARGET_ONLY)
                .bounded(1, 100_000_000),
            setting("ParallelLoadThreads")
                .applicable(APPLICABILITY_TARGET_ONLY)
                .bounded(1, 5)
                .defaulting_to("1"),
            // "Specifies where to migrate source tables on the target".
            setting("TargetDbType").applicable(APPLICABILITY_TARGET_ONLY),
        ],
    },
    EngineSettingsFamily {
        engines: &["postgres", "aurora-postgresql", "aurora-postgresql-serverless"],
        settings: &PostgreSQLSettings::SCHEMA,
        data_provider: Some(&PostgreSqlDataProviderSettings::SCHEMA),
        serverless_replication: true,
        published: &[
            // "If this value is set to N, you don't have to create tables or triggers on the
            // source database", and the schema the DDL artifacts are written to is that same
            // source's.
            setting("CaptureDdls").applicable(APPLICABILITY_SOURCE_ONLY),
            setting("DdlArtifactsSchema").applicable(APPLICABILITY_SOURCE_ONLY),
            // "prevents idle logical replication slots from holding onto old WAL logs, which
            // can result in storage full situations on the source" — and the schema and the
            // frequency configure that same heartbeat, which the catalog admits from one
            // minute up with no published ceiling.
            setting("HeartbeatEnable").applicable(APPLICABILITY_SOURCE_ONLY),
            setting("HeartbeatSchema").applicable(APPLICABILITY_SOURCE_ONLY),
            setting("HeartbeatFrequency")
                .applicable(APPLICABILITY_SOURCE_ONLY)
                .at_least(1),
            // "Sets the name of a previously created logical replication slot for a change
            // data capture (CDC) load of the PostgreSQL source instance" — and the plugin is
            // the one "to use to create a replication slot".
            setting("SlotName").applicable(APPLICABILITY_SOURCE_ONLY),
            setting("PluginName").applicable(APPLICABILITY_SOURCE_ONLY),
            // "Use the TrimSpaceInChar source endpoint setting to trim data on CHAR and NCHAR
            // data types during migration": how DMS reads a PostgreSQL source's own column
            // types, which DMS Serverless configures on none of its objects — as it does for
            // the data-type mappings and the source filter below.
            setting("TrimSpaceInChar")
                .applicable(APPLICABILITY_SOURCE_ONLY)
                .on(SERVERLESS_NOT_SUPPORTED),
            // "Disables the Unicode source filter with PostgreSQL, for values passed into the
            // Selection rule filter on Source Endpoint column values."
            setting("DisableUnicodeSourceFilter")
                .applicable(APPLICABILITY_SOURCE_ONLY)
                .on(SERVERLESS_NOT_SUPPORTED),
            // "When true, lets PostgreSQL migrate the boolean type as boolean", "When true,
            // DMS migrates JSONB data to CLOB" and "When true, DMS migrates LONG values as
            // VARCHAR": each reads a column of the SOURCE as another type, which DMS
            // Serverless configures nowhere.
            setting("MapBooleanAsBoolean")
                .applicable(APPLICABILITY_SOURCE_ONLY)
                .on(SERVERLESS_NOT_SUPPORTED),
            setting("MapJsonbAsClob")
                .applicable(APPLICABILITY_SOURCE_ONLY)
                .on(SERVERLESS_NOT_SUPPORTED),
            setting("MapLongVarcharAs")
                .applicable(APPLICABILITY_SOURCE_ONLY)
                .on(SERVERLESS_NOT_SUPPORTED),
            // "Specifies whether or not to fail the task when LOB data is truncated" on the
            // source DMS reads the LOB from.
            setting("FailTasksOnLobTruncation").applicable(APPLICABILITY_SOURCE_ONLY),
            // "Specifies the maximum size (in KB) of any .csv file used to transfer data to
            // PostgreSQL" — the data is transferred to the TARGET.
            setting("MaxFileSize").applicable(APPLICABILITY_TARGET_ONLY),
            // "The Babelfish for Aurora PostgreSQL database name for the endpoint" and
            // "Specifies whether to use default or babelfish settings": which dialect DMS
            // speaks to a Babelfish store, configured on no serverless object.
            setting("BabelfishDatabaseName").on(SERVERLESS_NOT_SUPPORTED),
            setting("DatabaseMode").on(SERVERLESS_NOT_SUPPORTED),
            // "Sets the client statement timeout for the PostgreSQL instance, in seconds": for
            // this store the timeout is part of how one replication reads it, so it is the
            // replication configuration's — unlike the MySQL client timeout of the same name.
            setting("ExecuteTimeout").on(SERVERLESS_REPLICATION_CONFIG),
            // "The IAM role arn you can use to authenticate the connection to your endpoint":
            // the endpoint's own way of authenticating to the database, which a serverless
            // replication does not use.
            setting("ServiceAccessRoleArn").on(SERVERLESS_NOT_SUPPORTED),
        ],
    },
    EngineSettingsFamily {
        engines: &["oracle"],
        settings: &OracleSettings::SCHEMA,
        data_provider: Some(&OracleDataProviderSettings::SCHEMA),
        serverless_replication: true,
        published: &[
            // "in order to use the Binary Reader to capture change data for an Amazon RDS for
            // Oracle as the source", on each of the five attributes that reading takes.
            setting("AccessAlternateDirectly").applicable(APPLICABILITY_SOURCE_ONLY),
            setting("UseAlternateFolderForOnline").applicable(APPLICABILITY_SOURCE_ONLY),
            setting("OraclePathPrefix").applicable(APPLICABILITY_SOURCE_ONLY),
            setting("UsePathPrefix").applicable(APPLICABILITY_SOURCE_ONLY),
            setting("ReplacePathPrefix").applicable(APPLICABILITY_SOURCE_ONLY),
            // "For an Oracle source endpoint, your Oracle Automatic Storage Management (ASM)
            // password" — and the server and the user name of that same source reading.
            setting("AsmPassword").applicable(APPLICABILITY_SOURCE_ONLY),
            setting("AsmServer").applicable(APPLICABILITY_SOURCE_ONLY),
            setting("AsmUser").applicable(APPLICABILITY_SOURCE_ONLY),
            // "For an Oracle source endpoint, the transparent data encryption (TDE) password
            // required by DMS to access Oracle redo logs", and the name of that key.
            setting("SecurityDbEncryption").applicable(APPLICABILITY_SOURCE_ONLY),
            setting("SecurityDbEncryptionName").applicable(APPLICABILITY_SOURCE_ONLY),
            // "Use the TrimSpaceInChar source endpoint setting to trim data on CHAR and NCHAR
            // data types during migration."
            setting("TrimSpaceInChar").applicable(APPLICABILITY_SOURCE_ONLY),
            // "If the source is an Oracle Active Data Guard standby database, use this
            // attribute to specify the time..."
            setting("StandbyDelayTime").applicable(APPLICABILITY_SOURCE_ONLY),
            // "This setting is useful in a switchover when you use an Oracle Data Guard
            // database as a source."
            setting("ExtraArchivedLogDestIds").applicable(APPLICABILITY_SOURCE_ONLY),
            // "this attribute helps to increase the commit rate on the Oracle target
            // database".
            setting("DirectPathNoLog").applicable(APPLICABILITY_TARGET_ONLY),
            // "create existing tables or indexes under the same tablespace on the target".
            setting("EnableHomogenousTablespace").applicable(APPLICABILITY_TARGET_ONLY),
            // "Note that the target table cannot have any constraints or indexes."
            setting("DirectPathParallelLoad").applicable(APPLICABILITY_TARGET_ONLY),
        ],
    },
    EngineSettingsFamily {
        // Babelfish answers on the SQL Server wire protocol, so DMS reaches a Babelfish
        // endpoint with its SQL Server client and the endpoint carries that client's settings
        // (`SqlServerAuthenticationMethod` is the authentication it offers), not those of the
        // PostgreSQL server underneath it.
        engines: &[
            "sqlserver",
            "azuredb",
            "azure-sql-managed-instance",
            "babelfish",
        ],
        settings: &MicrosoftSQLServerSettings::SCHEMA,
        data_provider: Some(&MicrosoftSqlServerDataProviderSettings::SCHEMA),
        serverless_replication: true,
        published: &[
            // "Use the TrimSpaceInChar source endpoint setting to right-trim data on CHAR and
            // NCHAR data types during migration."
            setting("TrimSpaceInChar").applicable(APPLICABILITY_SOURCE_ONLY),
            // "DMS only reads changes from transaction log backups and doesn't read from the
            // active transaction log file... it can add some source latency to ongoing
            // replication."
            setting("ReadBackupOnly").applicable(APPLICABILITY_SOURCE_ONLY),
        ],
    },
    EngineSettingsFamily {
        engines: &["sybase"],
        settings: &SybaseSettings::SCHEMA,
        data_provider: Some(&SybaseAseDataProviderSettings::SCHEMA),
        serverless_replication: true,
        // Every member of `SybaseSettings` is a connection parameter, which SAP ASE takes in
        // either direction; none of their docs names a direction, and the catalog states no
        // bound or default for any of them.
        published: &[],
    },
    EngineSettingsFamily {
        engines: &["db2", "db2-zos"],
        settings: &IBMDb2Settings::SCHEMA,
        // `IbmDb2zOsDataProviderSettings` declares the same connection members as the LUW one
        // beside the two Db2 LUW adds, so one shape reads both spellings.
        data_provider: Some(&IbmDb2LuwDataProviderSettings::SCHEMA),
        serverless_replication: true,
        published: &[
            // Every setting this family publishes beside the connection to the store is one
            // DMS Serverless configures on none of its objects: a serverless replication of a
            // Db2 store is configured with the data provider and the migration project alone,
            // so the log it reads from, the staging files it writes and the sizes of both are
            // the endpoint's own and nothing else's.
            //
            // "Enables ongoing replication (CDC) as a BOOLEAN value", and "For ongoing
            // replication (CDC), use CurrentLSN to specify a log sequence number (LSN) where
            // you want the replication to start" — the log DMS reads is the source's.
            setting("SetDataCaptureChanges")
                .applicable(APPLICABILITY_SOURCE_ONLY)
                .on(SERVERLESS_NOT_SUPPORTED),
            setting("CurrentLsn")
                .applicable(APPLICABILITY_SOURCE_ONLY)
                .on(SERVERLESS_NOT_SUPPORTED),
            // "before DMS times out operations performed by DMS on the Db2 target".
            setting("LoadTimeout")
                .applicable(APPLICABILITY_TARGET_ONLY)
                .on(SERVERLESS_NOT_SUPPORTED),
            // "DMS saves any .csv files to the Db2 LUW target that were used to replicate
            // data."
            setting("KeepCsvFiles")
                .applicable(APPLICABILITY_TARGET_ONLY)
                .on(SERVERLESS_NOT_SUPPORTED),
            // "Specifies the maximum size (in KB) of .csv files used to transfer data to Db2
            // LUW" — the data is transferred to the TARGET.
            setting("MaxFileSize")
                .applicable(APPLICABILITY_TARGET_ONLY)
                .on(SERVERLESS_NOT_SUPPORTED),
            // "Maximum number of bytes per read, as a NUMBER value", which the catalog admits
            // from eight KB up with no published ceiling.
            setting("MaxKBytesPerRead")
                .at_least(8)
                .on(SERVERLESS_NOT_SUPPORTED),
            // "The size (in KB) of the in-memory file write buffer used during CDC load to
            // Db2 LUW."
            setting("WriteBufferSize").on(SERVERLESS_NOT_SUPPORTED),
        ],
    },
    EngineSettingsFamily {
        engines: &["mongodb"],
        settings: &MongoDbSettings::SCHEMA,
        data_provider: Some(&MongoDbDataProviderSettings::SCHEMA),
        serverless_replication: true,
        published: &[
            // "The authentication type you use to access the MongoDB source endpoint. When
            // when set to "no", user name and password parameters are not used and can be
            // empty": the catalog publishes the other value `AuthTypeValue` carries, the
            // login an endpoint's user name and password name, as the applied default. How the
            // endpoint authenticates is configured on no serverless object — a serverless
            // replication authenticates with what its migration project's secret names — even
            // though a MongoDB data provider declares members of the same names.
            setting("AuthType")
                .defaulting_to("password")
                .on(SERVERLESS_NOT_SUPPORTED),
            // "For the default value, in MongoDB version 2.x, "default" is "mongodb_cr". For
            // MongoDB version 3.x or later, "default" is "scram_sha_1"": the default is the
            // value `AuthMechanismValue` spells `default`, whichever mechanism the server
            // resolves it to.
            setting("AuthMechanism")
                .defaulting_to("default")
                .on(SERVERLESS_NOT_SUPPORTED),
            // "The MongoDB database name. This setting isn't used when AuthType is set to
            // "no"": the database the login is authenticated against, read with the rest of
            // the authentication.
            setting("AuthSource").on(SERVERLESS_NOT_SUPPORTED),
            // The document-reading settings of a MongoDB source: DMS Serverless configures
            // how it reads a MongoDB source's documents on none of its objects, unlike the
            // DocumentDB source beside it, whose same-named settings a replication carries.
            setting("NestingLevel").on(SERVERLESS_NOT_SUPPORTED),
            setting("ExtractDocId").on(SERVERLESS_NOT_SUPPORTED),
            setting("DocsToInvestigate").on(SERVERLESS_NOT_SUPPORTED),
            // "DMS retrieves the entire document from the MongoDB source during migration."
            setting("UseUpdateLookUp").applicable(APPLICABILITY_SOURCE_ONLY),
            // "DMS only uses this setting if the target endpoint is a DocumentDB elastic
            // cluster."
            setting("ReplicateShardCollections").applicable(APPLICABILITY_TARGET_ONLY),
        ],
    },
    EngineSettingsFamily {
        engines: &["docdb", "documentdb"],
        settings: &DocDbSettings::SCHEMA,
        data_provider: Some(&DocDbDataProviderSettings::SCHEMA),
        serverless_replication: true,
        published: &[
            // "DMS retrieves the entire document from the DocumentDB source during
            // migration."
            setting("UseUpdateLookUp").applicable(APPLICABILITY_SOURCE_ONLY),
            // "Specifies whether the document ID is added to the target table."
            setting("ExtractDocId").applicable(APPLICABILITY_TARGET_ONLY),
            // "DMS only uses this setting if the target endpoint is a DocumentDB elastic
            // cluster."
            setting("ReplicateShardCollections").applicable(APPLICABILITY_TARGET_ONLY),
        ],
    },
    EngineSettingsFamily {
        engines: &["s3"],
        settings: &S3Settings::SCHEMA,
        // `DataProviderSettings` names no data provider for Amazon S3.
        data_provider: None,
        serverless_replication: true,
        published: &[
            // "Specifies how tables are defined in the S3 source files only."
            setting("ExternalTableDefinition").applicable(APPLICABILITY_SOURCE_ONLY),
            // "The delimiter used to separate rows in the .csv file for both source and
            // target", and the column delimiter alongside it.
            setting("CsvRowDelimiter").applicable(APPLICABILITY_BOTH),
            setting("CsvDelimiter").applicable(APPLICABILITY_BOTH),
            // "For an S3 source, when this value is set to true... For an S3 target, an
            // optional parameter used to set behavior to comply with RFC 4180", and the CDC
            // path, whose doc reads both ways as well.
            setting("Rfc4180").applicable(APPLICABILITY_BOTH),
            setting("CdcPath").applicable(APPLICABILITY_BOTH),
            // "An optional parameter to use GZIP to compress the target files."
            setting("CompressionType").applicable(APPLICABILITY_TARGET_ONLY),
            // "causes DMS to add a column with timestamp information to the endpoint data
            // for an Amazon S3 target".
            setting("TimestampColumnName").applicable(APPLICABILITY_TARGET_ONLY),
            // "DMS saves the transaction order for a change data capture (CDC) load on the
            // Amazon S3 target specified by CdcPath."
            setting("PreserveTransactions").applicable(APPLICABILITY_TARGET_ONLY),
            // "the maximum size (in KB) of any .csv file to be created while migrating to an
            // S3 target during full load".
            setting("MaxFileSize").applicable(APPLICABILITY_TARGET_ONLY),
            // "When creating an S3 target endpoint, set DatePartitionTimezone to convert the
            // current UTC time into a specified time zone."
            setting("DatePartitionTimezone").applicable(APPLICABILITY_TARGET_ONLY),
            // "Use the S3 target endpoint setting AddTrailingPaddingCharacter to add padding
            // on string data."
            setting("AddTrailingPaddingCharacter").applicable(APPLICABILITY_TARGET_ONLY),
            // "this parameter uses the task start time as the timestamp column value instead
            // of the time data is written to target".
            setting("UseTaskStartTimeForFullLoadTimestamp").applicable(APPLICABILITY_TARGET_ONLY),
        ],
    },
    EngineSettingsFamily {
        engines: &["dynamodb"],
        settings: &DynamoDbSettings::SCHEMA,
        data_provider: None,
        serverless_replication: true,
        // Amazon DynamoDB is a target only.
        published: &[],
    },
    EngineSettingsFamily {
        engines: &["kinesis"],
        settings: &KinesisSettings::SCHEMA,
        data_provider: None,
        serverless_replication: true,
        // Amazon Kinesis is a target only.
        published: &[],
    },
    EngineSettingsFamily {
        engines: &["kafka"],
        settings: &KafkaSettings::SCHEMA,
        data_provider: None,
        serverless_replication: true,
        // Kafka is a target only.
        published: &[
            // "Specifies using the large integer value with Kafka"
            // (`KafkaSettings$UseLargeIntegerValue`): for a Kafka target the catalog publishes
            // how a large integer travels with the connection to the broker rather than with
            // the replication, unlike the same-named setting of the Kinesis target beside it.
            setting("UseLargeIntegerValue").on(SERVERLESS_DATA_PROVIDER),
        ],
    },
    EngineSettingsFamily {
        engines: &["elasticsearch", "opensearch"],
        settings: &ElasticsearchSettings::SCHEMA,
        data_provider: None,
        serverless_replication: true,
        // The search services are targets only.
        published: &[],
    },
    EngineSettingsFamily {
        engines: &["neptune"],
        settings: &NeptuneSettings::SCHEMA,
        data_provider: None,
        serverless_replication: true,
        // Amazon Neptune is a target only.
        published: &[],
    },
    EngineSettingsFamily {
        engines: &["redshift", "redshift-serverless"],
        settings: &RedshiftSettings::SCHEMA,
        data_provider: Some(&RedshiftDataProviderSettings::SCHEMA),
        serverless_replication: true,
        // Amazon Redshift is a target only.
        published: &[],
    },
    EngineSettingsFamily {
        engines: &["redis"],
        settings: &RedisSettings::SCHEMA,
        data_provider: None,
        // DMS Serverless runs no replication to a Redis target, so every setting a Redis
        // endpoint takes is configured on none of its objects.
        serverless_replication: false,
        // Redis is a target only.
        published: &[
            // "The type of authentication to perform when connecting to a Redis target.
            // Options include none, auth-token, and auth-role... The auth-role option
            // requires AuthUserName and AuthPassword values to be provided": the member's own
            // documentation states the option set rather than a default, and the catalog
            // publishes the login its user name and password name as the applied one.
            setting("AuthType").defaulting_to("auth-role"),
            // "The connection to a Redis target endpoint using Transport Layer Security (TLS).
            // Valid values include plaintext and ssl-encryption. The default is
            // ssl-encryption."
            setting("SslSecurityProtocol").defaulting_to("ssl-encryption"),
        ],
    },
    EngineSettingsFamily {
        engines: &["timestream"],
        settings: &TimestreamSettings::SCHEMA,
        data_provider: None,
        serverless_replication: true,
        // Amazon Timestream is a target only.
        published: &[],
    },
    EngineSettingsFamily {
        engines: &["dms-transfer"],
        settings: &DmsTransferSettings::SCHEMA,
        data_provider: None,
        serverless_replication: true,
        // The transfer endpoint is a source only.
        published: &[
            // "The name of the S3 bucket to use" of a DMS transfer endpoint, which moves a
            // database's own files rather than opening a connection to a store: DMS
            // Serverless runs no transfer, so the bucket is configured on none of its
            // objects — unlike the bucket of an Amazon S3 endpoint, which IS the store.
            setting("BucketName").on(SERVERLESS_NOT_SUPPORTED),
        ],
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

/// The settings structure an endpoint request carries under `member`, matched by its letters and
/// digits alone, as the model spells that shape and the schema whose members say what its
/// settings admit.
///
/// A setting is named by its letters and digits wherever it is carried
/// ([`super::connection_attributes`]), and so is the structure that carries it: an endpoint
/// request carries each structure under a member of the SHAPE's own name
/// (`MicrosoftSQLServerSettings`, `KinesisSettings`, …
/// `smithy_query(query="operation",operation="CreateEndpoint")`), and the model spells that one
/// with the engine's own capitals while a caller writes the same name in plain camel.
pub fn settings_structure_read_as(member: &str) -> Option<(&'static str, &'static Schema)> {
    ENGINE_ENDPOINT_SETTINGS
        .iter()
        .map(|family| family.settings)
        .find(|settings| super::names_one_thing(settings.shape_id().shape_name(), member))
        .map(|settings| (settings.shape_id().shape_name(), settings))
}

/// The setting of `settings` the wire carries under `name` — matched by its LETTERS AND DIGITS
/// alone, since one setting has more than one spelling (the model's leading capital, and the
/// lower camel of the attribute a caller sends) and they name one setting — as the model spells
/// the member, with the value set the model constrains it to.
///
/// `None` for a name that is no setting of that structure, and for a setting the model
/// constrains to no set at all: there is no set to hold such a value to.
pub fn published_setting_value_set(
    settings: &'static Schema,
    name: &str,
) -> Option<(&'static str, &'static [&'static str])> {
    let member = settings.members().iter().copied().find(|member| {
        member
            .member_name()
            .is_some_and(|member_name| super::names_one_thing(member_name, name))
    })?;
    Some((member.member_name()?, enum_values_of(member)?))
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
    /// Which object of DMS Serverless this setting may be configured on, as the engine's
    /// catalog states it for this setting.
    pub serverless_object: &'static str,
    /// The ONE endpoint direction this setting is restricted to, or `None` for a setting
    /// restricted to no direction.
    pub applicability: Option<&'static str>,
    /// The least value admitted for this setting, where a bound is published for it.
    pub int_value_min: Option<i32>,
    /// The greatest value admitted for this setting, where a bound is published for it.
    pub int_value_max: Option<i32>,
    /// The value DMS applies to this setting when a create or a modify names none, for a
    /// setting the engine's catalog publishes a default for.
    pub default_value: Option<&'static str>,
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
            // Carried only where the catalog restricts the setting to one direction: the
            // member reports a restriction, and a setting valid on every endpoint its engine
            // runs is restricted to none.
            applicability: self.applicability.map(str::to_string),
            int_value_min: self.int_value_min,
            int_value_max: self.int_value_max,
            // Carried only for a setting the engine's catalog publishes a default for: the
            // member is "the default value of the endpoint setting if no value is specified",
            // which a setting DMS applies no value of its own to has none of.
            default_value: self.default_value.map(str::to_string),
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
        .filter_map(|member| setting_of(member, family, engine_name))
        .collect()
}

/// What ONE engine's catalog states where it differs from the catalog of the family it shares
/// a settings structure with.
///
/// DMS publishes this catalog per `EngineName`, so two engines reading one settings structure
/// can still place one of their shared settings differently; a row here is read before the
/// family's own ([`EngineSettingsFamily::published`]).
const ENGINE_OWN_SETTINGS: &[(&str, &[PublishedSetting])] = &[(
    "mysql",
    &[
        // "Cleans and recreates table metadata information on the replication instance when a
        // mismatch occurs" (`MySQLSettings$CleanSourceMetadataOnMismatch`): the MySQL catalog
        // publishes the metadata refresh as part of how one replication runs, while the
        // Aurora- and MariaDB-compatible catalogs reading the same settings structure place it
        // on no serverless object.
        setting("CleanSourceMetadataOnMismatch").on(SERVERLESS_REPLICATION_CONFIG),
    ],
)];

/// Which object of DMS Serverless a setting of `family` may be configured on where that
/// family's catalog states none for the setting itself ([`EngineSettingsFamily::published`]),
/// out of the four values this report publishes.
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
/// configuration's. An engine DMS Serverless runs no replication for at all places every
/// setting on none ([`EngineSettingsFamily::serverless_replication`]).
fn serverless_object(name: &str, family: &'static EngineSettingsFamily) -> &'static str {
    if !family.serverless_replication {
        return SERVERLESS_NOT_SUPPORTED;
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
///
/// What the model states about the member — its name, its type, the value set it is
/// constrained to and whether it is `@sensitive` — is read off the member itself; what the
/// engine's catalog states about the SETTING is read off that setting's own row
/// ([`EngineSettingsFamily::published`]), so a member the row states nothing for is reported
/// with that member absent.
fn setting_of(
    member: &'static Schema,
    family: &'static EngineSettingsFamily,
    engine_name: &str,
) -> Option<EndpointSettingRecord> {
    let name = member.member_name()?;
    let published = published_setting(name, family, engine_name);
    let enum_values = enum_values_of(member);
    let (modelled_min, modelled_max) = integer_bounds_of(member);
    let marked_sensitive = member
        .traits()
        .and_then(|traits| traits.get(&aws_smithy_schema::traits::SensitiveTrait::TRAIT_ID))
        .is_some();
    Some(EndpointSettingRecord {
        name,
        setting_type: setting_type_of(member, enum_values.is_some()),
        enum_values,
        sensitive: marked_sensitive || CONNECTION_IDENTITY_SETTINGS.contains(&name),
        serverless_object: published
            .and_then(|published| published.serverless_object)
            .unwrap_or_else(|| serverless_object(name, family)),
        // A restriction to one direction only: a setting the catalog states is valid in either
        // is restricted to neither, and is reported with no `Applicability` at all.
        applicability: published
            .and_then(|published| published.applicability)
            .filter(|applicability| *applicability != APPLICABILITY_BOTH),
        int_value_min: published
            .and_then(|published| published.int_value_min)
            .or(modelled_min),
        int_value_max: published
            .and_then(|published| published.int_value_max)
            .or(modelled_max),
        default_value: published.and_then(|published| published.default_value),
    })
}

/// What the catalog of `engine_name` states about the setting named `name`, or `None` for a
/// setting it states nothing of its own about.
///
/// The engine's own row is read first, then the one the family it shares a settings structure
/// with states ([`ENGINE_OWN_SETTINGS`], [`EngineSettingsFamily::published`]).
fn published_setting(
    name: &str,
    family: &'static EngineSettingsFamily,
    engine_name: &str,
) -> Option<&'static PublishedSetting> {
    ENGINE_OWN_SETTINGS
        .iter()
        .filter(|(engine, _)| engine.eq_ignore_ascii_case(engine_name))
        .flat_map(|(_, published)| published.iter())
        .chain(family.published.iter())
        .find(|published| published.name == name)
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

    /// `Applicability` is a RESTRICTION: it is reported exactly for a setting the engine's
    /// catalog restricts to ONE endpoint direction, and for no other setting.
    #[test]
    fn applicability_is_reported_only_where_the_setting_is_restricted_to_one_direction() {
        for engine in super::super::ENDPOINT_ENGINES {
            let family = family_of(engine.engine_name).expect("the engine's settings family");
            for record in endpoint_setting_catalog(engine.engine_name) {
                let restricted = published_setting(record.name, family, engine.engine_name)
                    .and_then(|published| published.applicability)
                    .filter(|applicability| *applicability != APPLICABILITY_BOTH);
                assert_eq!(
                    record.applicability, restricted,
                    "case {:?}/{:?}: expected the restriction the catalog states, got {:?}",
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

    /// Every row a family states is about a setting that family publishes, and every row an
    /// engine states of its own is about a setting that engine publishes: a name no settings
    /// structure carries would state facts about nothing.
    #[test]
    fn every_published_row_names_a_setting_the_family_publishes() {
        for family in ENGINE_ENDPOINT_SETTINGS {
            let published: Vec<&str> = family
                .settings
                .members()
                .iter()
                .filter_map(|member| member.member_name())
                .collect();
            for row in family.published {
                assert!(
                    published.contains(&row.name),
                    "case {:?}/{:?}: expected a setting the family publishes, got {published:?}",
                    family.engines,
                    row.name
                );
            }
        }
        for (engine_name, rows) in ENGINE_OWN_SETTINGS {
            let published: Vec<&str> = endpoint_setting_catalog(engine_name)
                .iter()
                .map(|record| record.name)
                .collect();
            for row in *rows {
                assert!(
                    published.contains(&row.name),
                    "case {engine_name:?}/{:?}: expected a setting the engine publishes, got \
                     {published:?}",
                    row.name
                );
            }
        }
    }

    /// A bound travels in a member that is "of an endpoint setting that is of type int", so
    /// every setting the catalog bounds is one the report publishes as an integer, and the
    /// least bound is no greater than the greatest.
    #[test]
    fn every_bounded_setting_is_an_integer_setting_bounded_the_right_way_round() {
        for family in ENGINE_ENDPOINT_SETTINGS {
            let catalog = endpoint_setting_catalog(family.engines[0]);
            for row in family
                .published
                .iter()
                .filter(|row| row.int_value_min.is_some() || row.int_value_max.is_some())
            {
                let record = catalog
                    .iter()
                    .find(|record| record.name == row.name)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {:?}/{:?}: expected a setting the family publishes",
                            family.engines, row.name
                        )
                    });
                assert_eq!(
                    record.setting_type,
                    Some(SETTING_TYPE_INTEGER),
                    "case {:?}/{:?}: expected a bound only on an integer setting, got {:?}",
                    family.engines,
                    row.name,
                    record.setting_type
                );
                assert!(
                    match (record.int_value_min, record.int_value_max) {
                        (Some(min), Some(max)) => min <= max,
                        _ => true,
                    },
                    "case {:?}/{:?}: expected the least bound to be no greater than the \
                     greatest, got {:?}..{:?}",
                    family.engines,
                    row.name,
                    record.int_value_min,
                    record.int_value_max
                );
            }
        }
    }

    /// A setting the catalog states no bound for carries none: the members report what the
    /// catalog publishes rather than a bound guessed for every integer.
    #[test]
    fn a_setting_the_catalog_bounds_nowhere_carries_no_bound() {
        for engine in super::super::ENDPOINT_ENGINES {
            let family = family_of(engine.engine_name).expect("the engine's settings family");
            for record in endpoint_setting_catalog(engine.engine_name) {
                let row = published_setting(record.name, family, engine.engine_name);
                if row.is_some_and(|row| row.int_value_min.is_some() || row.int_value_max.is_some())
                {
                    continue;
                }
                let modelled = family
                    .settings
                    .members()
                    .iter()
                    .find(|member| member.member_name() == Some(record.name))
                    .map(|member| integer_bounds_of(member))
                    .unwrap_or((None, None));
                assert_eq!(
                    (record.int_value_min, record.int_value_max),
                    modelled,
                    "case {:?}/{:?}: expected only the bounds the model states, got {:?}..{:?}",
                    engine.engine_name,
                    record.name,
                    record.int_value_min,
                    record.int_value_max
                );
            }
        }
    }

    /// A setting the catalog restricts to no direction carries no `Applicability` at all,
    /// whichever directions DMS runs the engine in.
    #[test]
    fn an_unrestricted_setting_carries_no_applicability() {
        // One row per engine whose published settings the catalog restricts nowhere, spanning
        // engines DMS runs as a target only, as a source only, and in both directions.
        for engine_name in [
            "dynamodb",
            "kinesis",
            "neptune",
            "redshift",
            "timestream",
            "sybase",
        ] {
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
    /// list of names — unless the engine's catalog states that setting's placement itself.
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
                if !declared.contains(&record.name)
                    || published_setting(record.name, family, engine_name)
                        .is_some_and(|published| published.serverless_object.is_some())
                {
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

    /// Every default a family publishes names a setting that family carries, and where that
    /// setting is one the model constrains to a value set the default is one of those values:
    /// a default a caller could not have sent is no default of the setting.
    #[test]
    fn every_default_names_a_setting_the_family_publishes_and_a_value_it_admits() {
        for family in ENGINE_ENDPOINT_SETTINGS {
            let catalog = endpoint_setting_catalog(family.engines[0]);
            for row in family.published {
                let Some(default_value) = row.default_value else {
                    continue;
                };
                let record = catalog.iter().find(|record| record.name == row.name);
                let Some(record) = record else {
                    panic!(
                        "case {:?}/{:?}: expected a setting the family publishes, got none",
                        family.engines, row.name
                    );
                };
                assert_eq!(
                    record.default_value,
                    Some(default_value),
                    "case {:?}/{:?}: expected the documented default to be reported, got {:?}",
                    family.engines,
                    row.name,
                    record.default_value
                );
                assert!(
                    record
                        .enum_values
                        .is_none_or(|values| values.contains(&default_value)),
                    "case {:?}/{:?}: expected a default the setting admits, got \
                     {default_value:?} outside {:?}",
                    family.engines,
                    row.name,
                    record.enum_values
                );
            }
        }
    }

    /// A setting the engine's catalog publishes no default for carries none: the member
    /// reports the value DMS applies when a create names none, which most settings have none
    /// of.
    #[test]
    fn a_setting_the_catalog_publishes_no_default_for_carries_none() {
        for engine in super::super::ENDPOINT_ENGINES {
            let family = family_of(engine.engine_name).expect("the engine's settings family");
            for record in endpoint_setting_catalog(engine.engine_name) {
                let published = published_setting(record.name, family, engine.engine_name)
                    .and_then(|published| published.default_value);
                assert_eq!(
                    record.default_value, published,
                    "case {:?}/{:?}: expected the catalog's own default, got {:?}",
                    engine.engine_name, record.name, record.default_value
                );
            }
        }
    }

    /// An engine that answers on another database's wire protocol publishes the settings of
    /// the client DMS reaches it with, not of the server underneath it.
    #[test]
    fn a_protocol_compatible_engine_reads_the_settings_of_the_protocol_it_answers_on() {
        // Each row is an engine, a setting the structure DMS connects to it with declares, and
        // one declared only by the structure of the store it is built on or compatible with.
        let cases: &[(&str, &str, &str)] = &[
            // Babelfish answers on the SQL Server protocol over a PostgreSQL server.
            ("babelfish", "BcpPacketSize", "BabelfishDatabaseName"),
            // Aurora MySQL and Aurora PostgreSQL answer on their own engines' protocols.
            ("aurora", "ServerTimezone", "SlotName"),
            ("aurora-postgresql", "SlotName", "ServerTimezone"),
            // Azure SQL answers on the SQL Server protocol.
            ("azuredb", "TlogAccessMode", "SlotName"),
            // Amazon DocumentDB is MongoDB-compatible and has its own settings structure.
            ("docdb", "ReplicateShardCollections", "AuthSource"),
        ];
        for (engine_name, published, foreign) in cases {
            let names: Vec<&str> = endpoint_setting_catalog(engine_name)
                .iter()
                .map(|record| record.name)
                .collect();
            assert!(
                names.contains(published),
                "case {engine_name:?}/{published:?}: expected the engine's own setting to be \
                 published, got {names:?}"
            );
            assert!(
                !names.contains(foreign),
                "case {engine_name:?}/{foreign:?}: expected another engine's setting to be \
                 absent, got {names:?}"
            );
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
