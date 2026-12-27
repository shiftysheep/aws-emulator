// SPDX-License-Identifier: CC0-1.0

//! WHICH reports the service-owned catalog publishes — the membership rule the enumeration
//! and every single-report read are held to.
//!
//! RULE: AWS Artifact has no `CreateReport`, so no caller brings a report into being and
//! nothing in a request decides what the catalog holds: every entry is a document the
//! service itself publishes, under the `ReportId` it assigned that document
//! (`smithy_query(query="operation",operation="ListReports")` fixes the shape of an entry
//! and never the catalog's content). An emulator may therefore seed an entry only for a
//! report the publisher's own record NAMES — a recording of the live listing keying it
//! `arn:aws:artifact:<region>::report/<id>:<version>` is that statement, and it is what
//! admits the row, whether or not the same recording also discloses the title, description
//! and periods published for the id — and may not mint one of its
//! own: an id that merely satisfies `ReportId`'s `^report-[a-zA-Z0-9]{16}$` names no
//! published report, so an entry keyed by it is a report the service does not serve, and a
//! client that lists the catalog and then names that id is handed a document AWS never
//! published.
//!
//! The rule has two halves, and this suite asserts both over a SET of inputs:
//!
//! 1. Every entry the enumeration reports is one of the published reports — asserted over
//!    the whole paged walk at several page sizes, so an entry reached on a later page is
//!    held to it as much as one on the first.
//! 2. An id the catalog does not publish is served by NO report operation — asserted over
//!    rows that differ along the FORM of the unpublished id: the ids this emulator itself
//!    once minted for reports whose published identity it did not have, an id of one
//!    repeated digit, an id of one repeated letter, a published id with one character
//!    changed, and a published id with its case flipped.

use crate::harness::{
    emulator, get_report, get_report_metadata, get_term_for_report, list_report_versions,
    list_reports, page_size_case, walk_reports, Answer, CATALOG,
};

/// The report ids the catalog publishes.
///
/// Source: the ids a recording of a live `ListReports` keys an entry by, which is what makes
/// them published identities — `report-073F0fUCdVVNKJrF`, `report-5eevElBv6MyRmQsD`,
/// `report-6tWXUYrEgWzLlxAR` and `report-CKWRe4CwVxUEA8yg`, and `report-0QjvdIs6Bsw4uPxb`,
/// `report-0c1IXmudeXuTlHJJ`, `report-7e9Lry5mRqaZefUf`,
/// `report-7g5j2DTVeNXWx7St`, `report-AHwka8cgwSd8kbj5`, `report-DqUA3nN9SgiaZDRm`,
/// `report-EoPCqoQjoEEMygkU` and
/// `report-G1t3WuRDBH148xiD` of the
/// accessibility-conformance class, plus `report-6V7DLoWXc5DU5VeM`, which the catalog
/// publishes under an accepted term, and `report-ACMviMe3x6fbaA9b`,
/// `report-Cd8YrsCXl2dESBcz` and `report-Ci1od57vfDdFobb2`, three more ids of the same
/// recorded listing (it keys every entry by `arn:aws:artifact:<region>::report/<id>:<version>`
/// and those keys are quoted in
/// `issues/things-that-now-work/20261130T193055Z-artifact-listreports-serves-a-subset-of-the-report.md`),
/// whose entries report the acceptance published for them rather than one their class file
/// chose — `PASSTHROUGH` for those three, as `harness::CATALOG` carries it —
/// `report-CBwlYI1PGW4jKnah` and `report-AgbrChD2I7XfDGTs`, two further keys of that listing
/// whose recorded entries disclose their titles and series, and the keys the same listing
/// names while disclosing no published member of them at all (the rows of
/// `src/state/keyed_reports.rs`, from `report-2qxiJVQcB8Y6i4h4` to
/// `report-yAXlZy0I5WGmD1TV`), each of which is a published report just as much as a fully
/// disclosed one. Spelled out here,
/// independently of `harness::CATALOG` (which carries each one's published members), so a
/// catalog that grows an entry under an id nothing published fails this suite.
const PUBLISHED_IDS: &[&str] = &[
    "report-073F0fUCdVVNKJrF",
    "report-0QjvdIs6Bsw4uPxb",
    "report-0c1IXmudeXuTlHJJ",
    "report-2qxiJVQcB8Y6i4h4",
    "report-4y9GefzXYQ9Akd9A",
    "report-5eevElBv6MyRmQsD",
    "report-6V7DLoWXc5DU5VeM",
    "report-6tWXUYrEgWzLlxAR",
    "report-7e9Lry5mRqaZefUf",
    "report-7g5j2DTVeNXWx7St",
    "report-9RNhIQWolrSBhJxz",
    "report-ACMviMe3x6fbaA9b",
    "report-AHwka8cgwSd8kbj5",
    "report-AgbrChD2I7XfDGTs",
    "report-CBwlYI1PGW4jKnah",
    "report-CKWRe4CwVxUEA8yg",
    "report-Cd8YrsCXl2dESBcz",
    "report-Ci1od57vfDdFobb2",
    "report-DqSUP2IRJj2cKe6w",
    "report-DqUA3nN9SgiaZDRm",
    "report-EDeEjVGX4MLA2dAZ",
    "report-EoPCqoQjoEEMygkU",
    "report-F4SvcHaoI6BDjNk7",
    "report-G1t3WuRDBH148xiD",
    "report-LIE0oFai46aosWjf",
    "report-Lp48Ohx8OLFSTTWT",
    "report-NLA8MHchjPXwUepK",
    "report-NLRDCoa1e9TWSmU0",
    "report-OFftmmcKOnaBCVxb",
    "report-PNCmhRXJDTe5l0na",
    "report-Qkuzy9w83mWdvBdQ",
    "report-Rc5aqCV2uF6KMfiX",
    "report-RnPJYy3ZfXeCO9tx",
    "report-S7DWZKRNsZRr2XhM",
    "report-Uwv3bgJchwOtKyff",
    "report-YqH0I3h2duVCCe5N",
    "report-a0ZbPJTGOMtrezay",
    "report-dOnbHSbqi1Wpco4F",
    "report-dnvDmaVUXFt5N4ZJ",
    "report-dtu65Skvph7SOGMV",
    "report-e6IIVwXArAieqo1R",
    "report-f5YazP77z5C7Urto",
    "report-fKrDN0SZZokcr6rx",
    "report-ig8j78ju8n2l2d3o",
    "report-n0igy4PijhPKnsIF",
    "report-nxC25NXo3fOkPSG3",
    "report-oCvIwaMbY3AkM3rz",
    "report-oSb1cpkvkB2w1GDc",
    "report-pMuIoxgVQUTXLcGa",
    "report-tM4OILzSqSvXmk06",
    "report-toXMAUq5hU4Vur08",
    "report-vgfbgyx4XYCEhanh",
    "report-xyc0nJFcDsfKvSV7",
    "report-yAXlZy0I5WGmD1TV",
];

