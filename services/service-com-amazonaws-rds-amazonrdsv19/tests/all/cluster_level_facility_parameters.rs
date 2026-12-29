// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the CLUSTER-level engine-default catalog
//! `DescribeEngineDefaultClusterParameters` publishes for a DB cluster parameter group family.
//!
//! The rules under test, each asserted over a TABLE spanning what the rule generalises over
//! rather than over one request:
//!
//! 1. A cluster family publishes the cluster-level entries of ITS OWN engine, including the
//!    ones a managed build adds at that level alone — the facilities that belong to the DB
//!    cluster rather than to one of its DB instances (cluster cache management, the layer that
//!    forwards a write to the writer) — and a family of an engine whose server has no setting
//!    of that name publishes no row for it.
//! 2. Each reported row carries its entry's published record column by column: the published
//!    sentence byte for byte, the apply type, the data type, the domain the value is drawn
//!    from, whether a caller may change it, and the value the list pins where it pins one.
//! 3. `Parameter$Source` is where the reported value comes from: `system` for an entry that
//!    bounds a facility the SERVICE runs around the engine, and `engine-default` for one the
//!    engine's own build settles — whichever engine publishes it and under whichever name.
//! 4. `MaxRecords` is "the maximum number of records to include in the response", so a caller
//!    who names one is served at most that many rows and a `Marker` to resume from; a caller
//!    who names none is served the family's WHOLE published list in a single response that
//!    carries no marker at all.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form POST
//! carrying the SigV4 credential scope the router keys on, and every assertion reads the XML
//! the emulator answered with.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_rds_amazonrdsv19::state::{
    APPLY_TYPE_DYNAMIC, APPLY_TYPE_STATIC, PARAMETER_SOURCE_ENGINE_DEFAULT,
    PARAMETER_SOURCE_SYSTEM,
};

use crate::db_instances::{call, emulator, expect_ok, optional_text};
use crate::engine_default_parameters::{reported, row_of, walk_parameter_report, Reported};

/// The operation under test.
const ACTION: &str = "DescribeEngineDefaultClusterParameters";

/// The largest page the operation admits ("Constraints: Minimum 20, maximum 100").
const LARGEST_PAGE: usize = 100;

/// The smallest page the operation admits, which a whole-report walk is read at so the walk
/// takes more than one page wherever the family publishes more rows than that.
const SMALLEST_PAGE: usize = 20;

/// One published record this suite holds the report to.
struct Record {
    /// The family the entry is read from.
    family: &'static str,
    /// `ParameterName`.
    name: &'static str,
    /// `Description`, the published sentence carried byte for byte.
    description: &'static str,
    /// `Source`.
    source: &'static str,
    /// `ApplyType`.
    apply_type: &'static str,
    /// `DataType`.
    data_type: &'static str,
    /// `AllowedValues`, the domain the value is drawn from.
    allowed_values: &'static str,
    /// `ParameterValue`, or `None` for an entry the published list pins no value for.
    value: Option<&'static str>,
}

