// SPDX-License-Identifier: CC0-1.0

//! Each member of a catalog entry is the value the published record states for THAT document.
//!
//! RULE: `ListReports` enumerates the published inventory as `ReportSummary` entries, and
//! every member of an entry is a value published WITH the document the entry's
//! `arn`/`id`/`version` identifies — `acceptanceType` ("Require explicit click-through
//! acceptance of the Term associated with this Report." / "Do not require …", an enum of
//! exactly two values) and `category` and `series` (`ShortStringAttribute`, free text) among
//! them (`smithy_query(query="shape",shape="ReportSummary")`,
//! `smithy_query(query="shape",shape="AcceptanceType")`). None of them is a property of the
//! class the emulator groups a row under, so a catalog that fixes one of them for a whole
//! class reports the wrong value for every document of that class published under the other:
//! a client filters the catalog by `category`/`series` to find a document and reads
//! `acceptanceType` to decide whether a term has to be put in front of a person before the
//! download, so a collapsed member either hides the document or waves a click-through
//! document through.
//!
//! The rows below span what the rule generalises over: the publication class a row is seeded
//! in (a compliance programme, a per-product accessibility-conformance report, and keys the
//! record names without disclosing their prose), which members the record states for the
//! entry (both the acceptance class and the category, the acceptance class alone, a whole
//! published identity, and none), both of `AcceptanceType`'s values, two categories, and
//! publication runs of one, four, ten, thirteen and sixteen versions. Each row's expected
//! values are spelled out here, independently of `harness::CATALOG` and of the seed, so a
//! catalog that re-collapses a member fails this suite rather than redefining what it
//! asserts.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::harness::{
    emulator, get_report_metadata, page_size_case, walk_reports, ACCEPTANCE_EXPLICIT,
    ACCEPTANCE_PASSTHROUGH, HOME_REGION,
};

/// The page sizes the enumeration is walked at: the unpaged call, the floor of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)`, a size that cuts the catalog mid-page
/// and its ceiling — a member is served the same whichever page its entry is reached on.
const PAGE_SIZES: &[Option<i32>] = &[None, Some(1), Some(7), Some(300)];

/// The two categories the rows below are published in. Source: the recorded catalog entries
/// quoted in the issue reports under `issues/` — `category` targets `ShortStringAttribute`
/// and has no modelled domain, so a value is transcribed from a record and never guessed.
const CERTIFICATIONS: &str = "Certifications and Attestations";
/// See [`CERTIFICATIONS`].
const ALIGNMENT: &str = "Alignment Documents";

/// One report of the inventory, with the members the published record states for it.
struct Stated {
    /// The `ReportId` the recorded listing keys the entry by.
    id: &'static str,
    /// The title the entry reports: the published one where a record discloses it, otherwise
    /// the one the catalog states for a key it does not.
    name: &'static str,
    series: &'static str,
    category: &'static str,
    /// One of `AcceptanceType`'s values.
    acceptance_type: &'static str,
    /// Every published version, ascending — the last of them is the one the enumeration
    /// reports.
    versions: &'static [i64],
    /// `periodStart` as the recording renders it, where the recorded entry discloses it:
    /// the instant AND the width of its fractional-second group, both content of the record.
    period_start: Option<&'static str>,
}

impl Stated {
    /// The version the enumeration reports for this report — its newest published one.
    fn latest(&self) -> i64 {
        self.versions
            .iter()
            .copied()
            .next_back()
            .expect("every row publishes a version")
    }

    /// The ARN the enumeration keys this report's entry by.
    fn arn(&self) -> String {
        format!(
            "arn:aws:artifact:{HOME_REGION}::report/{}:{}",
            self.id,
            self.latest()
        )
    }
}

/// The series the catalog states for a key whose published series no record discloses, and
/// the title it states for such a key: see `src/state/keyed_reports.rs`.
const KEYED_SERIES: &str = "AWS Artifact";

