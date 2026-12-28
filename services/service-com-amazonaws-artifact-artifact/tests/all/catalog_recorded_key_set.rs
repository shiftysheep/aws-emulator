// SPDX-License-Identifier: CC0-1.0

//! The enumeration of the report catalog is the WHOLE published inventory, however many
//! reports it holds.
//!
//! RULE: AWS Artifact has no `CreateReport`
//! (`smithy_query(query="list_operations")` binds no such operation), so the catalog is the
//! published inventory and nothing in a request decides what it holds. `ListReports` is
//! `@paginated(items: reports, inputToken: nextToken, outputToken: nextToken, pageSize:
//! maxResults)` with `maxResults` bounded by `@range(min: 1, max: 300)`
//! (`smithy_query(query="operation",operation="ListReports")`), so the UNION of the pages a
//! caller walks to exhaustion is that inventory — and only the union: a page is a cut of it,
//! not the whole of it. A caller walking to exhaustion therefore observes exactly one
//! `ReportSummary` per published report, under the ARN
//! `arn:aws:artifact:<region>::report/<reportId>:<version>` of its newest published version,
//! carrying that report's own stored values. A report the inventory leaves out is a
//! successful 200 a client reads as "no such report", with no error to retry on and no
//! `nextToken` leading to it, and the reads it would chain after discovery — the version
//! listing, the metadata read, the acceptance and the download — are unreachable for it.
//!
//! This suite reads the rule where the inventory is LARGER THAN ONE PAGE, which the other
//! catalog suites do not: it holds the enumeration to keys the published record names across
//! the whole walk, asserts that the walk really is longer than `maxResults`'s ceiling admits
//! in one page, and asserts the total order the cursor resumes in — ascending `ReportId`, each
//! id once.
//!
//! The rows differ along what the enumeration generalises over: how many versions the keyed
//! report publishes — one, two, three, four, five, six, seven, eight, nine, ten, twelve,
//! thirteen, fourteen, fifteen, sixteen and nineteen — which is what decides the ARN the entry
//! is keyed by and how long the report's own version listing is. They are crossed with the
//! page sizes the enumeration is walked at, so a key reached only on a later page is served
//! exactly as one on the first.

use serde_json::Value;

use crate::harness::{
    assert_rendered_date_time, emulator, get_report_metadata, list_reports, page_size_case,
    walk_reports, CATALOG, HOME_REGION,
};

/// The page sizes the enumeration is walked at: the unpaged call, the floor of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)` and its ceiling.
const PAGE_SIZES: &[Option<i32>] = &[None, Some(1), Some(300)];

/// `MaxResultsAttribute`'s published ceiling (`@range(min: 1, max: 300)`), spelled here rather
/// than imported so a changed bound in `src/state.rs` fails this suite.
const MAX_RESULTS_CEILING: usize = 300;

/// `PublishedState$PUBLISHED` and `PUBLIC`: the state and visibility of every entry of the
/// published inventory.
const PUBLISHED: &str = "PUBLISHED";
/// See [`PUBLISHED`].
const PUBLIC: &str = "PUBLIC";

/// `companyName`/`productName` of every entry: AWS publishes the catalog, under the AWS
/// product.
const AWS: &str = "AWS";

/// `ShortStringAttribute`'s published maximum, which `ReportSummary$name`,
/// `ReportSummary$series` and `ReportSummary$category` target: `@length(min: 1, max: 256)`
/// (`smithy_query(query="shape",shape="ShortStringAttribute")`).
const SHORT_STRING_MAX: usize = 256;

/// `LongStringAttribute`'s published maximum, which `ReportSummary$description` targets:
/// `@length(min: 1, max: 2048)`, `@pattern ^[^<>]*$`
/// (`smithy_query(query="shape",shape="LongStringAttribute")`).
const LONG_STRING_MAX: usize = 2048;

/// One ARN the recorded `ListReports` body keys an entry by, read for the two facts such a key
/// states: the report exists, at that many published versions.
struct Keyed {
    /// The `ReportId` the recorded ARN names.
    id: &'static str,
    /// The `:<version>` of that ARN — the newest published version, from which every version
    /// from the first follows (`VersionAttribute` is `@range(min: 1)`).
    published_versions: i64,
}

