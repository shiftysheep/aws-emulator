// SPDX-License-Identifier: CC0-1.0

//! A report the recorded catalog KEYS is in the inventory even when the recording discloses
//! nothing else about it.
//!
//! RULE: AWS Artifact has no `CreateReport`
//! (`smithy_query(query="list_operations")` binds no such operation), so the catalog is the
//! published inventory and `ListReports` is its enumeration — `@paginated(items: reports)`,
//! so the UNION of the pages is that inventory. MEMBERSHIP of the inventory is settled by the
//! publisher's own statement that a report exists: a key
//! `arn:aws:artifact:<region>::report/<reportId>:<version>` in a recording of the live
//! listing names a report under that id at that many published versions, so the enumeration
//! reports it once, under the ARN of its newest published version, carrying a whole
//! `ReportSummary` (`smithy_query(query="shape",shape="ReportSummary")`), and the reads a
//! client chains after discovery resolve it. Whether that same recording also discloses the
//! publisher's title, description or period text is a question about MEMBER VALUES, not about
//! membership: a key the inventory leaves out is a successful 200 a client reads as "no such
//! report", with no error to retry on and no `nextToken` leading to it.
//!
//! `catalog_published_text.rs` and `catalog_disclosed_entries.rs` hold the entries whose
//! published values a record discloses to those values, and `catalog_recorded_arn_keys.rs`
//! the keys disclosed in part. This suite is about the keys that disclose ONE thing — that
//! the report exists, at that many versions — and it asserts the two halves that follow from
//! it: the entry is enumerated at the ARN the key names, and it is a summary of a report
//! rather than a stub naming one.
//!
//! The rows differ along what the rule generalises over: how many versions the key reports
//! (one, two, three, seven, thirteen, thirty-two and sixty-one — the count decides the ARN
//! the entry is keyed by and the length of the report's own version listing) and whether the
//! recording discloses the published identity behind the key as well (`report-AgbrChD2I7XfDGTs`
//! does, and is held to those published values here too). They are crossed with the page
//! sizes the enumeration is walked at, so a key reached on a later page is served exactly as
//! one on the first.

use serde_json::Value;

use crate::harness::{
    assert_rendered_date_time, emulator, follow_announced_url, get_report, get_report_metadata,
    get_term_for_report, list_report_versions, page_size_case, walk_reports, HOME_REGION,
    KEYED_SERIES,
};

/// The page sizes the enumeration is walked at: the unpaged call, the floor of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)`, a size that cuts the catalog mid-page,
/// and its ceiling.
const PAGE_SIZES: &[Option<i32>] = &[None, Some(1), Some(7), Some(300)];

/// `PublishedState$PUBLISHED` and `PUBLIC`: the state and visibility of every entry of the
/// published inventory, as the recorded entries carry them.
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

/// One recorded catalog key, read for the one fact such a key states.
struct Keyed {
    /// The `ReportId` the recorded ARN names.
    id: &'static str,
    /// How many versions the key reports — its `:<version>`, the newest published one.
    published_versions: i64,
    /// The published title, where the recording discloses it; `None` where the key states
    /// only that the report exists, in which case the entry is held to the rule's other half
    /// — a complete summary, within the members' own constraints.
    name: Option<&'static str>,
    /// The published series, on the same terms as [`Keyed::name`].
    series: Option<&'static str>,
}