/// Well-formed `ReportId`s the catalog does not publish, each with the form it stands for.
///
/// The first group are the ids this emulator once minted itself, for compliance programmes
/// and evaluated products whose published identity it did not have; they satisfy
/// `ReportId`'s pattern and name no published report, which is exactly why no entry may be
/// keyed by them. The rest differ along the other forms an id can take while naming nothing.
const UNPUBLISHED_IDS: &[(&str, &str)] = &[
    ("a minted programme id", "report-9pQ2mT8xLbV4sZ1c"),
    ("a minted programme id", "report-Af3KdN7yRw2HqS5e"),
    ("a minted programme id", "report-Bq7WmF3xTk9ZpL2a"),
    ("a minted programme id", "report-C4tYhR8nJd6VxQ3b"),
    ("a minted programme id", "report-D9kPzX2mLb7TnR4c"),
    ("a minted programme id", "report-E2nVbK6yQw8MsZ5d"),
    ("a minted programme id", "report-F6sJdL9xRt3WqN7e"),
    ("a minted programme id", "report-G3mQfT7bXz5KpV8h"),
    ("a minted programme id", "report-H8wRnP4cYk2JsL6m"),
    ("a minted programme id", "report-J5zXkM9dVb3QtR7n"),
    ("a minted programme id", "report-K7bNqS2fWx8LmT4p"),
    ("a minted programme id", "report-L4dTvJ8hZn6RkQ9s"),
    ("a minted programme id", "report-T5xWnQ8dKb3VzL6p"),
    ("a minted per-product id", "report-M2hXsL5bQw9TnF4j"),
    ("a minted per-product id", "report-N7kDvR3mYt8ZpB6c"),
    ("a minted per-product id", "report-P5qZmJ8hXc2VtL9d"),
    ("a minted per-product id", "report-Q8tBnW4fKz6RmS3h"),
    ("a minted per-product id", "report-R3vYkT9pLd5XnQ7b"),
    ("a minted per-product id", "report-S6mFqH2xVb8JtZ4n"),
    ("one repeated digit", "report-0000000000000000"),
    ("one repeated letter", "report-zzzzzzzzzzzzzzzz"),
    ("a published id, one character changed", "report-073F0fUCdVVNKJrG"),
    ("a published id, case flipped", "report-073f0fucdvvnkjrf"),
];

/// The page sizes the enumeration is walked at: the unpaged call, the floor of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)`, a size that cuts the catalog
/// mid-page, and its ceiling.
const PAGE_SIZES: &[Option<i32>] = &[None, Some(1), Some(2), Some(300)];

