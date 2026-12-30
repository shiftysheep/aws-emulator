// SPDX-License-Identifier: CC0-1.0

//! The published record of a DOCUMENT-database cluster parameter, over every family of that
//! engine: what the cluster-level engine-default report carries for each entry, and what a
//! group of such a family admits as that entry's value.
//!
//! The rules under test:
//!
//! 1. `Parameter$Source` is "the source of the parameter value", so a report carries the
//!    source the value it reports comes from: the managed service for a parameter bounding a
//!    facility that service runs AROUND the engine, the engine's own build for a setting the
//!    build settles, and the caller for a value a caller set. Nearly every cluster parameter
//!    the document engine publishes bounds a facility of the managed service — the audit log,
//!    the change-stream log, the compression new collections are created with, the profiler,
//!    TLS termination, the monitor that expires documents — so those rows are reported under
//!    the service's source, and the recovery point objective of a GLOBAL database, which the
//!    engine's own build settles as it commits, under the engine's.
//! 2. A row's `DataType` and `AllowedValues` are the domain the service publishes for that
//!    parameter, which is also the domain a value written to a GROUP of that family is held
//!    to: a published word, a published selection of words and each published range bound are
//!    admitted, and a word or a number outside the domain is refused.
//!
//! The table below states the expected columns INDEPENDENTLY of the catalog the handlers read
//! (`service_common::rds_cluster_parameters::DOCDB_CLUSTER_PARAMETERS`), so a catalog that
//! drifts from the published record fails here, and the rules are asserted over EVERY family
//! this engine publishes rather than over the one a recording happened to ask for — each
//! family publishing the entries its own release line carries.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the production router
//! uses (`crate::db_instances::emulator`).

use std::collections::BTreeMap;

use service_com_amazonaws_rds_amazonrdsv19::state::{
    DOCDB_PARAMETER_GROUP_FAMILIES, DOCDB_PUBLISHED_PARAMETER_SOURCE,
    PARAMETER_SOURCE_ENGINE_DEFAULT, PARAMETER_SOURCE_USER,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_parameter_groups::{create_group, modify};
use crate::db_instances::{call, emulator, expect_error, expect_ok, texts};
use crate::engine_default_parameters::{reported, row_of, Reported};

/// The cluster-level engine-default report.
const ACTION: &str = "DescribeEngineDefaultClusterParameters";

/// The group-level listing the records are read back through.
const GROUP_ACTION: &str = "DescribeDBClusterParameters";

/// The code this front door refuses a parameter value outside the published domain with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The word a report carries as the `Source` of an entry of this catalog whose value the
/// managed service supplies, as the published report words it — stated here as that literal,
/// independently of the constant the handlers read it from (which the first test holds to it).
const PUBLISHED_SOURCE: &str = "system";

/// The word a report carries as the `Source` of an entry whose value the engine's own build
/// settles.
const ENGINE_SOURCE: &str = "engine-default";

/// What a DB cluster parameter group family of this engine is named after its release line
/// with.
const FAMILY_PREFIX: &str = "docdb";

/// One row of [`PUBLISHED`]: `(parameter, the release it was introduced in, apply type, data
/// type, allowed values, value, description, source)`.
type PublishedRecord = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    &'static str,
    &'static str,
);

/// The published record of each cluster parameter of the document engine, in the order the
/// report publishes them; see [`PublishedRecord`] for the columns.
///
/// Source: the published cluster-parameter record of a `docdb` family — the metadata the
/// service itself reports for each entry. The value domain of a parameter whose value is a
/// SELECTION of words is published as the words it may carry, which is what its `list` data
/// type says the value is; the domain of a numeric one is published as `<low>-<high>`. An entry
/// the published list pins NO value for carries no `ParameterValue` at all, which the `value`
/// column states as `None`.
const PUBLISHED: [PublishedRecord; 10] = [
    (
        "audit_logs",
        "4.0.0",
        "dynamic",
        "list",
        "enabled,disabled,ddl,dml_read,dml_write,all,none",
        Some("disabled"),
        "Enables auditing on cluster.",
        PUBLISHED_SOURCE,
    ),
    (
        "change_stream_log_retention_duration",
        "4.0.0",
        "dynamic",
        "integer",
        "3600-604800",
        Some("10800"),
        "Duration of time in seconds that the change stream log is retained and can be \
         consumed.",
        PUBLISHED_SOURCE,
    ),
    (
        "default_collection_compression",
        "8.0.0",
        "dynamic",
        "string",
        "disabled,lz4,zstd",
        Some("zstd"),
        "Default document compression setting for new collections in cluster",
        PUBLISHED_SOURCE,
    ),
    (
        "global_db_rpo",
        "8.0.1",
        "dynamic",
        "integer",
        "20-2147483647",
        None,
        "(s) Recovery point objective threshold, in seconds, that blocks user commits when it \
         is violated.",
        ENGINE_SOURCE,
    ),
    (
        "planner_version",
        "8.0.0",
        "dynamic",
        "float",
        "1.0,2.0,3.0",
        Some("3.0"),
        "Planner version to execute the query",
        PUBLISHED_SOURCE,
    ),
    (
        "profiler",
        "4.0.0",
        "dynamic",
        "string",
        "enabled,disabled",
        Some("disabled"),
        "Enables profiling for slow operations",
        PUBLISHED_SOURCE,
    ),
    (
        "profiler_sampling_rate",
        "4.0.0",
        "dynamic",
        "float",
        "0.0-1.0",
        Some("1.0"),
        "Sampling rate for logged operations",
        PUBLISHED_SOURCE,
    ),
    (
        "profiler_threshold_ms",
        "4.0.0",
        "dynamic",
        "integer",
        "50-2147483646",
        Some("100"),
        "Operations taking longer than profiler_threshold_ms are logged or profiled.",
        PUBLISHED_SOURCE,
    ),
    (
        "tls",
        "3.6.0",
        "static",
        "string",
        "disabled,enabled,fips-140-3,tls1.2+,tls1.3+",
        Some("enabled"),
        "TLS Settings",
        PUBLISHED_SOURCE,
    ),
    (
        "ttl_monitor",
        "3.6.0",
        "dynamic",
        "string",
        "enabled,disabled",
        Some("enabled"),
        "Enables TTL Monitoring",
        PUBLISHED_SOURCE,
    ),
];

