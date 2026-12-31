// SPDX-License-Identifier: CC0-1.0

//! The EFFECTIVE engine settings an endpoint runs with, and the one name-value string DMS
//! publishes them as.
//!
//! A `CreateEndpoint` request names some of the settings its engine publishes and leaves the
//! rest unnamed. The endpoint still runs with a value for every setting DMS states a default
//! for — "the default value of the endpoint setting if no value is specified using
//! CreateEndpoint or ModifyEndpoint" (`EndpointSetting$DefaultValue`) — so a read of the
//! endpoint reports the SUPPLIED value where the request named one and the DEFAULT where it
//! did not. The settings structure a response carries is the endpoint's effective
//! configuration, not an echo of the request's bag.
//!
//! The same effective configuration is what the endpoint's `ExtraConnectionAttributes`
//! string publishes: "Additional attributes associated with the connection. Each attribute is
//! specified as a name-value pair associated by an equal sign (=). Multiple attributes are
//! separated by a semicolon (;) with no additional white space"
//! (`CreateEndpoint$ExtraConnectionAttributes`). An endpoint whose attributes the request did
//! not write itself carries the bag DMS rendered from the settings it resolved — the names
//! ascending, each pair closed by its semicolon — which is the only place the merged
//! configuration is published as one value. A bag the request DID write is the caller's and
//! is reported back as written.
//!
//! Two readings are per-engine facts and are written out per engine family here, because
//! which settings DMS states a default for and which attribute names it publishes them under
//! belong to the engine rather than to endpoints in general:
//!
//! * the defaults ([`effective_s3_settings`], [`effective_mongo_db_settings`]), each one the
//!   default that setting's own model documentation states;
//! * the attribute names the bag is rendered under ([`S3_RENDERED_ATTRIBUTES`],
//!   [`MONGO_DB_RENDERED_ATTRIBUTES`]), which are the settings' own names in the lower-camel
//!   spelling an attribute is written in ("Example: `eventsPollInterval=5;`", the spelling
//!   [`super::connection_attributes`] already admits a bag's names in).
//!
//! An engine this module states neither for renders no bag at all: an attribute string
//! invented for it would be a claim about names DMS publishes nowhere.

use crate::ops::types::{DocDbSettings, Endpoint, MongoDbSettings, S3Settings};

/// "Either set this parameter to NONE (the default) or don't use it to leave the files
/// uncompressed" (`S3Settings$CompressionType`), in the spelling that sentence writes.
pub const S3_DEFAULT_COMPRESSION_TYPE: &str = "NONE";

/// "The delimiter used to separate columns in the .csv file for both source and target. The
/// default is a comma" (`S3Settings$CsvDelimiter`).
pub const S3_DEFAULT_CSV_DELIMITER: &str = ",";

/// "The delimiter used to separate rows in the .csv file for both source and target. The
/// default is a carriage return (\n)" (`S3Settings$CsvRowDelimiter`), written as that doc
/// writes it: the two characters of the escape, which is also how a caller writes the
/// delimiter into an attribute bag.
pub const S3_DEFAULT_CSV_ROW_DELIMITER: &str = "\\n";

/// "A value that enables statistics for Parquet pages and row groups... This parameter
/// defaults to true" (`S3Settings$EnableStatistics`).
pub const S3_DEFAULT_ENABLE_STATISTICS: bool = true;

/// "When set to true, this parameter partitions S3 bucket folders based on transaction commit
/// dates. The default value is false" (`S3Settings$DatePartitionEnabled`).
pub const S3_DEFAULT_DATE_PARTITION_ENABLED: bool = false;

/// "Identifies the sequence of the date format to use during folder partitioning. The default
/// value is YYYYMMDD. Use this parameter when DatePartitionedEnabled is set to true"
/// (`S3Settings$DatePartitionSequence`) — so the default belongs to a PARTITIONED endpoint
/// and an endpoint that partitions nothing carries no sequence at all.
pub const S3_DEFAULT_DATE_PARTITION_SEQUENCE: &str = "YYYYMMDD";