/// The published records the table is read over.
///
/// The rows differ along what the rules generalise over: the engine that publishes the entry
/// (both cluster vocabularies this front door serves), the LEVEL the entry belongs to a
/// facility of (a setting of the engine's own server against one of the layer the service runs
/// around it), the source of the reported value, the apply type, the data type and the domain,
/// and whether the published list pins a value at all.
///
/// The published sentences and columns are the ones the cluster-level engine-default list
/// carries for the entries; `apg_ccm_enabled` and the write-forwarding connect timeout are
/// entries no earlier issue cited.
const RECORDS: &[Record] = &[
    Record {
        family: "aurora-postgresql15",
        name: "ansi_qualified_update_set_target",
        description: "Support table and schema qualifiers in UPDATE ... SET statements.",
        source: PARAMETER_SOURCE_ENGINE_DEFAULT,
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "boolean",
        allowed_values: "0,1",
        value: None,
    },
    Record {
        family: "aurora-postgresql15",
        name: "apg_ccm_enabled",
        description: "Enable or disable cluster cache management for the cluster.",
        source: PARAMETER_SOURCE_ENGINE_DEFAULT,
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "boolean",
        allowed_values: "0,1",
        value: None,
    },
    Record {
        family: "aurora-postgresql15",
        name: "apg_write_forward.connect_timeout",
        description: "The max time to wait for establishing write forwarding connections to \
                      the primary before giving up",
        source: PARAMETER_SOURCE_SYSTEM,
        apply_type: APPLY_TYPE_STATIC,
        data_type: "integer",
        allowed_values: "1-2147483647",
        value: Some("30"),
    },
    // The second setting of that same layer, which the published list carries with its states
    // and the one it runs at and with NO sentence of its own — so the row reports an empty
    // Description beside a published value, the opposite pairing from the ANSI switches above.
    Record {
        family: "aurora-postgresql15",
        name: "apg_write_forward.consistency_mode",
        description: "",
        source: PARAMETER_SOURCE_SYSTEM,
        apply_type: APPLY_TYPE_STATIC,
        data_type: "string",
        allowed_values: "off,eventual,session,global",
        value: Some("session"),
    },
    Record {
        family: "aurora-postgresql16",
        name: "autovacuum",
        description: "Starts the autovacuum subprocess.",
        source: PARAMETER_SOURCE_ENGINE_DEFAULT,
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "boolean",
        allowed_values: "0,1",
        value: Some("1"),
    },
    Record {
        family: "aurora-postgresql16",
        name: "max_prepared_transactions",
        description: "Sets the maximum number of simultaneously prepared transactions.",
        source: PARAMETER_SOURCE_ENGINE_DEFAULT,
        apply_type: APPLY_TYPE_STATIC,
        data_type: "integer",
        allowed_values: "0-262143",
        value: Some("0"),
    },
    // The other cluster vocabulary's own spelling of the write-forwarding layer, so the source
    // rule is read over both engines rather than over one of them.
    Record {
        family: "aurora-mysql8.0",
        name: "aurora_fwd_writer_max_connections_pct",
        description: "The percentage of max_connections that can be used for connections \
                      forwarded from Readers.",
        source: PARAMETER_SOURCE_SYSTEM,
        apply_type: APPLY_TYPE_DYNAMIC,
        data_type: "integer",
        allowed_values: "0-90",
        value: Some("10"),
    },
];

/// Which families publish a cluster-level entry, as `(case, family, name, published)`.
///
/// The rows span the two engines of the PostgreSQL-compatible vocabulary, three release lines
/// of the Aurora build, and a family of the OTHER cluster vocabulary — against an entry both
/// PostgreSQL-compatible engines' servers have, which every one of their families publishes.
const CARRIED: &[(&str, &str, &str, bool)] = &[
    (
        "the Aurora build's cluster cache management, on its own families",
        "aurora-postgresql13",
        "apg_ccm_enabled",
        true,
    ),
    (
        "the same entry on a later line of the same engine",
        "aurora-postgresql16",
        "apg_ccm_enabled",
        true,
    ),
    (
        "the same entry on Amazon RDS for PostgreSQL, whose server has no such setting",
        "postgres16",
        "apg_ccm_enabled",
        false,
    ),
    (
        "the same entry on the MySQL-compatible vocabulary",
        "aurora-mysql8.0",
        "apg_ccm_enabled",
        false,
    ),
    (
        "the write-forwarding connect timeout, on the build that runs that layer",
        "aurora-postgresql15",
        "apg_write_forward.connect_timeout",
        true,
    ),
    (
        "the same entry on Amazon RDS for PostgreSQL",
        "postgres15",
        "apg_write_forward.connect_timeout",
        false,
    ),
    (
        "the forwarding layer's read consistency, on the build that runs that layer",
        "aurora-postgresql13",
        "apg_write_forward.consistency_mode",
        true,
    ),
    (
        "the same entry on Amazon RDS for PostgreSQL",
        "postgres15",
        "apg_write_forward.consistency_mode",
        false,
    ),
    (
        "the same entry on the MySQL-compatible vocabulary",
        "aurora-mysql8.0",
        "apg_write_forward.consistency_mode",
        false,
    ),
    (
        "a setting both PostgreSQL-compatible servers have, on the Aurora build",
        "aurora-postgresql15",
        "max_prepared_transactions",
        true,
    ),
    (
        "the same setting on Amazon RDS for PostgreSQL",
        "postgres15",
        "max_prepared_transactions",
        true,
    ),
];