/// The dotted components of an engine version or of a family's release line, read as numbers
/// so `3.6` precedes `4.0` and `10.0` does not precede `9.0`.
fn components(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or_default())
        .collect()
}

/// The release line `family` names (`docdb8.0` names the 8.0 line).
fn family_line(family: &str) -> &str {
    family
        .strip_prefix(FAMILY_PREFIX)
        .expect("a document-engine family is named after its release line")
}

/// Whether the release line `family` names carries a parameter the engine introduced at
/// `introduced`: compared over the components the LINE itself carries, so the 4.0 line carries
/// a parameter introduced at 4.0.0 and the 3.6 line does not.
fn family_carries(family: &str, introduced: &str) -> bool {
    let line = components(family_line(family));
    let release = components(introduced);
    let narrowed: Vec<u64> = release.into_iter().take(line.len()).collect();
    line >= narrowed
}

/// `Parameter$MinimumEngineVersion` for an entry introduced at `introduced`, as a report for
/// `family` carries it: "the earliest engine version to which the parameter can apply" inside
/// that family, which is the later of the release it was introduced in and the family's own
/// first release.
fn minimum_in_family(family: &str, introduced: &str) -> String {
    let first_release = format!("{}.0", family_line(family));
    if components(introduced) < components(&first_release) {
        return first_release;
    }
    introduced.to_string()
}

/// The release the document engine introduced `parameter` in, from [`PUBLISHED`].
fn introduced(parameter: &str) -> &'static str {
    PUBLISHED
        .iter()
        .find(|row| row.0 == parameter)
        .map(|row| row.1)
        .unwrap_or_else(|| panic!("{parameter} is one of the published entries"))
}

/// The cluster-level engine defaults of `family`, asserted to answer 200.
async fn engine_defaults_of(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
) -> Vec<Reported> {
    let body = expect_ok(
        case,
        call(router, ACTION, &[("DBParameterGroupFamily", family)]).await,
    );
    reported(&body)
}

#[tokio::test]
async fn every_document_engine_family_reports_its_published_cluster_parameter_records() {
    let router = emulator();

    assert_eq!(
        DOCDB_PUBLISHED_PARAMETER_SOURCE, PUBLISHED_SOURCE,
        "the source this catalog publishes its entries under is the word the report carries"
    );

    for family in DOCDB_PARAMETER_GROUP_FAMILIES {
        let case = format!("the cluster defaults of {family}");
        let rows = engine_defaults_of(&router, &case, family).await;

        for (name, introduced, apply_type, data_type, allowed_values, value, description, source) in
            PUBLISHED
        {
            let case = format!("{case}, {name}");
            let row = row_of(&rows, name);
            if !family_carries(family, introduced) {
                assert!(
                    row.is_none(),
                    "case {case:?}: this line predates the release the parameter was \
                     introduced in ({introduced}), so the family publishes no record of it, \
                     got {row:?}"
                );
                continue;
            }
            let Some(row) = row else {
                panic!(
                    "case {case:?}: expected {family} to publish {name}, got {:?}",
                    rows.iter().map(|row| row.name.clone()).collect::<Vec<String>>()
                );
            };
            assert_eq!(
                (
                    row.apply_type.as_deref(),
                    row.data_type.as_deref(),
                    row.allowed_values.as_deref(),
                    row.value.as_deref(),
                    row.description.as_deref(),
                    row.source.as_deref(),
                    row.minimum_engine_version.as_deref(),
                ),
                (
                    Some(apply_type),
                    Some(data_type),
                    Some(allowed_values),
                    value,
                    Some(description),
                    Some(source),
                    Some(minimum_in_family(family, introduced).as_str()),
                ),
                "case {case:?}: expected the record this engine publishes for the parameter, \
                 got {row:?}"
            );
        }

        // Rule 1 over the WHOLE report rather than over the named rows: a row carries the
        // engine's source only where this catalog states that its value is the engine build's
        // own, and every other row carries the service's.
        let engine_sourced: Vec<&str> = rows
            .iter()
            .filter(|row| row.source.as_deref() == Some(PARAMETER_SOURCE_ENGINE_DEFAULT))
            .map(|row| row.name.as_str())
            .collect();
        let published_as_the_engines: Vec<&str> = PUBLISHED
            .iter()
            .filter(|(name, introduced, .., source)| {
                *source == ENGINE_SOURCE && family_carries(family, introduced) && !name.is_empty()
            })
            .map(|(name, ..)| *name)
            .collect();
        assert_eq!(
            engine_sourced, published_as_the_engines,
            "case {case:?}: the rows carrying the engine's own source are the ones this catalog \
             publishes as the engine build's, got {rows:?}"
        );
    }
}