/// "Specifies a date separating delimiter to use during folder partitioning. The default value
/// is SLASH. Use this parameter when DatePartitionedEnabled is set to true"
/// (`S3Settings$DatePartitionDelimiter`), read the same way as the sequence beside it.
pub const S3_DEFAULT_DATE_PARTITION_DELIMITER: &str = "SLASH";

/// The login `AuthTypeValue` names for the user name and password an endpoint carries: "The
/// authentication type you use to access the MongoDB source endpoint. When when set to "no",
/// user name and password parameters are not used and can be empty"
/// (`MongoDbSettings$AuthType`), which is the default the settings catalog publishes for it.
pub const MONGO_DB_DEFAULT_AUTH_TYPE: &str = "password";

/// "For the default value, in MongoDB version 2.x, "default" is "mongodb_cr". For MongoDB
/// version 3.x or later, "default" is "scram_sha_1"" (`MongoDbSettings$AuthMechanism`): the
/// default is the value `AuthMechanismValue` spells `default`, whichever mechanism the server
/// resolves it to.
pub const MONGO_DB_DEFAULT_AUTH_MECHANISM: &str = "default";

/// "Specifies whether the document ID is added to the target table... Default value is
/// "false"" (`MongoDbSettings$ExtractDocId`), which the model types as a String.
pub const MONGO_DB_DEFAULT_EXTRACT_DOC_ID: &str = "false";

/// The settings of an Amazon S3 endpoint DMS publishes in the attribute bag, in the ascending
/// name order the bag is written in.
///
/// Each name is the setting's own member name in the lower-camel spelling an extra connection
/// attribute is written in; a setting with no effective value is left out of the bag rather
/// than written with an empty one.
pub const S3_RENDERED_ATTRIBUTES: &[&str] = &[
    "bucketFolder",
    "bucketName",
    "compressionType",
    "csvDelimiter",
    "csvRowDelimiter",
    "datePartitionDelimiter",
    "datePartitionEnabled",
    "datePartitionSequence",
];

/// The settings of a MongoDB endpoint DMS publishes in the attribute bag, read the same way
/// as the S3 names beside them.
///
/// The connection itself — the server, the port, the database and the login's user name — is
/// published in the endpoint's own members and is not written into the bag, and neither is the
/// encryption key, which is the endpoint's rather than one of the settings the migration runs
/// with.
pub const MONGO_DB_RENDERED_ATTRIBUTES: &[&str] =
    &["authMechanism", "authType", "extractDocId"];

/// These Amazon S3 settings with every default DMS applies filled in, and the date-partition
/// enums in the one case DMS holds them in.
///
/// The two date-partition members are held in lower case, whatever case the token the request
/// carried was written in, so a read of the endpoint reports one spelling of the value; the bag
/// publishes that same value in upper case ([`rendered_connection_attributes`]).
pub fn effective_s3_settings(mut s3: S3Settings) -> S3Settings {
    if s3.compression_type.is_none() {
        s3.compression_type = Some(S3_DEFAULT_COMPRESSION_TYPE.to_string());
    }
    if s3.csv_delimiter.is_none() {
        s3.csv_delimiter = Some(S3_DEFAULT_CSV_DELIMITER.to_string());
    }
    if s3.csv_row_delimiter.is_none() {
        s3.csv_row_delimiter = Some(S3_DEFAULT_CSV_ROW_DELIMITER.to_string());
    }
    if s3.enable_statistics.is_none() {
        s3.enable_statistics = Some(S3_DEFAULT_ENABLE_STATISTICS);
    }
    let partitioned = s3
        .date_partition_enabled
        .unwrap_or(S3_DEFAULT_DATE_PARTITION_ENABLED);
    s3.date_partition_enabled = Some(partitioned);
    // The sequence and the delimiter are the ones folder partitioning is performed with, so
    // DMS resolves them for an endpoint that partitions and leaves them unset for one that
    // does not.
    if partitioned {
        if s3.date_partition_sequence.is_none() {
            s3.date_partition_sequence = Some(S3_DEFAULT_DATE_PARTITION_SEQUENCE.to_string());
        }
        if s3.date_partition_delimiter.is_none() {
            s3.date_partition_delimiter = Some(S3_DEFAULT_DATE_PARTITION_DELIMITER.to_string());
        }
    }
    s3.date_partition_sequence = s3.date_partition_sequence.map(|value| held_case(&value));
    s3.date_partition_delimiter = s3.date_partition_delimiter.map(|value| held_case(&value));
    s3
}

