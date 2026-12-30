// SPDX-License-Identifier: CC0-1.0

//! What this view of the one `rds` front door reports for a cluster parameter the document
//! engine publishes, over every family of that engine.
//!
//! The rule: `Parameter$Source` is "the source of the parameter value", so a report carries
//! the source the value it reports comes from — the managed service for a parameter bounding a
//! facility that service runs AROUND the engine, the engine's own build for a setting the
//! build settles, and the caller for a value a caller set. Nearly every cluster parameter this
//! engine publishes bounds a facility of the managed service (the audit log, the change-stream
//! log, the compression new collections are created with, the profiler, TLS termination, the
//! monitor that expires documents), and the recovery point objective of a global database is
//! the setting the engine's own build settles. The RECORD of an entry — its columns and that
//! source — and WHICH entries a family lists are the one published answer in both views of this
//! door: a family lists the entries its own release LINE carries, which is what the Amazon RDS
//! view of the same door lists for it
//! (`services/service-com-amazonaws-rds-amazonrdsv19/tests/all/document_engine_cluster_parameter_records.rs`).
//!
//! The second rule is the one the published domain states: a row's `DataType` and
//! `AllowedValues` are the domain the service publishes for that parameter, and that domain is
//! what a value written to a group of the family is held to.
//!
//! The table below states the expected columns INDEPENDENTLY of the catalog the handlers read
//! (`state::DOCDB_CLUSTER_PARAMETERS`), and the rules are asserted over EVERY family this
//! engine publishes rather than over one.

use service_com_amazonaws_docdb_amazonrdsv19::state;

use crate::cluster_lifecycle::{error_code, texts, Docdb};

/// The group-level listing, which reports a family's published records for a group that
/// carries no setting of its own.
const LISTING: &str = "DescribeDBClusterParameters";

/// The write whose value the published domain bounds.
const MODIFY: &str = "ModifyDBClusterParameterGroup";

/// The code this front door refuses a parameter value outside the published domain with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The word a report carries as the `Source` of an entry of this catalogue whose value the
/// managed service supplies, as the published report words it — stated here as that literal,
/// independently of the constant the handlers read it from (which the first test holds to it).
const PUBLISHED_SOURCE: &str = "system";

/// The word a report carries as the `Source` of an entry whose value the engine's own build
/// settles.
const ENGINE_SOURCE: &str = "engine-default";

/// One row of [`PUBLISHED`]: `(parameter, the release it was introduced in, data type, allowed
/// values, description, source)`.
type PublishedRecord = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

/// The published record of each cluster parameter of this engine, in the order the report
/// publishes them; see [`PublishedRecord`] for the columns.
///
/// Source: the published cluster-parameter record of a `docdb` family. A parameter whose value
/// is a SELECTION of words publishes those words as its domain and `list` as its data type; a
/// numeric one publishes `<low>-<high>`.
const PUBLISHED: [PublishedRecord; 10] = [
    (
        "audit_logs",
        "4.0.0",
        "list",
        "enabled,disabled,ddl,dml_read,dml_write,all,none",
        "Enables auditing on cluster.",
        PUBLISHED_SOURCE,
    ),
    (
        "change_stream_log_retention_duration",
        "4.0.0",
        "integer",
        "3600-604800",
        "Duration of time in seconds that the change stream log is retained and can be \
         consumed.",
        PUBLISHED_SOURCE,
    ),
    (
        "default_collection_compression",
        "8.0.0",
        "string",
        "disabled,lz4,zstd",
        "Default document compression setting for new collections in cluster",
        PUBLISHED_SOURCE,
    ),
    (
        "global_db_rpo",
        "8.0.1",
        "integer",
        "20-2147483647",
        "(s) Recovery point objective threshold, in seconds, that blocks user commits when it \
         is violated.",
        ENGINE_SOURCE,
    ),
    (
        "planner_version",
        "8.0.0",
        "float",
        "1.0,2.0,3.0",
        "Planner version to execute the query",
        PUBLISHED_SOURCE,
    ),
    (
        "profiler",
        "4.0.0",
        "string",
        "enabled,disabled",
        "Enables profiling for slow operations",
        PUBLISHED_SOURCE,
    ),
    (
        "profiler_sampling_rate",
        "4.0.0",
        "float",
        "0.0-1.0",
        "Sampling rate for logged operations",
        PUBLISHED_SOURCE,
    ),
    (
        "profiler_threshold_ms",
        "4.0.0",
        "integer",
        "50-2147483646",
        "Operations taking longer than profiler_threshold_ms are logged or profiled.",
        PUBLISHED_SOURCE,
    ),
    (
        "tls",
        "3.6.0",
        "string",
        "disabled,enabled,fips-140-3,tls1.2+,tls1.3+",
        "TLS Settings",
        PUBLISHED_SOURCE,
    ),
    (
        "ttl_monitor",
        "3.6.0",
        "string",
        "enabled,disabled",
        "Enables TTL Monitoring",
        PUBLISHED_SOURCE,
    ),
];

/// The dotted components of a release or of a family's line, read as numbers so `3.6` precedes
/// `4.0` and `10.0` does not precede `9.0`.
fn components(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or_default())
        .collect()
}

/// Whether the release line `family` names carries a parameter introduced at `introduced`:
/// compared over the components the LINE itself carries, so the 4.0 line carries a parameter
/// introduced at 4.0.0 and the 3.6 line does not.
fn family_carries(family: &str, introduced: &str) -> bool {
    let line = components(family.trim_start_matches("docdb"));
    let release: Vec<u64> = components(introduced).into_iter().take(line.len()).collect();
    line >= release
}

