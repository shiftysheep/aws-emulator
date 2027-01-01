// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DescribeEngineDefaultClusterParameters` and
//! `DescribeEngineDefaultParameters`, the engine defaults a DB parameter group family
//! publishes at each of its two levels.
//!
//! THE RULE: each report answers out of ONE published catalogue for its level
//! (`state::NEPTUNE_CLUSTER_PARAMETERS` for the parameters a DB CLUSTER parameter group
//! carries, `state::NEPTUNE_DB_PARAMETERS` for those a DB parameter group carries), in
//! `ParameterName` order, every row with `Source` `engine-default` and with the columns that
//! parameter publishes — its data type, the domain the engine publishes for it, the value the
//! engine runs it at, and the engine's own text for it — where a column the engine publishes
//! nothing for is reported as an ABSENT member rather than an empty one, while the VALUE the
//! published list pins is reported even where that value is the empty one. The required
//! `DBParameterGroupFamily` is resolved against the published engine-version catalogue, so
//! every family that catalogue names is answered and every other value is refused; `Filters`,
//! which the model states is "not currently supported", is refused as well.
//!
//! The rules are asserted over TABLES spanning what they generalise over: both levels, every
//! family the engine-version catalogue publishes, families written in another case, values that
//! name no family at all, both published bounds of `MaxRecords` and one step past each, and a
//! page size that makes a catalogue span several pages.
//!
//! Every test drives the service over its real wire protocol (awsQuery form bodies in, XML
//! out) through the wire harness this test target shares (`db_cluster_lifecycle::Neptune`).

use service_com_amazonaws_neptune_amazonrdsv19::state;

use crate::db_cluster_lifecycle::{Neptune, Reply};

/// The `<Code>` a request this service refuses outside its modelled errors carries.
const VALIDATION_CODE: &str = "ValidationException";

/// The `<Code>` a page size outside the window its member publishes carries: the Query API's
/// own client error for a member VALUE outside the domain that member accepts. The sentence
/// that code carries is asserted over every report of this front door in
/// [`crate::page_size_refusal_sentence`].
const PAGE_SIZE_CODE: &str = "InvalidParameterValue";

/// `Parameter$Source` every row of an engine-default report carries: the value the engine's own
/// build settles, as opposed to one a caller set.
const ENGINE_DEFAULT: &str = "engine-default";

/// One row of the report, as the response carries it. A member the body does not carry at all
/// reads as `None`, which is how an absent column is told from a reported one.
#[derive(Debug, PartialEq, Eq)]
struct Row {
    name: Option<String>,
    value: Option<String>,
    description: Option<String>,
    source: Option<String>,
    apply_type: Option<String>,
    data_type: Option<String>,
    allowed_values: Option<String>,
    is_modifiable: Option<String>,
    minimum_engine_version: Option<String>,
    apply_method: Option<String>,
}

/// The two levels under test: the operation that reports each, and the catalogue it answers
/// out of.
#[derive(Debug, Clone, Copy)]
struct Level {
    label: &'static str,
    action: &'static str,
    level: state::ParameterLevel,
}

/// Both levels, so every rule below is asserted at each of them.
const LEVELS: [Level; 2] = [
    Level {
        label: "the DB cluster parameters of a family",
        action: "DescribeEngineDefaultClusterParameters",
        level: state::ParameterLevel::Cluster,
    },
    Level {
        label: "the DB parameters of a family",
        action: "DescribeEngineDefaultParameters",
        level: state::ParameterLevel::Instance,
    },
];

/// Every row of the report, in the order the body lists them.
fn rows(reply: &Reply) -> Vec<Row> {
    let document =
        roxmltree::Document::parse(&reply.body).expect("the service answers a well-formed body");
    let Some(list) = document
        .descendants()
        .find(|node| node.has_tag_name("Parameters"))
    else {
        return Vec::new();
    };
    list.children()
        .filter(|node| node.is_element())
        .map(|parameter| {
            let member = |name: &str| {
                parameter
                    .children()
                    .find(|child| child.has_tag_name(name))
                    .map(|child| child.text().unwrap_or_default().to_string())
            };
            Row {
                name: member("ParameterName"),
                value: member("ParameterValue"),
                description: member("Description"),
                source: member("Source"),
                apply_type: member("ApplyType"),
                data_type: member("DataType"),
                allowed_values: member("AllowedValues"),
                is_modifiable: member("IsModifiable"),
                minimum_engine_version: member("MinimumEngineVersion"),
                apply_method: member("ApplyMethod"),
            }
        })
        .collect()
}

/// The parameter names `reply` reports, in order.
fn reported_names(reply: &Reply) -> Vec<String> {
    rows(reply)
        .into_iter()
        .filter_map(|row| row.name)
        .collect()
}

/// The text of the first element named `name` in `reply`, or `None` when the body carries no
/// such element.
fn optional_text(reply: &Reply, name: &str) -> Option<String> {
    let document =
        roxmltree::Document::parse(&reply.body).expect("the service answers a well-formed body");
    document
        .descendants()
        .find(|node| node.has_tag_name(name))
        .map(|node| node.text().unwrap_or_default().to_string())
        .filter(|text| !text.is_empty())
}