/// Whether `id` satisfies `ReportId`'s `^report-[a-zA-Z0-9]{16}$`
/// (`smithy_query(query="shape",shape="ReportId")`), so an id a case names reaches the
/// handler on the strength of its form rather than being refused for its spelling.
fn is_well_formed(id: &str) -> bool {
    id.strip_prefix("report-").is_some_and(|rest| {
        rest.chars().count() == 16 && rest.chars().all(|character| character.is_ascii_alphanumeric())
    })
}

/// The refusal every report operation answers for an id the catalog does not publish: the
/// catalog IS the account's entitlement, so an id naming no published report is refused by
/// the front door rather than reported as a resource of this account.
fn assert_unpublished(case: &str, operation: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 401,
        "case {case:?}: {operation} must refuse an id the catalog does not publish, got {} \
         with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "UnauthorizedException",
        "case {case:?}: {operation} must answer UnauthorizedException, got {:?}",
        answer.body
    );
    assert!(
        answer.body["documentPresignedUrl"].is_null() && answer.body["reports"].is_null(),
        "case {case:?}: {operation} must report no report and announce no document, got {:?}",
        answer.body
    );
}

/// RULE half 1: every entry the enumeration reports is a published report, on whichever
/// page and at whichever page size, and every published report is reported exactly once.
#[tokio::test]
async fn the_enumeration_reports_published_reports_and_nothing_else() {
    let router = emulator();

    for size in PAGE_SIZES {
        let case = page_size_case(*size);
        let entries = walk_reports(&router, &case, *size).await;
        assert!(
            !entries.is_empty(),
            "case {case:?}: the enumeration must report entries for this rule to say anything"
        );

        let mut reported: Vec<String> = Vec::new();
        for (page, summary) in &entries {
            let id = summary["id"].as_str().unwrap_or_default().to_string();
            assert!(
                is_well_formed(&id),
                "case {case:?}: page {page} reported an id outside ReportId's own pattern, \
                 got {id:?}"
            );
            assert!(
                PUBLISHED_IDS.contains(&id.as_str()),
                "case {case:?}: page {page} reported {id:?}, which is no report this service \
                 publishes; the catalog may hold only published reports ({PUBLISHED_IDS:?})"
            );
            reported.push(id);
        }

        reported.sort_unstable();
        let mut expected: Vec<String> = PUBLISHED_IDS.iter().map(|id| (*id).to_string()).collect();
        expected.sort_unstable();
        assert_eq!(
            reported, expected,
            "case {case:?}: the enumeration reports every published report exactly once, got \
             {reported:?}"
        );
    }

    // The catalog the other suites assert the members of is the same set, so no suite can
    // hold a row for a report the enumeration does not publish.
    let mut named: Vec<&str> = CATALOG.iter().map(|row| row.id).collect();
    named.sort_unstable();
    let mut expected: Vec<&str> = PUBLISHED_IDS.to_vec();
    expected.sort_unstable();
    assert_eq!(
        named, expected,
        "the catalog table must name exactly the published reports, got {named:?}"
    );
}

/// RULE half 2: an id the catalog does not publish is served by no report operation — it is
/// absent from the listing and refused by every read that names it, whatever form the id
/// takes.
#[tokio::test]
async fn an_id_the_catalog_does_not_publish_is_served_by_no_report_operation() {
    let router = emulator();

    let listed = list_reports(&router, "?maxResults=300").await;
    assert_eq!(
        listed.status, 200,
        "the enumeration must be served, got {} with {:?}",
        listed.status, listed.body
    );
    let served: Vec<&str> = listed
        .reports()
        .iter()
        .map(|summary| summary["id"].as_str().unwrap_or_default())
        .collect();

    for (form, id) in UNPUBLISHED_IDS {
        let case = format!("{form}: {id}");
        assert!(
            is_well_formed(id),
            "case {case:?}: the row must satisfy ReportId's pattern, so it is refused for \
             naming no published report rather than for its spelling"
        );
        assert!(
            !served.contains(id),
            "case {case:?}: the enumeration must not report an unpublished id, got {served:?}"
        );

        assert_unpublished(
            &case,
            "GetReportMetadata",
            &get_report_metadata(&router, &format!("?reportId={id}")).await,
        );
        assert_unpublished(
            &case,
            "ListReportVersions",
            &list_report_versions(&router, &format!("?reportId={id}")).await,
        );
        assert_unpublished(
            &case,
            "GetTermForReport",
            &get_term_for_report(&router, &format!("?reportId={id}")).await,
        );
        assert_unpublished(
            &case,
            "GetReport",
            &get_report(&router, &format!("?reportId={id}&termToken=anything")).await,
        );
    }
}
