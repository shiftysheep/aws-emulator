// SPDX-License-Identifier: CC0-1.0

//! The COLUMN SCHEMA of the performance-monitor query plane: the ordered list of
//! columns, each with its name and its data type, that a query of a given
//! `queryType` lays its rows out under.
//!
//! The results of that plane are reported in a generic column-based format —
//! `QueryFields` is documented as "Generic column-based result format. Column names
//! are returned in 'fields', row data in 'data'. This allows different QueryTypes to
//! return different schemas without needing separate API operations"
//! (`smithy_query(query="shape",shape="QueryFields")`) — so a row is a bare,
//! POSITIONAL list of cells whose meaning comes only from the matching entry of
//! `fields`. The schema is therefore a property of the query TYPE the query was
//! started with and not of the rows one window happened to hold: a query whose
//! window holds no observed path still reports the full column list, beside an empty
//! `data`, because a caller discovers the columns of a query type from the answer
//! rather than from the rows.
//!
//! The model declares the FORMAT of a column ([`QueryField`]: a `@required` `name`
//! and a `@required` `type`) and the query types that have one
//! (`PerformanceMonitorQueryType`), but enumerates no query type's columns, so the
//! catalog below carries each type's columns in the order the service reports them.
//! The three columns `StartQueryPerformanceMonitor`'s own `filterParameters`
//! documentation names as the filterable fields of a top-paths query — `local_az_id`,
//! `remote_az_id` and `impact_level`
//! (`smithy_query(query="doc",shape="StartQueryPerformanceMonitorInput",member="filterParameters")`)
//! — are columns of that type's result set, which is what ties the catalog back to
//! the model.

use super::*;

/// The data type of a column holding TEXT.
const VARCHAR: &str = "varchar";

/// The data type of a column holding a whole-number COUNT, such as a byte or
/// traffic volume.
const BIGINT: &str = "bigint";

/// The data type of a column holding a fractional measurement, such as a score or a
/// round-trip time.
const DOUBLE: &str = "double";

/// The data type of a column whose cell carries a nested STRUCTURE, serialized as
/// JSON text inside the cell.
const JSON: &str = "json";

/// The `TOP_PATHS` column schema: the network paths a performance monitor's traffic
/// used, one row per path, with the two ends of the path, its traffic, its impact
/// and its round-trip time.
///
/// The order is the order the columns are reported in, which is the order each row's
/// cells appear in, so the two are read off one list.
const TOP_PATHS_COLUMNS: &[(&str, &str)] = &[
    // The local end of the path.
    ("local_az_id", VARCHAR),
    ("local_region", VARCHAR),
    // The remote end of it.
    ("remote_az_id", VARCHAR),
    ("remote_region", VARCHAR),
    ("remote_service_type", VARCHAR),
    ("flow_type", VARCHAR),
    // The traffic the path carried over the window.
    ("bytes_in", BIGINT),
    ("bytes_out", BIGINT),
    ("traffic_volume", BIGINT),
    // The impact the monitor scored the path at, which the top paths are ranked by.
    ("impact_score", DOUBLE),
    ("impact_level", VARCHAR),
    // The round-trip time measured over the path.
    ("rtt_ms_avg", DOUBLE),
    ("rtt_ms_p95", DOUBLE),
    // The subnet pairs the path breaks down into, nested inside the cell.
    ("subnet_paths", JSON),
];

/// The columns a performance-monitor query of `query_type` reports, in order.
///
/// `PerformanceMonitorQueryType` is an enum, so the framework's boundary validator
/// refuses a `queryType` outside it before a start ever mints a record: a type this
/// catalog has no columns for cannot be reached from the wire, and is answered with
/// no columns rather than with another type's.
pub fn performance_monitor_columns(query_type: &str) -> &'static [(&'static str, &'static str)] {
    match query_type {
        "TOP_PATHS" => TOP_PATHS_COLUMNS,
        _ => &[],
    }
}