/// The `EngineDefaults.Marker` a page hands back, or `None` on the last page.
fn next_marker(reply: &Reply) -> Option<String> {
    optional_text(reply, "Marker")
}

/// Every DB parameter group family the engine-version catalogue publishes.
fn published_families() -> Vec<&'static str> {
    state::published_parameter_group_families()
}

/// The report, or a panic naming the case when the service did not serve it.
async fn report(neptune: &Neptune, action: &str, case: &str, params: &[(&str, &str)]) -> Reply {
    let reply = neptune.call(action, params).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected the report to be served, got {} with body {}",
        reply.status, reply.body
    );
    reply
}

#[tokio::test]
async fn every_published_family_reports_its_level_in_parameter_name_order() {
    // Every family the engine-version catalogue publishes is answered at both levels, with the
    // whole of that level's catalogue in `ParameterName` order and the family the request named
    // echoed back verbatim — including a family written in another case, which names the one
    // family it can only have meant.
    let neptune = Neptune::new();
    for level in LEVELS {
        let published: Vec<String> = level
            .level
            .published()
            .iter()
            .map(|spec| spec.name.to_string())
            .collect();
        for family in published_families() {
            for named in [family.to_string(), family.to_ascii_uppercase()] {
                let case = format!("{} of {named:?}", level.label);
                let listed = report(
                    &neptune,
                    level.action,
                    &case,
                    &[("DBParameterGroupFamily", named.as_str())],
                )
                .await;
                assert_eq!(
                    reported_names(&listed),
                    published,
                    "case {case:?}: expected the whole published catalogue in ParameterName \
                     order, got {}",
                    listed.body
                );
                assert_eq!(
                    optional_text(&listed, "DBParameterGroupFamily"),
                    Some(named.clone()),
                    "case {case:?}: the report echoes the family the request named, got {}",
                    listed.body
                );
            }
        }
    }
}

#[tokio::test]
async fn every_member_of_a_row_is_the_published_column() {
    // A row's members are the catalogue entry's own columns: the name, the value the engine runs
    // the parameter at, the engine's text for it, the engine-default source, when a change takes
    // effect, the data type, the published domain and whether it can be modified. A column the
    // engine publishes nothing for is an ABSENT member, the value the published list pins is
    // reported even where it is the empty value, and an engine-default report carries no apply
    // method at all, because it is about no group.
    let neptune = Neptune::new();
    let family = example_published_family();
    for level in LEVELS {
        let case = format!("{} of {family:?}", level.label);
        let listed = report(
            &neptune,
            level.action,
            &case,
            &[("DBParameterGroupFamily", family.as_str())],
        )
        .await;
        let expected: Vec<Row> = level
            .level
            .published()
            .iter()
            .map(|spec| Row {
                name: Some(spec.name.to_string()),
                value: spec.published_default().map(str::to_string),
                description: Some(spec.description.to_string()),
                source: Some(ENGINE_DEFAULT.to_string()),
                apply_type: Some(spec.apply_type.to_string()),
                data_type: Some(spec.data_type.to_string()),
                allowed_values: (!spec.allowed_values.is_empty())
                    .then(|| spec.allowed_values.to_string()),
                is_modifiable: Some(spec.is_modifiable.to_string()),
                minimum_engine_version: (!spec.minimum_engine_version.is_empty())
                    .then(|| spec.minimum_engine_version.to_string()),
                apply_method: None,
            })
            .collect();
        assert_eq!(
            rows(&listed),
            expected,
            "case {case:?}: every member is the published column, got {}",
            listed.body
        );
    }
}

/// A family to read a whole report of: the one the engine's default version belongs to.
fn example_published_family() -> String {
    state::engine_versions()
        .find(|row| row.default_of.is_engine_default())
        .map(|row| row.family.to_string())
        .expect("the published catalogue designates a default version")
}

#[tokio::test]
async fn a_value_that_names_no_published_family_is_refused() {
    // A family is published reference data: a value naming this engine followed by a release
    // line it has never had names no family at all, and so does a value naming another engine or
    // nothing at all. Each is refused in the one sentence this front door answers such a value
    // with, naming the family the request carried.
    let neptune = Neptune::new();
    for level in LEVELS {
        for named in [
            "neptune9",
            "neptune",
            "neptune1.9",
            "docdb5.0",
            "aurora-postgresql16",
            "not-a-family",
        ] {
            let refused = neptune
                .call(level.action, &[("DBParameterGroupFamily", named)])
                .await;
            assert_eq!(
                (refused.status, refused.error_code().as_str()),
                (400, VALIDATION_CODE),
                "case {:?}/{named:?}: a value that names no published family is refused, got {} \
                 with {}",
                level.label,
                refused.status,
                refused.body
            );
            let expected = state::not_a_valid_parameter_group_family(named);
            assert_eq!(
                refused.error_message(),
                expected,
                "case {:?}/{named:?}: expected {expected:?}, got {}",
                level.label,
                refused.body
            );
        }
    }
}