/// The families rule 4 is read over: a family of each cluster vocabulary this front door
/// publishes a catalog for.
const WHOLE_REPORT_FAMILIES: [&str; 4] = [
    "aurora-postgresql15",
    "postgres16",
    "aurora-mysql8.0",
    "mysql8.0",
];

/// One response of the cluster-default report for `family`: the rows it carries and its
/// `Marker`. `page` names the `MaxRecords` to send, or `None` to send none at all.
async fn one_response(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
    page: Option<usize>,
) -> (Vec<Reported>, Option<String>) {
    let mut params: Vec<(String, String)> = vec![("DBParameterGroupFamily".into(), family.into())];
    if let Some(page) = page {
        params.push(("MaxRecords".into(), page.to_string()));
    }
    let body = expect_ok(case, call(router, ACTION, &params).await);
    (reported(&body), optional_text(&body, "Marker"))
}

/// Every row of `family`'s cluster-default report, walked page by page at the smallest page the
/// operation admits.
async fn whole_report(router: &MultiServiceRouter, case: &str, family: &str) -> Vec<Reported> {
    walk_parameter_report(
        router,
        case,
        ACTION,
        "DBParameterGroupFamily",
        family,
        SMALLEST_PAGE,
    )
    .await
    .0
}

/// Rules 1 and 2: a family publishes the cluster-level entries of its own engine, each with the
/// whole published record of that entry.
#[tokio::test]
async fn a_cluster_family_publishes_its_engines_cluster_level_entries() {
    let router = emulator();

    for record in RECORDS {
        let case = format!("{} of {}", record.name, record.family);
        let rows = whole_report(&router, &case, record.family).await;
        let Some(row) = row_of(&rows, record.name) else {
            panic!(
                "case {case:?}: the family publishes this cluster entry, got no row for it \
                 among {:?}",
                rows.iter().map(|row| &row.name).collect::<Vec<_>>()
            );
        };
        assert_eq!(
            row.description.as_deref(),
            Some(record.description),
            "case {case:?}: expected the published sentence {:?}, got {:?}",
            record.description,
            row.description
        );
        assert_eq!(
            row.apply_type.as_deref(),
            Some(record.apply_type),
            "case {case:?}: expected apply type {:?}, got {:?}",
            record.apply_type,
            row.apply_type
        );
        assert_eq!(
            row.data_type.as_deref(),
            Some(record.data_type),
            "case {case:?}: expected data type {:?}, got {:?}",
            record.data_type,
            row.data_type
        );
        assert_eq!(
            row.allowed_values.as_deref(),
            Some(record.allowed_values),
            "case {case:?}: expected the values it admits {:?}, got {:?}",
            record.allowed_values,
            row.allowed_values
        );
        // A row the published list pins no value for reports NO `ParameterValue`: an empty one
        // would say the cluster runs the parameter at the empty value.
        assert_eq!(
            row.value.as_deref(),
            record.value,
            "case {case:?}: expected the published value {:?}, got {:?}",
            record.value,
            row.value
        );
        assert_eq!(
            row.is_modifiable.as_deref(),
            Some("true"),
            "case {case:?}: expected IsModifiable true, got {:?}",
            row.is_modifiable
        );
    }
}

