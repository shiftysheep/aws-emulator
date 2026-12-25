// SPDX-License-Identifier: CC0-1.0

//! The endpoint types this service runs: which database engine DMS can read from, which it
//! can write to, whether it can capture ongoing changes there, and the replication engine
//! version each engine's support was released in.
//!
//! This is a fact about the SERVICE, not about an account: it is the same catalog for every
//! account and every Region, which is why nothing here is stored per request. It is the one
//! catalog `DescribeEndpointTypes` reports, and the engine names in it are the ones
//! `CreateEndpoint$EngineName` publishes, so every engine a caller can create an endpoint
//! for is one the report lists ([`endpoint_type_catalog`]), with the expanded name
//! [`super::engine_display_name`] already gives every other DMS report that carries an
//! engine.
//!
//! An engine is listed once per DIRECTION DMS runs it in — `SupportedEndpointType` carries
//! one `EndpointType` — so an engine DMS both migrates from and migrates to is two entries,
//! and an engine it only writes to is one. Each entry carries the direction's OWN
//! change-data-capture support and its own minimum replication engine version, since DMS
//! released an engine's two directions in different versions.
//!
//! The report publishes the catalog in the order a console lists the engines: by the
//! engine's expanded name, an engine's source entry before its target entry
//! ([`endpoint_type_catalog`]).

use crate::ops::types::{Filter, SupportedEndpointType};

use super::engine_display_name;

/// The endpoint type of an engine DMS migrates data OUT of, as
/// `ReplicationEndpointTypeValue` models it.
pub const ENDPOINT_TYPE_SOURCE: &str = "source";

/// The endpoint type of an engine DMS migrates data INTO, as `ReplicationEndpointTypeValue`
/// models it.
pub const ENDPOINT_TYPE_TARGET: &str = "target";

/// The filter names `DescribeEndpointTypes$Filters` publishes: "Valid filter names:
/// engine-name | endpoint-type".
pub const ENDPOINT_TYPE_FILTERS: &[&str] = &["engine-name", "endpoint-type"];

/// One entry of the catalog: a (engine, endpoint type) pair DMS runs an endpoint for.
///
/// A pair DMS does not run is ABSENT rather than carried with a false flag: `SupportsCDC`
/// says whether ongoing replication works for a pair the service supports, and the report
/// lists no entry at all for a pair it does not. Every member is per PAIR, because DMS
/// publishes a direction's own change-data-capture support and its own minimum engine
/// version: an engine whose two directions were released in different DMS versions carries
/// a different version on each of its two entries.
#[derive(Debug, Clone)]
pub struct EndpointEngine {
    /// The engine name, as `CreateEndpoint$EngineName` publishes it.
    pub engine_name: &'static str,
    /// `source` or `target`, as `ReplicationEndpointTypeValue` models them.
    pub endpoint_type: &'static str,
    /// Whether change data capture works for this engine in this direction.
    pub supports_cdc: bool,
    /// The DMS replication engine version this pair's support was released in, or `None`
    /// for a pair DMS has carried since before the version the member starts reporting
    /// from: "the earliest DMS engine version that supports this endpoint engine. Note that
    /// endpoint engines released with DMS versions earlier than 3.1.1 do not return a value
    /// for this parameter" (`SupportedEndpointType$ReplicationInstanceEngineMinimumVersion`).
    pub minimum_engine_version: Option<&'static str>,
}

/// Change data capture works for this direction of the engine: DMS can keep migrating the
/// changes made after the full load.
const WITH_CDC: bool = true;

/// Change data capture does NOT work for this direction of the engine: DMS migrates the data
/// that is there when the task runs and nothing after it.
const FULL_LOAD_ONLY: bool = false;