/// These MongoDB settings with every default DMS applies filled in, `endpoint_kms_key_id`
/// being the key the endpoint's connection parameters are encrypted with.
pub fn effective_mongo_db_settings(
    mut mongo_db: MongoDbSettings,
    endpoint_kms_key_id: &str,
) -> MongoDbSettings {
    if mongo_db.auth_type.is_none() {
        mongo_db.auth_type = Some(MONGO_DB_DEFAULT_AUTH_TYPE.to_string());
    }
    if mongo_db.auth_mechanism.is_none() {
        mongo_db.auth_mechanism = Some(MONGO_DB_DEFAULT_AUTH_MECHANISM.to_string());
    }
    if mongo_db.extract_doc_id.is_none() {
        mongo_db.extract_doc_id = Some(MONGO_DB_DEFAULT_EXTRACT_DOC_ID.to_string());
    }
    // "If you don't specify a value for the KmsKeyId parameter, then DMS uses your default
    // encryption key" (`MongoDbSettings$KmsKeyId`) — the same key the endpoint's own
    // `KmsKeyId` resolved to, since one endpoint's content is encrypted with one key.
    if mongo_db.kms_key_id.is_none() {
        mongo_db.kms_key_id = Some(endpoint_kms_key_id.to_string());
    }
    mongo_db
}

/// These DocumentDB settings with the endpoint's encryption key filled in, which
/// `DocDbSettings$KmsKeyId` states the same default for as the MongoDB setting of that name.
pub fn effective_doc_db_settings(
    mut doc_db: DocDbSettings,
    endpoint_kms_key_id: &str,
) -> DocDbSettings {
    if doc_db.kms_key_id.is_none() {
        doc_db.kms_key_id = Some(endpoint_kms_key_id.to_string());
    }
    doc_db
}

/// The one case DMS holds a settings enum in, whatever case the admitted token was written
/// in.
fn held_case(value: &str) -> String {
    value.to_ascii_lowercase()
}

/// The attribute bag DMS renders from `endpoint`'s effective settings, or `None` for an
/// endpoint whose engine publishes no rendering.
///
/// Read off the PROJECTED endpoint rather than the stored record, so the bag publishes the
/// settings a reader of the response sees, defaults included. Call it only where the endpoint
/// carries no bag of its own.
pub fn rendered_connection_attributes(endpoint: &Endpoint) -> Option<String> {
    let attributes = if let Some(s3) = endpoint.s3_settings.as_ref() {
        s3_attributes(s3)
    } else {
        mongo_db_attributes(endpoint.mongo_db_settings.as_ref()?)
    };
    if attributes.is_empty() {
        return None;
    }
    Some(rendered_bag(&attributes))
}