const STATED: &[Stated] = &[
    Stated {
        // The record states TWO of this entry's members and none of its prose: a replay of
        // the recorded listing reports its `category` as "Alignment Documents" and its
        // `acceptanceType` as disagreeing with the `PASSTHROUGH` this catalog served, which
        // for an enum of two values fixes the click-through one. Title and series stay the
        // ones the catalog states for such a key, which is what makes this row the case that
        // a stated member changes that member and nothing else.
        id: "report-2qxiJVQcB8Y6i4h4",
        name: "AWS Artifact report report-2qxiJVQcB8Y6i4h4",
        series: KEYED_SERIES,
        category: ALIGNMENT,
        acceptance_type: ACCEPTANCE_EXPLICIT,
        versions: &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13],
        period_start: None,
    },
    Stated {
        // The record states this entry's acceptance class alone, on a report publishing ONE
        // version.
        id: "report-TydM32Slo2Jj0FsW",
        name: "AWS Artifact report report-TydM32Slo2Jj0FsW",
        series: KEYED_SERIES,
        category: CERTIFICATIONS,
        acceptance_type: ACCEPTANCE_EXPLICIT,
        versions: &[1],
        period_start: None,
    },
    Stated {
        // The same, on the longest publication run the stated-acceptance rows carry.
        id: "report-6kppaB7Xqr53biLL",
        name: "AWS Artifact report report-6kppaB7Xqr53biLL",
        series: KEYED_SERIES,
        category: CERTIFICATIONS,
        acceptance_type: ACCEPTANCE_EXPLICIT,
        versions: &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
        period_start: None,
    },
    Stated {
        // The control: a key whose record states NEITHER member, so the entry carries the
        // acceptance class and the category the catalog states for such a key.
        id: "report-0nXRsThNM4eHtuyn",
        name: "AWS Artifact report report-0nXRsThNM4eHtuyn",
        series: KEYED_SERIES,
        category: CERTIFICATIONS,
        acceptance_type: ACCEPTANCE_PASSTHROUGH,
        versions: &[1, 2, 3, 4],
        period_start: None,
    },
    Stated {
        // A whole published identity: the recorded entry keyed
        // `…/report/report-8edLvaBFbvnQCR1L:1` discloses this report's title — whose
        // separator before the product evaluated is U+00A0 NO-BREAK SPACE, as published —
        // its `ACR` series and the period its one published version covers, with no
        // fractional-second group.
        id: "report-8edLvaBFbvnQCR1L",
        name: "Accessibility Conformance Report (VPAT) -\u{a0}AWS Batch",
        series: "ACR",
        category: CERTIFICATIONS,
        acceptance_type: ACCEPTANCE_PASSTHROUGH,
        versions: &[1],
        period_start: Some("2025-07-01T00:00:00Z"),
    },
    Stated {
        // A row of another class whose record states the click-through acceptance and the
        // alignment category: the rule is about the RECORD of a document, not about the file
        // a row is seeded in.
        id: "report-6tWXUYrEgWzLlxAR",
        name: "HDS Certification in English",
        series: "Healthcare",
        category: ALIGNMENT,
        acceptance_type: ACCEPTANCE_EXPLICIT,
        versions: &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        period_start: Some("2026-04-21T00:00:00Z"),
    },
];

/// Assert one reported entry — a summary or a detail — carries `row`'s stated members.
fn assert_stated_members(case: &str, entry: &Value, row: &Stated) {
    for (member, stated) in [
        ("id", row.id),
        ("name", row.name),
        ("series", row.series),
        ("category", row.category),
        ("acceptanceType", row.acceptance_type),
    ] {
        let reported = entry[member].as_str().unwrap_or_default();
        assert_eq!(
            reported, stated,
            "case {case:?}: {member} is the value the record states for {}, expected \
             {stated:?}, got {reported:?}",
            row.arn()
        );
    }
}

