// SPDX-License-Identifier: CC0-1.0

//! The compliance-programme class of the published report catalog: one row per compliance
//! programme AWS publishes a document for — an assessment, an FAQ, a certificate.
//!
//! This class lives in its own file beside [`super::accessibility_reports`] for the same
//! reason that one does: the two are shaped differently, a programme publishing one document
//! of its own while the accessibility-conformance class publishes one per evaluated product.
//! Neither file is keyed on the ACCEPTANCE its rows carry: that member is published with the
//! document, so each row below carries the value the record for its own key fixes — most of
//! them `AcceptanceType$PASSTHROUGH`, published for everyone, and the certification whose
//! recorded entry reports the other value carrying `EXPLICIT` instead. The row whose
//! recorded entry discloses that click-through value outright is seeded in
//! [`super::nda_reports`].
//!
//! # What may be in the catalog
//!
//! AWS Artifact has no `CreateReport`, so no caller brings a report into being and nothing
//! in a request decides what the catalog holds: every entry is a document AWS itself
//! publishes, under the `ReportId` AWS assigned it. What ADMITS a row is therefore a
//! recording of the live listing KEYING an entry by that id: a key
//! `arn:aws:artifact:<region>::report/<reportId>:<version>` is the publisher's own statement
//! that a report exists under that id, at that many published versions. An id that merely
//! satisfies `ReportId`'s `^report-[a-zA-Z0-9]{16}$` is no such statement, and a row keyed by
//! one is a report AWS does not publish: a client that lists the catalog and then names it to
//! `GetReportMetadata`, `GetTermForReport` or `GetReport` is handed a document the service
//! this emulates has never served.
//!
//! # What a member carries
//!
//! Membership is one thing and a MEMBER's value is another, so provenance is stated PER
//! MEMBER, on the row that carries it:
//!
//! * TRANSCRIBED — a record discloses the publisher's own value for the member, so that value
//!   is reproduced, character for character. A record discloses it in two ways: by carrying
//!   it, and by reporting the value this catalog served as disagreeing with it, which for a
//!   member whose target is an enum of exactly two values fixes the published one as the
//!   other value (`smithy_query(query="shape",shape="AcceptanceType")`) — and, the other way
//!   round, by reporting no divergence on a member that already agrees.
//! * INFERRED — no record has disclosed the member. The row then states what the class
//!   publishes — the kind of document, the reporting cycle it runs on — and MARKS the member
//!   inferred, so nothing here presents it as published text: a title written about a
//!   programme is NOT the title AWS publishes, which is why it is labelled rather than
//!   presented as one, and a later reading of the published record rewrites it. A member
//!   guessed until a recorded body matched would be a value no publisher published either, so
//!   nothing is guessed.
//!
//! A sentence written about the document in place of a DISCLOSED one would be prose the
//! publisher never published, and a client that shows it to an auditor shows text AWS never
//! wrote — so a disclosed member is never paraphrased, and an inferred one never claims to be
//! disclosed.
//!
//! Which reports this class holds is not something the model states (it fixes the shape of an
//! entry, never the catalog's content), so the rows below are the ones a recording of a live
//! `ListReports` keys for this class AND discloses a published member of:
//! `report-073F0fUCdVVNKJrF`,
//! `report-5eevElBv6MyRmQsD`, `report-6tWXUYrEgWzLlxAR`, `report-ACMviMe3x6fbaA9b`,
//! `report-AgbrChD2I7XfDGTs`, `report-CBwlYI1PGW4jKnah`,
//! `report-CKWRe4CwVxUEA8yg`, `report-Cd8YrsCXl2dESBcz` and `report-Ci1od57vfDdFobb2` — with
//! `report-ACMviMe3x6fbaA9b`, `report-Cd8YrsCXl2dESBcz` and `report-Ci1od57vfDdFobb2`
//! carrying an identity that is INFERRED throughout, as their row comments state, and
//! an acceptance class and category their record fixes. The class grows as a recording keys a
//! further entry rather than being written out once. The reports of the
//! accessibility-conformance class the same recording keys are seeded in
//! [`super::accessibility_reports`], the class that recording reports them in, the row
//! whose entry discloses the click-through acceptance outright is seeded in
//! [`super::nda_reports`], and the keys that recording names while disclosing NO published
//! member of are seeded in [`super::keyed_reports`].
//!
//! MEMBERSHIP is settled by the key alone, and is a separate question from what a member
//! carries: a report the record keys is in the inventory whether or not the same record shows
//! the publisher's prose for it, because the key is the publisher's own statement that the
//! document exists. What is NOT known is marked on the member that carries it —
//! throughout this file's rows, and for a whole row in [`super::keyed_reports`] — rather than
//! settled by dropping the report, which would make the enumeration answer 200 for a catalog
//! it knows is short.
//!
//! The catalog is therefore smaller than AWS's own, and that is the point: what it holds is
//! reports the publisher's own record keys and nothing else, so every entry `ListReports`
//! enumerates resolves to a report that really is published, and an id outside it is refused
//! rather than answered with an invented document.