/// One attribute of a rendered bag: the name DMS publishes the setting under and the value
/// the endpoint runs with, already written as the bag writes it.
type Attribute = (&'static str, String);

/// `attributes` written as one `ExtraConnectionAttributes` string: by ascending name, each
/// pair closed by the semicolon that separates it from the next.
fn rendered_bag(attributes: &[Attribute]) -> String {
    let mut ordered: Vec<&Attribute> = attributes.iter().collect();
    ordered.sort_by(|left, right| left.0.cmp(right.0));
    ordered
        .iter()
        .map(|(name, value)| format!("{name}={value};"))
        .collect()
}

/// The attributes an Amazon S3 endpoint's effective settings are published as, one per name
/// of [`S3_RENDERED_ATTRIBUTES`] the endpoint has a value for.
fn s3_attributes(s3: &S3Settings) -> Vec<Attribute> {
    [
        text_attribute("bucketFolder", s3.bucket_folder.as_deref()),
        text_attribute("bucketName", s3.bucket_name.as_deref()),
        enum_attribute("compressionType", s3.compression_type.as_deref()),
        text_attribute("csvDelimiter", s3.csv_delimiter.as_deref()),
        text_attribute("csvRowDelimiter", s3.csv_row_delimiter.as_deref()),
        enum_attribute(
            "datePartitionDelimiter",
            s3.date_partition_delimiter.as_deref(),
        ),
        flag_attribute("datePartitionEnabled", s3.date_partition_enabled),
        enum_attribute("datePartitionSequence", s3.date_partition_sequence.as_deref()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The attributes a MongoDB endpoint's effective settings are published as, read the same way
/// as the S3 ones.
fn mongo_db_attributes(mongo_db: &MongoDbSettings) -> Vec<Attribute> {
    [
        enum_attribute("authMechanism", mongo_db.auth_mechanism.as_deref()),
        enum_attribute("authType", mongo_db.auth_type.as_deref()),
        text_attribute("extractDocId", mongo_db.extract_doc_id.as_deref()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// A setting whose value is text, written into the bag as the endpoint holds it.
fn text_attribute(name: &'static str, value: Option<&str>) -> Option<Attribute> {
    value.map(|value| (name, value.to_string()))
}

/// A setting whose value comes from a closed set, which the bag writes in upper case whatever
/// case the endpoint holds it in.
fn enum_attribute(name: &'static str, value: Option<&str>) -> Option<Attribute> {
    value.map(|value| (name, value.to_ascii_uppercase()))
}

/// A setting whose value is a flag, written as the `true`/`false` its own documentation
/// spells it with.
fn flag_attribute(name: &'static str, value: Option<bool>) -> Option<Attribute> {
    value.map(|value| (name, value.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every name the bag of an engine is rendered under is one that engine publishes a
    /// setting for, which is the set an attribute bag the CALLER writes is held to as well
    /// ([`super::connection_attributes::endpoint_setting_names`]).
    #[test]
    fn every_rendered_attribute_names_a_setting_its_engine_publishes() {
        for (engine_name, rendered) in [
            ("s3", S3_RENDERED_ATTRIBUTES),
            ("mongodb", MONGO_DB_RENDERED_ATTRIBUTES),
        ] {
            let published = super::super::connection_attributes::endpoint_setting_names(
                engine_name,
            )
            .unwrap_or_else(|| panic!("case {engine_name:?}: the engine publishes settings"));
            for name in rendered {
                assert!(
                    published
                        .iter()
                        .any(|setting| setting.eq_ignore_ascii_case(name)),
                    "case {engine_name:?}/{name:?}: expected the rendered attribute to name a \
                     setting the engine publishes, got {published:?}"
                );
            }
        }
    }

    /// An endpoint that has a value for every setting its engine publishes in the bag renders
    /// exactly the names the engine's catalog above states, so the catalog and the rendering
    /// cannot drift from each other.
    #[test]
    fn a_fully_populated_bag_renders_every_name_its_catalog_states() {
        let s3 = effective_s3_settings(S3Settings {
            bucket_folder: Some("cdc".to_string()),
            bucket_name: Some("landing".to_string()),
            date_partition_enabled: Some(true),
            ..S3Settings::default()
        });
        let rendered: Vec<&str> = s3_attributes(&s3).iter().map(|(name, _)| *name).collect();
        assert_eq!(
            rendered, S3_RENDERED_ATTRIBUTES,
            "case \"s3\": expected the catalog's names, got {rendered:?}"
        );

        let mongo_db = effective_mongo_db_settings(MongoDbSettings::default(), "key");
        let rendered: Vec<&str> = mongo_db_attributes(&mongo_db)
            .iter()
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(
            rendered, MONGO_DB_RENDERED_ATTRIBUTES,
            "case \"mongodb\": expected the catalog's names, got {rendered:?}"
        );
    }

    /// The bag is written by ascending name whatever order the attributes were collected in,
    /// and every pair is closed by its own semicolon.
    #[test]
    fn a_rendered_bag_is_written_by_ascending_name() {
        let attributes: Vec<Attribute> = vec![
            ("csvDelimiter", ",".to_string()),
            ("bucketName", "landing".to_string()),
            ("compressionType", "NONE".to_string()),
        ];
        assert_eq!(
            rendered_bag(&attributes),
            "bucketName=landing;compressionType=NONE;csvDelimiter=,;",
            "case \"a bag collected out of order\": expected the pairs by ascending name"
        );
    }
}
