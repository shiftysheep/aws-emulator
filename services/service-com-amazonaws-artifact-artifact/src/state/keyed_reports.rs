// SPDX-License-Identifier: CC0-1.0

//! The class of the published report catalog the record KEYS without disclosing the
//! publisher's own prose: the reports a recording of a live `ListReports` names by ARN while
//! showing neither their title, nor their description, nor the instants their versions
//! cover.
//!
//! # Why the class exists
//!
//! AWS Artifact has no `CreateReport`, so what the catalog holds is the published inventory
//! and nothing in a request decides it. What ADMITS a row is therefore the publisher's own
//! statement that a report EXISTS: a key
//! `arn:aws:artifact:<region>::report/<reportId>:<version>` in a recording of the live
//! listing, which names a report under that id at that many published versions. That
//! statement is complete on its own — the report exists, and the enumeration of the
//! inventory has to report it — and it is independent of whether the same recording also
//! discloses the prose AWS publishes for the document.
//!
//! [`super::programme_reports`] and [`super::accessibility_reports`] hold the keys whose
//! published identity a record discloses in full or in part, each row spelling that identity
//! out. This file holds the rest: a key and a version count, and nothing else. Leaving them
//! out of the inventory is what a client reads as "no such report" — a well-formed 200 that
//! never mentions the document, with no error to retry on and no `nextToken` leading to it —
//! so the report is seeded, and what is not disclosed is marked rather than dressed up as
//! published text.
//!
//! # What a row of this class carries
//!
//! * TRANSCRIBED, from the recorded key: the `ReportId`, and how many versions the record
//!   reports under it (its `:<version>`). Both are the publisher's own statement.
//! * STATED BY THE CATALOG, and marked as such on the members below: the title, the
//!   description, the series, the category, the acceptance class and the instants the
//!   versions cover. None of them is presented as the publisher's: the title NAMES the
//!   report id rather than claiming to be the document's own title, and the description SAYS
//!   that the published text is not reproduced. A plausible compliance-document title
//!   written over one of these keys would be worse than that — a client selecting a document
//!   by title would be handed a document AWS publishes something else under — which is why
//!   this class states what it knows instead of composing prose about a document it has not
//!   read.
//!
//! A row graduates out of this file the moment a record discloses the identity behind its
//! key: it then moves to the class that publishes it, carrying the published values.

use super::*;

use ::chrono::{DateTime, Months, TimeZone, Utc};

/// The width a row states its published reporting period at; see
/// [`super::Report::period_fraction`].
use ::service_common::date_time_json::FractionalSeconds;

/// One recorded catalog key: the report the published record names, and how many versions it
/// names under it.
pub(super) struct KeyedReport {
    /// The `ReportId` the recorded ARN keys the entry by (`^report-[a-zA-Z0-9]{16}$`).
    pub(super) id: &'static str,
    /// How many versions the recorded key reports — the `:<version>` of the ARN, which is
    /// the newest published version, so the report publishes every version from 1 to it
    /// (`VersionAttribute` is `@range(min: 1)`).
    pub(super) published_versions: u32,
}