/// Every (engine, endpoint type) pair DMS runs an endpoint for, written in engine-name
/// order; the ORDER the report publishes them in is a reading of the catalog rather than of
/// this table ([`endpoint_type_catalog`]).
///
/// The engines are the ones `CreateEndpoint$EngineName` publishes, one entry per direction
/// DMS runs each in, so every engine a caller can create an endpoint for is published here
/// exactly once per direction. A second SPELLING of an engine already in the list is not a
/// second entry: `documentdb` is `docdb`'s other spelling, and DMS publishes the data store
/// once.
///
/// The change-data-capture flag and the minimum engine version are the ones the catalog
/// itself publishes per pair: a direction DMS can keep replicating changes in carries
/// [`WITH_CDC`] and one it performs a full load only for carries [`FULL_LOAD_ONLY`], while
/// the version is the release that direction's support arrived in — absent for a pair the
/// catalog does not date at all, which is every pair DMS ran before it reported the member
/// ("endpoint engines released with DMS versions earlier than 3.1.1 do not return a value
/// for this parameter") and a few later ones the catalog leaves undated as well.
pub const ENDPOINT_ENGINES: &[EndpointEngine] = &[
    source("aurora", WITH_CDC, None),
    target("aurora", WITH_CDC, None),
    source("aurora-postgresql", WITH_CDC, None),
    target("aurora-postgresql", WITH_CDC, None),
    target("aurora-postgresql-serverless", WITH_CDC, None),
    target("aurora-serverless", WITH_CDC, None),
    source("azure-sql-managed-instance", WITH_CDC, Some("3.4.5")),
    // "AWS DMS supports a full load migration only" for Azure SQL Database as a source:
    // the guide publishes no ongoing replication for it.
    source("azuredb", FULL_LOAD_ONLY, None),
    // DMS loads a Babelfish target from what a task reads; the guide publishes no ongoing
    // replication into it.
    target("babelfish", FULL_LOAD_ONLY, Some("3.4.7")),
    source("db2", WITH_CDC, None),
    target("db2", WITH_CDC, None),
    // "AWS DMS doesn't support change data capture (CDC) with IBM Db2 for z/OS databases":
    // the guide publishes a full load only for it.
    source("db2-zos", FULL_LOAD_ONLY, Some("3.4.7")),
    // The transfer endpoint moves the files DMS has been pointed at, and the catalog
    // publishes ongoing-change support for it.
    source("dms-transfer", WITH_CDC, None),
    source("docdb", WITH_CDC, Some("3.1.1")),
    target("docdb", WITH_CDC, Some("3.1.1")),
    target("dynamodb", WITH_CDC, None),
    target("elasticsearch", WITH_CDC, Some("3.1.1")),
    source("gcp-mysql", WITH_CDC, Some("3.4.6")),
    target("kafka", WITH_CDC, Some("3.3.1")),
    target("kinesis", WITH_CDC, Some("3.1.3")),
    source("mariadb", WITH_CDC, None),
    target("mariadb", WITH_CDC, None),
    source("mongodb", WITH_CDC, None),
    source("mysql", WITH_CDC, None),
    target("mysql", WITH_CDC, None),
    // Neptune is loaded from the data a task reads; DMS publishes no ongoing replication
    // into it.
    target("neptune", FULL_LOAD_ONLY, Some("3.3.2")),
    // The search targets are published undated: the catalog carries no minimum engine
    // version for the OpenSearch entry even though it dates the Elasticsearch one.
    target("opensearch", WITH_CDC, None),
    source("oracle", WITH_CDC, None),
    target("oracle", WITH_CDC, None),
    source("postgres", WITH_CDC, None),
    target("postgres", WITH_CDC, None),
    target("redis", WITH_CDC, Some("3.4.4")),
    target("redshift", WITH_CDC, None),
    target("redshift-serverless", WITH_CDC, Some("3.5.1")),
    source("s3", WITH_CDC, None),
    target("s3", WITH_CDC, None),
    source("sqlserver", WITH_CDC, None),
    target("sqlserver", WITH_CDC, None),
    source("sybase", WITH_CDC, None),
    target("sybase", WITH_CDC, None),
    target("timestream", WITH_CDC, Some("3.5.1")),
];

/// The entry for an engine DMS migrates data OUT of, written as a function so the table
/// above reads as a table.
const fn source(
    engine_name: &'static str,
    supports_cdc: bool,
    minimum_engine_version: Option<&'static str>,
) -> EndpointEngine {
    EndpointEngine {
        engine_name,
        endpoint_type: ENDPOINT_TYPE_SOURCE,
        supports_cdc,
        minimum_engine_version,
    }
}