/// The column schema of `query` as the wire carries it, for a query of the
/// performance-monitor plane.
///
/// Derived from the `queryType` the query was STARTED with, so the answer describes
/// the result set of that query type however many rows the window holds — and a
/// query of a plane that names no query type, and whose results carry no column
/// schema at all, reports none.
pub fn query_fields(query: &Query) -> Vec<QueryField> {
    performance_monitor_columns(query.terms.query_type().unwrap_or_default())
        .iter()
        .map(|(name, data_type)| QueryField {
            name: (*name).to_string(),
            r#type: (*data_type).to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A started performance-monitor query of `query_type`.
    fn paths_query(query_type: &str) -> Query {
        let started_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_766_000_000);
        Query {
            query_id: "q".to_string(),
            kind: QueryKind::PerformanceMonitor,
            owner: "schema-monitor".to_string(),
            terms: QueryTerms::Paths {
                query_type: query_type.to_string(),
                filters: Vec::new(),
            },
            start_time: ::aws_smithy_types::DateTime::from_secs(1_765_996_400),
            end_time: ::aws_smithy_types::DateTime::from_secs(1_766_000_000),
            limit: None,
            status: QueryStatus::Succeeded,
            running_at: started_at,
            succeeded_at: started_at,
        }
    }

    /// A started top-contributors query, the plane whose results carry no columns.
    fn contributors_query() -> Query {
        let mut query = paths_query("TOP_PATHS");
        query.kind = QueryKind::MonitorTopContributors;
        query.terms = QueryTerms::TopContributors {
            metric_name: "DATA_TRANSFERRED".to_string(),
            destination_category: "UNCLASSIFIED".to_string(),
        };
        query
    }

    /// THE RULE: every query type of the performance-monitor plane reports a column
    /// schema that is well formed — every column named and typed, no name repeated —
    /// whatever the query was started with and whatever rows its window holds.
    ///
    /// The row is every value `PerformanceMonitorQueryType` declares
    /// (`smithy_query(query="shape",shape="PerformanceMonitorQueryType")`), so the
    /// table spans the dimension the schema varies along rather than the one query
    /// the issue recorded.
    #[test]
    fn every_query_type_reports_a_well_formed_column_schema() {
        for case in crate::ops::types::PERFORMANCE_MONITOR_QUERY_TYPE_VALUES {
            let fields = query_fields(&paths_query(case));
            assert!(
                !fields.is_empty(),
                "case {case:?}: expected the query type's columns, got none"
            );
            let mut seen: BTreeSet<&str> = BTreeSet::new();
            for field in &fields {
                assert!(
                    !field.name.is_empty() && !field.r#type.is_empty(),
                    "case {case:?}: every column is named and typed, got {field:?}"
                );
                assert!(
                    [VARCHAR, BIGINT, DOUBLE, JSON].contains(&field.r#type.as_str()),
                    "case {case:?}: expected a declared column type, got {:?}",
                    field.r#type
                );
                assert!(
                    seen.insert(field.name.as_str()),
                    "case {case:?}: every column name is its own, got {:?} twice",
                    field.name
                );
            }
        }
    }

    /// The columns a caller can FILTER a top-paths query on are columns of its
    /// result set, which is what the operation's own documentation ties the schema
    /// to.
    #[test]
    fn the_filterable_fields_of_a_top_paths_query_are_columns_of_its_results() {
        let fields = query_fields(&paths_query("TOP_PATHS"));
        let names: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
        for case in ["local_az_id", "remote_az_id", "impact_level"] {
            assert!(
                names.contains(&case),
                "case {case:?}: expected the filterable field among the columns, got {names:?}"
            );
        }
    }

    /// The schema is a property of the query TYPE: the same type reports the same
    /// columns in the same order however the query was started, and a plane that
    /// names no query type reports none.
    #[test]
    fn the_schema_follows_the_query_type_and_nothing_else() {
        let baseline: Vec<(String, String)> = query_fields(&paths_query("TOP_PATHS"))
            .into_iter()
            .map(|field| (field.name, field.r#type))
            .collect();

        let mut other_window = paths_query("TOP_PATHS");
        other_window.end_time = ::aws_smithy_types::DateTime::from_secs(1_766_000_600);
        let mut other_terms = paths_query("TOP_PATHS");
        other_terms.limit = Some(500);
        other_terms.terms = QueryTerms::Paths {
            query_type: "TOP_PATHS".to_string(),
            filters: vec![FilterParameter {
                field: "local_az_id".to_string(),
                operator: "IN".to_string(),
                values: vec!["usw2-az1".to_string()],
            }],
        };
        let mut still_running = paths_query("TOP_PATHS");
        still_running.status = QueryStatus::Running;

        for (case, query) in [
            ("another window", other_window),
            ("another limit and filter set", other_terms),
            ("a query that has not finished", still_running),
        ] {
            let fields: Vec<(String, String)> = query_fields(&query)
                .into_iter()
                .map(|field| (field.name, field.r#type))
                .collect();
            assert_eq!(
                fields, baseline,
                "case {case:?}: expected the query type's own schema, got {fields:?}"
            );
        }

        assert!(
            query_fields(&contributors_query()).is_empty(),
            "a plane whose results carry no column schema reports none, got {:?}",
            query_fields(&contributors_query())
        );
    }
}
