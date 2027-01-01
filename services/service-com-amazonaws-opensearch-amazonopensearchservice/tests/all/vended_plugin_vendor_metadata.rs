// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the VENDOR's data in a read of a package the SERVICE publishes.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`]
//! and the two package reads from [`super::published_package_catalog`]; this suite adds
//! no second copy of either, and states the rule neither of them holds.
//!
//! The rule under test: every value a read of a published package reports about the
//! software is the catalog's PUBLISHED data for that package, carried verbatim —
//! `PackageOwner` is the vendor that vends the plugin, `PluginProperties$Description`
//! and `$ClassName` are the plugin's own published description and entry point, and
//! `PackageConfiguration$LicenseFilepath` is the path the licence that plugin cannot run
//! without is read from — so the listing and the by-id history read report one set of
//! values for one package and neither composes text or figures of its own. The
//! description the PACKAGE is described by is a different member
//! (`PackageDetails$PackageDescription`, the description the catalog publishes with that
//! one package), so the two are never substituted for one another.
//!
//! ```text
//! smithy_query(query="shape",shape="PackageDetails,PluginProperties,PackageConfiguration",model_path="services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json")
//! ```
//!
//! The rows are every build of every plugin the catalog publishes, read off
//! `state::PUBLISHED_PACKAGES` rather than written out here, so the cases span both
//! vendors, every engine release a plugin is published for and revision counts from one
//! upwards — and a plugin, a build or a revision the service starts publishing is
//! covered without this suite being edited.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    PublishedBuild, PublishedPackage, PUBLISHED_PACKAGES, REQUIREMENT_LEVEL_REQUIRED,
};

use super::domain_lifecycle::{error_code, string_member, Emulator};
use super::published_package_catalog::{
    describe, history, reported, service_published, version_entries, whole_listing,
};

/// Every (plugin, build) pair the catalog publishes — one package each — so a case
/// covers the whole catalog rather than one row of it.
fn published_builds() -> Vec<(&'static PublishedPackage, &'static PublishedBuild)> {
    PUBLISHED_PACKAGES
        .iter()
        .flat_map(|row| row.builds.iter().map(move |build| (row, build)))
        .collect()
}

/// The listing's entry for the package `package_id` names.
fn entry_of<'a>(listing: &'a [Value], package_id: &str, case: &str) -> &'a Value {
    listing
        .iter()
        .find(|package| package["PackageID"].as_str() == Some(package_id))
        .unwrap_or_else(|| panic!("case {case}: expected the listing to report {package_id}"))
}

/// How long a `DescribePackagesFilter$Value` member may be, as an inclusive range —
/// the length the request boundary applies to that member.
const FILTER_VALUE_CHARS: ::std::ops::RangeInclusive<usize> = 3..=256;

/// Whether `value` is a value a filter may carry at all — the constraints
/// `DescribePackagesFilterValue` declares:
///
/// ```text
/// smithy_query(query="shape",shape="DescribePackagesFilter,DescribePackagesFilterValues,DescribePackagesFilterValue",model_path="services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json")
/// ```
///
/// Its pattern `^[0-9a-zA-Z\*\.\_\\\/\?-]+$` admits no space, so a vendor that publishes
/// itself under a name with one is a value no filter can carry, whatever the catalog
/// reports it as.
fn is_filter_value(value: &str) -> bool {
    FILTER_VALUE_CHARS.contains(&value.chars().count())
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || ['*', '.', '_', '\\', '/', '?', '-'].contains(&character)
        })
}

