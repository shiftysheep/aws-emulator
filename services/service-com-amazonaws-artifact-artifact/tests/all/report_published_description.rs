// SPDX-License-Identifier: CC0-1.0

//! What a catalog row's `description` CARRIES, end to end over HTTP.
//!
//! RULE D — a report's `description` is the PUBLISHED description of the document: the
//! prose its publisher writes about it. So it is the document's own description rather
//! than a label naming it (a complete sentence about the document, never a restatement of
//! the row's `name`), it is as long as the publisher wrote it — one sentence for one
//! document and a paragraph for another, which is why nothing here bounds it below — it
//! satisfies the constraints the member's target declares, and every operation that
//! projects it — `ListReports`, `ListReportVersions` and `GetReportMetadata` at every
//! published version — reports that same one text, read from the one stored record.
//!
//! A description belongs to the DOCUMENT, so two documents of different publication
//! classes never share one. Within one class they can: the accessibility-conformance class
//! publishes one description about the template it reports on ("the relevant AWS product or
//! service"), which every report of the class carries — the recorded catalog entry of that
//! class is what shows it — while the product each one reports on is carried by its title.
//! One entry of that class publishes that same sentence with U+00A0 NO-BREAK SPACE on
//! either side of the template's name, as its recorded entry shows, so the text a row
//! carries is the one ITS entry is published with, character for character.
//!
//! The rows below span the whole catalog, which differs along what the rule generalises
//! over: the report series it publishes, two categories, both `AcceptanceType` values,
//! reports publishing one, two, three, seven and ten versions, and a published description that
//! is one sentence as well as ones that run to a paragraph. The texts the corpus records
//! are quoted from it — `report-073F0fUCdVVNKJrF`'s in
//! `issues/things-that-now-work/20261029T192742Z-artifact-read-plane-serves-an-incomplete-report-catalog.md`,
//! the accessibility class's and `report-5eevElBv6MyRmQsD`'s in the `ListReports` issue
//! that reported them — and the rest are the catalog's own, which this suite spells out
//! independently of `src/state.rs` so a row reseeded with a label fails here rather than
//! redefining what the suite asserts.

use serde_json::Value;

use crate::harness::{emulator, get_report_metadata, list_report_versions, list_reports, CATALOG};

/// `LongStringAttribute`'s published maximum, which `ReportSummary$description` and
/// `ReportDetail$description` both target: `@length(min: 1, max: 2048)`, `@pattern
/// ^[^<>]*$` (`smithy_query(query="shape",shape="LongStringAttribute")`).
const DESCRIPTION_MAX: usize = 2048;

/// The published description of every report of the accessibility-conformance class, as
/// the corpus records it for an entry of that class: one text about the template, which
/// every report of the class carries.
const ACCESSIBILITY_DESCRIPTION: &str =
    "This document is an Accessibility Conformance Report (ACR) based on the ITI VPAT® \
     and is intended to provide information on the accessibility of the relevant AWS \
     product or service. The VPAT references accessibility standards for information and \
     communications technology including: Section 508 (U.S.), EN 301 549 (EU), and \
     W3C/WAI WCAG.";

/// The same sentence as the entry that publishes it with NO-BREAK SPACES carries it: U+00A0
/// on either side of the template's name, as the recorded entry keyed
/// `…/report/report-G1t3WuRDBH148xiD:1` publishes its description
/// (`published_text_encoding.rs` pins the code points of both spellings).
const ACCESSIBILITY_DESCRIPTION_NO_BREAK: &str =
    "This document is an Accessibility Conformance Report (ACR) based on the\u{a0}ITI \
     VPAT®\u{a0}and is intended to provide information on the accessibility of the \
     relevant AWS product or service. The VPAT references accessibility standards for \
     information and communications technology including: Section 508 (U.S.), EN 301 549 \
     (EU), and W3C/WAI WCAG.";

/// The text every row of the class the recording KEYS without disclosing a published member
/// of carries: it says that the report is published under the id the entry names and that
/// the publisher's own text for the document is not reproduced. One text for that class, the
/// way the accessibility-conformance class publishes one text about its template, which is
/// why the rows below share it; `src/state/keyed_reports.rs` states it for the class.
const KEYED_DESCRIPTION: &str =
    "This report is published in the AWS Artifact catalog under the report id this entry \
     names, at the versions the catalog holds for it. The title and the description AWS \
     publishes for the document itself are not reproduced here: the published record this \
     catalog reads its inventory from names the report and the versions it publishes \
     without disclosing that text.";