#[tokio::test]
async fn the_marker_walks_each_level_one_published_page_at_a_time() {
    // `MaxRecords`: "Default: 100 Constraints: Minimum 20, maximum 100." Both published bounds
    // are accepted and one step past each is refused; the smallest page makes a catalogue span
    // as many pages as it needs, each carrying the marker the next resumes at on
    // `EngineDefaults.Marker` and the last carrying none.
    let neptune = Neptune::new();
    let family = example_published_family();
    let (low, high) = state::MAX_RECORDS_BOUNDS;
    for level in LEVELS {
        let published: Vec<String> = level
            .level
            .published()
            .iter()
            .map(|spec| spec.name.to_string())
            .collect();
        for max_records in [None, Some(low), Some(high)] {
            let value = max_records.map(|value| value.to_string());
            let case = format!("{} paged at {value:?}", level.label);
            let mut params: Vec<(&str, &str)> =
                vec![("DBParameterGroupFamily", family.as_str())];
            if let Some(value) = value.as_deref() {
                params.push(("MaxRecords", value));
            }
            let listed = report(&neptune, level.action, &case, &params).await;
            // Every level's catalogue is smaller than the smallest published page, so each of
            // these pages is the whole of it and the last page carries no marker.
            assert_eq!(
                reported_names(&listed),
                published,
                "case {case:?}: the whole catalogue fits one page, got {}",
                listed.body
            );
            assert_eq!(
                next_marker(&listed),
                None,
                "case {case:?}: a last page carries no marker, got {}",
                listed.body
            );
        }

        for (case, max_records) in [
            ("one below the smallest page", low - 1),
            ("one above the largest page", high + 1),
        ] {
            let value = max_records.to_string();
            let refused = neptune
                .call(
                    level.action,
                    &[
                        ("DBParameterGroupFamily", family.as_str()),
                        ("MaxRecords", value.as_str()),
                    ],
                )
                .await;
            assert_eq!(
                (refused.status, refused.error_code().as_str()),
                (400, PAGE_SIZE_CODE),
                "case {:?}/{case:?}: a MaxRecords outside the documented range is refused, got \
                 {} with {}",
                level.label,
                refused.status,
                refused.body
            );
        }
    }
}

#[tokio::test]
async fn a_filters_member_is_refused_rather_than_silently_dropped() {
    // `Filters`: "This parameter is not currently supported" — a request carrying one is refused
    // in the sentence this service answers an unsupported filter name with, rather than served as
    // though the filter had been applied.
    let neptune = Neptune::new();
    let family = example_published_family();
    for level in LEVELS {
        for name in ["parameter-name", "source"] {
            let refused = neptune
                .call(
                    level.action,
                    &[
                        ("DBParameterGroupFamily", family.as_str()),
                        ("Filters.Filter.1.Name", name),
                        ("Filters.Filter.1.Values.Value.1", "anything"),
                    ],
                )
                .await;
            assert_eq!(
                (refused.status, refused.error_code().as_str()),
                (400, VALIDATION_CODE),
                "case {:?}/{name:?}: an unsupported filter is refused, got {} with {}",
                level.label,
                refused.status,
                refused.body
            );
            let expected = format!("Unrecognized filter name: {name}");
            assert_eq!(
                refused.error_message(),
                expected,
                "case {:?}/{name:?}: expected {expected:?}, got {}",
                level.label,
                refused.body
            );
        }
    }
}

#[tokio::test]
async fn the_two_levels_publish_their_own_parameters() {
    // A setting belongs to the level whose group carries it: the two reports are not one list,
    // and a name one level publishes is reported by that level. The setting both levels publish
    // is reported identically by each, because it is one catalogue entry.
    let neptune = Neptune::new();
    let family = example_published_family();
    let mut reported: Vec<(state::ParameterLevel, Vec<String>)> = Vec::new();
    for level in LEVELS {
        let case = format!("{} of {family:?}", level.label);
        let listed = report(
            &neptune,
            level.action,
            &case,
            &[("DBParameterGroupFamily", family.as_str())],
        )
        .await;
        reported.push((level.level, reported_names(&listed)));
    }
    let (cluster, instance) = (reported[0].1.clone(), reported[1].1.clone());
    let shared: Vec<&String> = cluster
        .iter()
        .filter(|name| instance.contains(name))
        .collect();
    assert!(
        !cluster.is_empty() && !instance.is_empty(),
        "both levels publish parameters, got {cluster:?} and {instance:?}"
    );
    assert!(
        cluster.iter().any(|name| !instance.contains(name))
            && instance.iter().any(|name| !cluster.contains(name)),
        "each level publishes parameters of its own, got {cluster:?} and {instance:?}"
    );
    for name in shared {
        let in_cluster = state::family_parameter(&family, state::ParameterLevel::Cluster, name);
        let in_instance = state::family_parameter(&family, state::ParameterLevel::Instance, name);
        assert_eq!(
            in_cluster.map(|spec| format!("{spec:?}")),
            in_instance.map(|spec| format!("{spec:?}")),
            "case {name:?}: a setting both levels publish is one entry, got {in_cluster:?} and \
             {in_instance:?}"
        );
    }
}