#[tokio::test]
async fn a_group_of_a_document_engine_family_holds_a_value_to_the_published_domain() {
    let router = emulator();

    // (case, parameter, value, admitted). The rows span what the domains generalise over: a
    // published word, the word that selects every class and the one that selects none, a
    // SELECTION of several words, a word the domain does not carry, the empty selection, each
    // published bound of a numeric domain and one step past each — over entries and values
    // the recorded report did not name.
    let rows: [(&str, &str, &str, bool); 15] = [
        ("a published word", "audit_logs", "enabled", true),
        ("the word that selects every audited class", "audit_logs", "all", true),
        ("the word that selects none of them", "audit_logs", "none", true),
        (
            "a selection of several audited classes",
            "audit_logs",
            "ddl,dml_read,dml_write",
            true,
        ),
        ("a word the domain does not carry", "audit_logs", "dml", false),
        (
            "a selection carrying one word outside the domain",
            "audit_logs",
            "ddl,dml",
            false,
        ),
        (
            "the empty selection, which this entry publishes no value for",
            "audit_logs",
            "",
            false,
        ),
        (
            "the low bound of the retention range",
            "change_stream_log_retention_duration",
            "3600",
            true,
        ),
        (
            "the high bound of the retention range",
            "change_stream_log_retention_duration",
            "604800",
            true,
        ),
        (
            "one second under the low bound",
            "change_stream_log_retention_duration",
            "3599",
            false,
        ),
        (
            "one second past the high bound",
            "change_stream_log_retention_duration",
            "604801",
            false,
        ),
        ("a published TLS word", "tls", "tls1.3+", true),
        ("a TLS word the domain does not carry", "tls", "tls1.1+", false),
        (
            "the high bound of the sampling rate",
            "profiler_sampling_rate",
            "1.0",
            true,
        ),
        (
            "a sampling rate past that bound",
            "profiler_sampling_rate",
            "1.1",
            false,
        ),
    ];

    for (index, family) in DOCDB_PARAMETER_GROUP_FAMILIES.into_iter().enumerate() {
        let group = create_group(
            &router,
            family,
            &format!("doc-param-domain-{index}"),
            family,
        )
        .await;
        // What the group is left carrying, by parameter name: the last value each parameter
        // took, which is what its own listing must then report back.
        let mut taken: BTreeMap<&str, &str> = BTreeMap::new();

        for (case, parameter, value, admitted) in rows {
            // A family whose release line predates the parameter carries no such parameter at
            // all, which is a different rule and a different refusal; the first test above
            // holds the published records to that line.
            if !family_carries(family, introduced(parameter)) {
                continue;
            }
            let case = format!("{family}, {case}");
            let answered = modify(&router, &group, parameter, value, None).await;
            if admitted {
                expect_ok(&case, answered);
                taken.insert(parameter, value);
                continue;
            }
            expect_error(&case, answered, 400, INVALID_PARAMETER_VALUE);
        }

        // The round trip: what the group reports back are the values it took, each under the
        // CALLER's source rather than the published one.
        let case = format!("{family}, the group's own parameters");
        let listed = expect_ok(
            &case,
            call(
                &router,
                GROUP_ACTION,
                &[
                    ("DBClusterParameterGroupName", group.as_str()),
                    ("Source", PARAMETER_SOURCE_USER),
                ],
            )
            .await,
        );
        assert_eq!(
            (
                texts(&listed, "ParameterName"),
                texts(&listed, "ParameterValue"),
                texts(&listed, "Source"),
            ),
            (
                taken.keys().map(|name| (*name).to_string()).collect(),
                taken.values().map(|value| (*value).to_string()).collect(),
                vec![PARAMETER_SOURCE_USER.to_string(); taken.len()],
            ),
            "case {case:?}: the group must report the values it took under the caller's \
             source, got {listed}"
        );
    }
}