/// The rows of [`PUBLISHED`] the family `family` publishes, in report order.
fn published_rows(family: &str) -> Vec<PublishedRecord> {
    PUBLISHED
        .into_iter()
        .filter(|(_, introduced, ..)| family_carries(family, introduced))
        .collect()
}

/// The columns of [`published_rows`] under `element`, in report order.
fn published_column(family: &str, element: &str) -> Vec<String> {
    published_rows(family)
        .into_iter()
        .map(|(name, _, data_type, allowed_values, description, _)| {
            match element {
                "ParameterName" => name,
                "DataType" => data_type,
                "AllowedValues" => allowed_values,
                _ => description,
            }
            .to_string()
        })
        .collect()
}

#[tokio::test]
async fn a_published_parameter_is_reported_under_the_source_its_value_comes_from() {
    let docdb = Docdb::new();

    assert_eq!(
        (
            state::DOCDB_PUBLISHED_PARAMETER_SOURCE,
            state::PARAMETER_SOURCE_ENGINE_DEFAULT
        ),
        (PUBLISHED_SOURCE, ENGINE_SOURCE),
        "the sources this catalogue publishes its entries under are the words the report carries"
    );

    for family in state::DOCDB_PARAMETER_GROUP_FAMILIES {
        // The engine's own `default.<family>` group carries no setting a caller made, so its
        // listing IS the family's published records — under every name the `Source` filter
        // selects them by, and under none at all.
        let group = state::default_parameter_group_name(family);
        for source in [
            None,
            Some("engine"),
            Some(state::PARAMETER_SOURCE_ENGINE_DEFAULT),
            Some("service"),
            Some(state::PARAMETER_SOURCE_SYSTEM),
        ] {
            let case = format!("{family} under Source {source:?}");
            let mut params = vec![("DBClusterParameterGroupName", group.as_str())];
            if let Some(source) = source {
                params.push(("Source", source));
            }
            let reported = docdb.ok(&case, LISTING, &params).await;

            for element in ["ParameterName", "DataType", "AllowedValues", "Description"] {
                let got = texts(&reported, element);
                let want = published_column(family, element);
                assert_eq!(
                    got, want,
                    "case {case:?}: expected <{element}> {want:?} over the family's published \
                     parameters, got {got:?}"
                );
            }
            let sources = texts(&reported, "Source");
            let want: Vec<String> = published_rows(family)
                .into_iter()
                .map(|(.., source)| source.to_string())
                .collect();
            assert_eq!(
                sources, want,
                "case {case:?}: every published parameter is reported under the source its \
                 value comes from, got {sources:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_value_written_to_a_group_is_held_to_the_published_domain() {
    let docdb = Docdb::new();

    // (case, parameter, value, admitted): a published word, the word that selects every
    // audited class and the one that selects none, a SELECTION of several words, a word
    // outside the domain, the empty selection, and each published bound of a numeric domain
    // with one step past it — over entries and values the recorded report did not name.
    let rows: [(&str, &str, &str, bool); 12] = [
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
    ];

    for (index, family) in state::DOCDB_PARAMETER_GROUP_FAMILIES
        .into_iter()
        .enumerate()
    {
        let group = format!("doc-domain-cpg-{index}");
        docdb
            .ok(
                family,
                "CreateDBClusterParameterGroup",
                &[
                    ("DBClusterParameterGroupName", &group),
                    ("DBParameterGroupFamily", family),
                    ("Description", "a group under test"),
                ],
            )
            .await;

        for (case, parameter, value, admitted) in rows {
            let case = format!("{family}, {case}");
            let reply = docdb
                .call(
                    MODIFY,
                    &[
                        ("DBClusterParameterGroupName", &group),
                        ("Parameters.Parameter.1.ParameterName", parameter),
                        ("Parameters.Parameter.1.ParameterValue", value),
                    ],
                )
                .await;
            if admitted {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: {value:?} is published for {parameter}, so the write must \
                     be served, got {} with {}",
                    reply.status, reply.xml
                );
                continue;
            }
            assert_eq!(
                (reply.status, error_code(&reply.xml).as_str()),
                (400, INVALID_PARAMETER_VALUE),
                "case {case:?}: {value:?} is outside the published domain of {parameter}, so \
                 the write must be refused, got {} with {}",
                reply.status,
                reply.xml
            );
        }

        // The round trip: what the group reports back are the values it took, each under the
        // CALLER's source rather than the published one.
        let listed = docdb
            .ok(
                family,
                LISTING,
                &[
                    ("DBClusterParameterGroupName", &group),
                    ("Source", state::PARAMETER_SOURCE_USER),
                ],
            )
            .await;
        assert_eq!(
            (
                texts(&listed, "ParameterName"),
                texts(&listed, "ParameterValue"),
                texts(&listed, "Source"),
            ),
            (
                vec![
                    "audit_logs".to_string(),
                    "change_stream_log_retention_duration".to_string(),
                    "tls".to_string(),
                ],
                vec![
                    "ddl,dml_read,dml_write".to_string(),
                    "604800".to_string(),
                    "tls1.3+".to_string(),
                ],
                vec![state::PARAMETER_SOURCE_USER.to_string(); 3],
            ),
            "case {family:?}: the group must report the values it took under the caller's \
             source, got {listed}"
        );
    }
}