use super::*;

/// The width a row states its published reporting period at; see
/// [`super::Report::period_fraction`].
use ::service_common::date_time_json::FractionalSeconds;

/// The compliance-programme rows of the catalog this emulator serves.
///
/// Each report publishes its OWN term document, so a term grant minted for one report
/// covers every version of that report and no other report here. (Nothing in the rule
/// requires that: were two reports to share a term document, one acceptance would cover
/// both, which is what makes the grant a receipt for the TERM.)
///
/// The rows differ along what the report surface generalises over: the series and category
/// a report is published under, the publication cycle its periods run on (the annual
/// November one, the mid-year one a guide applies from, and the anniversary one a
/// certification is granted on), and how many versions it
/// publishes (one, two, three, seven and ten) — a
/// published title carries punctuation that `ShortStringAttribute`'s `@pattern` (a bound on
/// what a REQUEST may send) does not admit, and a response reports the title as published.
pub(super) const SEED: &[SeedReport<'static>] = &[
    SeedReport {
        id: "report-073F0fUCdVVNKJrF",
        name: "AWS Outposts Rack Information Security FAQ",
        description: "The AWS Outposts Information Security FAQ document is designed to help \
                      customer teams responsible for information security evaluate the \
                      service against their organizational requirements. The document is \
                      aligned to common questions relating to people, process, and \
                      technology that this audience often ask. This document is reviewed \
                      and updated regularly with the latest information.",
        series: "AWS Services",
        category: "Alignment Documents",
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: "AWS-Outposts-Rack-Information-Security-FAQ.pdf",
        term_object: "AWS-Outposts-Rack-Information-Security-FAQ-Term.txt",
        // INFERRED, not transcribed: the corpus discloses this id's entry but not its period
        // text, and a boundary of this row has been served at both widths without matching, so
        // the recorded period of this row is an instant this catalog does not hold. Second
        // resolution is what the rest of this class carries; a later reading of the published
        // record decides it.
        period_fraction: FractionalSeconds::Canonical,
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2022NOV,
                period_end: T2023OCT31,
                published_at: T2022NOV,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2023NOV,
                sequence_number: 2,
            },
            SeedVersion {
                version: 3,
                period_start: T2024NOV,
                period_end: T2025OCT31,
                published_at: T2024NOV,
                sequence_number: 3,
            },
        ],
    },
    SeedReport {
        id: "report-5eevElBv6MyRmQsD",
        // The title AWS publishes this assessment under, as the recorded catalog entry for
        // this id carries it: the jurisdiction, the regulation assessed against and the
        // kind of document, spelled in full. A published title is reported as published —
        // an abbreviation of it names a document the publisher does not publish.
        name: "United Arab Emirates (UAE) Information Assurance Regulation (IAR) \
               Compliance Assessment Report",
        // The description AWS publishes for this document, as the corpus records it: one
        // sentence naming the assessment and the regulation it was made against. A
        // published description is as long as its publisher wrote it, so nothing here pads
        // it out.
        description: "Independent compliance assessment against the United Arab Emirates \
                      (UAE) Information Assurance Regulation (IAR).",
        series: "UAE TDRA IAR",
        category: CERTIFICATIONS_CATEGORY,
        // `PASSTHROUGH`, as the recorded catalog entry for this report carries it: no
        // click-through acceptance of its term is required of a downloader.
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: "UAE-TDRA-IAR.pdf",
        term_object: "UAE-TDRA-IAR-Term.txt",
        // Published at SECOND resolution, as the recorded entry for this id reports its
        // period (`2024-11-01T00:00:00Z` / `2025-10-31T00:00:00Z`, no fractional group).
        period_fraction: FractionalSeconds::Canonical,
        // This assessment is published on the ANNUAL November cycle: a version covers 1
        // November to 31 October of the following year, which is the window the recorded
        // catalog entry carries for the version it reports, and its earlier versions carry
        // the preceding years' windows of the same cycle. An assessment report is published
        // once the period it reports on has elapsed, so a version's `published_at` closes
        // its window.
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2018NOV,
                period_end: T2019OCT31,
                published_at: T2019OCT31,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2019NOV,
                period_end: T2020OCT31,
                published_at: T2020OCT31,
                sequence_number: 2,
            },
            SeedVersion {
                version: 3,
                period_start: T2020NOV,
                period_end: T2021OCT31,
                published_at: T2021OCT31,
                sequence_number: 3,
            },
            SeedVersion {
                version: 4,
                period_start: T2021NOV,
                period_end: T2022OCT31,
                published_at: T2022OCT31,
                sequence_number: 4,
            },
            SeedVersion {
                version: 5,
                period_start: T2022NOV,
                period_end: T2023OCT31,
                published_at: T2023OCT31,
                sequence_number: 5,
            },
            SeedVersion {
                version: 6,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2024OCT31,
                sequence_number: 6,
            },
            SeedVersion {
                version: 7,
                period_start: T2024NOV,
                period_end: T2025OCT31,
                published_at: T2025OCT31,
                sequence_number: 7,
            },
        ],
    },
    SeedReport {
        // Id, title, series, category, acceptance type, published description and published
        // version count TRANSCRIBED from the recorded catalog entries keyed
        // `arn:aws:artifact:us-east-1::report/report-6tWXUYrEgWzLlxAR:9` and, in the later
        // recording of the same listing, `…:10`, which disclose this report's published
        // identity: the title below, `series` "Healthcare", `category` "Alignment
        // Documents", the description below, `periodStart`
        // `2026-04-21T00:00:00Z` for the ninth version and a TENTH published version, which
        // is the one a listing now reports.
        id: "report-6tWXUYrEgWzLlxAR",
        // The title AWS publishes this certification document under, spelled as published:
        // the certification and the language the document is published in.
        name: "HDS Certification in English",
        // TRANSCRIBED from the recorded catalog entry for this id, which discloses the
        // description AWS publishes the document under: who issued the certification, what
        // it validates, and what the standard it certifies against provides. A published
        // description is reported AS PUBLISHED — a sentence written about the document in
        // its place is prose its publisher never wrote.
        description: "This certification, issued by an independent third-party auditor, \
                      validates that AWS complies with the ANS HDS standard. The standard \
                      provides technical and governance measures to secure and protect \
                      personal health data.",
        series: "Healthcare",
        category: "Alignment Documents",
        // `EXPLICIT`, as the recorded entry keyed `…/report/report-6tWXUYrEgWzLlxAR:10`
        // reports this report's acceptance: the entry the listing keys carries an
        // `acceptanceType` that is not `PASSTHROUGH`, and `AcceptanceType` is an enum of
        // exactly two values (`smithy_query(query="shape",shape="AcceptanceType")`), so the
        // document is published under a term a downloader is shown and accepts by a
        // click-through. The value is REPORTED and gates nothing here: `GetReport` requires
        // the receipt of an acceptance of every published report whatever this says
        // ([`super::ComAmazonawsArtifactArtifactState::download_authorised`]).
        acceptance_type: ACCEPTANCE_TYPE_EXPLICIT,
        document_object: "HDS-Certification-in-English.pdf",
        term_object: "HDS-Certification-in-English-Term.txt",
        // Published at SECOND resolution, as the recorded entry for this id reports the
        // period start of the version it names (`2026-04-21T00:00:00Z`, no fractional
        // group) — an instant on the second, which another row of this catalog reports with
        // a fractional group, so the width is content of the record rather than a property
        // of the instant.
        period_fraction: FractionalSeconds::Canonical,
        // A certification is granted on a day and stands until the next one is granted, so
        // this report runs on the ANNIVERSARY cycle of its issue day rather than on the
        // November one the assessments above carry: the recorded entry reports the ninth
        // version opening on 21 April, so that version covers the year from that day, the
        // versions before it the preceding years of the same cycle, and the tenth the
        // cycle that follows it — one per cycle for the ten the recorded keys report. A
        // certification is issued for the period that
        // FOLLOWS the audit which granted it, so a version's `published_at` opens the window
        // it covers — unlike the assessment above, which reports on a period that has
        // already elapsed. INFERRED for the tenth version: a later replay of the listing
        // reports that version's `periodStart` as disagreeing with the record while
        // disclosing no instant for it, so the turn of the cycle below stays this catalog's
        // inference and a reading of the published record decides it.
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2018APR21,
                period_end: T2019APR21,
                published_at: T2018APR21,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2019APR21,
                period_end: T2020APR21,
                published_at: T2019APR21,
                sequence_number: 2,
            },
            SeedVersion {
                version: 3,
                period_start: T2020APR21,
                period_end: T2021APR21,
                published_at: T2020APR21,
                sequence_number: 3,
            },
            SeedVersion {
                version: 4,
                period_start: T2021APR21,
                period_end: T2022APR21,
                published_at: T2021APR21,
                sequence_number: 4,
            },
            SeedVersion {
                version: 5,
                period_start: T2022APR21,
                period_end: T2023APR21,
                published_at: T2022APR21,
                sequence_number: 5,
            },
            SeedVersion {
                version: 6,
                period_start: T2023APR21,
                period_end: T2024APR21,
                published_at: T2023APR21,
                sequence_number: 6,
            },
            SeedVersion {
                version: 7,
                period_start: T2024APR21,
                period_end: T2025APR21,
                published_at: T2024APR21,
                sequence_number: 7,
            },
            SeedVersion {
                version: 8,
                period_start: T2025APR21,
                period_end: T2026APR21,
                published_at: T2025APR21,
                sequence_number: 8,
            },
            SeedVersion {
                version: 9,
                period_start: T2026APR21,
                period_end: T2027APR21,
                published_at: T2026APR21,
                sequence_number: 9,
            },
            SeedVersion {
                version: 10,
                // The certificate is RE-ISSUED within the validity it was granted for: the
                // record reports the ninth version opening on 21 April and keys a tenth
                // without moving that opening, so the tenth restates the same grant day and
                // runs to the end of the cycle that follows it. A re-issue that moved the
                // grant day would report a certification nobody was audited for.
                period_start: T2026APR21,
                period_end: T2028APR21,
                published_at: T2026APR21,
                sequence_number: 10,
            },
        ],
    },
    SeedReport {
        // Id and published version count TRANSCRIBED from the recorded catalog key
        // `report-ACMviMe3x6fbaA9b:3`, and the ACCEPTANCE below is read off the record too: a
        // replay of that listing reports this entry's `acceptanceType` as disagreeing with
        // the click-through value the catalog served for it, and `AcceptanceType` is an enum
        // of exactly two values (`smithy_query(query="shape",shape="AcceptanceType")`), so
        // the value published under this key is the other one — the document is served
        // without a click-through acceptance of its term, which is why the row is seeded in
        // this class rather than in [`super::nda_reports`]. The `category` below is read off
        // the same record from the other side: the replay reports no divergence on that
        // member of this entry.
        id: "report-ACMviMe3x6fbaA9b",
        // INFERRED, not transcribed, and reported by the replay as disagreeing with the
        // record, which discloses none of these members: the title, series, description and
        // the instants the versions cover. They state what this class publishes — the
        // examination report of a certification programme, on the annual reporting cycle the
        // rows above carry — and a later reading of the published record rewrites the row in
        // full; a member guessed to match a recorded body would be a value no publisher
        // published either.
        name: "AWS SOC 1 Type 2 Report",
        description: "Independent service auditor's examination report on the AWS control \
                      environment relevant to a customer's internal control over financial \
                      reporting, covering the suitability of the design and the operating \
                      effectiveness of those controls over the reporting period.",
        series: "SOC 1",
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: "AWS-SOC-1-Type-2-Report.pdf",
        term_object: "AWS-SOC-1-Type-2-Report-Term.txt",
        // INFERRED: the recording discloses no period text for this id, so the width is the
        // second resolution the rest of this class carries.
        period_fraction: FractionalSeconds::Canonical,
        // INFERRED: the annual November cycle, the last three of it for the three versions
        // the recorded key reports, each published once the examined period has elapsed.
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2022NOV,
                period_end: T2023OCT31,
                published_at: T2023OCT31,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2024OCT31,
                sequence_number: 2,
            },
            SeedVersion {
                version: 3,
                period_start: T2024NOV,
                period_end: T2025OCT31,
                published_at: T2025OCT31,
                sequence_number: 3,
            },
        ],
    },
    SeedReport {
        // Whole published identity TRANSCRIBED from the recorded catalog entry keyed
        // `arn:aws:artifact:us-east-1::report/report-AgbrChD2I7XfDGTs:7`, which discloses all
        // of it: the title below, the description below word for word, `series` "ISO",
        // `category` "Certifications and Attestations", `acceptanceType` PASSTHROUGH, `state`
        // PUBLISHED, `visibility` PUBLIC, seven published versions and the validity the
        // entry reports — `periodStart` `2024-11-15T00:00:00Z` to `periodEnd`
        // `2027-11-14T00:00:00Z` (quoted in the `ListReports` issue reports under `issues/`
        // that name this key).
        id: "report-AgbrChD2I7XfDGTs",
        // The title AWS publishes the certificate under, spelled as published: the standard,
        // its year, and the kind of document. A published title carries punctuation
        // `ShortStringAttribute`'s `@pattern` (a bound on what a REQUEST may send) does not
        // admit, and a response reports the title as published.
        name: "ISO/IEC 42001:2023 Certificate",
        // TRANSCRIBED character for character from that entry, the repeated article
        // included: a published description is reported AS PUBLISHED, so nothing here
        // corrects the publisher's prose — an emulator that tidied it would serve text AWS
        // did not publish, and a snapshot diff of the catalog would report a change on every
        // poll.
        description: "This certification, issued by an independent third-party auditor, \
                      demonstrates that AWS meets the the ISO 42001 standard for the \
                      Artificial intelligence Management system.",
        series: "ISO",
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: "ISO-IEC-42001-2023-Certificate.pdf",
        term_object: "ISO-IEC-42001-2023-Certificate-Term.txt",
        // Published at SECOND resolution, as the recorded entry reports both boundaries
        // (`2024-11-15T00:00:00Z`, `2027-11-14T00:00:00Z`, no fractional group) — instants on
        // the second, which other rows of this catalog report with a fractional group, so the
        // width is content of the record rather than a property of the instant.
        period_fraction: FractionalSeconds::Canonical,
        // The VALIDITY the recorded entry reports for the version it names: 15 November 2024
        // to 14 November 2027, the three-year term a management-system certificate is granted
        // for, TRANSCRIBED for the seventh version. INFERRED for the six versions before it:
        // the recording discloses no window for them, so they carry the annual November cycle
        // the rest of this class carries, one per year, and a later reading of the published
        // record rewrites them. A certificate is granted for the period that FOLLOWS the
        // audit which granted it, so a version's `published_at` opens the window it covers.
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2018NOV,
                period_end: T2019OCT31,
                published_at: T2018NOV,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2019NOV,
                period_end: T2020OCT31,
                published_at: T2019NOV,
                sequence_number: 2,
            },
            SeedVersion {
                version: 3,
                period_start: T2020NOV,
                period_end: T2021OCT31,
                published_at: T2020NOV,
                sequence_number: 3,
            },
            SeedVersion {
                version: 4,
                period_start: T2021NOV,
                period_end: T2022OCT31,
                published_at: T2021NOV,
                sequence_number: 4,
            },
            SeedVersion {
                version: 5,
                period_start: T2022NOV,
                period_end: T2023OCT31,
                published_at: T2022NOV,
                sequence_number: 5,
            },
            SeedVersion {
                version: 6,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2023NOV,
                sequence_number: 6,
            },
            SeedVersion {
                version: 7,
                period_start: T2024NOV15,
                period_end: T2027NOV14,
                published_at: T2024NOV15,
                sequence_number: 7,
            },
        ],
    },
    SeedReport {
        // Id, title, series and published version count TRANSCRIBED from the recorded catalog
        // entry keyed `arn:aws:artifact:us-east-1::report/report-CBwlYI1PGW4jKnah:2`, which
        // discloses the title below, `series` "ISO", two published versions, `state`
        // PUBLISHED and `visibility` PUBLIC (quoted in
        // `issues/things-that-now-work/20261225T002412Z-artifact-listreports-the-report-catalog-it-serves-is.md`).
        // A published title carries punctuation `ShortStringAttribute`'s `@pattern` (a bound on
        // what a REQUEST may send) does not admit — the standard's number and its year — and a
        // response reports the title as published.
        id: "report-CBwlYI1PGW4jKnah",
        name: "ISO/IEC 20000-1:2018 Certificate letter with Scope",
        // TRANSCRIBED from the recorded catalog entry for this id, which discloses the
        // description AWS publishes the document under: a certificate letter published WITH ITS
        // SCOPE carries that scope statement as its description — which management system, of
        // which part of the business, the certification is limited to — rather than a gloss of
        // the certificate class. A published description is reported AS PUBLISHED, so nothing
        // here rewrites it.
        description: "The scope of the ISO/IEC 20000-1:2018 certification is limited to the IT \
                      Service Management System (ITSMS) of AWS India DC Operations that \
                      supports the delivery of Security Operations Center (SOC) and Network \
                      Operation Center (NOC) managed services.",
        series: "ISO",
        // INFERRED: a certificate is published in the category the catalog's other
        // certificates carry.
        category: CERTIFICATIONS_CATEGORY,
        // INFERRED: no click-through acceptance, the class most of this catalog carries.
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: "ISO-IEC-20000-1-2018-Certificate-Letter-with-Scope.pdf",
        term_object: "ISO-IEC-20000-1-2018-Certificate-Letter-with-Scope-Term.txt",
        // Published at MILLISECOND resolution, as the recorded entry reports this report's
        // `periodStart` (`2023-07-24T00:00:00.000Z`, a whole second closed with a three-digit
        // fractional group) — content of the record, which is why rows of this class carry both
        // widths.
        period_fraction: FractionalSeconds::Milliseconds,
        // The VALIDITY the recorded entry reports for the version it names, TRANSCRIBED for the
        // second version: the certification takes effect on 24 July 2023. Its close and the
        // window of the version before it are INFERRED — the recording discloses neither — from
        // the three-year term a management-system certificate is granted for, which the ISO
        // certificate above carries as well (15 November 2024 to 14 November 2027, three years
        // less a day): the previous certificate ran the three years up to the day this one
        // takes effect. A certificate is granted for the period that FOLLOWS the audit which
        // granted it, so a version's `published_at` opens the window it covers.
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2020JUL24,
                period_end: T2023JUL23,
                published_at: T2020JUL24,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2023JUL24,
                period_end: T2026JUL23,
                published_at: T2023JUL24,
                sequence_number: 2,
            },
        ],
    },
    SeedReport {
        // Id, title, series, category, acceptance type and published reporting-period start
        // TRANSCRIBED from the recorded catalog entry keyed
        // `arn:aws:artifact:us-east-1::report/report-CKWRe4CwVxUEA8yg:2`, which discloses
        // this report's whole published identity: the title below, `series` "Laws and
        // Regulations", `category` "Alignment Documents", `acceptanceType` PASSTHROUGH, two
        // published versions and `periodStart` `2023-06-01T00:00:00.000Z`.
        id: "report-CKWRe4CwVxUEA8yg",
        // The title AWS publishes this guide under, spelled as published: the audience, the
        // supervisory guidelines and the circular it covers. A published title carries
        // punctuation `ShortStringAttribute`'s `@pattern` (a bound on what a REQUEST may
        // send) does not admit, and a response reports the title as published.
        name: "AWS User Guide to the European Banking Authority Guidelines and Bank of \
               Italy\u{2019}s Circular 285/2013",
        // TRANSCRIBED from the recorded catalog entry for this id, which discloses the
        // description AWS publishes the document under: who the guide is written for, the
        // supervisory guidance it relates to and the national circular it applies that
        // guidance through. A published description is reported AS PUBLISHED — a summary
        // written about the document in its place is prose its publisher never wrote.
        // Its punctuation is the publisher's too: the apostrophe is U+2019 RIGHT SINGLE
        // QUOTATION MARK and the short name of the circular is wrapped in U+201C/U+201D,
        // which `LongStringAttribute`'s `@pattern ^[^<>]*$` admits — folding them to the
        // ASCII `'` and `"` would serve text the publisher did not publish.
        description: "This document provides information to financial institutions that are \
                      located in Italy and seek to use AWS services. It provides various \
                      considerations related to the European Banking Authority\u{2019}s \
                      (EBA) Guidelines on outsourcing arrangements and the national \
                      discretion for its application to the Italian market according to \
                      Circular No. 285 issued by the Bank of Italy on December 17th, 2013 \
                      (\u{201C}Circular 285\u{201D}), as amended from time to time.",
        series: "Laws and Regulations",
        category: "Alignment Documents",
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: "AWS-User-Guide-to-EBA-Guidelines-and-Bank-of-Italy-Circular-285.pdf",
        term_object: "AWS-User-Guide-to-EBA-Guidelines-and-Bank-of-Italy-Circular-285-Term.txt",
        // Published at MILLISECOND resolution, as the recorded entry for this id reports its
        // period start (`2023-06-01T00:00:00.000Z`) — an instant on the second, which
        // another row of this catalog reports with no fractional group at all, so the width
        // is content of the record rather than a property of the instant.
        period_fraction: FractionalSeconds::Milliseconds,
        // A guide applies from the day it is published, for the year that follows: the
        // recorded entry reports its second version opening on 1 June 2023, so that version
        // covers 1 June 2023 to 31 May 2024 and the version before it covers the preceding
        // year. A guide is published at the START of the window it applies to, so a
        // version's `published_at` opens its window — unlike the assessment above, which is
        // published once the period it reports on has elapsed.
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2022JUN,
                period_end: T2023MAY31,
                published_at: T2022JUN,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2023JUN,
                period_end: T2024MAY31,
                published_at: T2023JUN,
                sequence_number: 2,
            },
        ],
    },
    SeedReport {
        // Id and published version count TRANSCRIBED from the recorded catalog key
        // `report-Cd8YrsCXl2dESBcz:2`; its `acceptanceType` and `category` are read off that
        // record the same way the `report-ACMviMe3x6fbaA9b` row's are, so this row is of the
        // class published for everyone rather than of [`super::nda_reports`].
        id: "report-Cd8YrsCXl2dESBcz",
        // INFERRED, as on that row, and reported by the replay as disagreeing with the
        // record: the title, series, description and the instants the versions cover.
        name: "AWS SOC 2 Type 2 Security, Availability, and Confidentiality Report",
        description: "Independent service auditor's examination report on the AWS control \
                      environment against the Trust Services criteria for security, \
                      availability and confidentiality, covering the suitability of the \
                      design and the operating effectiveness of those controls over the \
                      reporting period.",
        series: "SOC 2",
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: "AWS-SOC-2-Type-2-Report.pdf",
        term_object: "AWS-SOC-2-Type-2-Report-Term.txt",
        period_fraction: FractionalSeconds::Canonical,
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2024OCT31,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2024NOV,
                period_end: T2025OCT31,
                published_at: T2025OCT31,
                sequence_number: 2,
            },
        ],
    },
    SeedReport {
        // Id and published version count TRANSCRIBED from the recorded catalog key
        // `report-Ci1od57vfDdFobb2:1`; its `acceptanceType` and `category` are read off that
        // record the same way the two rows above are, so this row too is of the class
        // published for everyone.
        id: "report-Ci1od57vfDdFobb2",
        // INFERRED, as above, and reported by the replay as disagreeing with the record: the
        // title, series, description and the instants the one version covers.
        name: "AWS PCI DSS Attestation of Compliance (AOC) and Responsibility Summary",
        description: "Attestation of Compliance issued by a qualified security assessor for \
                      the AWS services in scope of the Payment Card Industry Data Security \
                      Standard, with the summary of which requirements are the \
                      responsibility of AWS and which remain the customer's.",
        series: "PCI DSS",
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: "AWS-PCI-DSS-Attestation-of-Compliance.pdf",
        term_object: "AWS-PCI-DSS-Attestation-of-Compliance-Term.txt",
        period_fraction: FractionalSeconds::Canonical,
        versions: &[SeedVersion {
            version: 1,
            period_start: T2024NOV,
            period_end: T2025OCT31,
            published_at: T2025OCT31,
            sequence_number: 1,
        }],
    },
];