/// RULE, from the listing a client discovers a document through: every member of the entry is
/// the value the record states for that document, on whichever page it is reached and at
/// whichever page size.
#[tokio::test]
async fn every_entry_reports_the_members_the_record_states_for_its_own_document() {
    let router = emulator();

    for size in PAGE_SIZES {
        let case = page_size_case(*size);
        let entries = walk_reports(&router, &case, *size).await;
        assert!(
            !entries.is_empty(),
            "case {case:?}: the enumeration must report entries for this rule to say anything"
        );

        for row in STATED {
            let case = format!("{case} {}", row.id);
            let found: Vec<&Value> = entries
                .iter()
                .map(|(_, summary)| summary)
                .filter(|summary| summary["id"].as_str() == Some(row.id))
                .collect();
            assert_eq!(
                found.len(),
                1,
                "case {case:?}: a published report is enumerated exactly once across the \
                 walk, got {} entries out of {}",
                found.len(),
                entries.len()
            );
            let entry = found[0];
            assert_stated_members(&case, entry, row);
            assert_eq!(
                entry["arn"].as_str().unwrap_or_default(),
                row.arn(),
                "case {case:?}: the entry is keyed by the ARN of its newest published \
                 version, got {entry:?}"
            );
            assert_eq!(
                entry["version"].as_i64(),
                Some(row.latest()),
                "case {case:?}: the entry reports the newest published version, got {entry:?}"
            );
            if let Some(stated) = row.period_start {
                let reported = entry["periodStart"].as_str().unwrap_or_default();
                assert_eq!(
                    reported, stated,
                    "case {case:?}: periodStart is the instant the record states for this \
                     version, expected {stated:?}, got {reported:?}"
                );
            }
        }
    }
}

/// RULE, through the single-report read a client drives next: both projections read ONE
/// stored record, so the metadata of every published version reports the members the
/// enumeration reported.
#[tokio::test]
async fn the_single_report_read_projects_the_same_stated_members() {
    let router = emulator();

    for row in STATED {
        for version in row.versions {
            let case = format!("{} v{version}", row.id);
            let metadata = get_report_metadata(
                &router,
                &format!("?reportId={}&reportVersion={version}", row.id),
            )
            .await;
            assert_eq!(
                metadata.status, 200,
                "case {case:?}: the metadata read must be served, got {} with {:?}",
                metadata.status, metadata.body
            );
            assert_stated_members(&case, &metadata.body["reportDetails"], row);
        }
    }
}

/// RULE, read over the WHOLE enumeration: these members are published per document, so the
/// catalog a client filters reports more than one value of each — one that collapsed them
/// would answer every filter with the same set.
#[tokio::test]
async fn the_enumeration_reports_several_categories_and_both_acceptance_classes() {
    let router = emulator();
    let entries = walk_reports(&router, "whole catalog", Some(300)).await;

    let mut categories: BTreeSet<&str> = BTreeSet::new();
    let mut classes: BTreeSet<&str> = BTreeSet::new();
    for (_, summary) in &entries {
        if let Some(category) = summary["category"].as_str() {
            categories.insert(category);
        }
        if let Some(class) = summary["acceptanceType"].as_str() {
            classes.insert(class);
        }
    }

    for stated in [CERTIFICATIONS, ALIGNMENT] {
        assert!(
            categories.contains(stated),
            "the enumeration must report the category {stated:?} some of its documents are \
             published in, got {categories:?}"
        );
    }
    for stated in [ACCEPTANCE_PASSTHROUGH, ACCEPTANCE_EXPLICIT] {
        assert!(
            classes.contains(stated),
            "the enumeration must report the acceptance class {stated:?} some of its \
             documents are published under, got {classes:?}"
        );
    }

    // And the click-through class is a real subset of the catalog rather than all or nothing
    // of it: the records state it for some documents and not for others.
    let explicit = entries
        .iter()
        .filter(|(_, summary)| summary["acceptanceType"].as_str() == Some(ACCEPTANCE_EXPLICIT))
        .count();
    assert!(
        explicit > 0 && explicit < entries.len(),
        "the click-through class must be the documents whose record states it, got {explicit} \
         of {} entries",
        entries.len()
    );
}
