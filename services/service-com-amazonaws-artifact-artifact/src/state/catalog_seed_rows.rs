// SPDX-License-Identifier: CC0-1.0

//! What the catalog HOLDS once the published classes are materialised into the store.
//!
//! RULE: AWS Artifact has no `CreateReport`, so nothing in a request decides what the report
//! catalog holds: it is the published inventory, and `ListReports` enumerates it. Every
//! report the inventory holds is therefore one entry of that enumeration, under the
//! `ReportId` it is published with, carrying the values published for THAT report — so the
//! materialisation from the class files into the store may neither drop a published report
//! nor bind one row's members to another row's id. A row dropped on the way in is a 200 a
//! client reads as "no such report", and one bound to the wrong id is a client selecting the
//! wrong document.
//!
//! These are the two halves of that rule asserted where the inventory is BUILT, over every
//! class of it at once — the compliance programmes, the per-product accessibility-conformance
//! reports, the rows whose record fixes the click-through acceptance and the rows composed
//! from a recorded key alone — rather than over the
//! few entries one suite spells out. The wire side of the same rule, end to end over HTTP,
//! lives in this crate's `tests/all/` suites.

use super::*;

/// Every seeded row of every class that spells its members out, in the order
/// [`super::seed_catalog`] chains them.
///
/// [`keyed_reports::KEYED`] is not among them: its rows are composed from the recorded key
/// rather than written out, so what they carry is asserted in that module and what the
/// catalog HOLDS of them is asserted below alongside these.
fn seeded() -> Vec<&'static SeedReport<'static>> {
    SEED.iter()
        .chain(accessibility_reports::ACCESSIBILITY_SEED.iter())
        .chain(nda_reports::NDA_SEED.iter())
        .collect()
}

/// `ShortStringAttribute`'s published bounds, which `name`, `series`, `category`,
/// `companyName` and `productName` target: `@length(min: 1, max: 256)`.
const SHORT_STRING: std::ops::RangeInclusive<usize> = 1..=256;

/// `LongStringAttribute`'s published bounds, which `description` targets:
/// `@length(min: 1, max: 2048)`, `@pattern ^[^<>]*$`.
const LONG_STRING: std::ops::RangeInclusive<usize> = 1..=2048;

/// Whether `id` satisfies `ReportId`'s `^report-[a-zA-Z0-9]{16}$`.
fn is_report_id(id: &str) -> bool {
    id.strip_prefix("report-").is_some_and(|rest| {
        rest.chars().count() == 16 && rest.chars().all(|character| character.is_ascii_alphanumeric())
    })
}

/// RULE half 1: the catalog holds one entry per published report the classes hold — no id is
/// seeded twice (which would silently replace a published report with another) and no row is
/// lost between the class files and the store.
#[test]
fn the_catalog_holds_every_published_report_the_classes_seed() {
    let rows = seeded();
    let catalog = seed_catalog();

    let mut ids: BTreeSet<&str> = BTreeSet::new();
    for row in &rows {
        assert!(
            ids.insert(row.id),
            "case {:?}: a published report is seeded once, so no two class rows may key the \
             same ReportId",
            row.id
        );
    }
    for key in keyed_reports::KEYED {
        assert!(
            ids.insert(key.id),
            "case {:?}: a published report is seeded once, so a key seeded as a whole row of \
             its own may not also be spelled out by a class file",
            key.id
        );
    }
    assert_eq!(
        catalog.len(),
        ids.len(),
        "the catalog holds one entry per seeded published report, expected {} entries, got {} \
         ({:?})",
        ids.len(),
        catalog.len(),
        catalog.keys().collect::<Vec<_>>()
    );
    for id in &ids {
        assert!(
            catalog.contains_key(*id),
            "case {id:?}: the report is seeded by a class file, so the catalog must hold it, \
             got {:?}",
            catalog.keys().collect::<Vec<_>>()
        );
    }
}

/// RULE, for the class composed from the recorded key alone: the catalog holds one entry per
/// key, under that key's own `ReportId`, holding every version from the first to the one the
/// key names — so the ARN the enumeration reports for it is the ARN the record keys.
#[test]
fn every_recorded_key_is_held_at_the_versions_its_key_names() {
    let catalog = seed_catalog();

    for key in keyed_reports::KEYED {
        let case = key.id;
        let report = catalog
            .get(key.id)
            .unwrap_or_else(|| panic!("case {case:?}: the catalog must hold this keyed report"));
        let published: Vec<i64> = report.versions.keys().copied().collect();
        let expected: Vec<i64> = (1..=i64::from(key.published_versions)).collect();
        assert_eq!(
            published, expected,
            "case {case:?}: the key reports {} published versions, got {published:?}",
            key.published_versions
        );
        assert_eq!(
            report.id, key.id,
            "case {case:?}: the entry is keyed by its own ReportId, got {:?}",
            report.id
        );
        assert_eq!(
            report.visibility, VISIBILITY_PUBLIC,
            "case {case:?}: every report of this catalog is visible to every account, got {:?}",
            report.visibility
        );
    }
}