/// The recorded catalog keys this suite holds the inventory to.
///
/// Source: the `$.reports[arn="arn:aws:artifact:us-east-1::report/<id>:<version>"]` keys a
/// replay of the recorded `ListReports` body reports as entries the served catalog did not
/// hold, quoted in the issue reports under `issues/` that name them. Each row is read for the
/// id and the version count the key states; `report-AgbrChD2I7XfDGTs` is the one whose
/// recorded entry also discloses a published title and series, so those are asserted for it.
/// Spelled out here from those keys rather than from `harness::CATALOG` or the seed, so an
/// inventory reseeded without one of them fails here. The rows are a SPAN of the version
/// counts the keys report rather than every key: the whole key set is held to the inventory
/// by `harness::CATALOG`, which this suite's walk is independent of.
const KEYED: &[Keyed] = &[
    Keyed {
        id: "report-yAXlZy0I5WGmD1TV",
        published_versions: 1,
        name: None,
        series: None,
    },
    Keyed {
        id: "report-Qkuzy9w83mWdvBdQ",
        published_versions: 2,
        name: None,
        series: None,
    },
    Keyed {
        id: "report-OFftmmcKOnaBCVxb",
        published_versions: 3,
        name: None,
        series: None,
    },
    Keyed {
        // The key whose recorded entry discloses the published identity behind it as well.
        id: "report-AgbrChD2I7XfDGTs",
        published_versions: 7,
        name: Some("ISO/IEC 42001:2023 Certificate"),
        series: Some("ISO"),
    },
    Keyed {
        id: "report-2qxiJVQcB8Y6i4h4",
        published_versions: 13,
        name: None,
        series: None,
    },
    Keyed {
        id: "report-fKrDN0SZZokcr6rx",
        published_versions: 32,
        name: None,
        series: None,
    },
    Keyed {
        // The longest publication run any recorded key reports.
        id: "report-LIE0oFai46aosWjf",
        published_versions: 61,
        name: None,
        series: None,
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

/// Assert `entry` is a whole `ReportSummary` of the report `row`'s key names: the members
/// every entry of the published inventory carries, each within its target's constraints, plus
/// the published values the key discloses where it discloses any.
fn assert_summary_of(case: &str, entry: &Value, row: &Keyed) {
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

    for member in ["name", "series", "category"] {
        let reported = entry[member].as_str().unwrap_or_default();
        assert!(
            (1..=SHORT_STRING_MAX).contains(&reported.chars().count()),
            "case {case:?}: {member} targets ShortStringAttribute (@length 1..256), so the \
             entry for {} must carry one, got {reported:?}",
            arn_of(row)
        );
    }
    let description = entry["description"].as_str().unwrap_or_default();
    assert!(
        (1..=LONG_STRING_MAX).contains(&description.chars().count())
            && !description.contains('<')
            && !description.contains('>'),
        "case {case:?}: description targets LongStringAttribute (@length 1..2048, @pattern \
         ^[^<>]*$), so the entry for {} must carry one, got {description:?}",
        arn_of(row)
    );
    // A key that discloses nothing but the report's existence still says what the entry is
    // NOT: a row of the class the catalog states its members for reports that class's label,
    // never another report's published series.
    if row.series.is_none() {
        let reported = entry["series"].as_str().unwrap_or_default();
        assert_eq!(
            reported, KEYED_SERIES,
            "case {case:?}: a key disclosing no published series is reported under the label \
             its class states, got {reported:?}"
        );
    }
    for (member, published) in [("name", row.name), ("series", row.series)] {
        if let Some(published) = published {
            let reported = entry[member].as_str().unwrap_or_default();
            assert_eq!(
                reported, published,
                "case {case:?}: {member} is the value published for {}, expected \
                 {published:?}, got {reported:?}",
                arn_of(row)
            );
        }
    }

    let start = assert_rendered_date_time(case, "periodStart", &entry["periodStart"]);
    let end = assert_rendered_date_time(case, "periodEnd", &entry["periodEnd"]);
    assert!(
        start.secs() < end.secs(),
        "case {case:?}: the period of {} opens before it closes, got {:?} to {:?}",
        arn_of(row),
        entry["periodStart"],
        entry["periodEnd"]
    );
}

/// RULE half 1: every recorded key is enumerated once across the exhausted walk, at every
/// page size, under the ARN the key names and carrying a whole summary.
#[tokio::test]
async fn every_recorded_key_is_enumerated_under_the_arn_it_names() {
    let router = emulator();

    for size in PAGE_SIZES {
        let walked = page_size_case(*size);
        let entries = walk_reports(&router, &walked, *size).await;

        for row in KEYED {
            let case = format!("{walked} {}", arn_of(row));
            assert_summary_of(&case, enumerated(&case, &entries, row), row);
        }
    }
}

/// RULE half 2: the key is backed by a record, so the reads a client chains after discovering
/// it resolve — the report's own version listing holds every version from the first to the
/// one the key names, the metadata read of each of them projects the same record as the
/// entry, and the acceptance mints the receipt that serves the document the report publishes.
#[tokio::test]
async fn a_recorded_key_resolves_through_the_reads_a_client_chains() {
    let router = emulator();
    let entries = walk_reports(&router, "keyed round trip", Some(9)).await;

    for row in KEYED {
        let case = arn_of(row);
        let entry = enumerated(&case, &entries, row).clone();

        let versions = list_report_versions(&router, &format!("?reportId={}", row.id)).await;
        assert_eq!(
            versions.status, 200,
            "case {case:?}: the version listing must be served, got {} with {:?}",
            versions.status, versions.body
        );
        let published: Vec<i64> = versions
            .reports()
            .iter()
            .map(|summary| summary["version"].as_i64().unwrap_or_default())
            .collect();
        let expected: Vec<i64> = (1..=row.published_versions).collect();
        assert_eq!(
            published, expected,
            "case {case:?}: the key reports {} published versions, so the report's own \
             listing holds every one of them, got {published:?}",
            row.published_versions
        );

        // The first, a middle and the newest version: the record answers at the version the
        // entry names and at the ones before it, whichever end of the run they sit at.
        let middle = row.published_versions.div_euclid(2).max(1);
        for version in [1, middle, row.published_versions] {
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
            for member in ["name", "series", "category", "acceptanceType", "description"] {
                assert_eq!(
                    detail[member].as_str().unwrap_or_default(),
                    entry[member].as_str().unwrap_or_default(),
                    "case {case:?}: the enumeration and the read project ONE record, so \
                     {member} must agree, got {detail:?}"
                );
            }
        }

        // The download chain: the entry names a document this service really holds.
        let term = get_term_for_report(&router, &format!("?reportId={}", row.id)).await;
        assert_eq!(
            term.status, 200,
            "case {case:?}: the term of a published report must be served, got {} with {:?}",
            term.status, term.body
        );
        let token = term.body["termToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the acceptance mints a receipt, got {:?}",
                    term.body
                )
            })
            .to_string();
        let served = get_report(&router, &format!("?reportId={}&termToken={token}", row.id)).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the receipt of this report's own acceptance must serve it, got {} \
             with {:?}",
            served.status, served.body
        );
        let url = served.body["documentPresignedUrl"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a served download announces a document, got {:?}",
                    served.body
                )
            })
            .to_string();
        let document = follow_announced_url(&router, &case, &url).await;
        assert_eq!(
            document.status, 200,
            "case {case:?}: the announced document must resolve, got {} for {url:?}",
            document.status
        );
        assert!(
            !document.bytes.is_empty(),
            "case {case:?}: the announced document must carry bytes, got {} for {url:?}",
            document.bytes.len()
        );
    }
}