/// The recorded catalog keys whose published identity no record has disclosed.
///
/// Source: the `$.reports[arn="arn:aws:artifact:us-east-1::report/<id>:<version>"]` keys a
/// replay of the recorded `ListReports` body reports as whole entries this catalog does not
/// hold, quoted in the issue reports under `issues/` that name them. Each key is read for
/// exactly two facts — the id, and the version count — because that is all such a key
/// states. The rows differ along what the enumeration generalises over: how many versions a
/// report publishes, from one to sixty-one, which is what decides the ARN its entry is keyed
/// by and how long its own version listing is.
pub(super) const KEYED: &[KeyedReport] = &[
    KeyedReport {
        id: "report-2qxiJVQcB8Y6i4h4",
        published_versions: 13,
    },
    KeyedReport {
        id: "report-4y9GefzXYQ9Akd9A",
        published_versions: 5,
    },
    KeyedReport {
        id: "report-9RNhIQWolrSBhJxz",
        published_versions: 23,
    },
    KeyedReport {
        id: "report-DqSUP2IRJj2cKe6w",
        published_versions: 1,
    },
    KeyedReport {
        id: "report-EDeEjVGX4MLA2dAZ",
        published_versions: 1,
    },
    KeyedReport {
        id: "report-F4SvcHaoI6BDjNk7",
        published_versions: 7,
    },
    KeyedReport {
        id: "report-LIE0oFai46aosWjf",
        published_versions: 61,
    },
    KeyedReport {
        id: "report-Lp48Ohx8OLFSTTWT",
        published_versions: 16,
    },
    KeyedReport {
        id: "report-NLA8MHchjPXwUepK",
        published_versions: 4,
    },
    KeyedReport {
        id: "report-NLRDCoa1e9TWSmU0",
        published_versions: 16,
    },
    KeyedReport {
        id: "report-OFftmmcKOnaBCVxb",
        published_versions: 3,
    },
    KeyedReport {
        id: "report-PNCmhRXJDTe5l0na",
        published_versions: 1,
    },
    KeyedReport {
        id: "report-Qkuzy9w83mWdvBdQ",
        published_versions: 2,
    },
    KeyedReport {
        id: "report-Rc5aqCV2uF6KMfiX",
        published_versions: 2,
    },
    KeyedReport {
        id: "report-RnPJYy3ZfXeCO9tx",
        published_versions: 5,
    },
    KeyedReport {
        id: "report-S7DWZKRNsZRr2XhM",
        published_versions: 5,
    },
    KeyedReport {
        id: "report-Uwv3bgJchwOtKyff",
        published_versions: 6,
    },
    KeyedReport {
        id: "report-YqH0I3h2duVCCe5N",
        published_versions: 3,
    },
    KeyedReport {
        id: "report-a0ZbPJTGOMtrezay",
        published_versions: 16,
    },
    KeyedReport {
        id: "report-dOnbHSbqi1Wpco4F",
        published_versions: 3,
    },
    KeyedReport {
        id: "report-dnvDmaVUXFt5N4ZJ",
        published_versions: 20,
    },
    KeyedReport {
        id: "report-dtu65Skvph7SOGMV",
        published_versions: 15,
    },
    KeyedReport {
        id: "report-e6IIVwXArAieqo1R",
        published_versions: 4,
    },
    KeyedReport {
        id: "report-f5YazP77z5C7Urto",
        published_versions: 1,
    },
    KeyedReport {
        id: "report-fKrDN0SZZokcr6rx",
        published_versions: 32,
    },
    KeyedReport {
        id: "report-ig8j78ju8n2l2d3o",
        published_versions: 16,
    },
    KeyedReport {
        id: "report-n0igy4PijhPKnsIF",
        published_versions: 22,
    },
    KeyedReport {
        id: "report-nxC25NXo3fOkPSG3",
        published_versions: 1,
    },
    KeyedReport {
        id: "report-oCvIwaMbY3AkM3rz",
        published_versions: 1,
    },
    KeyedReport {
        id: "report-oSb1cpkvkB2w1GDc",
        published_versions: 1,
    },
    KeyedReport {
        id: "report-pMuIoxgVQUTXLcGa",
        published_versions: 31,
    },
    KeyedReport {
        id: "report-tM4OILzSqSvXmk06",
        published_versions: 3,
    },
    KeyedReport {
        id: "report-toXMAUq5hU4Vur08",
        published_versions: 14,
    },
    KeyedReport {
        id: "report-vgfbgyx4XYCEhanh",
        published_versions: 15,
    },
    KeyedReport {
        id: "report-xyc0nJFcDsfKvSV7",
        published_versions: 9,
    },
    KeyedReport {
        id: "report-yAXlZy0I5WGmD1TV",
        published_versions: 1,
    },
];

/// The series this class reports: the catalog's own label, not a publication series read off
/// a record. Every row of the class carries it, which is what makes them one class — and what
/// lets the description below be one text for the class rather than one per row.
const KEYED_SERIES: &str = "AWS Artifact";

/// What a row of this class SAYS about its document: that the report is published under the
/// id the entry names, and that the publisher's own text for it is not reproduced.
///
/// One text for the whole class, the way the accessibility-conformance class publishes one
/// text about the template it reports on. It describes the entry rather than restating the
/// row's title, series or category, and satisfies `LongStringAttribute`'s
/// `@length(min: 1, max: 2048)` and `@pattern ^[^<>]*$`
/// (`smithy_query(query="shape",shape="LongStringAttribute")`).
const KEYED_DESCRIPTION: &str =
    "This report is published in the AWS Artifact catalog under the report id this entry \
     names, at the versions the catalog holds for it. The title and the description AWS \
     publishes for the document itself are not reproduced here: the published record this \
     catalog reads its inventory from names the report and the versions it publishes \
     without disclosing that text.";

/// The calendar month the NEWEST published version of every row of this class covers.
///
/// STATED BY THE CATALOG: a recorded key says how many versions a report publishes and
/// nothing about when any of them was published, so the run is laid out backwards from one
/// anchor — November 2025, the most recent month this catalog records a publication in
/// ([`super::accessibility_reports`]'s latest batch) — one version per month, so the
/// boundaries a row reports are month-aligned instants and a row publishing dozens of
/// versions spans a publication history rather than decades of them.
const ANCHOR_YEAR: i32 = 2025;
/// See [`ANCHOR_YEAR`].
const ANCHOR_MONTH: u32 = 11;

/// Every row of this class, materialised into the record the store holds.
///
/// Built through [`super::materialise`], the one materialisation of a catalog row, so these
/// rows carry their members exactly the way the classes beside them do.
pub(super) fn keyed_catalog() -> Vec<Report> {
    KEYED.iter().map(keyed_row).collect()
}

