// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the cache node types a parameter group FAMILY reports a
//! node-type-scoped value for.
//!
//! The rule under test: a parameter whose value the cache node type fixes
//! publishes one `CacheNodeType`/`Value` pair per cache node type a new cluster
//! can be created on, and the value it carries is that node type's own published
//! capacity or the share of it the parameter is. The value is the NODE's figure,
//! which no engine release changes, so every published family reports the same
//! node types — the families whose line predates the release a node type family
//! became available on included, and whatever the engine catalog the family
//! draws on. The families the node-type catalogue holds apart as the previous
//! generation, for which "creation of new clusters is not supported", are
//! reported by no family at all: the value is what a caller sizes a cluster it is
//! creating or scaling from.
//!
//! Which node types a cluster of a given engine VERSION may be created on is the
//! separate question the catalogue's engine-version gate answers — see
//! [`GATED_NODE_TYPE_FAMILIES`], asserted here to be published by every family
//! whatever its line, because a per-node-type default is a catalog fact about the
//! node and not a statement about what that family's releases may launch.
//!
//! Every assertion goes over the wire through the same router the production
//! emulator mounts, reusing the harness in [`crate::harness`], the parameter
//! scanners in [`crate::describe_cache_parameters`] and the engine-default
//! driver in [`crate::custom_group_parameter_catalog`]; only the HTTP status and
//! the XML body are inspected, so a list that was not projected from the
//! persisted catalog cannot pass. The tables below range over what the rule
//! generalises over — the ENGINE catalog, the family's version line (the oldest
//! line of each engine, the lines around every published release and the newest
//! line), the node type FAMILY (each family the model gates on a release and
//! families it gates on none), the node SIZE, the node-type-scoped parameter and
//! the read that reports it (a family default group, a group of one's own and the
//! engine defaults of a family) — so the one family and the one node type a
//! recorded call happens to name are each one row of many.

use std::collections::{BTreeMap, BTreeSet};

use service_com_amazonaws_elasticache_amazonelasticachev9::ops::list_allowed_node_type_modifications as catalogue;
use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::custom_group_parameter_catalog::engine_defaults;
use crate::describe_cache_parameters::{create_group, describe_ok, one, reported};
use crate::harness::{Emulator, Reply};
use crate::node_type_scoped_parameter_inventory::{published_node_types, scoped_parameters};

/// The cache node type families the node-type catalogue gates on an engine
/// version, as the prefix of their node type names.
///
/// Source: `CreateCacheClusterMessage$CacheNodeType`'s documentation, which
/// states for the M6g, R6g and T4g families that they are "available only for
/// Redis OSS engine version 5.0.6 onward and for Memcached engine version
/// 1.5.16 onward", and states no floor for any other family — which is the
/// reading `ops::list_allowed_node_type_modifications::NODE_TYPE_FAMILIES`
/// carries as `version_gated`. Written out here rather than read off that table
/// so a table that drifts fails this suite instead of agreeing with itself.
///
/// That gate is on what a cluster of an engine version may be CREATED on. A
/// per-node-type parameter default is the node's own capacity, so these families
/// are published by every family's catalog, the lines below their release
/// included — which is what [`LINES_BELOW_THE_GATED_FLOOR`] is asserted on.
const GATED_NODE_TYPE_FAMILIES: [&str; 3] = ["cache.m6g.", "cache.r6g.", "cache.t4g."];

/// The published parameter group families whose engine line ends BELOW the
/// release the gated node type families need.
///
/// Source: the floors in [`GATED_NODE_TYPE_FAMILIES`] against each line's own
/// releases — the Memcached 1.4 line ends below Memcached 1.5.16, and the Redis
/// OSS lines up to and including 4 end below Redis OSS 5.0.6. Every other
/// published family's line reaches its engine's floor: Memcached 1.5 carries
/// 1.5.16 itself, and the Redis OSS 5 line carries 5.0.6.
const LINES_BELOW_THE_GATED_FLOOR: [&str; 5] = [
    "memcached1.4",
    "redis2.6",
    "redis2.8",
    "redis3.2",
    "redis4.0",
];

/// The cache node type families the node-type catalogue holds apart as the
/// PREVIOUS generation, as the prefix of their node type names.
///
/// Source: the same documentation, which groups them under "Previous
/// generation: (not recommended. Existing clusters are still supported but
/// creation of new clusters is not supported for these types.)" — the reading
/// `ops::list_allowed_node_type_modifications::NODE_TYPE_FAMILIES` carries as
/// `current_generation`. Written out here rather than read off that table for
/// the reason [`GATED_NODE_TYPE_FAMILIES`] is.
const PREVIOUS_GENERATION_NODE_TYPE_FAMILIES: [&str; 6] = [
    "cache.t1.",
    "cache.m1.",
    "cache.m2.",
    "cache.m3.",
    "cache.c1.",
    "cache.r3.",
];

