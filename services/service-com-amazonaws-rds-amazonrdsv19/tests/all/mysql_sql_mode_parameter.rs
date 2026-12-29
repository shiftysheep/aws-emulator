// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `sql_mode` parameter the MySQL-compatible engines publish, and
//! for the ORDER a page of the published default-parameter report is cut from.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form
//! POST carrying the SigV4 credential scope the router keys on, so the assertions read the
//! XML the emulator itself answered with.
//!
//! The rules under test:
//!
//! * a published read-only catalogue reports the rows the engine publishes, so a parameter
//!   the engine carries is IN the family's report: the server SQL mode is a parameter of
//!   every DB parameter group family of the MySQL-compatible engines, reported as a `list`
//!   of the modes the engine publishes, `dynamic` and modifiable, with the mode set the
//!   engine's own build settles on — the same set a session of such a server runs in, so the
//!   catalogue and the engine cannot disagree about the mode in force;
//! * the report is in PARAMETER-NAME order, so any page cut from it carries its rows in that
//!   order and a `Marker` walks one total order — a row missing from the catalogue would
//!   shift every row after it on every page;
//! * a parameter belongs to the vocabulary of ITS engine: a PostgreSQL family publishes no
//!   row for a MySQL server mode.
//!
//! The tables span what the rules generalise over: the families of the three
//! MySQL-compatible engines in more than one release line each, a PostgreSQL family on the
//! other side of the vocabulary rule, and both reports that publish a parameter's record —
//! the family's own defaults and a DB parameter group's.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    APPLY_METHOD_IMMEDIATE, APPLY_TYPE_DYNAMIC, PARAMETER_SOURCE_ENGINE_DEFAULT,
    PARAMETER_SOURCE_USER,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, optional_text, subtrees, text};

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The parameter under test.
const PARAMETER: &str = "sql_mode";

/// The DB parameter group families the rule is asserted over: the MySQL-compatible engines
/// this front door serves, in more than one release line each where it has them.
const MYSQL_FAMILIES: [&str; 5] = [
    "mysql8.4",
    "mysql8.0",
    "mysql5.7",
    "mariadb10.11",
    "aurora-mysql8.0",
];

/// Families of the OTHER vocabulary, which publishes no MySQL server mode.
const POSTGRES_FAMILIES: [&str; 2] = ["postgres16", "aurora-postgresql16"];

/// The one `<Parameter>` a report carries for `name`, and `None` for a report that carries
/// none.
fn one_parameter(case: &str, body: &str, name: &str) -> Option<String> {
    let found: Vec<String> = subtrees(body, "Parameter")
        .into_iter()
        .filter(|entry| optional_text(entry, "ParameterName").as_deref() == Some(name))
        .collect();
    assert!(
        found.len() <= 1,
        "case {case:?}: a report carries a parameter at most once, got {found:?}"
    );
    found.into_iter().next()
}

/// `DescribeEngineDefaultParameters` for one family, narrowed to `name`.
async fn engine_default(router: &MultiServiceRouter, family: &str, name: &str) -> String {
    expect_ok(
        family,
        call(
            router,
            "DescribeEngineDefaultParameters",
            &params![
                "DBParameterGroupFamily" => family,
                "Filters.Filter.1.Name" => "parameter-name",
                "Filters.Filter.1.Values.Value.1" => name,
            ],
        )
        .await,
    )
}

/// The modes an `AllowedValues` column publishes, as the list it is written as.
fn published_modes(allowed_values: &str) -> Vec<&str> {
    allowed_values.split(',').collect()
}

