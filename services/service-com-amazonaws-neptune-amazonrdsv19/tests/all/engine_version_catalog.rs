// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DescribeDBEngineVersions`, the report of the engine versions this
//! control plane publishes.
//!
//! THE RULE: the report answers out of ONE published catalogue (`state::ENGINE_VERSIONS`),
//! oldest release first, and every input member of the operation is a FILTER over it —
//! `Engine`, `EngineVersion` (matched exactly or by the major version line it belongs to) and
//! `DBParameterGroupFamily` select the rows that match, `DefaultOnly` narrows to the default
//! version of the engine, or of the line a request narrowed to — so a value that names nothing
//! the catalogue carries selects no record instead of refusing the call, while the `Filters`
//! member the model states is "not currently supported" IS refused. Every member of a record is
//! that row's own or derived from the release it names: the family of its line, the product and
//! the RELEASE in its description, the log types the release can export, the capabilities of
//! that release, and an upgrade chain naming every later release the catalogue publishes.
//!
//! The same catalogue answers which family a version belongs to, so a cluster created on a
//! published version reports the family this report publishes for it.
//!
//! The rules are asserted over TABLES spanning what they generalise over: every published row,
//! each documented filter alone and crossed, the case of a value, both published bounds of
//! `MaxRecords` and one step past each, and a page size that makes the catalogue span several
//! pages.
//!
//! Every test drives the service over its real wire protocol (awsQuery form bodies in, XML
//! out) through the wire harness this test target shares (`db_cluster_lifecycle::Neptune`), so
//! each assertion reads the XML the emulator itself answered with.

use service_com_amazonaws_neptune_amazonrdsv19::state;

use crate::db_cluster_lifecycle::{Neptune, Reply};

/// The operation under test.
const ACTION: &str = "DescribeDBEngineVersions";

/// The `<Code>` a request this service refuses outside its modelled errors carries.
const VALIDATION_CODE: &str = "ValidationException";

/// The `<Code>` a page size outside the window its member publishes carries: the Query API's
/// own client error for a member VALUE outside the domain that member accepts. The sentence
/// that code carries is asserted over every report of this front door in
/// [`crate::page_size_refusal_sentence`].
const PAGE_SIZE_CODE: &str = "InvalidParameterValue";

/// The engine this view of the shared front door serves.
const ENGINE: &str = "neptune";

/// One record of the report, as the response carries it.
#[derive(Debug, PartialEq, Eq)]
struct Record {
    engine: String,
    version: String,
    family: String,
    engine_description: String,
    version_description: String,
    exportable_log_types: Vec<String>,
    supports_log_exports: String,
    supports_read_replica: String,
    supports_global_databases: String,
    upgrade_targets: Vec<Target>,
}

/// One upgrade target of such a record.
#[derive(Debug, PartialEq, Eq)]
struct Target {
    engine: String,
    version: String,
    description: String,
    auto_upgrade: String,
    is_major_version_upgrade: String,
    supports_global_databases: String,
}

/// Every record of the report, in the order the body lists them.
fn records(reply: &Reply) -> Vec<Record> {
    let document =
        roxmltree::Document::parse(&reply.body).expect("the service answers a well-formed body");
    let Some(list) = document
        .descendants()
        .find(|node| node.has_tag_name("DBEngineVersions"))
    else {
        return Vec::new();
    };
    list.children()
        .filter(|node| node.is_element())
        .map(|version| {
            let member = |name: &str| text_of(version, name);
            Record {
                engine: member("Engine"),
                version: member("EngineVersion"),
                family: member("DBParameterGroupFamily"),
                engine_description: member("DBEngineDescription"),
                version_description: member("DBEngineVersionDescription"),
                exportable_log_types: children_text(version, "ExportableLogTypes"),
                supports_log_exports: member("SupportsLogExportsToCloudwatchLogs"),
                supports_read_replica: member("SupportsReadReplica"),
                supports_global_databases: member("SupportsGlobalDatabases"),
                upgrade_targets: targets(version),
            }
        })
        .collect()
}