/// Whether `cache_node_type` belongs to one of the node type families the
/// catalogue gates on an engine version.
fn gated(cache_node_type: &str) -> bool {
    GATED_NODE_TYPE_FAMILIES
        .iter()
        .any(|prefix| cache_node_type.starts_with(prefix))
}

/// Whether `cache_node_type` belongs to one of the previous-generation families.
fn previous_generation(cache_node_type: &str) -> bool {
    let known = PREVIOUS_GENERATION_NODE_TYPE_FAMILIES
        .iter()
        .any(|prefix| cache_node_type.starts_with(prefix));
    // The list above is this suite's own reading of the catalogue's grouping,
    // written out so a table that drifts fails here; the service answers the
    // same question through the catalogue itself, and the two must agree.
    assert_eq!(
        known,
        !catalogue::is_creatable_node_type(cache_node_type),
        "case {cache_node_type}: the catalogue and this suite must agree on which node types a \
         new cluster is created on"
    );
    known
}

/// The cache node types `family` must report a node-type-scoped value for: the
/// node types the published node-type catalogue names, less the previous
/// generation no new cluster is created on — the same list for every published
/// family, because a per-node-type value is the node's own capacity.
///
/// `pub(crate)` because the suites that assert the WHOLE list of one family read
/// the same expectation, and a second copy of it would be a second thing to keep
/// correct.
pub(crate) fn expected_node_types(family: &str) -> BTreeSet<String> {
    assert!(
        state::PARAMETER_GROUP_FAMILIES.contains(&family),
        "case {family}: a published parameter group family"
    );
    published_node_types()
        .into_iter()
        .filter(|node_type| !previous_generation(node_type))
        .collect()
}

/// One row of the rule: a family, a cache node type, and whether that family
/// reports a node-type-scoped value for it.
///
/// The rows cover each node type family the catalogue gates, at several sizes,
/// on lines below the release it names, on the line that reaches it and on lines
/// above it, in both engine catalogs — node type families the catalogue gates on
/// nothing, including the later Arm generations it does not gate — and the
/// previous generation, which no family reports.
const COVERAGE: [(&str, &str, bool); 24] = [
    // The Memcached engine floor of the gated families: the 1.4 line is below
    // it, the 1.5 line reaches it, and the per-node-type default is published
    // either way.
    ("memcached1.4", "cache.m6g.large", true),
    ("memcached1.4", "cache.r6g.16xlarge", true),
    ("memcached1.4", "cache.t4g.micro", true),
    ("memcached1.4", "cache.m7g.2xlarge", true),
    ("memcached1.4", "cache.m5.large", true),
    ("memcached1.4", "cache.c1.xlarge", false),
    ("memcached1.5", "cache.m6g.large", true),
    ("memcached1.5", "cache.t4g.micro", true),
    ("memcached1.6", "cache.r7g.16xlarge", true),
    // The Redis OSS engine floor of the gated families, with the lines below it,
    // the line that reaches it and the lines above it.
    ("redis2.6", "cache.m6g.large", true),
    ("redis2.6", "cache.r6g.large", true),
    ("redis2.6", "cache.t4g.small", true),
    ("redis2.6", "cache.m7g.16xlarge", true),
    ("redis2.6", "cache.r7g.xlarge", true),
    ("redis2.6", "cache.m4.large", true),
    ("redis2.6", "cache.r4.16xlarge", true),
    ("redis2.8", "cache.t4g.medium", true),
    ("redis3.2", "cache.m6g.8xlarge", true),
    ("redis4.0", "cache.r6g.2xlarge", true),
    ("redis4.0", "cache.t3.medium", true),
    ("redis5.0", "cache.m6g.large", true),
    ("redis5.0", "cache.r7g.16xlarge", true),
    ("redis6.x", "cache.t4g.micro", true),
    // The previous generation, which no family publishes a default for.
    ("valkey9", "cache.m3.2xlarge", false),
];

/// The node types every node-type-scoped row of `reply` reports a value for,
/// asserting all of those rows report the same list.
fn reported_node_types(case: &str, reply: &Reply) -> BTreeSet<String> {
    let rows: Vec<_> = reported(reply)
        .into_iter()
        .filter(|row| row.node_type_specific)
        .collect();
    assert!(
        !rows.is_empty(),
        "case {case}: a published family reports the parameters its node type fixes, got {}",
        reply.body
    );
    let mut lists: Vec<(String, BTreeSet<String>)> = Vec::new();
    for row in &rows {
        lists.push((
            row.name.clone(),
            row.node_type_values()
                .into_iter()
                .map(|(node_type, _)| node_type)
                .collect(),
        ));
    }
    let (first_name, first) = lists.first().cloned().expect("the rows are not empty");
    for (name, list) in &lists {
        assert_eq!(
            list, &first,
            "case {case}/{name}: every node-type-scoped row of one family covers the same node \
             types as {first_name}, got {list:?}"
        );
    }
    first
}

