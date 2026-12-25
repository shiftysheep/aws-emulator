// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the elements the shared `rds` Query front door publishes on the
//! published CATALOG records this view answers with — the engine-version record, each of its
//! upgrade targets and each orderable instance option — names this view's model declares no
//! member for, so no handler of this crate can project one
//! (`smithy_query(query="shape",shape="DBEngineVersion,UpgradeTarget,OrderableDBInstanceOption")`).
//!
//! The rule under test: the door answers a catalog read from its own record whichever view a
//! client addressed, so an engine-version record carries the LINE the release belongs to
//! (`MajorEngineVersion`), the RELEASE within that line (`MinorEngineVersion`), whether the
//! door still offers it (`Status`) and the whole capability set the door reports per version,
//! each of its upgrade targets carries the target's own version components and the upgrade
//! capabilities of reaching it, and each orderable option carries the two optimizations of the
//! combination and whether an order of it must supply processor features. Every value is the
//! ENGINE's own published answer, read from the one catalog both views of this door read
//! (`service_common::docdb_engine_catalog`), so this view and the Amazon RDS view of the same
//! door cannot report different records for one version.
//!
//! The rule generalises over the RELEASE, so the table spans every version the catalog
//! publishes — the oldest line, the lines carrying several releases and the newest line alike —
//! and each row is read out of the unfiltered report as well as out of the one-version report,
//! because what carries the elements is the RECORD and not the call that selected it. The
//! option rule generalises over the (version, class) combination, so that table spans the
//! published classes of several families crossed with two releases.
//!
//! Every test drives the service over its real wire protocol (awsQuery form bodies in, XML
//! out) through the shared [`Docdb`] harness, and every assertion reads the raw XML — so an
//! element the serializer omits fails rather than reading as a default.

use crate::cluster_lifecycle::{count, texts, Docdb};

/// The catalog both views of this front door answer for this engine.
use ::service_common::docdb_engine_catalog as catalog;

/// The `<DBEngineVersion>` record blocks of a report, in the order the report publishes them.
///
/// Each element this door publishes is written on the record it belongs to, so an assertion
/// about one record narrows to that record's own block first: the version's own elements and
/// its targets' carry the same names, and the whole-document reader would read them as one
/// sequence.
fn version_blocks(xml: &str) -> Vec<String> {
    blocks(xml, "DBEngineVersion")
}

/// The `<UpgradeTarget>` blocks nested in ONE engine-version record's `ValidUpgradeTarget`.
fn target_blocks(record: &str) -> Vec<String> {
    let Some(start) = record.find("<ValidUpgradeTarget>") else {
        return Vec::new();
    };
    let subtree = &record[start..];
    let end = subtree
        .find("</ValidUpgradeTarget>")
        .unwrap_or(subtree.len());
    blocks(&subtree[..end], "UpgradeTarget")
}

/// One engine-version record WITHOUT the upgrade targets nested in it, which is where that
/// record's own elements are read: a target carries members of the same names.
fn without_targets(record: &str) -> String {
    let Some(start) = record.find("<ValidUpgradeTarget>") else {
        return record.to_string();
    };
    let tail = &record[start..];
    let resume = tail
        .find("</ValidUpgradeTarget>")
        .map(|at| at + "</ValidUpgradeTarget>".len())
        .unwrap_or(tail.len());
    format!("{}{}", &record[..start], &tail[resume..])
}

/// The body of each `<tag>` element of `xml`, at the one nesting level `tag` appears at.
///
/// Read with the same reader the whole suite reads an element's text with, which matches the
/// element's FULL name whether or not the start tag carries an attribute.
fn blocks(xml: &str, tag: &str) -> Vec<String> {
    texts(xml, tag)
}

/// The one text of `tag` in `block`, asserting the element is written exactly once: an element
/// published a second time beside the record's own member is as wrong as a missing one.
fn one(case: &str, block: &str, tag: &str) -> String {
    let found = texts(block, tag);
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one <{tag}> on this record, got {found:?} in {block}"
    );
    found.into_iter().next().unwrap_or_default()
}

/// The `<member>` texts of the list element `tag` in `block`.
fn list_members(block: &str, tag: &str) -> Vec<String> {
    texts(block, tag)
        .into_iter()
        .next()
        .map(|body| texts(&body, "member"))
        .unwrap_or_default()
}