/// The recorded catalog keys this suite holds the inventory to.
///
/// Source: the `$.reports[arn="arn:aws:artifact:us-east-1::report/<id>:<version>"]` keys a
/// replay of the recorded `ListReports` body reports, quoted in the issue reports under
/// `issues/` that name them. Spelled out here from those keys rather than from
/// `harness::CATALOG` or the seed, so an inventory reseeded without one of them fails here.
///
/// One row per version count the recorded keys name across the span this suite covers, so the
/// table is a span of the class rather than a list of the keys: the whole key set is held to
/// the inventory by `harness::CATALOG`, which this suite's walk is independent of.
const KEYED: &[Keyed] = &[
    Keyed {
        id: "report-8edLvaBFbvnQCR1L",
        published_versions: 1,
    },
    Keyed {
        id: "report-1KaYpOBS1YqdkgLq",
        published_versions: 2,
    },
    Keyed {
        id: "report-2yywphQJLJKFJbqK",
        published_versions: 3,
    },
    Keyed {
        id: "report-0nXRsThNM4eHtuyn",
        published_versions: 4,
    },
    Keyed {
        id: "report-zwmfu2DoodFPZ4bY",
        published_versions: 5,
    },
    Keyed {
        id: "report-ZZ9Qlzf0gWAWHWzD",
        published_versions: 6,
    },
    Keyed {
        id: "report-tLlIyjyC6gj9G8WO",
        published_versions: 7,
    },
    Keyed {
        id: "report-kOqYq4G23tSP0n6r",
        published_versions: 8,
    },
    Keyed {
        id: "report-4Ti2BohPRQ2orMGi",
        published_versions: 9,
    },
    Keyed {
        id: "report-SKRnQ7WHSwhC3efI",
        published_versions: 10,
    },
    Keyed {
        id: "report-QsSAxv9WCa68SIyV",
        published_versions: 12,
    },
    Keyed {
        id: "report-h5fNSvlRyleMft3K",
        published_versions: 13,
    },
    Keyed {
        id: "report-dv7twXv4bDeclrTV",
        published_versions: 14,
    },
    Keyed {
        id: "report-vsFjS1j7sKj9Laad",
        published_versions: 15,
    },
    Keyed {
        id: "report-6kppaB7Xqr53biLL",
        published_versions: 16,
    },
    Keyed {
        id: "report-HDnyY89Xu5CWmbG1",
        published_versions: 19,
    },
];

/// The ARN the recorded listing keys `row`'s entry by.
fn arn_of(row: &Keyed) -> String {
    format!(
        "arn:aws:artifact:{HOME_REGION}::report/{}:{}",
        row.id, row.published_versions
    )
}

/// The one entry the walk reported for `row` — a key the enumeration never reports is the
/// defect this suite is about.
fn enumerated<'a>(case: &str, entries: &'a [(usize, Value)], row: &Keyed) -> &'a Value {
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

/// RULE half 1: every recorded key is reported once across the exhausted walk, at every page
/// size, under the ARN the key names and carrying a whole `ReportSummary`.
#[tokio::test]
async fn every_recorded_key_is_enumerated_across_the_exhausted_walk() {
    let router = emulator();

    for size in PAGE_SIZES {
        let walked = page_size_case(*size);
        let entries = walk_reports(&router, &walked, *size).await;

        for row in KEYED {
            let case = format!("{walked} {}", arn_of(row));
            let entry = enumerated(&case, &entries, row);

            for (member, expected) in [
                ("id", row.id.to_string()),
                ("arn", arn_of(row)),
                ("companyName", AWS.to_string()),
                ("productName", AWS.to_string()),
                ("state", PUBLISHED.to_string()),
                ("visibility", PUBLIC.to_string()),
            ] {
                let reported = entry[member].as_str().unwrap_or_default();
                assert_eq!(
                    reported, expected,
                    "case {case:?}: {member} of the entry keyed {} must be {expected:?}, got \
                     {reported:?}",
                    arn_of(row)
                );
            }
            assert_eq!(
                entry["version"].as_i64(),
                Some(row.published_versions),
                "case {case:?}: the entry names the version its key does, got {entry:?}"
            );

            // A summary of a report, not a stub naming one: every member within its target's
            // own constraints.
            for member in ["name", "series", "category"] {
                let reported = entry[member].as_str().unwrap_or_default();
                assert!(
                    (1..=SHORT_STRING_MAX).contains(&reported.chars().count()),
                    "case {case:?}: {member} targets ShortStringAttribute (@length 1..256), so \
                     the entry for {} must carry one, got {reported:?}",
                    arn_of(row)
                );
            }
            let description = entry["description"].as_str().unwrap_or_default();
            assert!(
                (1..=LONG_STRING_MAX).contains(&description.chars().count())
                    && !description.contains('<')
                    && !description.contains('>'),
                "case {case:?}: description targets LongStringAttribute (@length 1..2048, \
                 @pattern ^[^<>]*$), so the entry for {} must carry one, got {description:?}",
                arn_of(row)
            );
            let start = assert_rendered_date_time(&case, "periodStart", &entry["periodStart"]);
            let end = assert_rendered_date_time(&case, "periodEnd", &entry["periodEnd"]);
            assert!(
                start.secs() < end.secs(),
                "case {case:?}: the period of {} opens before it closes, got {:?} to {:?}",
                arn_of(row),
                entry["periodStart"],
                entry["periodEnd"]
            );
        }
    }
}