#[tokio::test]
async fn every_read_of_a_published_package_reports_the_vendors_published_metadata() {
    let emulator = Emulator::new();
    let listing = service_published(&whole_listing(&emulator, "the published catalog").await);
    let builds = published_builds();
    assert!(
        !builds.is_empty(),
        "expected the catalog to publish a package at all, got none"
    );

    // What makes the rule observable rather than one value agreeing with itself: the
    // catalog publishes more than one vendor, more than one licence path, and a plugin
    // whose packages are described differently from the plugin itself. Collected across
    // the whole catalog and asserted once, below.
    let mut vendors: BTreeSet<&'static str> = BTreeSet::new();
    let mut licence_paths: BTreeSet<Option<&'static str>> = BTreeSet::new();
    let mut package_descriptions: BTreeMap<&'static str, BTreeSet<&'static str>> = BTreeMap::new();

    for (row, build) in &builds {
        let case = format!("{} for {}", row.name, build.engine_version);
        let entry = entry_of(&listing, build.package_id, &case);

        // "The owner of the package": the vendor that vends the plugin, as the catalog
        // publishes it.
        assert_eq!(
            entry["PackageOwner"].as_str(),
            Some(row.publisher),
            "case {case}: expected the vendor that publishes the plugin, got {entry:?}"
        );
        // "A user-specified description of the package": the description the catalog
        // publishes with THIS package, which is not the plugin's own text.
        assert_eq!(
            entry["PackageDescription"].as_str(),
            Some(build.description),
            "case {case}: expected the description this package is published with, got {entry:?}"
        );

        let properties = &entry["AvailablePluginProperties"];
        assert_eq!(
            properties["Name"].as_str(),
            Some(row.name),
            "case {case}: expected the plugin the package installs, got {properties:?}"
        );
        assert_eq!(
            properties["Description"].as_str(),
            Some(row.description),
            "case {case}: expected the plugin's published description, got {properties:?}"
        );
        assert_eq!(
            properties["ClassName"].as_str(),
            Some(row.class_name),
            "case {case}: expected the plugin's published entry point, got {properties:?}"
        );

        let configuration = &entry["AvailablePackageConfiguration"];
        assert_eq!(
            configuration["LicenseFilepath"].as_str(),
            row.license_filepath,
            "case {case}: expected the path the plugin's licence is read from, got \
             {configuration:?}"
        );
        assert_eq!(
            configuration["ConfigurationRequirement"].as_str(),
            Some(row.configuration_requirement),
            "case {case}: expected the configuration the plugin requires, got {configuration:?}"
        );
        // A licence path is published exactly where a licence is required, so the two
        // halves of one configuration cannot disagree.
        assert_eq!(
            configuration["LicenseRequirement"].as_str() == Some(REQUIREMENT_LEVEL_REQUIRED),
            row.license_filepath.is_some(),
            "case {case}: a licence path is published exactly where a licence is required, got \
             {configuration:?}"
        );

        // The by-id read of the same package: every revision of it reports the same
        // published plugin and the same published configuration, because those describe
        // the software and the licence rather than one archive.
        let answer = history(&emulator, build.package_id, "").await;
        let entries = version_entries(&answer, &case);
        assert_eq!(
            entries.len(),
            build.versions.len(),
            "case {case}: expected one history entry per published revision, got {entries:?}"
        );
        for (position, revision) in entries.iter().enumerate() {
            let case = format!("{case}, entry {position}");
            let reported_properties = &revision["PluginProperties"];
            assert_eq!(
                reported_properties["Description"].as_str(),
                Some(row.description),
                "case {case}: expected the plugin's published description, got \
                 {reported_properties:?}"
            );
            assert_eq!(
                reported_properties["ClassName"].as_str(),
                Some(row.class_name),
                "case {case}: expected the plugin's published entry point, got \
                 {reported_properties:?}"
            );
            assert_eq!(
                revision["PackageConfiguration"], *configuration,
                "case {case}: expected the configuration the listing reports for the package, \
                 got {revision:?}"
            );
        }

        vendors.insert(row.publisher);
        licence_paths.insert(row.license_filepath);
        package_descriptions
            .entry(row.name)
            .or_default()
            .insert(build.description);
    }

    assert!(
        vendors.len() > 1,
        "expected the catalog to vend plugins of more than one vendor, so that an owner read off \
         one package cannot stand for another, got {vendors:?}"
    );
    assert!(
        licence_paths.len() > 1,
        "expected the catalog to publish more than one licence path, got {licence_paths:?}"
    );
    assert!(
        package_descriptions
            .values()
            .any(|descriptions| descriptions.len() > 1),
        "expected a plugin whose packages are described one per package, so that a package \
         description cannot be the plugin's own text, got {package_descriptions:?}"
    );
}

#[tokio::test]
async fn the_listing_selects_a_published_package_by_the_vendor_that_vends_it() {
    let emulator = Emulator::new();

    // Rows: every vendor the catalog publishes a plugin of, with the packages it is the
    // owner of — the set a client filtering by `PackageOwner` must be answered with.
    let mut by_vendor: BTreeMap<&'static str, BTreeSet<&'static str>> = BTreeMap::new();
    for (row, build) in published_builds() {
        by_vendor
            .entry(row.publisher)
            .or_default()
            .insert(build.package_id);
    }
    assert!(
        by_vendor.len() > 1,
        "expected the catalog to vend plugins of more than one vendor, got {by_vendor:?}"
    );

    let mut selectable = 0_usize;
    let mut refused = 0_usize;
    for (vendor, expected) in &by_vendor {
        let case = format!("PackageOwner={vendor}");
        let answer = describe(
            &emulator,
            json!({ "Filters": [{ "Name": "PackageOwner", "Value": [vendor] }] }),
        )
        .await;

        // A vendor whose published name is no `DescribePackagesFilter$Value` at all
        // cannot be asked for: the filter value's own constraints decide that, before
        // any package is read.
        if !is_filter_value(vendor) {
            assert_eq!(
                answer.status, 400,
                "case {case}: expected a filter value outside the modelled constraints to be \
                 refused, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                error_code(&answer),
                "ValidationException",
                "case {case}: expected the modelled refusal, got {:?}",
                answer.body
            );
            refused += 1;
            continue;
        }

        let selected: BTreeSet<String> = reported(&answer, &case)
            .iter()
            .map(|package| string_member(package, "PackageID", &case))
            .collect();
        let wanted: BTreeSet<String> = expected.iter().map(|id| (*id).to_owned()).collect();
        assert_eq!(
            selected, wanted,
            "case {case}: expected exactly the packages that vendor vends, got {selected:?}"
        );
        selectable += 1;
    }

    // The table really spans both halves of the rule above.
    assert!(
        selectable > 0 && refused > 0,
        "expected the catalog to publish a vendor name the filter admits and one it does not, got \
         {selectable} selectable and {refused} refused of {by_vendor:?}"
    );

    // A vendor the catalog publishes no plugin of selects nothing: the filter reads the
    // owner the catalog publishes rather than matching anything that looks like one.
    let case = "PackageOwner=a vendor the catalog does not publish";
    let answer = describe(
        &emulator,
        json!({ "Filters": [{ "Name": "PackageOwner", "Value": ["Nobody-Ltd"] }] }),
    )
    .await;
    assert!(
        reported(&answer, case).is_empty(),
        "case {case}: expected no package, got {:?}",
        answer.body
    );
}
