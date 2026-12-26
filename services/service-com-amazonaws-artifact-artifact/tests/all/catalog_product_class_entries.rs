// SPDX-License-Identifier: CC0-1.0

//! The per-product accessibility-conformance class of the published inventory: one entry per
//! evaluated product, each carrying ITS OWN published identity.
//!
//! RULE: AWS Artifact has no `CreateReport`, so the catalog is the published inventory and
//! `ListReports` enumerates it (`@paginated(items: reports)`, so the union of the pages is
//! the inventory, `smithy_query(query="operation",operation="ListReports")`). A published
//! report is therefore an entry of that union, reported under the ARN
//! `arn:aws:artifact:<region>::report/<reportId>:<version>` of its latest published version,
//! and every member of the entry is the value published for the report that ARN identifies —
//! its title, series, category, acceptance type and the boundaries of the period that
//! version covers — reproduced as published, the title's own characters included
//! (`ReportSummary$name` targets `ShortStringAttribute`, whose `@pattern` bounds what a
//! REQUEST may send rather than what the inventory publishes, and
//! `ReportSummary$description` targets `LongStringAttribute`, whose `@pattern ^[^<>]*$`
//! excludes `<` and `>` and nothing else). Nothing in a request decides any of it.
//!
//! This suite reads the rule over ONE publication class: the conformance report AWS
//! publishes per product it has evaluated. The class is where the rule bites hardest,
//! because its reports share a series, a category, an acceptance type and one published
//! description — so an inventory can carry the right class metadata under an ARN and still
//! report the wrong document, by holding no entry for a product at all or by binding one
//! product's title and period to another product's ARN.
//!
//! The rows are the identities of this class a recording of a live `ListReports` discloses,
//! spelled out from the recorded entries rather than from `harness::CATALOG` or the seed in
//! `src/state.rs`, so a class reseeded without one of them — or with another product's title
//! or window under its ARN — fails here. They differ along what the rule generalises over:
//! the product evaluated, the character the published title separates the template from the
//! product with (an ASCII space and a U+00A0 NO-BREAK SPACE), the publication batch the
//! reported version belongs to (a fourth-quarter one, a third-quarter one and the one
//! another row reports at a different width), how many versions the report publishes (one,
//! two and three) and the fractional-second width its boundaries are published at (none and
//! three digits).

use std::collections::BTreeSet;

use serde_json::Value;

use crate::harness::{
    emulator, fraction_digits, get_report_metadata, list_report_versions, page_size_case,
    walk_reports, HOME_REGION,
};

/// The page sizes the enumeration is walked at: the unpaged call, the floor of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)`, a size that cuts the class mid-page,
/// and its ceiling.
const PAGE_SIZES: &[Option<i32>] = &[None, Some(1), Some(3), Some(300)];

/// The series this class is published under, as the recorded entries of it carry it.
const ACR_SERIES: &str = "ACR";

/// The category it is published in, likewise recorded.
const ACR_CATEGORY: &str = "Certifications and Attestations";

/// `AcceptanceType$PASSTHROUGH`: no click-through acceptance is asked of a downloader of
/// this class, as its recorded entries report.
const ACR_ACCEPTANCE: &str = "PASSTHROUGH";

/// The stem every published title of this class opens with: the kind of document and the
/// template it is reported on. What follows it is the separator the entry is PUBLISHED with
/// and then the product evaluated, which is why the separator is not part of the stem.
const ACR_TITLE_STEM: &str = "Accessibility Conformance Report (VPAT) -";

/// One report of the class whose published identity a recording discloses.
struct Product {
    /// The `ReportId` the recorded listing keys the entry by.
    id: &'static str,
    /// The product the report was published for — what the published title names after the
    /// stem and its separator.
    product: &'static str,
    /// The character the published title separates [`ACR_TITLE_STEM`] from
    /// [`Product::product`] with, as published.
    separator: char,
    /// Every published version of the report, ascending; the last is the one the
    /// enumeration reports.
    versions: &'static [i64],
    /// `periodStart` of the reported version, as the recording renders it: the instant AND
    /// the presence and width of the fractional-second group, both content of the record.
    period_start: &'static str,
    /// `periodEnd` of that version: the 1 January that follows the batch the version was
    /// published in, at the row's own width.
    period_end: &'static str,
}