#[tokio::test]
async fn every_family_reports_the_node_types_a_new_cluster_runs_and_no_others() {
    let emulator = Emulator::new();

    // The axes: the family's line, the node type family and size, the
    // node-type-scoped parameter, and the read that reports the list.
    let mut created: Vec<&str> = Vec::new();
    for (family, node_type, present) in COVERAGE {
        let own = format!("arm-floor-{}", family.replace('.', ""));
        if !created.contains(&family) {
            create_group(&emulator, &own, family).await;
            created.push(family);
        }
        for (read, reply) in [
            (
                "default group",
                describe_ok(
                    &emulator,
                    &format!("default.{family}"),
                    &[("MaxRecords", "100")],
                )
                .await,
            ),
            (
                "own group",
                describe_ok(&emulator, &own, &[("MaxRecords", "100")]).await,
            ),
            ("engine defaults", engine_defaults(&emulator, family).await),
        ] {
            for parameter in scoped_parameters(family) {
                let case = format!("{family}/{read}/{parameter}/{node_type}");
                let row = one(&reply, &case, &parameter);
                let value = row
                    .node_type_values()
                    .into_iter()
                    .find(|(reported_type, _)| reported_type == node_type)
                    .map(|(_, value)| value);
                assert_eq!(
                    value.is_some(),
                    present,
                    "case {case}: expected reported={present}, got {value:?}"
                );
                if present {
                    let number: i64 = value.as_deref().unwrap_or_default().parse().unwrap_or(0);
                    assert!(
                        number > 0,
                        "case {case}: a node type a new cluster runs fixes a positive value, got \
                         {value:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn every_family_reports_exactly_the_node_types_a_new_cluster_runs() {
    let emulator = Emulator::new();

    // The whole list, on every published family rather than a sample of them,
    // through both reads that carry it.
    for family in state::PARAMETER_GROUP_FAMILIES {
        let expected = expected_node_types(family);
        assert!(
            !expected.is_empty(),
            "case {family}: every published family runs node types"
        );
        // The gated families are in that list whatever the family's line: the
        // engine-version gate is on what a cluster may be created on, not on
        // which node types a catalog publishes a default for.
        let below = LINES_BELOW_THE_GATED_FLOOR.contains(&family);
        assert!(
            expected.iter().any(|node_type| gated(node_type)),
            "case {family} (its line ends below the release the gated families name: {below}): \
             the gated node type families are published too, got {expected:?}"
        );
        for (read, reply) in [
            (
                "default group",
                describe_ok(
                    &emulator,
                    &format!("default.{family}"),
                    &[("MaxRecords", "100")],
                )
                .await,
            ),
            ("engine defaults", engine_defaults(&emulator, family).await),
        ] {
            let case = format!("{family}/{read}");
            let reported_types = reported_node_types(&case, &reply);
            assert_eq!(
                reported_types, expected,
                "case {case}: expected the node types a new cluster runs"
            );
        }
    }
}

#[tokio::test]
async fn every_line_of_an_engine_reports_the_same_node_types_and_the_same_values() {
    let emulator = Emulator::new();

    // The invariant behind the rule: a per-node-type value is the node type's
    // own capacity, or a published share of it, so inside one engine catalog
    // every line reports the same node types and the same value for each —
    // a line below the release a node type family needs included, because what
    // that release gates is which clusters may be created on it.
    //
    // One line's reading: the family and the value each node type it reports
    // fixes.
    type Line = (String, BTreeMap<String, String>);
    let mut per_engine: BTreeMap<String, Vec<Line>> = BTreeMap::new();
    for family in state::PARAMETER_GROUP_FAMILIES {
        let reply = describe_ok(
            &emulator,
            &format!("default.{family}"),
            &[("MaxRecords", "100")],
        )
        .await;
        let case = format!("{family}/capacity");
        // The one parameter both engine catalogs publish a node's whole
        // capacity through differs by engine, so the row is picked by what the
        // family publishes rather than by name.
        let parameter = scoped_parameters(family)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case}: a published family has scoped parameters"));
        let row = one(&reply, &case, &parameter);
        let values: BTreeMap<String, String> = row.node_type_values().into_iter().collect();
        assert!(
            !values.is_empty(),
            "case {case}: a scoped row reports what the node types fix, got {row:?}"
        );
        per_engine
            .entry(state::family_engine(family).to_string())
            .or_default()
            .push((family.to_string(), values));
    }
    for (engine, families) in &per_engine {
        for window in families.windows(2) {
            let (older_family, older) = &window[0];
            let (newer_family, newer) = &window[1];
            let case = format!("{engine}/{older_family}->{newer_family}");
            let missing: Vec<&String> = older
                .keys()
                .filter(|node_type| !newer.contains_key(*node_type))
                .collect();
            assert!(
                missing.is_empty(),
                "case {case}: every line of one engine reports the same node types, got \
                 {missing:?} missing"
            );
            assert_eq!(
                older.len(),
                newer.len(),
                "case {case}: every line of one engine reports the same node types"
            );
            for (node_type, value) in older {
                assert_eq!(
                    newer.get(node_type),
                    Some(value),
                    "case {case}/{node_type}: a node type fixes its own value on either line"
                );
            }
        }
    }
}