/// RULE half 2: the union of the pages is the inventory and nothing else — the walk is longer
/// than one page can carry, reports each id once, and reports them in the ascending `ReportId`
/// order the cursor resumes in, so no entry is skipped or served twice by a resumed walk.
#[tokio::test]
async fn the_exhausted_walk_is_the_whole_inventory_in_one_total_order() {
    let router = emulator();

    // The unpaged call: a request naming no `maxResults` asked for no page at all, so it is
    // answered with the whole inventory and no cursor.
    let whole = list_reports(&router, "").await;
    assert_eq!(
        whole.status, 200,
        "the unpaged enumeration must be served, got {} with {:?}",
        whole.status, whole.body
    );
    let unpaged: Vec<&str> = whole
        .reports()
        .iter()
        .map(|summary| summary["id"].as_str().unwrap_or_default())
        .collect();
    assert!(
        unpaged.len() > MAX_RESULTS_CEILING,
        "the published inventory holds more reports than one page may carry, so a client that \
         does not page sees all of them and one that pages must walk to exhaustion; got {} \
         entries",
        unpaged.len()
    );
    assert!(
        whole.next_token().is_none(),
        "the unpaged enumeration cut no page, so it carries no cursor, got {:?}",
        whole.next_token()
    );

    for size in PAGE_SIZES {
        let case = page_size_case(*size);
        let entries = walk_reports(&router, &case, *size).await;
        let walked: Vec<&str> = entries
            .iter()
            .map(|(_, summary)| summary["id"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            walked, unpaged,
            "case {case:?}: the union of the pages is the inventory the unpaged call reports, \
             in one order; got {} entries against {}",
            walked.len(),
            unpaged.len()
        );
        for pair in walked.windows(2) {
            assert!(
                pair[0] < pair[1],
                "case {case:?}: the enumeration reports each report once, in ascending ReportId \
                 order, got {:?} then {:?}",
                pair[0],
                pair[1]
            );
        }
    }

    // And the table the other suites hold the inventory to is that same sequence, so none of
    // them can be reading a catalog in another order or short of an entry.
    let named: Vec<&str> = CATALOG.iter().map(|row| row.id).collect();
    assert_eq!(
        named, unpaged,
        "the catalog table must name exactly the enumerated reports, in the enumeration's own \
         order; got {} rows against {} entries",
        named.len(),
        unpaged.len()
    );
}

/// RULE half 3: a key is backed by a RECORD, so the read a client chains after discovering an
/// entry answers from the same one — at the version the key names and at the first version the
/// report published, whichever end of the run that is.
#[tokio::test]
async fn a_recorded_key_resolves_to_the_record_the_entry_projected() {
    let router = emulator();
    let entries = walk_reports(&router, "recorded key round trip", Some(97)).await;

    for row in KEYED {
        let case = arn_of(row);
        let entry = enumerated(&case, &entries, row).clone();

        for version in [1, row.published_versions] {
            let case = format!("{case} read at v{version}");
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
                detail["arn"].as_str().unwrap_or_default(),
                format!("arn:aws:artifact:{HOME_REGION}::report/{}:{version}", row.id),
                "case {case:?}: the read names the ARN of the version asked for, got {detail:?}"
            );
            for member in [
                "id",
                "name",
                "series",
                "category",
                "companyName",
                "productName",
                "acceptanceType",
                "description",
                "state",
                "visibility",
            ] {
                assert_eq!(
                    detail[member].as_str().unwrap_or_default(),
                    entry[member].as_str().unwrap_or_default(),
                    "case {case:?}: the enumeration and the read project ONE record, so \
                     {member} must agree, got {detail:?}"
                );
            }
        }
    }
}
