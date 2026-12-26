// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ENGINE METADATA this control plane publishes as fixed text and
//! fixed edges: the engine-default parameter catalogues of a DB parameter group family and the
//! upgrade chain of a published engine version.
//!
//! THE RULES these tables pin, each asserted over the wire (awsQuery form bodies in, XML out)
//! through the harness this test target shares (`db_cluster_lifecycle::Neptune`):
//!
//! 1. `Parameter$ParameterValue` is reported for every entry the published list PINS a value
//!    for, carrying the EMPTY value where that is what the list pins — the member is present
//!    as an empty element rather than left out, so a client reading it to learn a default
//!    never has to tell an absent member from an empty default.
//! 2. `Parameter$Description` is the engine's own published text for that parameter name,
//!    reported byte for byte, at both levels a family has.
//! 3. `DBEngineVersion$ValidUpgradeTarget` names every release the catalogue publishes AFTER
//!    the version, not just the next step of the chain, each target reporting its own
//!    capabilities.
//!
//! The expectations below are LITERALS rather than the catalogue read back through itself, so
//! a published value that drifts fails here; each table spans what its rule generalises over
//! (a pinned empty value, a switch, an enumeration, an integer, both parameter levels; the
//! oldest release, a release inside the newest line, and the newest release of all), and names
//! entries the issue that occasioned these rules never cited.

use service_com_amazonaws_neptune_amazonrdsv19::state;

use crate::db_cluster_lifecycle::{Neptune, Reply};

/// The report of the parameters a DB CLUSTER parameter group family publishes.
const CLUSTER_DEFAULTS: &str = "DescribeEngineDefaultClusterParameters";

/// The report of the parameters a DB parameter group family publishes.
const INSTANCE_DEFAULTS: &str = "DescribeEngineDefaultParameters";

/// The report of the engine versions this control plane publishes.
const ENGINE_VERSIONS: &str = "DescribeDBEngineVersions";

/// One entry of a published parameter catalogue, as this suite asserts it: the operation that
/// reports it, the parameter name, the value the published list pins for it (`Some("")` where
/// the pinned value is the empty one), and the engine's own text for it.
struct PublishedEntry {
    action: &'static str,
    name: &'static str,
    value: Option<&'static str>,
    description: &'static str,
}

/// One row, so the table below reads as a table.
const fn entry(
    action: &'static str,
    name: &'static str,
    value: Option<&'static str>,
    description: &'static str,
) -> PublishedEntry {
    PublishedEntry {
        action,
        name,
        value,
        description,
    }
}

/// The published entries this suite pins, at both levels.
///
/// Source: the engine-default reports of a family of this engine as the API itself publishes
/// them, which is what `service_common::rds_cluster_parameters::NEPTUNE_CLUSTER_PARAMETERS` and
/// `NEPTUNE_DB_PARAMETERS` carry — the text of a parameter's `Description` is that catalogue's
/// own column and nothing in it comes from the request.
///
/// The rows differ along what the two rules generalise over: a value the list pins as the EMPTY
/// one (a configuration document, a feature selection, a role), a switch's own value, an
/// enumeration's, an integer's, and a word of a three-valued setting — at the cluster level and
/// at the instance level.
const PUBLISHED_ENTRIES: &[PublishedEntry] = &[
    entry(
        CLUSTER_DEFAULTS,
        "neptune_autoscaling_config",
        Some(""),
        "Reader Configs for Autoscaled Readers",
    ),
    entry(
        CLUSTER_DEFAULTS,
        "neptune_enable_audit_log",
        Some("0"),
        "Toggle audit logging for Neptune",
    ),
    entry(
        CLUSTER_DEFAULTS,
        "neptune_enable_inline_server_generated_edge_id",
        Some("0"),
        "Toggle inline server generated edge id",
    ),
    entry(
        CLUSTER_DEFAULTS,
        "neptune_enable_slow_query_log",
        Some("disabled"),
        "Enable Slow query logs for Neptune",
    ),
    entry(
        CLUSTER_DEFAULTS,
        "neptune_lab_mode",
        Some(""),
        "Enables Neptune engine experimental features",
    ),
    entry(
        CLUSTER_DEFAULTS,
        "neptune_streams",
        Some("0"),
        "Enable or disable Neptune Streams feature",
    ),
    entry(
        INSTANCE_DEFAULTS,
        "neptune_dfe_query_engine",
        Some("viaQueryHint"),
        "DFE engine settings",
    ),
    entry(
        INSTANCE_DEFAULTS,
        "neptune_query_timeout",
        Some("120000"),
        "Graph query timeout (ms).",
    ),
    entry(
        INSTANCE_DEFAULTS,
        "neptune_result_cache",
        Some("0"),
        "Enable or disable Result Cache feature",
    ),
];