/// How the wire spells a flag.
fn flag(value: bool) -> String {
    value.to_string()
}

/// Assert the elements this door publishes on the engine-version record of `version`, and on
/// each of that record's upgrade targets.
fn assert_version_record(case: &str, record: &str, version: &str) {
    let published = catalog::engine_version(version)
        .unwrap_or_else(|| panic!("case {case:?}: {version} is a version this catalog publishes"));
    let capabilities = catalog::VERSION_CAPABILITIES;
    let own = without_targets(record);
    let reported = [
        ("MajorEngineVersion", one(case, &own, "MajorEngineVersion")),
        ("MinorEngineVersion", one(case, &own, "MinorEngineVersion")),
        ("Status", one(case, &own, "Status")),
        ("SupportsRDSProxy", one(case, &own, "SupportsRDSProxy")),
        ("SupportsCluster", one(case, &own, "SupportsCluster")),
        ("SupportsReadReplica", one(case, &own, "SupportsReadReplica")),
        (
            "SupportsGlobalDatabases",
            one(case, &own, "SupportsGlobalDatabases"),
        ),
        (
            "SupportsParallelQuery",
            one(case, &own, "SupportsParallelQuery"),
        ),
        ("SupportsBabelfish", one(case, &own, "SupportsBabelfish")),
        (
            "SupportsLimitlessDatabase",
            one(case, &own, "SupportsLimitlessDatabase"),
        ),
        ("SupportsDataGroups", one(case, &own, "SupportsDataGroups")),
        (
            "SupportsIntegrations",
            one(case, &own, "SupportsIntegrations"),
        ),
        (
            "SupportsLocalWriteForwarding",
            one(case, &own, "SupportsLocalWriteForwarding"),
        ),
    ];
    let expected = [
        ("MajorEngineVersion", published.major.to_string()),
        ("MinorEngineVersion", published.minor.to_string()),
        ("Status", catalog::VERSION_STATUS.to_string()),
        ("SupportsRDSProxy", flag(capabilities.rds_proxy)),
        ("SupportsCluster", flag(capabilities.cluster)),
        ("SupportsReadReplica", flag(capabilities.read_replica)),
        (
            "SupportsGlobalDatabases",
            flag(capabilities.global_databases),
        ),
        ("SupportsParallelQuery", flag(capabilities.parallel_query)),
        ("SupportsBabelfish", flag(capabilities.babelfish)),
        (
            "SupportsLimitlessDatabase",
            flag(capabilities.limitless_database),
        ),
        ("SupportsDataGroups", flag(capabilities.data_groups)),
        ("SupportsIntegrations", flag(capabilities.integrations)),
        (
            "SupportsLocalWriteForwarding",
            flag(capabilities.local_write_forwarding),
        ),
    ];
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the elements this door publishes on the record of {version}, \
         read from the engine's own catalog, got {record}"
    );

    // The log types the release can export, which are the ENGINE's and so the same for every
    // published release — the oldest line included — and the export flag that follows them.
    let log_types: Vec<String> = catalog::exportable_log_types(version)
        .into_iter()
        .map(|log_type| log_type.to_string())
        .collect();
    assert!(
        !log_types.is_empty(),
        "case {case:?}: this engine publishes log types for every release it offers, so the \
         catalog has to name some for {version}"
    );
    assert_eq!(
        (
            list_members(&own, "ExportableLogTypes"),
            one(case, &own, "SupportsLogExportsToCloudwatchLogs"),
        ),
        (log_types.clone(), flag(true)),
        "case {case:?}: expected the log types {log_types:?} of this release and the export \
         flag that follows them, got {own}"
    );

    // The one description the door renders on such a record is the VERSION's: the recorded
    // record carries no `DBEngineDescription` element at all.
    assert_eq!(
        texts(&own, "DBEngineDescription"),
        Vec::<String>::new(),
        "case {case:?}: this view's engine-version record publishes no DBEngineDescription, got \
         {own}"
    );

    // Each target of the record: the components of the TARGET's own release, and the two
    // upgrade capabilities of reaching it.
    let targets = catalog::upgrade_targets(version);
    let blocks = target_blocks(record);
    assert_eq!(
        blocks.len(),
        targets.len(),
        "case {case:?}: expected one target block per published upgrade target of {version}, \
         got {record}"
    );
    for (block, target) in blocks.iter().zip(targets) {
        let target_case = format!("{case} -> {}", target.version);
        let reported = [
            one(&target_case, block, "MajorEngineVersion"),
            one(&target_case, block, "MinorEngineVersion"),
            one(&target_case, block, "SupportsSnapshotUpgrade"),
            one(&target_case, block, "SupportsDataGroups"),
        ];
        let expected = [
            target.major.to_string(),
            target.minor.to_string(),
            flag(capabilities.snapshot_upgrade),
            flag(capabilities.data_groups),
        ];
        assert_eq!(
            reported, expected,
            "case {target_case:?}: expected the target's own version components and upgrade \
             capabilities, got {block}"
        );
    }
}