/// One recorded key as the catalog holds it.
fn keyed_row(key: &KeyedReport) -> Report {
    let name = keyed_name(key.id);
    let document_object = format!("AWS-Artifact-Report-{}.pdf", key.id);
    let term_object = format!("AWS-Artifact-Report-{}-Term.txt", key.id);
    let versions = published_versions(key);

    super::materialise(&SeedReport {
        id: key.id,
        // STATED BY THE CATALOG: the title names the report the key identifies. The
        // published title is not disclosed, and a title belongs to ONE document, so naming
        // the id is what this row can say without claiming that AWS publishes the document
        // under some other name.
        name: &name,
        description: KEYED_DESCRIPTION,
        series: KEYED_SERIES,
        // STATED BY THE CATALOG: the category most of the published catalog carries.
        category: CERTIFICATIONS_CATEGORY,
        // STATED BY THE CATALOG: the acceptance class most of the published catalog carries
        // — the document is reported as one no click-through acceptance is asked for. It
        // gates nothing either way: `GetReport` requires the receipt of an acceptance of
        // every published report whatever this says
        // ([`super::ComAmazonawsArtifactArtifactState::download_authorised`]).
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: &document_object,
        term_object: &term_object,
        // STATED BY THE CATALOG: no period text is disclosed for these keys, so the width is
        // the second resolution most of the catalog carries.
        period_fraction: FractionalSeconds::Canonical,
        versions: &versions,
    })
}

/// The title a row of this class carries — see the `name` member in [`keyed_row`].
fn keyed_name(id: &str) -> String {
    format!("AWS Artifact report {id}")
}

/// Every version the recorded key reports, ascending: version 1 up to the one the key names,
/// each covering one month of the run that ends at the anchor month.
fn published_versions(key: &KeyedReport) -> Vec<SeedVersion> {
    (1..=key.published_versions)
        .map(|version| {
            // The newest version covers the anchor month and each earlier one the month
            // before it, so a row's run ends where the catalog's record of publication does.
            let (period_start, period_end) = month_window(key.published_versions - version);
            SeedVersion {
                version: i64::from(version),
                period_start,
                period_end,
                // A document re-published every month is published at the start of the month
                // it covers, so the publication instant opens that version's window.
                published_at: period_start,
                // The n-th document published for the report, which is what the
                // optimistic-locking member reports.
                sequence_number: i64::from(version),
            }
        })
        .collect()
}

/// The month `months_back` months before the anchor month, as the seconds since the Unix
/// epoch its boundaries fall on.
///
/// Calendar arithmetic through `chrono`: months are of different lengths, so the boundaries
/// are computed by a calendar rather than by counting days.
fn month_window(months_back: u32) -> (u64, u64) {
    let anchor = Utc
        .with_ymd_and_hms(ANCHOR_YEAR, ANCHOR_MONTH, 1, 0, 0, 0)
        .single()
        .expect("the anchor month is a constant of this module and opens at one instant");
    let start = anchor
        .checked_sub_months(Months::new(months_back))
        .expect("the longest run a recorded key reports stays within the calendar");
    let end = start
        .checked_add_months(Months::new(1))
        .expect("the month after a month of that run stays within the calendar");
    (epoch_seconds(start), epoch_seconds(end))
}

/// `instant` as the seconds since the Unix epoch the stored record holds.
fn epoch_seconds(instant: DateTime<Utc>) -> u64 {
    u64::try_from(instant.timestamp())
        .expect("every month of the run is after the Unix epoch")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a recorded key names a report that EXISTS at that many published versions, so
    /// the row seeded for it holds version 1 up to the version the key names, ascending,
    /// each covering a month-aligned window that opens before it closes.
    #[test]
    fn a_keyed_row_holds_every_version_from_the_first_to_the_one_its_key_names() {
        for key in KEYED {
            let case = key.id;
            let versions = published_versions(key);
            let numbers: Vec<i64> = versions.iter().map(|version| version.version).collect();
            let expected: Vec<i64> = (1..=i64::from(key.published_versions)).collect();
            assert_eq!(
                numbers, expected,
                "case {case:?}: the recorded key reports {} published versions, got \
                 {numbers:?}",
                key.published_versions
            );
            for version in &versions {
                assert!(
                    version.period_start < version.period_end,
                    "case {case:?} v{}: a reporting period opens before it closes, got {} to {}",
                    version.version,
                    version.period_start,
                    version.period_end
                );
            }
            for pair in versions.windows(2) {
                assert!(
                    pair[0].period_start < pair[1].period_start,
                    "case {case:?}: a later version covers a later month, got {} then {}",
                    pair[0].period_start,
                    pair[1].period_start
                );
            }
        }
    }

    /// RULE: the title of a catalog entry names ONE report, so no two rows of this class can
    /// carry the same one — and neither can a row restate its own description, series or
    /// category in it.
    #[test]
    fn every_keyed_row_is_titled_for_its_own_report() {
        let mut titles: BTreeSet<String> = BTreeSet::new();
        for key in KEYED {
            let title = keyed_name(key.id);
            assert!(
                title.contains(key.id),
                "case {:?}: the title names the report the key identifies, got {title:?}",
                key.id
            );
            assert!(
                titles.insert(title.clone()),
                "case {:?}: a title names one report, got {title:?} twice",
                key.id
            );
            assert!(
                title != KEYED_DESCRIPTION && title != KEYED_SERIES,
                "case {:?}: a title is not the class's description or series, got {title:?}",
                key.id
            );
        }
    }
}