/// One reported parameter: the members this suite reads, each `None` when the body carries no
/// such element at all, which is how an ABSENT member is told from an empty one.
#[derive(Debug, PartialEq, Eq)]
struct Reported {
    value: Option<String>,
    description: Option<String>,
}

/// The parameter named `name` in `reply`, or `None` when the report carries no such entry.
fn reported(reply: &Reply, name: &str) -> Option<Reported> {
    let document =
        roxmltree::Document::parse(&reply.body).expect("the service answers a well-formed body");
    document
        .descendants()
        .find(|node| node.has_tag_name("Parameters"))?
        .children()
        .filter(|node| node.is_element())
        .find(|parameter| member(*parameter, "ParameterName").as_deref() == Some(name))
        .map(|parameter| Reported {
            value: member(parameter, "ParameterValue"),
            description: member(parameter, "Description"),
        })
}

/// The text of the direct child element `name`, or `None` when the element is absent. An
/// element that is present but empty reads as `Some("")`.
fn member(node: roxmltree::Node<'_, '_>, name: &str) -> Option<String> {
    node.children()
        .find(|child| child.has_tag_name(name))
        .map(|child| child.text().unwrap_or_default().to_string())
}

/// A family to read the reports of: the one the engine's own default version belongs to.
fn published_family() -> String {
    state::engine_versions()
        .find(|row| row.default_of.is_engine_default())
        .map(|row| row.family.to_string())
        .expect("the published catalogue designates a default version")
}

/// The report `action` serves, or a panic naming the case when it did not serve one.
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
async fn an_engine_default_entry_reports_the_pinned_value_and_the_engines_own_text() {
    // Rules 1 and 2 over the table above: every entry reports a `ParameterValue` — the empty
    // element where the published list pins the empty value — and the engine's own text for the
    // parameter, byte for byte.
    let neptune = Neptune::new();
    let family = published_family();
    for row in PUBLISHED_ENTRIES {
        let case = format!("{} of {family:?}: {}", row.action, row.name);
        let listed = report(
            &neptune,
            row.action,
            &case,
            &[("DBParameterGroupFamily", family.as_str())],
        )
        .await;
        let found = reported(&listed, row.name);
        let expected = Reported {
            value: row.value.map(str::to_string),
            description: Some(row.description.to_string()),
        };
        assert_eq!(
            found,
            Some(expected),
            "case {case:?}: expected the pinned value {:?} and the published text {:?}, got {}",
            row.value,
            row.description,
            listed.body
        );
    }
}

#[tokio::test]
async fn every_published_entry_of_this_engine_carries_a_parameter_value_member() {
    // Rule 1 over the WHOLE of both catalogues rather than the rows named above: this engine's
    // published lists pin a value for every entry they carry, so no entry of either report may
    // leave the member out — the earlier fault reported it for the entries whose pinned value is
    // non-empty alone.
    let neptune = Neptune::new();
    let family = published_family();
    for (action, level) in [
        (CLUSTER_DEFAULTS, state::ParameterLevel::Cluster),
        (INSTANCE_DEFAULTS, state::ParameterLevel::Instance),
    ] {
        let case = format!("{action} of {family:?}");
        let listed = report(
            &neptune,
            action,
            &case,
            &[("DBParameterGroupFamily", family.as_str())],
        )
        .await;
        for spec in level.published() {
            let found = reported(&listed, spec.name);
            assert_eq!(
                found.as_ref().map(|entry| entry.value.clone()),
                Some(Some(spec.default_value.to_string())),
                "case {case:?}: {} must report the value its list pins, empty or not, got {found:?}",
                spec.name
            );
            assert_eq!(
                found.as_ref().and_then(|entry| entry.description.clone()),
                Some(spec.description.to_string()),
                "case {case:?}: {} must report the engine's own text for it, got {found:?}",
                spec.name
            );
        }
    }
}