#[tokio::test]
async fn every_engine_version_record_carries_the_elements_this_door_publishes() {
    let docdb = Docdb::new();
    let published: Vec<&'static catalog::EngineVersion> = catalog::engine_versions().collect();
    assert!(
        published.len() > 1,
        "case \"the published catalog\": the rule generalises over the release, so the catalog \
         has to publish more than one, got {published:?}"
    );

    // 1. The unfiltered report: every published release, each record carrying its own
    //    elements. The records are in the catalog's own order, so each is checked against the
    //    release it is the record of.
    let listed = docdb
        .ok("every version", "DescribeDBEngineVersions", &[])
        .await;
    let records = version_blocks(&listed);
    let reported: Vec<String> = records
        .iter()
        .map(|record| {
            texts(&without_targets(record), "EngineVersion")
                .into_iter()
                .next()
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(
        reported,
        published
            .iter()
            .map(|version| version.version.to_string())
            .collect::<Vec<String>>(),
        "case \"every version\": expected one record per published engine version, in the \
         catalog's own order, got {reported:?}"
    );
    for (record, version) in records.iter().zip(published.iter()) {
        assert_version_record(
            &format!("every version / {}", version.version),
            record,
            version.version,
        );
    }

    // 2. One row per published release, selected on its own, so the elements are shown to
    //    follow the RECORD rather than the report that holds it.
    for version in &published {
        let one_version = docdb
            .ok(
                version.version,
                "DescribeDBEngineVersions",
                &[("EngineVersion", version.version)],
            )
            .await;
        let records = version_blocks(&one_version);
        assert_eq!(
            records.len(),
            1,
            "case {:?}: expected the one record of this release, got {one_version}",
            version.version
        );
        assert_version_record(version.version, &records[0], version.version);
    }
}

#[tokio::test]
async fn every_orderable_option_carries_the_elements_this_door_publishes() {
    let docdb = Docdb::new();
    let capabilities = catalog::OPTION_CAPABILITIES;
    // The combinations an order picks from: two releases of different lines crossed with the
    // published classes of three families, plus the serverless capacity class, which is not a
    // `db.<family>.<size>` class at all.
    let classes = catalog::orderable_classes();
    let releases: Vec<&'static str> = [
        catalog::DEFAULT_ENGINE_VERSION,
        catalog::ENGINE_VERSIONS[0].version,
    ]
    .to_vec();
    for version in releases {
        for class in &classes {
            let case = format!("{version} / {class}");
            let listed = docdb
                .ok(
                    &case,
                    "DescribeOrderableDBInstanceOptions",
                    &[
                        ("Engine", catalog::ENGINE),
                        ("EngineVersion", version),
                        ("DBInstanceClass", class),
                    ],
                )
                .await;
            let options = count(&listed, "OrderableDBInstanceOption");
            assert!(
                options > 0,
                "case {case:?}: this engine publishes an option for every class it offers, got \
                 {listed}"
            );
            for element in [
                ("SupportsOptimizedReads", capabilities.optimized_reads),
                ("SupportsOptimizedWrites", capabilities.optimized_writes),
                (
                    "RequiresCustomProcessorFeatures",
                    capabilities.requires_custom_processor_features,
                ),
            ] {
                let (name, expected) = element;
                let reported = texts(&listed, name);
                assert_eq!(
                    reported,
                    vec![flag(expected); options],
                    "case {case:?}: expected {name}={expected} on each of the {options} \
                     option(s) and on none of them twice, got {listed}"
                );
            }
        }
    }
}