/// Rule 3: an entry bounding a facility the service runs AROUND the engine is sourced `system`
/// and one the engine's own build settles is sourced `engine-default`, whichever engine
/// publishes it.
#[tokio::test]
async fn the_source_of_a_cluster_entry_is_where_its_value_comes_from() {
    let router = emulator();

    for record in RECORDS {
        let case = format!("{} of {}", record.name, record.family);
        let rows = whole_report(&router, &case, record.family).await;
        let Some(row) = row_of(&rows, record.name) else {
            panic!("case {case:?}: the family publishes this cluster entry, got no row for it");
        };
        assert_eq!(
            row.source.as_deref(),
            Some(record.source),
            "case {case:?}: expected the source its value comes from {:?}, got {:?}",
            record.source,
            row.source
        );
    }

    // No entry of a published catalog is reported as a value a CALLER set, whichever source the
    // published record has: `user` is a group's own setting and not a published default.
    for family in WHOLE_REPORT_FAMILIES {
        let rows = whole_report(&router, family, family).await;
        for row in &rows {
            assert!(
                matches!(
                    row.source.as_deref(),
                    Some(PARAMETER_SOURCE_ENGINE_DEFAULT) | Some(PARAMETER_SOURCE_SYSTEM)
                ),
                "case {:?}: a published default is sourced by the engine or by the system \
                 around it, got {:?}",
                format!("{family} {}", row.name),
                row.source
            );
        }
    }
}

/// Rule 1, the other direction: a family of an engine whose server has no setting of the name
/// publishes no row for it, and one whose server has it publishes one.
#[tokio::test]
async fn a_family_publishes_no_row_for_a_setting_its_engine_does_not_have() {
    let router = emulator();

    for (case, family, name, published) in CARRIED {
        let case = format!("{case} ({family} {name})");
        let rows = whole_report(&router, &case, family).await;
        let row = row_of(&rows, name);
        assert_eq!(
            row.is_some(),
            *published,
            "case {case:?}: expected the family to publish this entry == {published}, got {row:?}"
        );
    }
}

/// Rule 4: a request naming a `MaxRecords` is served at most that many rows, and a request
/// naming none is served the family's whole published list in one response with no `Marker`.
#[tokio::test]
async fn a_request_naming_no_max_records_is_served_the_whole_published_list() {
    let router = emulator();

    for family in WHOLE_REPORT_FAMILIES {
        let whole: Vec<String> = whole_report(&router, family, family)
            .await
            .iter()
            .map(|row| row.name.clone())
            .collect();
        assert!(
            !whole.is_empty(),
            "case {family:?}: a cluster family publishes cluster parameters, got none"
        );

        let (unpaged, marker) = one_response(&router, family, family, None).await;
        assert_eq!(
            marker, None,
            "case {family:?}: a response carrying the whole published list owes no Marker, got \
             {marker:?}"
        );
        assert_eq!(
            unpaged
                .iter()
                .map(|row| row.name.clone())
                .collect::<Vec<_>>(),
            whole,
            "case {family:?}: expected the family's whole published list in one response"
        );

        // A caller who DOES name a page is served that page and a marker to resume from, which
        // is the same list read in windows.
        let (first, marker) = one_response(&router, family, family, Some(SMALLEST_PAGE)).await;
        assert!(
            first.len() <= SMALLEST_PAGE,
            "case {family:?}: a page is at most the MaxRecords asked for, got {} rows",
            first.len()
        );
        assert_eq!(
            marker.is_some(),
            whole.len() > SMALLEST_PAGE,
            "case {family:?}: a page that leaves rows unreported owes a Marker, got {marker:?} \
             for a list of {} rows",
            whole.len()
        );
        let (largest, _) = one_response(&router, family, family, Some(LARGEST_PAGE)).await;
        assert!(
            largest.len() <= LARGEST_PAGE,
            "case {family:?}: a page is at most the MaxRecords asked for, got {} rows",
            largest.len()
        );
    }
}