/// The entry for an engine DMS migrates data INTO.
const fn target(
    engine_name: &'static str,
    supports_cdc: bool,
    minimum_engine_version: Option<&'static str>,
) -> EndpointEngine {
    EndpointEngine {
        engine_name,
        endpoint_type: ENDPOINT_TYPE_TARGET,
        supports_cdc,
        minimum_engine_version,
    }
}

/// One entry of the catalog: a (engine, endpoint type) pair DMS runs, which is one
/// `SupportedEndpointType` of the report.
#[derive(Debug, Clone)]
pub struct SupportedEndpointTypeRecord {
    /// What a `Marker` resumes this entry at: the pair itself, which is unique in the
    /// catalog and the same on every call, so a marker one page minted resumes the next page
    /// at the entry it was minted for.
    pub key: String,
    /// The engine name this entry is for.
    pub engine_name: &'static str,
    /// `source` or `target`, as `ReplicationEndpointTypeValue` models them.
    pub endpoint_type: &'static str,
    /// Whether change data capture works for this engine in this direction.
    pub supports_cdc: bool,
    /// The earliest DMS engine version supporting this endpoint engine, when the engine was
    /// released late enough for DMS to report one.
    pub minimum_engine_version: Option<&'static str>,
}

impl SupportedEndpointTypeRecord {
    /// This entry as the modelled `SupportedEndpointType` shape — the ONE projection the
    /// catalog is reported through, so every reader of it sees the same member set.
    pub fn to_shape(&self) -> SupportedEndpointType {
        SupportedEndpointType {
            engine_name: Some(self.engine_name.to_string()),
            supports_cdc: self.supports_cdc,
            // The report carries the endpoint type as `ReplicationEndpointTypeValue` models
            // it, lowercase; the uppercase form is what a stored ENDPOINT is reported with.
            endpoint_type: Some(self.endpoint_type.to_string()),
            replication_instance_engine_minimum_version: self
                .minimum_engine_version
                .map(str::to_string),
            engine_display_name: Some(engine_display_name(self.engine_name)),
        }
    }
}

/// Every endpoint type DMS supports, one per (engine, endpoint type) pair, in the order the
/// report publishes them: by the engine's expanded name
/// ([`super::engine_display_name`] — the name a console shows the engine under), and an
/// engine's source entry before its target entry.
///
/// The order is fixed, which is what lets the report be paged: a `Marker` minted for one page
/// resumes the next at the same entry however many times the catalog is read.
pub fn endpoint_type_catalog() -> Vec<SupportedEndpointTypeRecord> {
    let mut catalog: Vec<SupportedEndpointTypeRecord> = ENDPOINT_ENGINES
        .iter()
        .map(|entry| SupportedEndpointTypeRecord {
            key: format!("{}/{}", entry.engine_name, entry.endpoint_type),
            engine_name: entry.engine_name,
            endpoint_type: entry.endpoint_type,
            supports_cdc: entry.supports_cdc,
            minimum_engine_version: entry.minimum_engine_version,
        })
        .collect();
    catalog.sort_by(|left, right| {
        engine_display_name(left.engine_name)
            .to_lowercase()
            .cmp(&engine_display_name(right.engine_name).to_lowercase())
            .then_with(|| left.endpoint_type.cmp(right.endpoint_type))
            .then_with(|| left.engine_name.cmp(right.engine_name))
    });
    catalog
}