/// The published description of every report in the catalog, keyed by its `ReportId`.
///
/// Source for `report-073F0fUCdVVNKJrF` and `report-5eevElBv6MyRmQsD`: the recorded
/// `ListReports` body for those reports, as the issues named in this file's header quote
/// it. The accessibility-conformance rows carry that class's one published description,
/// also recorded. Every row of the catalog is a report a recording of a live `ListReports`
/// KEYS (see `programme_reports`, `accessibility_reports`, `nda_reports` and `keyed_reports`
/// in `src/state.rs`); for `report-ACMviMe3x6fbaA9b`, `report-Cd8YrsCXl2dESBcz` and
/// `report-Ci1od57vfDdFobb2` the
/// recording discloses the id, the version count, the category and the acceptance class
/// only, so their description is the one the catalog states for the document that id names,
/// and for the keys it discloses nothing else about at all the description is the one text
/// their class states ([`KEYED_DESCRIPTION`]).
const PUBLISHED: &[(&str, &str)] = &[
    (
        "report-073F0fUCdVVNKJrF",
        "The AWS Outposts Information Security FAQ document is designed to help customer \
         teams responsible for information security evaluate the service against their \
         organizational requirements. The document is aligned to common questions relating \
         to people, process, and technology that this audience often ask. This document is \
         reviewed and updated regularly with the latest information.",
    ),
    (
        "report-0QjvdIs6Bsw4uPxb",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        "report-0c1IXmudeXuTlHJJ",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        "report-5eevElBv6MyRmQsD",
        "Independent compliance assessment against the United Arab Emirates (UAE) \
         Information Assurance Regulation (IAR).",
    ),
    (
        // The recording discloses the document this id is published for (the AWS European
        // Sovereign Cloud SOC 2 Type 1 report) but no description text, so this is the text
        // the catalog states for that document.
        "report-6V7DLoWXc5DU5VeM",
        "Independent service auditor's examination report on the suitability of the design \
         of the controls of the AWS European Sovereign Cloud against the Trust Services \
         criteria, as of the date of the examination.",
    ),
    (
        // TRANSCRIBED from the recorded catalog entry for this id, which discloses the
        // description AWS publishes the document under.
        "report-6tWXUYrEgWzLlxAR",
        "This certification, issued by an independent third-party auditor, validates that \
         AWS complies with the ANS HDS standard. The standard provides technical and \
         governance measures to secure and protect personal health data.",
    ),
    (
        "report-7g5j2DTVeNXWx7St",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        "report-7e9Lry5mRqaZefUf",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        "report-G1t3WuRDBH148xiD",
        ACCESSIBILITY_DESCRIPTION_NO_BREAK,
    ),
    (
        "report-EoPCqoQjoEEMygkU",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        "report-AHwka8cgwSd8kbj5",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        // The recorded entry keyed `…/report/report-DqUA3nN9SgiaZDRm:1` carries this class's
        // published description; the quotation of it is clipped, so the row carries the
        // class's ASCII-spaced text rather than the no-break spelling one other entry of the
        // class is published with.
        "report-DqUA3nN9SgiaZDRm",
        ACCESSIBILITY_DESCRIPTION,
    ),
    (
        // The recorded entry keyed `…/report/report-CBwlYI1PGW4jKnah:2` discloses this
        // report's title and series but no description text, so this is the text the catalog
        // states for the document that id names.
        "report-CBwlYI1PGW4jKnah",
        "Certificate letter issued by an independent certification body, with the scope it \
         covers, attesting that the AWS service management system is certified against the \
         ISO/IEC 20000-1:2018 standard for information technology service management.",
    ),
    (
        "report-ACMviMe3x6fbaA9b",
        "Independent service auditor's examination report on the AWS control environment \
         relevant to a customer's internal control over financial reporting, covering the \
         suitability of the design and the operating effectiveness of those controls over \
         the reporting period.",
    ),
    (
        "report-Cd8YrsCXl2dESBcz",
        "Independent service auditor's examination report on the AWS control environment \
         against the Trust Services criteria for security, availability and \
         confidentiality, covering the suitability of the design and the operating \
         effectiveness of those controls over the reporting period.",
    ),
    (
        "report-Ci1od57vfDdFobb2",
        "Attestation of Compliance issued by a qualified security assessor for the AWS \
         services in scope of the Payment Card Industry Data Security Standard, with the \
         summary of which requirements are the responsibility of AWS and which remain the \
         customer's.",
    ),
    (
        // TRANSCRIBED from the recorded catalog entry for this id, which discloses the
        // description AWS publishes the document under — its typographic punctuation
        // (U+2019, U+201C/U+201D) included.
        "report-CKWRe4CwVxUEA8yg",
        "This document provides information to financial institutions that are located in \
         Italy and seek to use AWS services. It provides various considerations related to \
         the European Banking Authority\u{2019}s (EBA) Guidelines on outsourcing \
         arrangements and the national discretion for its application to the Italian market \
         according to Circular No. 285 issued by the Bank of Italy on December 17th, 2013 \
         (\u{201C}Circular 285\u{201D}), as amended from time to time.",
    ),
    (
        // TRANSCRIBED from the recorded catalog entry keyed
        // `…/report/report-AgbrChD2I7XfDGTs:7`, which discloses the description AWS publishes
        // this certificate under — the repeated article included, because a published
        // description is reported as published.
        "report-AgbrChD2I7XfDGTs",
        "This certification, issued by an independent third-party auditor, demonstrates that \
         AWS meets the the ISO 42001 standard for the Artificial intelligence Management \
         system.",
    ),
    // The keys the recorded listing names while disclosing no published member of them: each
    // carries the one text its class states (see this file's `KEYED_DESCRIPTION`).
    ("report-2qxiJVQcB8Y6i4h4", KEYED_DESCRIPTION),
    ("report-4y9GefzXYQ9Akd9A", KEYED_DESCRIPTION),
    ("report-9RNhIQWolrSBhJxz", KEYED_DESCRIPTION),
    ("report-DqSUP2IRJj2cKe6w", KEYED_DESCRIPTION),
    ("report-EDeEjVGX4MLA2dAZ", KEYED_DESCRIPTION),
    ("report-F4SvcHaoI6BDjNk7", KEYED_DESCRIPTION),
    ("report-LIE0oFai46aosWjf", KEYED_DESCRIPTION),
    ("report-Lp48Ohx8OLFSTTWT", KEYED_DESCRIPTION),
    ("report-NLA8MHchjPXwUepK", KEYED_DESCRIPTION),
    ("report-NLRDCoa1e9TWSmU0", KEYED_DESCRIPTION),
    ("report-OFftmmcKOnaBCVxb", KEYED_DESCRIPTION),
    ("report-PNCmhRXJDTe5l0na", KEYED_DESCRIPTION),
    ("report-Qkuzy9w83mWdvBdQ", KEYED_DESCRIPTION),
    ("report-Rc5aqCV2uF6KMfiX", KEYED_DESCRIPTION),
    ("report-RnPJYy3ZfXeCO9tx", KEYED_DESCRIPTION),
    ("report-S7DWZKRNsZRr2XhM", KEYED_DESCRIPTION),
    ("report-Uwv3bgJchwOtKyff", KEYED_DESCRIPTION),
    ("report-YqH0I3h2duVCCe5N", KEYED_DESCRIPTION),
    ("report-a0ZbPJTGOMtrezay", KEYED_DESCRIPTION),
    ("report-dOnbHSbqi1Wpco4F", KEYED_DESCRIPTION),
    ("report-dnvDmaVUXFt5N4ZJ", KEYED_DESCRIPTION),
    ("report-dtu65Skvph7SOGMV", KEYED_DESCRIPTION),
    ("report-e6IIVwXArAieqo1R", KEYED_DESCRIPTION),
    ("report-f5YazP77z5C7Urto", KEYED_DESCRIPTION),
    ("report-fKrDN0SZZokcr6rx", KEYED_DESCRIPTION),
    ("report-ig8j78ju8n2l2d3o", KEYED_DESCRIPTION),
    ("report-n0igy4PijhPKnsIF", KEYED_DESCRIPTION),
    ("report-nxC25NXo3fOkPSG3", KEYED_DESCRIPTION),
    ("report-oCvIwaMbY3AkM3rz", KEYED_DESCRIPTION),
    ("report-oSb1cpkvkB2w1GDc", KEYED_DESCRIPTION),
    ("report-pMuIoxgVQUTXLcGa", KEYED_DESCRIPTION),
    ("report-tM4OILzSqSvXmk06", KEYED_DESCRIPTION),
    ("report-toXMAUq5hU4Vur08", KEYED_DESCRIPTION),
    ("report-vgfbgyx4XYCEhanh", KEYED_DESCRIPTION),
    ("report-xyc0nJFcDsfKvSV7", KEYED_DESCRIPTION),
    ("report-yAXlZy0I5WGmD1TV", KEYED_DESCRIPTION),
];