/// The upgrade targets of one record, in the order the body lists them.
fn targets(version: roxmltree::Node<'_, '_>) -> Vec<Target> {
    version
        .children()
        .find(|node| node.has_tag_name("ValidUpgradeTarget"))
        .map(|list| {
            list.children()
                .filter(|node| node.is_element())
                .map(|target| Target {
                    engine: text_of(target, "Engine"),
                    version: text_of(target, "EngineVersion"),
                    description: text_of(target, "Description"),
                    auto_upgrade: text_of(target, "AutoUpgrade"),
                    is_major_version_upgrade: text_of(target, "IsMajorVersionUpgrade"),
                    supports_global_databases: text_of(target, "SupportsGlobalDatabases"),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The text of the direct child element `name`, or the empty string when absent.
fn text_of(node: roxmltree::Node<'_, '_>, name: &str) -> String {
    node.children()
        .find(|child| child.has_tag_name(name))
        .map(|child| child.text().unwrap_or_default().to_string())
        .unwrap_or_default()
}

/// The texts of every element child of the direct child element `name` (an XML list).
fn children_text(node: roxmltree::Node<'_, '_>, name: &str) -> Vec<String> {
    node.children()
        .find(|child| child.has_tag_name(name))
        .map(|list| {
            list.children()
                .filter(|child| child.is_element())
                .map(|child| child.text().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The versions `reply` reports, in order.
fn reported_versions(reply: &Reply) -> Vec<String> {
    records(reply)
        .into_iter()
        .map(|record| record.version)
        .collect()
}

/// The text of the first element named `name` in `reply`, or `None` when the body carries no
/// such element — which is how an ABSENT member is told from a reported one.
fn optional_text(reply: &Reply, name: &str) -> Option<String> {
    let document =
        roxmltree::Document::parse(&reply.body).expect("the service answers a well-formed body");
    document
        .descendants()
        .find(|node| node.has_tag_name(name))
        .map(|node| node.text().unwrap_or_default().to_string())
        .filter(|text| !text.is_empty())
}

/// Every published version, in the catalogue's own order.
fn every_version() -> Vec<String> {
    state::engine_versions()
        .map(|row| row.version.to_string())
        .collect()
}

/// The version the catalogue designates the engine's default.
fn default_version() -> String {
    state::engine_versions()
        .find(|row| row.default_of.is_engine_default())
        .map(|row| row.version.to_string())
        .expect("the published catalogue designates a default version")
}

/// The report, or a panic naming the case when the service did not serve it.
async fn report(neptune: &Neptune, case: &str, params: &[(&str, &str)]) -> Reply {
    let reply = neptune.call(ACTION, params).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected the report to be served, got {} with body {}",
        reply.status, reply.body
    );
    reply
}

#[tokio::test]
async fn every_member_of_a_record_is_read_out_of_the_published_catalogue() {
    // Every record's members are the catalogue row's own: the engine, the release, the family
    // of its line, the engine's description, the product and release in the version
    // description, the log types that release exports, and the capability flags of that
    // release.
    let neptune = Neptune::new();
    let listed = report(&neptune, "the whole report", &[]).await;

    let expected: Vec<Record> = state::engine_versions()
        .map(|row| Record {
            engine: ENGINE.to_string(),
            version: row.version.to_string(),
            family: row.family.to_string(),
            engine_description: state::ENGINE_DESCRIPTION.to_string(),
            version_description: state::engine_version_description(row.version),
            exportable_log_types: state::exportable_log_types(row.version),
            supports_log_exports: "true".to_string(),
            supports_read_replica: "false".to_string(),
            supports_global_databases: state::supports_global_databases(row.version).to_string(),
            upgrade_targets: state::valid_upgrade_targets(row)
                .into_iter()
                .map(|target| Target {
                    engine: target.engine.unwrap_or_default(),
                    version: target.engine_version.clone().unwrap_or_default(),
                    description: target.description.unwrap_or_default(),
                    auto_upgrade: target.auto_upgrade.unwrap_or_default().to_string(),
                    is_major_version_upgrade: target
                        .is_major_version_upgrade
                        .unwrap_or_default()
                        .to_string(),
                    supports_global_databases: target
                        .supports_global_databases
                        .unwrap_or_default()
                        .to_string(),
                })
                .collect(),
        })
        .collect();
    let actual = records(&listed);
    assert_eq!(
        actual, expected,
        "case \"the whole report\": expected the published catalogue in its own order, got {}",
        listed.body
    );

    // Each record's description names the product and the RELEASE of its version, which is the
    // version plus the build the engine publishes for it, and every record carries the audit
    // log among its exportable log types.
    for record in &actual {
        assert!(
            record.version_description.starts_with("Neptune ")
                && record.version_description.contains(&record.version),
            "case {:?}: the description names the product and the release of this version, \
             got {:?}",
            record.version,
            record.version_description
        );
        assert!(
            record.exportable_log_types.contains(&"audit".to_string()),
            "case {:?}: every published release exports the audit log, got {:?}",
            record.version,
            record.exportable_log_types
        );
    }
}

#[tokio::test]
async fn the_upgrade_chain_names_every_later_published_release() {
    // The chain names every release published after the version: a later release of the line it
    // runs (a minor upgrade) and every release of a line published after it (a major upgrade).
    // Asserted over every published row, so the table spans a release inside a line, a line's
    // last release, and the engine's own latest release, which has nothing after it at all.
    let neptune = Neptune::new();
    let listed = report(&neptune, "the whole report", &[]).await;
    let published = every_version();

    for record in records(&listed) {
        let row = state::engine_versions()
            .find(|row| row.version == record.version)
            .expect("every reported record is a published row");
        let expected: Vec<String> = state::engine_versions()
            .skip_while(|candidate| candidate.version != row.version)
            .skip(1)
            .map(|candidate| candidate.version.to_string())
            .collect();
        let named: Vec<String> = record
            .upgrade_targets
            .iter()
            .map(|target| target.version.clone())
            .collect();
        assert_eq!(
            named, expected,
            "case {:?}: expected every later published release {expected:?}, got {named:?}",
            record.version
        );

        for target in &record.upgrade_targets {
            // A target is published, names this engine, and reports whether reaching it
            // crosses a line. Nothing is applied automatically: this control plane applies a
            // later BUILD of the running version by itself, never another published version.
            assert!(
                published.contains(&target.version),
                "case {:?}: a target names a published version, got {:?}",
                record.version,
                target.version
            );
            assert_eq!(
                (target.engine.as_str(), target.auto_upgrade.as_str()),
                (ENGINE, "false"),
                "case {:?}: a target names this engine and is applied by no automatic upgrade, \
                 got {target:?}",
                record.version
            );
            let crosses_a_line = state::engine_versions()
                .find(|candidate| candidate.version == target.version)
                .is_some_and(|candidate| candidate.line != row.line);
            assert_eq!(
                target.is_major_version_upgrade,
                crosses_a_line.to_string(),
                "case {:?}: reaching {:?} is a major version upgrade only across lines, got \
                 {target:?}",
                record.version,
                target.version
            );
            // Every capability a target reports is the TARGET's own.
            assert_eq!(
                target.supports_global_databases,
                state::supports_global_databases(&target.version).to_string(),
                "case {:?}: the target {:?} reports its OWN global-database support, got \
                 {target:?}",
                record.version,
                target.version
            );
        }
    }
}

/// One row of the filter table: the case, the request's parameters, and the versions the report
/// must carry, in order.
struct FilterCase {
    label: &'static str,
    params: Vec<(&'static str, String)>,
    expected: Vec<String>,
}

/// The table: each documented filter on its own, crossed with `DefaultOnly`, in both cases of a
/// value, and naming values the catalogue does not carry.
fn filter_cases() -> Vec<FilterCase> {
    let default = default_version();
    let line_of_default = state::engine_versions()
        .find(|row| row.default_of.is_engine_default())
        .expect("the catalogue designates a default version");
    let family = line_of_default.family.to_string();
    let line = line_of_default.line.to_string();
    let releases_of_the_line: Vec<String> = state::engine_versions()
        .filter(|row| row.line == line_of_default.line)
        .map(|row| row.version.to_string())
        .collect();
    let first_line = state::engine_versions()
        .next()
        .expect("the catalogue publishes a release");
    let first_family_releases: Vec<String> = state::engine_versions()
        .filter(|row| row.family == first_line.family)
        .map(|row| row.version.to_string())
        .collect();
    let first_family_default = state::engine_versions()
        .filter(|row| row.family == first_line.family)
        .find(|row| row.default_of.is_line_default())
        .map(|row| row.version.to_string())
        .expect("every published line designates a default release");
    vec![
        FilterCase {
            label: "no filter at all",
            params: vec![],
            expected: every_version(),
        },
        FilterCase {
            label: "the engine this view serves",
            params: vec![("Engine", ENGINE.to_string())],
            expected: every_version(),
        },
        FilterCase {
            label: "the engine named in another case",
            params: vec![("Engine", "NEPTUNE".to_string())],
            expected: every_version(),
        },
        FilterCase {
            label: "another engine of the shared front door",
            params: vec![("Engine", "docdb".to_string())],
            expected: Vec::new(),
        },
        FilterCase {
            label: "one published release by name",
            params: vec![("EngineVersion", default.clone())],
            expected: vec![default.clone()],
        },
        FilterCase {
            label: "a published release in another case",
            params: vec![("EngineVersion", default.to_ascii_uppercase())],
            expected: vec![default.clone()],
        },
        FilterCase {
            label: "a major version line, which selects its releases",
            params: vec![("EngineVersion", line.clone())],
            expected: releases_of_the_line.clone(),
        },
        FilterCase {
            label: "a release this engine has never had",
            params: vec![("EngineVersion", "9.9.9.9".to_string())],
            expected: Vec::new(),
        },
        FilterCase {
            label: "a published parameter group family",
            params: vec![("DBParameterGroupFamily", family.clone())],
            expected: releases_of_the_line.clone(),
        },
        FilterCase {
            label: "the family of the engine's first line",
            params: vec![("DBParameterGroupFamily", first_line.family.to_string())],
            expected: first_family_releases,
        },
        FilterCase {
            label: "a family no line of this engine publishes",
            params: vec![("DBParameterGroupFamily", "neptune9".to_string())],
            expected: Vec::new(),
        },
        FilterCase {
            label: "DefaultOnly, which selects the engine's default version",
            params: vec![("DefaultOnly", "true".to_string())],
            expected: vec![default.clone()],
        },
        FilterCase {
            label: "DefaultOnly false keeps the whole report",
            params: vec![("DefaultOnly", "false".to_string())],
            expected: every_version(),
        },
        FilterCase {
            label: "DefaultOnly narrowed to a family selects that line's default",
            params: vec![
                ("DefaultOnly", "true".to_string()),
                ("DBParameterGroupFamily", first_line.family.to_string()),
            ],
            expected: vec![first_family_default],
        },
        FilterCase {
            label: "DefaultOnly narrowed to the default's own line",
            params: vec![
                ("DefaultOnly", "true".to_string()),
                ("EngineVersion", line),
            ],
            expected: vec![default.clone()],
        },
        FilterCase {
            label: "the engine and one of its releases together",
            params: vec![
                ("Engine", ENGINE.to_string()),
                ("EngineVersion", default.clone()),
            ],
            expected: vec![default.clone()],
        },
        FilterCase {
            label: "another engine and a release this one publishes",
            params: vec![
                ("Engine", "aurora-postgresql".to_string()),
                ("EngineVersion", default),
            ],
            expected: Vec::new(),
        },
        FilterCase {
            label: "a release that is not in the family named beside it",
            params: vec![
                ("EngineVersion", first_family_releases_first()),
                ("DBParameterGroupFamily", family),
            ],
            expected: Vec::new(),
        },
    ]
}

/// The first release of the engine's first line, for the row that crosses two filters that
/// cannot both hold.
fn first_family_releases_first() -> String {
    state::engine_versions()
        .next()
        .map(|row| row.version.to_string())
        .expect("the catalogue publishes a release")
}

#[tokio::test]
async fn every_documented_filter_selects_out_of_the_catalogue() {
    let neptune = Neptune::new();
    for case in filter_cases() {
        let params: Vec<(&str, &str)> = case
            .params
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let listed = report(&neptune, case.label, &params).await;
        let versions = reported_versions(&listed);
        assert_eq!(
            versions, case.expected,
            "case {:?}: expected {:?}, got {}",
            case.label, case.expected, listed.body
        );
    }
}

#[tokio::test]
async fn the_marker_walks_the_catalogue_one_published_page_at_a_time() {
    // `MaxRecords`: "Default: 100 Constraints: Minimum 20, maximum 100." Both published bounds
    // are accepted and one step past each is refused; the smallest page makes the catalogue
    // span several pages, each carrying the marker the next resumes at and the last carrying
    // none.
    let neptune = Neptune::new();
    let (low, high) = state::MAX_RECORDS_BOUNDS;
    for (case, max_records) in [
        ("no MaxRecords, so the default page", None),
        ("the largest page the member documents", Some(high)),
    ] {
        let value = max_records.map(|value| value.to_string());
        let mut params: Vec<(&str, &str)> = Vec::new();
        if let Some(value) = value.as_deref() {
            params.push(("MaxRecords", value));
        }
        let listed = report(&neptune, case, &params).await;
        assert_eq!(
            reported_versions(&listed),
            every_version(),
            "case {case:?}: the whole catalogue fits one page, got {}",
            listed.body
        );
        assert_eq!(
            optional_text(&listed, "Marker"),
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
        let refused = neptune.call(ACTION, &[("MaxRecords", value.as_str())]).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, PAGE_SIZE_CODE),
            "case {case:?}: a MaxRecords outside the documented range is refused, got {} with {}",
            refused.status,
            refused.body
        );
    }

    let page_size = low.to_string();
    let mut walked: Vec<String> = Vec::new();
    let mut marker: Option<String> = None;
    for step in 0..=every_version().len() {
        let mut params: Vec<(&str, &str)> = vec![("MaxRecords", page_size.as_str())];
        if let Some(from) = marker.as_deref() {
            params.push(("Marker", from));
        }
        let case = format!("page {step} of the walk");
        let listed = report(&neptune, &case, &params).await;
        let versions = reported_versions(&listed);
        assert!(
            versions.len() <= low as usize,
            "case {case:?}: a page carries at most the page size, got {versions:?}"
        );
        walked.extend(versions);
        marker = optional_text(&listed, "Marker");
        if marker.is_none() {
            break;
        }
    }
    assert_eq!(
        marker, None,
        "the walk ends on a page with no marker, got {marker:?}"
    );
    assert_eq!(
        walked,
        every_version(),
        "the walked pages are the whole catalogue in its published order, got {walked:?}"
    );
}

#[tokio::test]
async fn a_filters_member_is_refused_rather_than_silently_dropped() {
    // `Filters`: "Not currently supported" — so this report supports no filter name at all, and
    // a request carrying one is refused in the sentence this service answers an unsupported
    // filter name with, naming the name the request carried.
    let neptune = Neptune::new();
    for (case, name, params) in [
        (
            "a filter name another report of this API publishes",
            "engine",
            vec![
                ("Filters.Filter.1.Name", "engine"),
                ("Filters.Filter.1.Values.Value.1", ENGINE),
            ],
        ),
        (
            "a filter beside a supported member",
            "engine-version",
            vec![
                ("Engine", ENGINE),
                ("Filters.Filter.1.Name", "engine-version"),
                ("Filters.Filter.1.Values.Value.1", "1.4.8.0"),
            ],
        ),
    ] {
        let refused = neptune.call(ACTION, &params).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, VALIDATION_CODE),
            "case {case:?}: an unsupported filter is refused, got {} with {}",
            refused.status,
            refused.body
        );
        let expected = format!("Unrecognized filter name: {name}");
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {}",
            refused.body
        );
    }
}

#[tokio::test]
async fn a_cluster_runs_the_family_this_report_publishes_for_its_version() {
    // The cross-report rule: the family a version belongs to is this catalogue's own column, so
    // a cluster created on a published version reports the family the report publishes for it —
    // including the engine's first line, whose family is NOT the line's own name. Read off the
    // wire from both reports, so neither can be answered from a catalogue of its own.
    let neptune = Neptune::new();
    let rows: Vec<(String, String)> = [
        state::engine_versions().next(),
        state::engine_versions().find(|row| row.default_of.is_engine_default()),
    ]
    .into_iter()
    .flatten()
    .map(|row| (row.version.to_string(), row.family.to_string()))
    .collect();

    for (index, (version, family)) in rows.iter().enumerate() {
        let listed = report(
            &neptune,
            version,
            &[("EngineVersion", version.as_str())],
        )
        .await;
        assert_eq!(
            records(&listed)
                .first()
                .map(|record| record.family.clone()),
            Some(family.clone()),
            "case {version:?}: the report publishes the family of this version, got {}",
            listed.body
        );

        let identifier = format!("emu-engine-version-{index}");
        let created = neptune
            .call(
                "CreateDBCluster",
                &[
                    ("DBClusterIdentifier", identifier.as_str()),
                    ("Engine", ENGINE),
                    ("EngineVersion", version.as_str()),
                ],
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {version:?}: expected the create to be served, got {} with body {}",
            created.status, created.body
        );
        let group = format!("default.{family}");
        assert_eq!(
            optional_text(&created, "DBClusterParameterGroup"),
            Some(group.clone()),
            "case {version:?}: a cluster of this version gets the default group of {family:?}, \
             got {}",
            created.body
        );
    }
}
