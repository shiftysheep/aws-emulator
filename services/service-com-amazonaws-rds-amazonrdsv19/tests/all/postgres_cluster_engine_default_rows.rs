// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH cluster entries a PostgreSQL-compatible DB cluster parameter
//! group family publishes, and what each reported row carries — the catalog
//! `DescribeEngineDefaultClusterParameters` reports for such a family.
//!
//! Every call goes over the wire: the service is mounted on a `MultiServiceRouter` exactly as
//! the production router mounts it (`crate::db_instances::emulator`), each request is a real
//! awsQuery form POST, and every assertion reads the XML the emulator answered with.
//!
//! The rules under test, each over a TABLE spanning what the rule generalises over rather than
//! over one request:
//!
//! 1. A family reports its ENGINE's published cluster entries: an entry only one engine of a
//!    shared vocabulary adds to the server it runs is carried by THAT engine's families alone,
//!    and an entry the server gained at a later release is carried only from the release line
//!    whose published list carries it. The rows span both bounds, both engines of the
//!    PostgreSQL-compatible vocabulary and three release lines of each, and include entries no
//!    issue cited.
//! 2. Each reported row carries the published record of its entry — apply type, data type, the
//!    values it admits, modifiability, the engine's own source — and a row the published list
//!    pins NO value for reports no `ParameterValue` at all rather than an empty one.
//! 3. The report is in parameter-name order, so the entries that sort before every other
//!    entry are the ones reported first.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    APPLY_TYPE_DYNAMIC, APPLY_TYPE_STATIC, PARAMETER_SOURCE_ENGINE_DEFAULT,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::emulator;
use crate::engine_default_parameters::{row_of, walk_parameter_report, Reported};

/// The operation under test.
const ACTION: &str = "DescribeEngineDefaultClusterParameters";

/// One published cluster entry of the PostgreSQL-compatible vocabulary, with the two published
/// facts that decide which families carry it.
struct Entry {
    /// The parameter name the report carries.
    name: &'static str,
    apply_type: &'static str,
    data_type: &'static str,
    /// The values the published record admits, as `AllowedValues` reports them.
    allowed_values: &'static str,
    /// The value the published list pins, or `""` where it pins none — in which case the row
    /// reports no `ParameterValue`.
    value: &'static str,
    /// The ONE engine of the vocabulary whose server has the setting, or `""` where both do.
    only_engine: &'static str,
    /// The earliest major release line whose published list carries the entry; `0` for an
    /// entry every line's list carries.
    published_from: u32,
}

/// The entries under test, drawn from the PostgreSQL-compatible cluster list: the three ANSI
/// SQL compatibility switches the Amazon Aurora PostgreSQL build adds to the server (published
/// with no value of their own, from the release line that first carried the SQL-dialect
/// compatibility layer), the insert-based vacuum pair the server itself gained at its 13
/// release, a cluster-wide ceiling every line publishes, and one vacuum setting the issue did
/// not cite — so the table spans an engine-scoped entry, a release-scoped one, an unbounded
/// one, a static apply type beside the dynamic ones and all three numeric and boolean data
/// types.
const PUBLISHED: [Entry; 7] = [
    Entry {
        name: "ansi_constraint_trigger_ordering",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "boolean",
        allowed_values: "0,1",
        value: "",
        only_engine: "aurora-postgresql",
        published_from: 13,
    },
    Entry {
        name: "ansi_force_foreign_key_checks",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "boolean",
        allowed_values: "0,1",
        value: "",
        only_engine: "aurora-postgresql",
        published_from: 13,
    },
    Entry {
        name: "ansi_qualified_update_set_target",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "boolean",
        allowed_values: "0,1",
        value: "",
        only_engine: "aurora-postgresql",
        published_from: 13,
    },
    Entry {
        name: "autovacuum_vacuum_insert_scale_factor",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "float",
        allowed_values: "0-100",
        value: "0.2",
        only_engine: "",
        published_from: 13,
    },
    Entry {
        name: "autovacuum_vacuum_insert_threshold",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "integer",
        allowed_values: "-1-2147483647",
        value: "1000",
        only_engine: "",
        published_from: 13,
    },
    Entry {
        name: "max_logical_replication_workers",
        apply_type: APPLY_TYPE_STATIC,
        data_type: "integer",
        allowed_values: "0-262143",
        value: "4",
        only_engine: "",
        published_from: 0,
    },
    Entry {
        name: "autovacuum_naptime",
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "integer",
        allowed_values: "1-2147483647",
        value: "15",
        only_engine: "",
        published_from: 0,
    },
];

/// The families the table is read over: three release lines of each engine of the
/// PostgreSQL-compatible vocabulary, as `(engine, family, the major line it names)` — a line
/// before the two release-scoped entries arrived, the line they arrived in, and a later one.
const FAMILIES: [(&str, &str, u32); 6] = [
    ("aurora-postgresql", "aurora-postgresql11", 11),
    ("aurora-postgresql", "aurora-postgresql13", 13),
    ("aurora-postgresql", "aurora-postgresql16", 16),
    ("postgres", "postgres11", 11),
    ("postgres", "postgres13", 13),
    ("postgres", "postgres16", 16),
];