/// RULE half 2: every member of a catalog entry is the value its OWN row publishes — the
/// identity follows the `ReportId`, never the position of the row or the class file it is
/// seeded in — and every published version it holds is that row's own, ascending, so the
/// version the enumeration reports is the newest one published.
#[test]
fn every_catalog_entry_carries_the_members_its_own_row_publishes() {
    let catalog = seed_catalog();

    for row in seeded() {
        let case = row.id;
        let report = catalog
            .get(row.id)
            .unwrap_or_else(|| panic!("case {case:?}: the catalog must hold this published report"));

        for (member, published, stored) in [
            ("id", row.id, report.id.as_str()),
            ("name", row.name, report.name.as_str()),
            ("series", row.series, report.series.as_str()),
            ("category", row.category, report.category.as_str()),
            (
                "acceptanceType",
                row.acceptance_type,
                report.acceptance_type.as_str(),
            ),
        ] {
            assert_eq!(
                stored, published,
                "case {case:?}: {member} is the value published for this report, expected \
                 {published:?}, got {stored:?}"
            );
        }
        assert_eq!(
            report.company_name, COMPANY_NAME,
            "case {case:?}: AWS publishes the catalog, got {:?}",
            report.company_name
        );
        assert_eq!(
            report.product_name, PRODUCT_NAME,
            "case {case:?}: AWS publishes the catalog, got {:?}",
            report.product_name
        );
        assert_eq!(
            report.visibility, VISIBILITY_PUBLIC,
            "case {case:?}: every report of this catalog is visible to every account, got {:?}",
            report.visibility
        );
        assert_eq!(
            report.term.object, row.term_object,
            "case {case:?}: the term document governing the report is its own, got {:?}",
            report.term.object
        );

        // Every published version the row holds, under its own number, ascending — the last
        // of them is what a listing reports for the report.
        let published: Vec<i64> = report.versions.keys().copied().collect();
        let expected: Vec<i64> = row.versions.iter().map(|version| version.version).collect();
        assert_eq!(
            published, expected,
            "case {case:?}: the entry holds the versions this report publishes, got \
             {published:?}"
        );
        assert!(
            published.windows(2).all(|pair| pair[0] < pair[1]),
            "case {case:?}: published versions ascend, so the newest is the one a listing \
             reports, got {published:?}"
        );
        assert_eq!(
            published.first().copied(),
            Some(1),
            "case {case:?}: VersionAttribute is @range(min: 1) and a report's first published \
             version is 1, got {published:?}"
        );
        for (number, version) in &report.versions {
            let case = format!("{case} v{number}");
            assert_eq!(
                version.description, row.description,
                "case {case:?}: description is the text published for this report, expected \
                 {:?}, got {:?}",
                row.description, version.description
            );
            assert!(
                version.period_start < version.period_end,
                "case {case:?}: a reporting period opens before it closes, got {:?} to {:?}",
                version.period_start,
                version.period_end
            );
        }
    }
}

/// RULE, on what a published entry may CARRY: every member of every seeded row is a value
/// `ReportSummary` admits — the id under `ReportId`'s own pattern, the short strings and the
/// description within the lengths their targets declare, and the description free of the two
/// characters `LongStringAttribute`'s pattern excludes. A row outside them is an entry the
/// serializer would have to truncate or refuse.
#[test]
fn every_seeded_row_is_within_the_published_member_constraints() {
    for row in seeded() {
        let case = row.id;
        assert!(
            is_report_id(row.id),
            "case {case:?}: a catalog entry is keyed by a ReportId (^report-[a-zA-Z0-9]{{16}}$)"
        );
        for (member, text) in [
            ("name", row.name),
            ("series", row.series),
            ("category", row.category),
        ] {
            assert!(
                SHORT_STRING.contains(&text.chars().count()),
                "case {case:?}: {member} targets ShortStringAttribute (@length 1..256), got {} \
                 characters ({text:?})",
                text.chars().count()
            );
        }
        assert!(
            LONG_STRING.contains(&row.description.chars().count())
                && !row.description.contains('<')
                && !row.description.contains('>'),
            "case {case:?}: description targets LongStringAttribute (@length 1..2048, @pattern \
             ^[^<>]*$), got {} characters ({:?})",
            row.description.chars().count(),
            row.description
        );
        assert!(
            [ACCEPTANCE_TYPE_EXPLICIT, ACCEPTANCE_TYPE_PASSTHROUGH].contains(&row.acceptance_type),
            "case {case:?}: acceptanceType is one of AcceptanceType's values, got {:?}",
            row.acceptance_type
        );
        assert!(
            !row.versions.is_empty(),
            "case {case:?}: a report exists because a version of it is published"
        );
    }
}