/// Whether `record` satisfies every filter the request carries: each filter narrows the
/// report to the entries whose matching attribute is one of that filter's values.
///
/// A filter value that matches no entry narrows the report to nothing, which is an empty
/// answer — this report models no error, so there is no "not found" for a catalog the caller
/// asked a question about.
pub fn matches_endpoint_type_filters(
    record: &SupportedEndpointTypeRecord,
    filters: &[Filter],
) -> bool {
    filters.iter().all(|filter| match filter.name.as_str() {
        "engine-name" => filter
            .values
            .iter()
            .any(|value| value.as_str() == record.engine_name),
        "endpoint-type" => filter
            .values
            .iter()
            .any(|value| value.as_str() == record.endpoint_type),
        // `super::check_filter_names` has already refused every other name.
        _ => true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every engine an endpoint can be created for: the ones `CreateEndpoint$EngineName`
    /// publishes, in the order that member's doc lists them, plus the ones the model carries
    /// an endpoint settings structure for that the doc's list — introduced with "include",
    /// so a reading of it rather than a closed set — leaves out (`Endpoint$TimestreamSettings`,
    /// "Settings in JSON format for the target Amazon Timestream endpoint").
    ///
    /// The doc's own list: "Valid values, depending on the EndpointType value, include "mysql",
    /// "oracle", "postgres", "mariadb", "aurora", "aurora-postgresql", "opensearch",
    /// "redshift", "s3", "db2", "db2-zos", "azuredb", "sybase", "dynamodb", "mongodb",
    /// "kinesis", "kafka", "elasticsearch", "docdb", "sqlserver", "neptune", "babelfish",
    /// redshift-serverless, aurora-serverless, aurora-postgresql-serverless, gcp-mysql,
    /// azure-sql-managed-instance, redis, dms-transfer".
    const PUBLISHED_ENGINES: &[&str] = &[
        "mysql",
        "oracle",
        "postgres",
        "mariadb",
        "aurora",
        "aurora-postgresql",
        "opensearch",
        "redshift",
        "s3",
        "db2",
        "db2-zos",
        "azuredb",
        "sybase",
        "dynamodb",
        "mongodb",
        "kinesis",
        "kafka",
        "elasticsearch",
        "docdb",
        "sqlserver",
        "neptune",
        "babelfish",
        "redshift-serverless",
        "aurora-serverless",
        "aurora-postgresql-serverless",
        "gcp-mysql",
        "azure-sql-managed-instance",
        "redis",
        "dms-transfer",
        "timestream",
    ];

    #[test]
    fn the_catalog_publishes_the_engines_the_create_publishes_and_no_others() {
        let catalog = endpoint_type_catalog();
        for engine_name in PUBLISHED_ENGINES {
            let entries = catalog
                .iter()
                .filter(|record| record.engine_name == *engine_name)
                .count();
            assert!(
                (1..=2).contains(&entries),
                "case {engine_name:?}: expected the engine an endpoint can be created for to \
                 be listed once per direction DMS runs it in, got {entries} entries"
            );
        }
        for record in &catalog {
            assert!(
                PUBLISHED_ENGINES.contains(&record.engine_name),
                "case {:?}: expected the report to publish only engines the create publishes, \
                 got {:?}",
                record.key,
                record.engine_name
            );
        }
    }

    #[test]
    fn every_entry_carries_the_engines_expanded_name() {
        for record in endpoint_type_catalog() {
            let shape = record.to_shape();
            assert_eq!(
                shape.engine_display_name,
                Some(engine_display_name(record.engine_name)),
                "case {:?}: expected the entry to carry the engine's expanded name, got \
                 {shape:?}",
                record.key
            );
        }
    }

    /// The published order: by expanded name, an engine's source entry before its target
    /// entry — the order a caller walking the report with a `Marker` reads it in.
    #[test]
    fn the_catalog_is_published_by_expanded_name_with_source_before_target() {
        let catalog = endpoint_type_catalog();
        let published: Vec<(String, &str)> = catalog
            .iter()
            .map(|record| {
                (
                    engine_display_name(record.engine_name).to_lowercase(),
                    record.endpoint_type,
                )
            })
            .collect();
        let mut sorted = published.clone();
        sorted.sort();
        assert_eq!(
            published, sorted,
            "case \"the published order\": expected the entries by expanded name with source \
             before target, got {published:?}"
        );
    }

    #[test]
    fn each_entry_names_one_direction_and_each_pair_is_listed_once() {
        let catalog = endpoint_type_catalog();
        let mut keys: Vec<&str> = Vec::new();
        for record in &catalog {
            assert!(
                [ENDPOINT_TYPE_SOURCE, ENDPOINT_TYPE_TARGET].contains(&record.endpoint_type),
                "case {:?}: expected a modelled endpoint type, got {:?}",
                record.key,
                record.endpoint_type
            );
            assert!(
                !keys.contains(&record.key.as_str()),
                "case {:?}: expected each engine and endpoint type pair once, got {catalog:?}",
                record.key
            );
            keys.push(record.key.as_str());
        }
    }
}