#[tokio::test]
async fn every_mysql_family_publishes_the_server_sql_mode_parameter() {
    let router = emulator();
    for family in MYSQL_FAMILIES {
        let reported = engine_default(&router, family, PARAMETER).await;
        let parameter = one_parameter(family, &reported, PARAMETER).unwrap_or_else(|| {
            panic!("case {family:?}: the family's defaults must publish {PARAMETER}, got {reported}")
        });

        assert_eq!(
            optional_text(&parameter, "ApplyType").as_deref(),
            Some(APPLY_TYPE_DYNAMIC),
            "case {family:?}: a SQL-mode change is in force for the sessions opened after it, \
             so expected ApplyType {APPLY_TYPE_DYNAMIC:?}, got {parameter}"
        );
        assert_eq!(
            optional_text(&parameter, "IsModifiable").as_deref(),
            Some("true"),
            "case {family:?}: a client sets the server SQL mode through this parameter, so it \
             is modifiable, got {parameter}"
        );
        // The engine's own build settles the mode set, so the row is sourced
        // `engine-default` — and the value it reports is the mode set a session of the
        // family's servers runs in until a group sets another.
        assert_eq!(
            optional_text(&parameter, "Source").as_deref(),
            Some(PARAMETER_SOURCE_ENGINE_DEFAULT),
            "case {family:?}: the value the engine's own build settles is sourced \
             {PARAMETER_SOURCE_ENGINE_DEFAULT:?}, got {parameter}"
        );
        // The value is a COMBINATION of the published modes rather than one of them, which is
        // what the `list` data type reports.
        assert_eq!(
            optional_text(&parameter, "DataType").as_deref(),
            Some("list"),
            "case {family:?}: a value combining several modes is published as a list, got \
             {parameter}"
        );

        // The published default is drawn from the published domain: every mode the reported
        // value combines is one `AllowedValues` admits, and the domain is published in
        // ascending mode order, each mode in the engine's own upper-case spelling.
        let allowed = text(&parameter, "AllowedValues");
        let modes = published_modes(&allowed);
        assert!(
            modes.len() > 1,
            "case {family:?}: the SQL modes are published as a list of them, got {allowed:?}"
        );
        for mode in &modes {
            assert!(
                !mode.is_empty()
                    && mode
                        .chars()
                        .all(|letter| letter.is_ascii_uppercase() || letter == '_'),
                "case {family:?}: a published SQL mode is named in upper case, got {mode:?}"
            );
        }
        let mut ascending = modes.clone();
        ascending.sort_unstable();
        ascending.dedup();
        assert_eq!(
            modes, ascending,
            "case {family:?}: the published modes are listed once each in ascending order, \
             got {allowed:?}"
        );
        let value = text(&parameter, "ParameterValue");
        for mode in published_modes(&value) {
            assert!(
                modes.contains(&mode),
                "case {family:?}: the published value {value:?} may only combine modes the \
                 domain admits, and {mode:?} is not among {allowed:?}"
            );
        }

        // A GROUP of the family publishes the same record, takes a value for it and reports
        // the value back as the caller's own — the round trip through the group's report.
        let group = format!("emu-sqlmode-{}", family.replace(['.', '-'], ""));
        expect_ok(
            family,
            call(
                &router,
                "CreateDBParameterGroup",
                &params![
                    "DBParameterGroupName" => &group,
                    "DBParameterGroupFamily" => family,
                    "Description" => "the sql_mode suite",
                ],
            )
            .await,
        );
        // A value drawn from the report's own domain rather than restated here: the first
        // mode the family publishes.
        let set_to = modes[0].to_string();
        expect_ok(
            family,
            call(
                &router,
                "ModifyDBParameterGroup",
                &params![
                    "DBParameterGroupName" => &group,
                    "Parameters.Parameter.1.ParameterName" => PARAMETER,
                    "Parameters.Parameter.1.ParameterValue" => &set_to,
                    "Parameters.Parameter.1.ApplyMethod" => APPLY_METHOD_IMMEDIATE,
                ],
            )
            .await,
        );
        let read_back = expect_ok(
            family,
            call(
                &router,
                "DescribeDBParameters",
                &params![
                    "DBParameterGroupName" => &group,
                    "Filters.Filter.1.Name" => "parameter-name",
                    "Filters.Filter.1.Values.Value.1" => PARAMETER,
                ],
            )
            .await,
        );
        let in_group = one_parameter(family, &read_back, PARAMETER).unwrap_or_else(|| {
            panic!("case {family:?}: a group of the family reports {PARAMETER}, got {read_back}")
        });
        assert_eq!(
            text(&in_group, "ParameterValue"),
            set_to,
            "case {family:?}: the group reports the modes the caller set, got {in_group}"
        );
        assert_eq!(
            optional_text(&in_group, "Source").as_deref(),
            Some(PARAMETER_SOURCE_USER),
            "case {family:?}: a value the caller set is sourced {PARAMETER_SOURCE_USER:?}, got \
             {in_group}"
        );
    }
}

#[tokio::test]
async fn a_postgresql_family_publishes_no_mysql_server_mode() {
    let router = emulator();
    for family in POSTGRES_FAMILIES {
        let reported = engine_default(&router, family, PARAMETER).await;
        assert!(
            one_parameter(family, &reported, PARAMETER).is_none(),
            "case {family:?}: a MySQL server mode is no parameter of the PostgreSQL \
             vocabulary, got {reported}"
        );
    }
}

#[tokio::test]
async fn the_default_parameter_report_is_served_in_parameter_name_order() {
    let router = emulator();
    // Every family of both vocabularies, read through page sizes that cut the report at
    // different points: the order is the REPORT's, so it holds however the pages fall.
    for family in MYSQL_FAMILIES.iter().chain(POSTGRES_FAMILIES.iter()) {
        for page_size in [20, 100] {
            let case = format!("{family} in pages of {page_size}");
            let mut names: Vec<String> = Vec::new();
            let mut marker: Option<String> = None;
            for page in 0..200 {
                let case = format!("{case}, page {page}");
                let mut request: Vec<(&str, String)> = vec![
                    ("DBParameterGroupFamily", (*family).to_string()),
                    ("MaxRecords", page_size.to_string()),
                ];
                if let Some(from) = &marker {
                    request.push(("Marker", from.clone()));
                }
                let body = expect_ok(&case, call(&router, "DescribeEngineDefaultParameters", &request).await);
                let page_names: Vec<String> = subtrees(&body, "Parameter")
                    .into_iter()
                    .filter_map(|entry| optional_text(&entry, "ParameterName"))
                    .collect();
                assert!(
                    page_names.len() <= page_size,
                    "case {case:?}: a page holds at most MaxRecords={page_size} rows, got {}",
                    page_names.len()
                );
                names.extend(page_names);
                marker = subtrees(&body, "EngineDefaults")
                    .first()
                    .and_then(|defaults| optional_text(defaults, "Marker"));
                if marker.is_none() {
                    break;
                }
            }
            assert!(
                marker.is_none(),
                "case {case:?}: paging over the report must terminate"
            );
            let mut ascending = names.clone();
            ascending.sort();
            ascending.dedup();
            assert_eq!(
                names, ascending,
                "case {case:?}: the report serves each parameter once, in parameter-name \
                 order, got {names:?}"
            );
        }
    }
}