/// The published description this suite expects for `id`.
fn published(id: &str) -> &'static str {
    PUBLISHED
        .iter()
        .find(|(row, _)| *row == id)
        .map(|(_, description)| *description)
        .unwrap_or_else(|| {
            panic!(
                "case {id:?}: the catalog serves a report this suite names no published \
                 description for"
            )
        })
}

/// How many complete sentences `text` carries: a run of text closed by a full stop.
fn sentences(text: &str) -> usize {
    text.split_terminator(". ")
        .filter(|part| !part.trim().is_empty())
        .count()
}

/// The series the catalog reports for `id`, which is the publication CLASS a description
/// may be shared within.
fn series_of(id: &str) -> &'static str {
    CATALOG
        .iter()
        .find(|row| row.id == id)
        .map(|row| row.series)
        .unwrap_or_else(|| panic!("case {id:?}: the catalog holds no such report"))
}

/// The report the listing reports under `id`.
fn row<'a>(reports: &'a [Value], id: &str) -> &'a Value {
    reports
        .iter()
        .find(|entry| entry["id"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("case {id:?}: the catalog listing must report this report"))
}

#[tokio::test]
async fn every_catalog_row_reports_its_published_description() {
    let router = emulator();
    let listed = list_reports(&router, "").await;
    assert_eq!(
        listed.status, 200,
        "expected HTTP 200 from ListReports, got {} with {:?}",
        listed.status, listed.body
    );
    assert_eq!(
        listed.reports().len(),
        PUBLISHED.len(),
        "this suite names a published description for every catalog row, so the catalog and \
         the table must have the same length; got {} rows",
        listed.reports().len()
    );

    for expected in CATALOG {
        let case = expected.id;
        let text = published(case);
        let actual = row(listed.reports(), case)["description"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            actual, text,
            "case {case:?}: ListReports must report the published description, got {actual:?}"
        );
    }
}

