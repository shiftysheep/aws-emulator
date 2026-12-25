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
//! * `Sensitive` marks the settings the model marks `@sensitive` (a password, a secret), and
//!   is absent on the rest: the member is "a value that marks this endpoint setting as
//!   sensitive" (`EndpointSetting$Sensitive`), so it is carried where the marking holds.
//! * `IntValueMin` and `IntValueMax` are the bounds the model publishes for an integer
//!   setting (`@range`), which is what those members are "of an endpoint setting that is of
//!   type int".
//! * `Applicability` is "the relevance or validity of an endpoint setting for an engine name
//!   and its endpoint type" (`EndpointSetting$Applicability`): the endpoint direction the
//!   setting is valid in, which is the direction the setting's own documentation restricts it
//!   to ([`EngineSettingsFamily::applicability`]) and otherwise the directions DMS runs that
//!   engine in at all ([`super::ENDPOINT_ENGINES`]).
//!
//! `Units` and `DefaultValue` are reported for no setting: the model publishes a unit and a
//! default for none of these members in any form this report can read, and a value invented
//! here would be a claim about DMS the service makes nowhere.

use aws_smithy_schema::{Schema, ShapeType};
use aws_smithy_schema_server::constraints::{EnumTrait, RangeTrait};

use crate::ops::types::{
    DmsTransferSettings, DocDbSettings, DynamoDbSettings, ElasticsearchSettings, EndpointSetting,
    GcpMySQLSettings, IBMDb2Settings, KafkaSettings, KinesisSettings, MicrosoftSQLServerSettings,
    MongoDbSettings, MySQLSettings, NeptuneSettings, OracleSettings, PostgreSQLSettings,
    RedisSettings, RedshiftSettings, S3Settings, SybaseSettings, TimestreamSettings,
};

use super::endpoint_types::{ENDPOINT_TYPE_SOURCE, ENDPOINT_TYPE_TARGET};
use super::engine_display_name;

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

/// A setting that is valid on an endpoint of either direction.
pub const APPLICABILITY_BOTH: &str = "BOTH";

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
    /// The settings of this family whose own documentation restricts them to ONE endpoint
    /// direction, each paired with that direction.
    ///
    /// A setting absent from this list is published for every direction DMS runs the engine
    /// in: the list carries only what the model's own member documentation states, and the
    /// quote grounding each entry is written beside it.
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
        applicability: &[
            // "Specifies the time zone for the source MySQL database."
            ("ServerTimezone", APPLICABILITY_SOURCE_ONLY),
            // "Sets the client statement timeout (in seconds) for a MySQL source endpoint."
            ("ExecuteTimeout", APPLICABILITY_SOURCE_ONLY),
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
        // Google Cloud SQL for MySQL is a source only, so every setting of it is already
        // published for that one direction.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &[
            "postgres",
            "aurora-postgresql",
            "aurora-postgresql-serverless",
            "babelfish",
        ],
        settings: &PostgreSQLSettings::SCHEMA,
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
        // Every member of `SybaseSettings` is a connection parameter, which SAP ASE takes in
        // either direction; none of their docs names a direction.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["db2", "db2-zos"],
        settings: &IBMDb2Settings::SCHEMA,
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
        // MongoDB is a source only, so every setting of it is already published for that one
        // direction.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["docdb", "documentdb"],
        settings: &DocDbSettings::SCHEMA,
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
        // Amazon DynamoDB is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["kinesis"],
        settings: &KinesisSettings::SCHEMA,
        // Amazon Kinesis is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["kafka"],
        settings: &KafkaSettings::SCHEMA,
        // Kafka is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["elasticsearch", "opensearch"],
        settings: &ElasticsearchSettings::SCHEMA,
        // The search services are targets only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["neptune"],
        settings: &NeptuneSettings::SCHEMA,
        // Amazon Neptune is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["redshift", "redshift-serverless"],
        settings: &RedshiftSettings::SCHEMA,
        // Amazon Redshift is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["redis"],
        settings: &RedisSettings::SCHEMA,
        // Redis is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["timestream"],
        settings: &TimestreamSettings::SCHEMA,
        // Amazon Timestream is a target only.
        applicability: &[],
    },
    EngineSettingsFamily {
        engines: &["dms-transfer"],
        settings: &DmsTransferSettings::SCHEMA,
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
    /// Whether the model marks this setting `@sensitive`.
    pub sensitive: bool,
    /// The endpoint direction this setting is valid in.
    pub applicability: &'static str,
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
            // Carried where the marking holds and absent where it does not: the member marks
            // a setting as sensitive rather than reporting a flag for every setting.
            sensitive: self.sensitive.then_some(true),
            units: None,
            applicability: Some(self.applicability.to_string()),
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
    let directions = engine_endpoint_directions(engine_name);
    family
        .settings
        .members()
        .iter()
        .filter_map(|member| setting_of(member, family, directions))
        .collect()
}