/// One upgrade chain this suite pins: a published release and every release the catalogue
/// publishes after it, in the report's own order.
///
/// Source: the recorded engine-version record of the oldest published release, whose
/// `ValidUpgradeTarget` names the next release of its own line and then releases of the line
/// after it beyond that line's first — an upgrade a caller asks for by naming the version it
/// wants, not one step at a time.
///
/// The rows differ along what the rule generalises over: the oldest release (whose chain
/// crosses every later line), a release inside the newest line (whose chain stays in it), and
/// the newest release of all, which has nothing after it.
const UPGRADE_CHAINS: &[(&str, &[&str])] = &[
    (
        "1.1.1.0",
        &[
            "1.1.2.0", "1.2.0.0", "1.2.0.1", "1.2.0.2", "1.2.1.0", "1.2.1.1", "1.2.1.2", "1.3.0.0",
            "1.3.1.0", "1.3.2.0", "1.3.2.1", "1.3.3.0", "1.3.4.0", "1.4.0.0", "1.4.1.0", "1.4.2.0",
            "1.4.3.0", "1.4.4.0", "1.4.5.0", "1.4.6.0", "1.4.7.0", "1.4.8.0",
        ],
    ),
    ("1.4.6.0", &["1.4.7.0", "1.4.8.0"]),
    ("1.4.8.0", &[]),
];

#[tokio::test]
async fn a_published_version_can_be_upgraded_to_every_later_published_release() {
    // Rule 3: the report of one version names every release published after it, each target
    // naming this engine and reporting whether reaching it crosses a major version line.
    let neptune = Neptune::new();
    for (version, chain) in UPGRADE_CHAINS {
        let case = format!("the upgrade chain of {version:?}");
        let listed = report(
            &neptune,
            ENGINE_VERSIONS,
            &case,
            &[("Engine", "neptune"), ("EngineVersion", version)],
        )
        .await;
        let document = roxmltree::Document::parse(&listed.body)
            .expect("the service answers a well-formed body");
        let record = document
            .descendants()
            .find(|node| node.has_tag_name("DBEngineVersion"))
            .unwrap_or_else(|| panic!("case {case:?}: the report carries the record of {version}"));
        let targets: Vec<roxmltree::Node<'_, '_>> = record
            .children()
            .find(|node| node.has_tag_name("ValidUpgradeTarget"))
            .map(|list| list.children().filter(|node| node.is_element()).collect())
            .unwrap_or_default();
        let named: Vec<String> = targets
            .iter()
            .filter_map(|target| member(*target, "EngineVersion"))
            .collect();
        assert_eq!(
            named, *chain,
            "case {case:?}: expected the chain {chain:?}, got {}",
            listed.body
        );
        for target in &targets {
            let crosses_a_line = member(*target, "EngineVersion")
                .and_then(|reached| {
                    let from = state::published_engine_version(version)?;
                    let to = state::published_engine_version(&reached)?;
                    Some(from.line != to.line)
                })
                .unwrap_or_else(|| panic!("case {case:?}: a target names a published release"));
            assert_eq!(
                (
                    member(*target, "Engine"),
                    member(*target, "IsMajorVersionUpgrade")
                ),
                (
                    Some("neptune".to_string()),
                    Some(crosses_a_line.to_string())
                ),
                "case {case:?}: a target names this engine and whether reaching it crosses a \
                 line, got {}",
                listed.body
            );
        }
    }
}