/// Whether `family`, of `engine` and naming the major release `line`, publishes `entry`.
fn carried(entry: &Entry, engine: &str, line: u32) -> bool {
    (entry.only_engine.is_empty() || entry.only_engine == engine) && line >= entry.published_from
}

/// Every row of one family's whole cluster-default report, page by page.
async fn cluster_defaults_of(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
) -> Vec<Reported> {
    walk_parameter_report(
        router,
        case,
        ACTION,
        "DBParameterGroupFamily",
        family,
        // The largest page the operation admits ("Constraints: Minimum 20, maximum 100").
        100,
    )
    .await
    .0
}

/// A family reports the cluster entries its own engine and its own release line publish, each
/// with the whole published record — and no row at all for an entry its engine's server does
/// not have or its line's published list does not carry.
#[tokio::test]
async fn a_family_reports_the_cluster_entries_its_engine_and_release_publish() {
    let router = emulator();

    for (engine, family, line) in FAMILIES {
        let rows = cluster_defaults_of(&router, family, family).await;
        assert!(
            !rows.is_empty(),
            "case {family:?}: a PostgreSQL-compatible cluster family publishes cluster \
             parameters, got none"
        );

        for entry in &PUBLISHED {
            let case = format!("{family} {}", entry.name);
            let row = row_of(&rows, entry.name);
            if !carried(entry, engine, line) {
                assert!(
                    row.is_none(),
                    "case {case:?}: the {engine} server at the {line} line does not have this \
                     setting, so the family publishes no row for it, got {row:?}"
                );
                continue;
            }
            let Some(row) = row else {
                panic!(
                    "case {case:?}: the family publishes this entry, got no row for it among \
                     {:?}",
                    rows.iter().map(|row| &row.name).collect::<Vec<_>>()
                );
            };
            assert_eq!(
                row.apply_type.as_deref(),
                Some(entry.apply_type),
                "case {case:?}: expected apply type {:?}, got {:?}",
                entry.apply_type,
                row.apply_type
            );
            assert_eq!(
                row.data_type.as_deref(),
                Some(entry.data_type),
                "case {case:?}: expected data type {:?}, got {:?}",
                entry.data_type,
                row.data_type
            );
            assert_eq!(
                row.allowed_values.as_deref(),
                Some(entry.allowed_values),
                "case {case:?}: expected the values it admits {:?}, got {:?}",
                entry.allowed_values,
                row.allowed_values
            );
            // A row the published list pins no value for reports NO `ParameterValue`: an empty
            // one would say the cluster runs the parameter at the empty value.
            assert_eq!(
                row.value.as_deref(),
                (!entry.value.is_empty()).then_some(entry.value),
                "case {case:?}: expected the published value {:?}, got {:?}",
                entry.value,
                row.value
            );
            assert_eq!(
                row.source.as_deref(),
                Some(PARAMETER_SOURCE_ENGINE_DEFAULT),
                "case {case:?}: the engine's own build settles this value, got source {:?}",
                row.source
            );
            assert_eq!(
                row.is_modifiable.as_deref(),
                Some("true"),
                "case {case:?}: expected IsModifiable true, got {:?}",
                row.is_modifiable
            );
            // None of these entries names an engine release of its own, so none reports
            // `MinimumEngineVersion`.
            assert_eq!(
                row.minimum_engine_version, None,
                "case {case:?}: the published record names no engine version, got {:?}",
                row.minimum_engine_version
            );
            assert!(
                row.description.as_ref().is_some_and(|text| !text.is_empty()),
                "case {case:?}: expected the engine's own sentence for the parameter, got {:?}",
                row.description
            );
        }
    }
}

/// The report is in parameter-name order, so the entries that sort before every other entry of
/// the family's list — the ANSI SQL compatibility switches, for a family of the engine that
/// publishes them — are the rows the report opens with.
#[tokio::test]
async fn the_report_opens_with_the_entries_that_sort_first() {
    let router = emulator();

    for (engine, family, line) in FAMILIES {
        let rows = cluster_defaults_of(&router, family, family).await;
        let names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
        let mut ordered = names.clone();
        ordered.sort();
        ordered.dedup();
        assert_eq!(
            names, ordered,
            "case {family:?}: expected ascending, unique parameter names, got {names:?}"
        );

        let switches: Vec<&str> = PUBLISHED
            .iter()
            .filter(|entry| entry.name.starts_with("ansi_") && carried(entry, engine, line))
            .map(|entry| entry.name)
            .collect();
        if switches.is_empty() {
            assert!(
                !names.iter().any(|name| name.starts_with("ansi_")),
                "case {family:?}: this engine's server has no such setting, so no row of the \
                 report is one, got {names:?}"
            );
            continue;
        }
        assert_eq!(
            names.iter().take(switches.len()).collect::<Vec<_>>(),
            switches.iter().collect::<Vec<_>>(),
            "case {family:?}: expected the report to open with {switches:?}, got {names:?}"
        );
    }
}