/// The directions DMS runs `engine_name` in at all, as the endpoint type catalog publishes
/// them: an engine listed in one direction only is valid in that one, an engine listed in
/// both is valid in both.
///
/// A second SPELLING of an engine is the same data store, which the type catalog publishes
/// once ("documentdb is docdb's other spelling"), so a spelling is resolved through the
/// expanded name both spellings share.
fn engine_endpoint_directions(engine_name: &str) -> &'static str {
    let display_name = engine_display_name(engine_name);
    let mut source = false;
    let mut target = false;
    for entry in super::ENDPOINT_ENGINES {
        if engine_display_name(entry.engine_name) != display_name {
            continue;
        }
        match entry.endpoint_type {
            ENDPOINT_TYPE_SOURCE => source = true,
            ENDPOINT_TYPE_TARGET => target = true,
            _ => {}
        }
    }
    match (source, target) {
        (true, false) => APPLICABILITY_SOURCE_ONLY,
        (false, true) => APPLICABILITY_TARGET_ONLY,
        _ => APPLICABILITY_BOTH,
    }
}

/// One member of a settings structure, read as a setting of the engine, or `None` for a
/// member carrying no name to publish it under.
///
/// `directions` is what the engine itself is run in, which a setting whose own documentation
/// restricts it to one direction narrows.
fn setting_of(
    member: &'static Schema,
    family: &'static EngineSettingsFamily,
    directions: &'static str,
) -> Option<EndpointSettingRecord> {
    let name = member.member_name()?;
    let enum_values = enum_values_of(member);
    let (int_value_min, int_value_max) = integer_bounds_of(member);
    Some(EndpointSettingRecord {
        name,
        setting_type: setting_type_of(member, enum_values.is_some()),
        enum_values,
        sensitive: member
            .traits()
            .and_then(|traits| traits.get(&aws_smithy_schema::traits::SensitiveTrait::TRAIT_ID))
            .is_some(),
        applicability: family
            .applicability
            .iter()
            .find(|(setting, _)| *setting == name)
            .map_or(directions, |(_, applicability)| applicability),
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

    /// Every reported applicability is a direction, and a setting the family restricts
    /// carries the restricted direction while every other carries the engine's own.
    #[test]
    fn applicability_is_the_direction_the_setting_is_valid_in() {
        for engine in super::super::ENDPOINT_ENGINES {
            let family = family_of(engine.engine_name).expect("the engine's settings family");
            let directions = engine_endpoint_directions(engine.engine_name);
            for record in endpoint_setting_catalog(engine.engine_name) {
                let restricted = family
                    .applicability
                    .iter()
                    .find(|(setting, _)| *setting == record.name)
                    .map(|(_, applicability)| *applicability);
                assert_eq!(
                    record.applicability,
                    restricted.unwrap_or(directions),
                    "case {:?}/{:?}: expected the direction the setting is valid in",
                    engine.engine_name,
                    record.name
                );
                assert!(
                    [
                        APPLICABILITY_SOURCE_ONLY,
                        APPLICABILITY_TARGET_ONLY,
                        APPLICABILITY_BOTH
                    ]
                    .contains(&record.applicability),
                    "case {:?}/{:?}: expected an endpoint direction, got {:?}",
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

    /// An engine DMS runs in one direction only publishes every setting for that direction,
    /// unless the setting's own documentation restricts it.
    #[test]
    fn an_engine_of_one_direction_publishes_its_settings_for_that_direction() {
        // One row per direction a one-way engine runs in, naming engines the issue did not
        // cite.
        let cases: &[(&str, &str)] = &[
            ("dynamodb", APPLICABILITY_TARGET_ONLY),
            ("kinesis", APPLICABILITY_TARGET_ONLY),
            ("neptune", APPLICABILITY_TARGET_ONLY),
            ("redshift", APPLICABILITY_TARGET_ONLY),
            ("mongodb", APPLICABILITY_SOURCE_ONLY),
            ("gcp-mysql", APPLICABILITY_SOURCE_ONLY),
            ("dms-transfer", APPLICABILITY_SOURCE_ONLY),
        ];
        for (engine_name, expected) in cases {
            for record in endpoint_setting_catalog(engine_name) {
                assert_eq!(
                    record.applicability, *expected,
                    "case {engine_name:?}/{:?}: expected {expected:?}, got {:?}",
                    record.name, record.applicability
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