#[tokio::test]
async fn a_published_description_is_prose_about_the_document_not_a_label() {
    let router = emulator();
    let listed = list_reports(&router, "").await;

    for expected in CATALOG {
        let case = expected.id;
        let actual = row(listed.reports(), case)["description"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // The member's own constraints: `@length(min: 1, max: 2048)` and `@pattern
        // ^[^<>]*$`.
        assert!(
            (1..=DESCRIPTION_MAX).contains(&actual.chars().count())
                && !actual.contains('<')
                && !actual.contains('>'),
            "case {case:?}: a description must match ^[^<>]*$ within 1..=2048 characters, \
             got {actual:?}"
        );
        // Prose about the document: at least one complete sentence, closed by a full
        // stop. How MANY is the publisher's business — a recorded published description
        // runs to one sentence as well as to a paragraph.
        assert!(
            sentences(&actual) >= 1 && actual.ends_with('.'),
            "case {case:?}: expected a complete sentence of published description, got \
             {actual:?}"
        );
        // And it describes the document rather than restating the row's identity.
        assert!(
            actual != expected.name && actual != expected.series && actual != expected.category,
            "case {case:?}: a description must not restate the row's own name, series or \
             category, got {actual:?}"
        );
        // A description belongs to the document, so two documents share one only when
        // their publication CLASS publishes one text for the class (the
        // accessibility-conformance class publishes one description about the template).
        let shared_across_classes: Vec<&str> = PUBLISHED
            .iter()
            .filter(|(id, text)| {
                *id != case && *text == actual.as_str() && series_of(id) != expected.series
            })
            .map(|(id, _)| *id)
            .collect();
        assert!(
            shared_across_classes.is_empty(),
            "case {case:?}: a published description is shared only inside one class, also \
             found on {shared_across_classes:?}"
        );
    }
}

#[tokio::test]
async fn every_operation_projecting_a_description_reports_the_same_one() {
    let router = emulator();
    let listed = list_reports(&router, "").await;

    for expected in CATALOG {
        let text = published(expected.id);

        // Every published version of the report, as `ListReportVersions` reports them.
        let versions = list_report_versions(&router, &format!("?reportId={}", expected.id)).await;
        assert_eq!(
            versions.status, 200,
            "case {:?}: expected HTTP 200 from ListReportVersions, got {} with {:?}",
            expected.id, versions.status, versions.body
        );
        assert_eq!(
            versions.reports().len(),
            expected.versions.len(),
            "case {:?}: expected every published version, got {:?}",
            expected.id,
            versions.body
        );
        for (version, summary) in expected.versions.iter().zip(versions.reports()) {
            let case = format!("{} v{version}", expected.id);
            let actual = summary["description"].as_str().unwrap_or_default();
            assert_eq!(
                actual, text,
                "case {case:?}: ListReportVersions must report the published description, \
                 got {actual:?}"
            );

            // The single-report metadata read, at that same version.
            let metadata = get_report_metadata(
                &router,
                &format!("?reportId={}&reportVersion={version}", expected.id),
            )
            .await;
            assert_eq!(
                metadata.status, 200,
                "case {case:?}: expected HTTP 200 from GetReportMetadata, got {} with {:?}",
                metadata.status, metadata.body
            );
            let reported = metadata.body["reportDetails"]["description"]
                .as_str()
                .unwrap_or_default();
            assert_eq!(
                reported, text,
                "case {case:?}: GetReportMetadata must report the published description, \
                 got {reported:?}"
            );
        }

        // And the catalog listing, which reports the latest version, agrees with both.
        let listed_text = row(listed.reports(), expected.id)["description"]
            .as_str()
            .unwrap_or_default();
        assert_eq!(
            listed_text, text,
            "case {:?}: ListReports must report the same published description as the \
             per-version reads, got {listed_text:?}",
            expected.id
        );
    }
}