/// The disclosed identities of the class.
///
/// Source: the recorded `ListReports` entries quoted in the issue reports under `issues/`
/// that name each id — `…/report/report-7e9Lry5mRqaZefUf:1` and
/// `…/report/report-EoPCqoQjoEEMygkU:1` disclose a whole entry each,
/// `…/report/report-G1t3WuRDBH148xiD:1` discloses a title whose separator is U+00A0 and a
/// `periodStart` of `2025-07-01T00:00:00Z`, `…/report/report-7g5j2DTVeNXWx7St:1` a
/// `periodStart` of `2024-11-01T00:00:00.000Z`, `…/report/report-DqUA3nN9SgiaZDRm:1` a whole
/// entry for a further product of the class, `…/report/report-AHwka8cgwSd8kbj5:2` a whole
/// entry at a second published version starting `2023-12-01T00:00:00.000Z`,
/// and `…/report/report-0c1IXmudeXuTlHJJ:3` a
/// third published version starting `2025-10-01T00:00:00Z`. A report the recording keys but
/// discloses no published identity for is NOT a row here and is not in the inventory either
/// (`catalog_published_identity.rs`), so this table grows as the identity behind one of
/// those keys becomes known.
const PRODUCTS: &[Product] = &[
    Product {
        id: "report-0c1IXmudeXuTlHJJ",
        product: "Amazon Polly",
        separator: ' ',
        versions: &[1, 2, 3],
        // No fractional group at all, for an instant on the second.
        period_start: "2025-10-01T00:00:00Z",
        period_end: "2026-01-01T00:00:00Z",
    },
    Product {
        id: "report-7e9Lry5mRqaZefUf",
        product: "AWS Resource Explorer",
        separator: ' ',
        versions: &[1],
        // The SAME instant the row below reports with no fractional group, published at
        // millisecond resolution.
        period_start: "2024-11-01T00:00:00.000Z",
        period_end: "2025-01-01T00:00:00.000Z",
    },
    Product {
        id: "report-7g5j2DTVeNXWx7St",
        product: "AWS Transfer Family",
        separator: ' ',
        versions: &[1],
        period_start: "2024-11-01T00:00:00.000Z",
        period_end: "2025-01-01T00:00:00.000Z",
    },
    Product {
        // The one row of the class whose recorded entry names a SECOND published version,
        // and the one published in the December round rather than the November one.
        id: "report-AHwka8cgwSd8kbj5",
        product: "AWS Directory Service",
        separator: ' ',
        versions: &[1, 2],
        period_start: "2023-12-01T00:00:00.000Z",
        period_end: "2024-01-01T00:00:00.000Z",
    },
    Product {
        // The entry keyed `…/report/report-DqUA3nN9SgiaZDRm:1` discloses a whole entry of the
        // class for a product no other row names.
        id: "report-DqUA3nN9SgiaZDRm",
        product: "AWS Launch Wizard",
        separator: ' ',
        versions: &[1],
        period_start: "2024-11-01T00:00:00.000Z",
        period_end: "2025-01-01T00:00:00.000Z",
    },
    Product {
        id: "report-EoPCqoQjoEEMygkU",
        product: "Amazon SageMaker Neo",
        separator: ' ',
        versions: &[1],
        period_start: "2024-11-01T00:00:00.000Z",
        period_end: "2025-01-01T00:00:00.000Z",
    },
    Product {
        // The published title of this entry carries U+00A0 NO-BREAK SPACE where the rows
        // above carry an ASCII space.
        id: "report-G1t3WuRDBH148xiD",
        product: "AWS Console Mobile Application (ACMA) for Android",
        separator: '\u{a0}',
        versions: &[1],
        period_start: "2025-07-01T00:00:00Z",
        period_end: "2026-01-01T00:00:00Z",
    },
];

/// The newest version `row` publishes — the one the enumeration reports.
fn latest(row: &Product) -> i64 {
    *row.versions
        .last()
        .expect("a published report publishes a version")
}

/// The published title of `row`: the stem, the separator it is published with, the product.
fn title_of(row: &Product) -> String {
    format!("{ACR_TITLE_STEM}{}{}", row.separator, row.product)
}

/// The ARN the recorded listing keys `row`'s entry by.
fn arn_of(row: &Product) -> String {
    format!(
        "arn:aws:artifact:{HOME_REGION}::report/{}:{}",
        row.id,
        latest(row)
    )
}

/// The one entry the walk reported for `row`, or a failure naming the walk — a product of
/// the class the enumeration never reports is the defect this suite is about.
fn enumerated<'a>(case: &str, entries: &'a [(usize, Value)], row: &Product) -> &'a Value {
    let found: Vec<&Value> = entries
        .iter()
        .map(|(_, summary)| summary)
        .filter(|summary| summary["id"].as_str() == Some(row.id))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: the report keyed {} is enumerated exactly once across the exhausted \
         walk, got {} entries out of {}",
        arn_of(row),
        found.len(),
        entries.len()
    );
    found[0]
}

