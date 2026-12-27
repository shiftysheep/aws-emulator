// SPDX-License-Identifier: CC0-1.0

//! The rows of the published report catalog whose record fixes the acceptance
//! `AcceptanceType$EXPLICIT` — the reports AWS serves only after the term governing them has
//! been accepted by a click-through ("Require explicit click-through acceptance of the Term
//! associated with this Report.", `smithy_query(query="shape",shape="AcceptanceType")`).
//!
//! # What puts a row here
//!
//! The acceptance is PUBLISHED with the document, so it is read off the record for the row's
//! own key, never chosen by the file the row is seeded in: a row sits here when the record
//! for its key fixes the click-through value, and it is seeded with the class whose
//! publication SHAPE it has — [`super::SEED`], one row per compliance programme, or
//! [`super::accessibility_reports`], one row per evaluated product — when the record fixes
//! that value for it there. So this file holds the row whose recorded entry discloses
//! `EXPLICIT` outright, and a row joins or leaves it as a record decides, which is what
//! happened to three ids it once carried: `report-ACMviMe3x6fbaA9b`,
//! `report-Cd8YrsCXl2dESBcz` and `report-Ci1od57vfDdFobb2`, whose entries a replay of the
//! recorded listing reports as disagreeing with the `EXPLICIT` this catalog served for them —
//! and the enum has exactly two values, so the published one is `PASSTHROUGH` and those rows
//! are seeded in [`super::programme_reports`].
//!
//! What the CATALOG as a whole has to hold is both of the enum's values, and more than one
//! row of the click-through one: a client decides whether to put a term document in front of
//! a person by reading that member, so an inventory carrying one value leaves the other class
//! with nothing to list, no term to accept and no download to gate however correctly the
//! operations behave, and a receipt minted by accepting one row's term is a receipt for that
//! term and for no other row
//! ([`super::ComAmazonawsArtifactArtifactState::grant_covers`]), which a single click-through
//! row would leave unreachable. That is a property of the inventory, which
//! [`seed_catalog`](super::seed_catalog) assembles from every class, not of any one file.
//!
//! # What is transcribed and what is inferred
//!
//! Per member, as [`super::programme_reports`] states the rule for the catalog as a whole.
//! TRANSCRIBED for the row below is its `ReportId`, the NUMBER of versions it
//! publishes, its `acceptanceType`, its `category` and the DOCUMENT the entry is published
//! for — the AWS European Sovereign Cloud SOC 2 Type 1 report — which the recorded entry
//! keyed `report-6V7DLoWXc5DU5VeM:2` discloses, so that row's acceptance and title are
//! read off the record rather than chosen here. INFERRED, and marked as such on the row, is
//! what that recording does not disclose: the published description and the instants the
//! versions cover. They are stated as such a document is published — the examination report
//! of a certification programme, on the annual reporting cycle the catalog's other programme
//! reports carry — and a later reading of the published record decides them. The same
//! inference is what [`super::accessibility_reports`] records for a row whose published title
//! the corpus never showed.
//!
//! An inference is a STATED one, not a settled value: a later replay of the recorded listing
//! reports an inferred member as disagreeing with the record while still disclosing none of
//! them. So what a row carries stays what it states, each member marked inferred where it is,
//! and the row is rewritten in full the moment a reading of the published record discloses the
//! identity behind its key — a member guessed to match a recorded body would be a value no
//! publisher published either.
//!
//! An inference is a STATED one, not a settled value: a later replay of the recorded listing
//! reports an inferred member as disagreeing with the record while still disclosing none of
//! them. So what a row carries stays what this class publishes, each member marked inferred
//! where it is, and the row is rewritten in full the moment a reading of the published record
//! discloses the identity behind its key — a member guessed to match a recorded body would be
//! a value no publisher published either.

use super::*;

/// The width a row states its published reporting period at; see
/// [`super::Report::period_fraction`].
use ::service_common::date_time_json::FractionalSeconds;

/// The reports this catalog publishes under a term that has to be accepted first.
///
/// Published on the ANNUAL reporting cycle the catalog's other programme reports carry (1
/// November to 31 October of the following year), and an examination document is published
/// once the period it reports on has elapsed, so a version's `published_at` closes the window
/// it covers.
pub(super) const NDA_SEED: &[SeedReport<'static>] = &[
    SeedReport {
        // Id, published version count, acceptance type and category TRANSCRIBED from the
        // recorded catalog entry keyed `report-6V7DLoWXc5DU5VeM:2`, which discloses
        // `acceptanceType` EXPLICIT, `category` "Certifications and Attestations", two
        // published versions and that the entry is published for the AWS European Sovereign
        // Cloud SOC 2 Type 1 report (quoted in
        // `issues/things-that-do-not-work/20261210T004007Z-artifact-listreports-seed-state-holds-a-partial-report.md`).
        id: "report-6V7DLoWXc5DU5VeM",
        // The document the recorded entry names: the SOC 2 Type 1 examination of the AWS
        // European Sovereign Cloud, titled the way this class titles a SOC document — the
        // scope examined, the report family and the type.
        name: "AWS European Sovereign Cloud SOC 2 Type 1 Report",
        // INFERRED, not transcribed: the recording discloses that the entry carries a
        // description but not its text, so this states what the document IS — a Type 1
        // examination, which reports on the suitability of the design of the controls as of
        // a point in time rather than on their operation over a period, as a Type 2 does.
        description: "Independent service auditor's examination report on the suitability of \
                      the design of the controls of the AWS European Sovereign Cloud against \
                      the Trust Services criteria, as of the date of the examination.",
        series: "SOC 2",
        category: CERTIFICATIONS_CATEGORY,
        acceptance_type: ACCEPTANCE_TYPE_EXPLICIT,
        document_object: "AWS-European-Sovereign-Cloud-SOC-2-Type-1-Report.pdf",
        term_object: "AWS-European-Sovereign-Cloud-SOC-2-Type-1-Report-Term.txt",
        // INFERRED, not transcribed: the recording discloses no period text for this id, so
        // the width is the second resolution the catalog's other programme reports carry.
        period_fraction: FractionalSeconds::Canonical,
        // INFERRED: the annual November cycle this class carries, the last two of it for the
        // two versions the recorded key reports, published once the examined period has
        // elapsed.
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
];
