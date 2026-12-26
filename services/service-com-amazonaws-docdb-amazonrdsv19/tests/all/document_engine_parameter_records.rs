// SPDX-License-Identifier: CC0-1.0

//! What this view of the one `rds` front door reports for a cluster parameter the document
//! engine publishes, over every family of that engine.
//!
//! The rule: `Parameter$Source` is "the source of the parameter value", so a report carries
//! the source the value it reports comes from — the managed service for a parameter bounding a
//! facility that service runs AROUND the engine, the engine's own build for a setting the
//! build settles, and the caller for a value a caller set. Every cluster parameter this engine
//! publishes bounds a facility of the managed service (the audit log, the change-stream log,
//! the profiler, TLS termination, the monitor that expires documents), so every published row
//! of every family of this engine is reported under the service's source. The RECORD of an
//! entry — its columns and that source — is the one published record in both views of this
//! door; what each view decides for itself is which entries a family LISTS (this view publishes
//! the engine's catalogue per family, `state::published_parameters`, and the Amazon RDS view
//! narrows the same records to the entries a release line carries,
//! `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/document_engine_cluster_parameter_records.rs`).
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

/// The word a report carries as the `Source` of every entry of this catalogue, as the
/// published report words it — stated here as that literal, independently of the constant the
/// handlers read it from (which the first test holds to it).
const PUBLISHED_SOURCE: &str = "system";

/// The published record of each cluster parameter of this engine, in the order the report
/// publishes them: `(parameter, data type, allowed values, description)`.
///
/// Source: the published cluster-parameter record of a `docdb` family. A parameter whose value
/// is a SELECTION of words publishes those words as its domain and `list` as its data type; a
/// numeric one publishes `<low>-<high>`.
const PUBLISHED: [(&str, &str, &str, &str); 7] = [
    (
        "audit_logs",
        "list",
        "enabled,disabled,ddl,dml_read,dml_write,all,none",
        "Enables auditing on cluster.",
    ),
    (
        "change_stream_log_retention_duration",
        "integer",
        "3600-604800",
        "Duration of time in seconds that the change stream log is retained and can be \
         consumed.",
    ),
    (
        "profiler",
        "string",
        "enabled,disabled",
        "Enables database profiler.",
    ),
    (
        "profiler_sampling_rate",
        "float",
        "0.0-1.0",
        "Fraction of slow operations that should be profiled or logged.",
    ),
    (
        "profiler_threshold_ms",
        "integer",
        "50-2147483646",
        "Operations taking longer than profiler_threshold_ms are logged or profiled.",
    ),
    (
        "tls",
        "string",
        "disabled,enabled,fips-140-3,tls1.2+,tls1.3+",
        "TLS Settings",
    ),
    (
        "ttl_monitor",
        "string",
        "enabled,disabled",
        "Enables TTL Monitoring",
    ),
];

/// The columns of [`PUBLISHED`] under `element`, in report order.
fn published_column(element: &str) -> Vec<String> {
    PUBLISHED
        .iter()
        .map(|(name, data_type, allowed_values, description)| {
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
        state::DOCDB_PUBLISHED_PARAMETER_SOURCE, PUBLISHED_SOURCE,
        "the source this catalogue publishes its entries under is the word the report carries"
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
                let want = published_column(element);
                assert_eq!(
                    got, want,
                    "case {case:?}: expected <{element}> {want:?} over the family's published \
                     parameters, got {got:?}"
                );
            }
            let sources = texts(&reported, "Source");
            assert_eq!(
                sources,
                vec![PUBLISHED_SOURCE.to_string(); PUBLISHED.len()],
                "case {case:?}: every published parameter of this engine is one the managed \
                 service supplies the value of, got {sources:?}"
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