/// RULE: every disclosed product of the class is an entry of the enumeration, carrying that
/// product's published title — separator included — the class's shared members, the ARN of
/// its latest published version, and the boundaries of the batch that version was published
/// in, at the width they are published at. Asserted at every page size, so an entry reached
/// on a later page is served exactly as one on the first.
#[tokio::test]
async fn every_disclosed_product_is_enumerated_with_its_own_published_identity() {
    let router = emulator();

    for size in PAGE_SIZES {
        let walked = page_size_case(*size);
        let entries = walk_reports(&router, &walked, *size).await;

        for row in PRODUCTS {
            let case = format!("{walked} {}", arn_of(row));
            let entry = enumerated(&case, &entries, row);

            for (member, published) in [
                ("id", row.id.to_string()),
                ("arn", arn_of(row)),
                ("name", title_of(row)),
                ("series", ACR_SERIES.to_string()),
                ("category", ACR_CATEGORY.to_string()),
                ("acceptanceType", ACR_ACCEPTANCE.to_string()),
                ("periodStart", row.period_start.to_string()),
                ("periodEnd", row.period_end.to_string()),
            ] {
                let reported = entry[member].as_str().unwrap_or_default();
                assert_eq!(
                    reported, published,
                    "case {case:?}: {member} is the value published for {}, expected \
                     {published:?}, got {reported:?}",
                    arn_of(row)
                );
            }
            assert_eq!(
                entry["version"].as_i64(),
                Some(latest(row)),
                "case {case:?}: the entry names the report's latest published version, got \
                 {entry:?}"
            );
            // The width of a boundary is content of the published record, not of the
            // instant: two rows here state the same instant at different widths.
            let start = entry["periodStart"].as_str().unwrap_or_default();
            assert_eq!(
                fraction_digits(start),
                fraction_digits(row.period_start),
                "case {case:?}: periodStart is reported at the width it is published at, \
                 expected {:?}, got {start:?}",
                row.period_start
            );
        }
    }
}

/// RULE, on the title's characters: the published separator is reported as itself. A title
/// whose U+00A0 has been collapsed to an ASCII space is word-for-word right and
/// character-for-character wrong, so the folding is named and rejected rather than only the
/// published text being compared.
#[tokio::test]
async fn a_published_title_reports_the_separator_it_is_published_with() {
    let router = emulator();
    let entries = walk_reports(&router, "title separators", None).await;

    for row in PRODUCTS {
        let case = arn_of(row);
        let title = enumerated(&case, &entries, row)["name"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let separated = title.strip_prefix(ACR_TITLE_STEM).unwrap_or_else(|| {
            panic!(
                "case {case:?}: a report of this class is titled {ACR_TITLE_STEM:?} followed \
                 by the product evaluated, got {title:?}"
            )
        });
        let reported = separated.chars().next().unwrap_or_default();
        assert_eq!(
            reported,
            row.separator,
            "case {case:?}: the title separates the template from the product with \
             U+{:04X}, as it is published, got U+{:04X} in {title:?}",
            u32::from(row.separator),
            u32::from(reported)
        );
        assert_eq!(
            separated
                .strip_prefix(row.separator)
                .unwrap_or_default()
                .trim(),
            row.product,
            "case {case:?}: the title names the product evaluated, got {title:?}"
        );
    }
}

/// RULE, through the reads a client chains after discovering an entry: the class is a SET of
/// reports, one per product — so no two entries name one product — and each id resolves at
/// every version it publishes, with the same title the enumeration projected.
#[tokio::test]
async fn each_product_of_the_class_resolves_as_its_own_report() {
    let router = emulator();

    let mut products: BTreeSet<String> = BTreeSet::new();
    for row in PRODUCTS {
        assert!(
            products.insert(row.product.to_string()),
            "case {:?}: the class publishes one report per product, so {:?} must be named by \
             one row only",
            row.id,
            row.product
        );

        let versions = list_report_versions(&router, &format!("?reportId={}", row.id)).await;
        assert_eq!(
            versions.status, 200,
            "case {:?}: the version listing must be served, got {} with {:?}",
            row.id, versions.status, versions.body
        );
        let published: Vec<i64> = versions
            .reports()
            .iter()
            .map(|summary| summary["version"].as_i64().unwrap_or_default())
            .collect();
        assert_eq!(
            published,
            row.versions.to_vec(),
            "case {:?}: every published version of this report must be listed, got \
             {published:?}",
            row.id
        );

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
            let detail = &metadata.body["reportDetails"];
            assert_eq!(
                detail["name"].as_str().unwrap_or_default(),
                title_of(row),
                "case {case:?}: the read projects the title published for this report, got \
                 {detail:?}"
            );
            assert_eq!(
                detail["arn"].as_str().unwrap_or_default(),
                format!(
                    "arn:aws:artifact:{HOME_REGION}::report/{}:{version}",
                    row.id
                ),
                "case {case:?}: the read names the ARN of the version asked for, got {detail:?}"
            );
        }
    }
}
