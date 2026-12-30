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
//! out. This file holds the rest: a key, a version count, and whichever members of that
//! entry a record states the published value of without naming the document. Leaving them
//! out of the inventory is what a client reads as "no such report" — a well-formed 200 that
//! never mentions the document, with no error to retry on and no `nextToken` leading to it —
//! so the report is seeded, and what is not disclosed is marked rather than dressed up as
//! published text.
//!
//! # What a row of this class carries
//!
//! * TRANSCRIBED, from the recorded key: the `ReportId`, and how many versions the record
//!   reports under it (its `:<version>`). Both are the publisher's own statement.
//! * TRANSCRIBED, from what the record states about that entry's own members: the acceptance
//!   class and the category, where a record states them
//!   ([`KeyedReport::requiring_click_through_acceptance`], [`KeyedReport::in_category`]).
//!   A record states a member either by carrying its value or by reporting the value this
//!   catalog served for it as disagreeing — which, for a member whose target is an enum of
//!   exactly two values, fixes the published one as the other value. These are published
//!   per DOCUMENT, not per class, so they are carried per row rather than fixed for the
//!   file: a client filters the catalog by category and decides from the acceptance class
//!   whether a download needs a click-through, so a row that reported the class's value over
//!   a disclosed one would answer both questions wrongly.
//! * STATED BY THE CATALOG, and marked as such on the members below: the title, the
//!   description, the series, and the instants the
//!   versions cover, plus the acceptance class and the category of a row whose record states
//!   neither. None of them is presented as the publisher's: the title NAMES the
//!   report id rather than claiming to be the document's own title, and the description SAYS
//!   that the published text is not reproduced. A plausible compliance-document title
//!   written over one of these keys would be worse than that — a client selecting a document
//!   by title would be handed a document AWS publishes something else under — which is why
//!   this class states what it knows instead of composing prose about a document it has not
//!   read.
//!
//! A row graduates out of this file the moment a record discloses the TITLE and the prose
//! behind its
//! key: it then moves to the class that publishes it, carrying the published values. A record
//! that names only the CLASS an entry belongs to does not graduate it — [`super::programme_reports`]
//! and [`super::accessibility_reports`] hold every row of a class to that class's published
//! title shape and publication cycle, which a key naming neither the document nor its period
//! could satisfy only with a title and a window the publisher never stated.

use super::*;

use ::chrono::{DateTime, Months, TimeZone, Utc};

/// The width a row states its published reporting period at; see
/// [`super::Report::period_fraction`].
use ::service_common::date_time_json::FractionalSeconds;

/// One recorded catalog key: the report the published record names, how many versions it
/// names under it, and the members of that entry the same record discloses the published
/// value of.
pub(super) struct KeyedReport {
    /// The `ReportId` the recorded ARN keys the entry by (`^report-[a-zA-Z0-9]{16}$`).
    pub(super) id: &'static str,
    /// How many versions the recorded key reports — the `:<version>` of the ARN, which is
    /// the newest published version, so the report publishes every version from 1 to it
    /// (`VersionAttribute` is `@range(min: 1)`).
    pub(super) published_versions: u32,
    /// Which of `AcceptanceType`'s values the document is published under — whether a
    /// downloader is shown the term governing it and accepts it by a click-through.
    ///
    /// PER ROW, because the value is published WITH the document rather than with the class
    /// a row is seeded in: the class's stated value ([`KeyedReport::new`]) is what a row
    /// whose record discloses nothing about it carries, and a row whose recorded entry
    /// reports an acceptance disagreeing with that value carries the other one
    /// ([`KeyedReport::requiring_click_through_acceptance`]) — the enum has exactly two
    /// values, so a disagreement on it fixes the published one
    /// (`smithy_query(query="shape",shape="AcceptanceType")`).
    pub(super) acceptance_type: &'static str,
    /// The `category` the document is published in, the same way: the class's stated
    /// category unless a record discloses this entry's own
    /// ([`KeyedReport::in_category`]).
    pub(super) category: &'static str,
}

impl KeyedReport {
    /// One key, read off one recorded ARN: the two facts such a key states, and the members
    /// the class STATES for a key disclosing nothing else — the category and the acceptance
    /// class most of the published catalog carries.
    ///
    /// A constructor rather than a struct literal per row, so the inventory below reads as the
    /// transcription it is — one line per recorded key — and a key is added to it by
    /// transcribing one more.
    const fn new(id: &'static str, published_versions: u32) -> Self {
        Self {
            id,
            published_versions,
            // STATED BY THE CATALOG: the acceptance class and the category most of the
            // published catalog carries, for a key whose record discloses neither. The two
            // methods below are how a row that DOES disclose one carries the published value
            // instead.
            acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
            category: CERTIFICATIONS_CATEGORY,
        }
    }

    /// The same key, TRANSCRIBED as published under a term a downloader accepts by a
    /// click-through: the recorded entry for it reports an `acceptanceType` that disagrees
    /// with the class's stated `PASSTHROUGH`, and `AcceptanceType` is an enum of exactly two
    /// values, so the published one is `EXPLICIT`.
    ///
    /// The value is REPORTED and gates nothing: `GetReport` requires the receipt of an
    /// acceptance of every published report whatever it says
    /// ([`super::ComAmazonawsArtifactArtifactState::download_authorised`]).
    const fn requiring_click_through_acceptance(self) -> Self {
        Self {
            id: self.id,
            published_versions: self.published_versions,
            acceptance_type: ACCEPTANCE_TYPE_EXPLICIT,
            category: self.category,
        }
    }

    /// The same key, TRANSCRIBED as published in `category`: the recorded entry for it
    /// carries that category, which is a published value of the document and not of the class
    /// the row is seeded in.
    const fn in_category(self, category: &'static str) -> Self {
        Self {
            id: self.id,
            published_versions: self.published_versions,
            acceptance_type: self.acceptance_type,
            category,
        }
    }
}

/// The recorded catalog keys whose published PROSE no record has disclosed.
///
/// Source: the `$.reports[arn="arn:aws:artifact:us-east-1::report/<id>:<version>"]` keys a
/// replay of the recorded `ListReports` body reports, quoted in the issue reports under
/// `issues/` that name them. A key is read for the two facts it states — the id, and the
/// version count — and a row carries, beside them, every member of its entry the same replay
/// discloses the published value of: a member the replay reports as DISAGREEING with what
/// this catalog served is disclosed when the member's target fixes the alternative, which is
/// the case for `acceptanceType` (an enum of two values, so a disagreement with the class's
/// `PASSTHROUGH` fixes `EXPLICIT`), and a member whose published value a report quotes is
/// transcribed outright. The rows differ along what the enumeration generalises over: how
/// many versions a report publishes, from one to sixty-one, which is what decides the ARN its
/// entry is keyed by and how long its own version listing is, and which of its published
/// members a record has disclosed — neither, the acceptance class, or the acceptance class
/// and the category together.
///
/// Every key the recorded listing names and no other class of this catalog publishes is a row
/// here: the inventory is the publisher's, so a key left out of it is an enumeration that
/// answers 200 for a catalog it knows is short. A key graduates out of this table the moment a
/// record discloses the published TITLE and prose behind it — it then moves to the class that
/// publishes those values.
pub(super) const KEYED: &[KeyedReport] = &[
    KeyedReport::new("report-0nXRsThNM4eHtuyn", 4),
    KeyedReport::new("report-0rFcyFMKMKeV4r7E", 1),
    KeyedReport::new("report-0tuV14iFC4pwSHN8", 1),
    KeyedReport::new("report-1KaYpOBS1YqdkgLq", 2),
    KeyedReport::new("report-1eeKakKqkqNogdxu", 2),
    KeyedReport::new("report-1gzd64WKTKBTmkWL", 1),
    KeyedReport::new("report-24ZPZtKtq4lXM7xK", 1),
    KeyedReport::new("report-2CT7khLdHVukyFrr", 2),
    KeyedReport::new("report-2eb6Lw3okRxAr46L", 1),
    KeyedReport::new("report-2qxiJVQcB8Y6i4h4", 13)
        .requiring_click_through_acceptance()
        .in_category(ALIGNMENT_CATEGORY),
    KeyedReport::new("report-2yywphQJLJKFJbqK", 3),
    KeyedReport::new("report-3CyU4KfcUSoTTugQ", 2),
    KeyedReport::new("report-3GPLgTvoK6hNNlCM", 4),
    KeyedReport::new("report-3LgCBR1UcBMJrgZQ", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-3WVRBLePOhJq9Ps2", 3).requiring_click_through_acceptance(),
    KeyedReport::new("report-3aNG2JkvUOoRMJke", 1),
    KeyedReport::new("report-3eT3e9E7lskzdfzg", 2),
    KeyedReport::new("report-3uXXAP052cP70xWZ", 2),
    KeyedReport::new("report-3vlDroh1ZfDCy54Z", 2),
    KeyedReport::new("report-44fCKoiTqg5ukTmG", 2),
    KeyedReport::new("report-4EOEHbrWabh3GXCc", 4),
    KeyedReport::new("report-4PqLatIiw2rzPQ4r", 2),
    KeyedReport::new("report-4Ti2BohPRQ2orMGi", 9).requiring_click_through_acceptance(),
    KeyedReport::new("report-4ZWXj1ySRufvzpvZ", 2),
    KeyedReport::new("report-4bczfzeG1YlRAWWh", 2),
    KeyedReport::new("report-4lTPw8JiQNeAMNr6", 1),
    KeyedReport::new("report-4q124TUw3Unqqumi", 5),
    KeyedReport::new("report-4y9GefzXYQ9Akd9A", 5),
    KeyedReport::new("report-4yhjoely7xZEVoSJ", 7),
    KeyedReport::new("report-5WYmKFxO0e7UFeZf", 1),
    KeyedReport::new("report-6TPJASCatHU5f4Ee", 3),
    KeyedReport::new("report-6VGZEmNyEh5RtVkI", 1),
    KeyedReport::new("report-6an5Mwl7c0aIcuMW", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-6kppaB7Xqr53biLL", 16).requiring_click_through_acceptance(),
    KeyedReport::new("report-6lQxFXmgheGrxTyS", 2),
    KeyedReport::new("report-6xdplykjRJbHIgym", 1),
    KeyedReport::new("report-7CKH3Ut6fUqGOa5b", 1),
    KeyedReport::new("report-7FWSUONRBMsiJt4d", 1),
    KeyedReport::new("report-7Hqlu31FYzy6WpME", 2),
    KeyedReport::new("report-7uLZ2776Z6xQ7MH5", 1),
    KeyedReport::new("report-83oLlIW0DJFUJI5W", 1),
    KeyedReport::new("report-89hNnK79CoCrDfPj", 3),
    KeyedReport::new("report-8LtTmJefCJN9jTPx", 1),
    KeyedReport::new("report-8UIPaR1wmWheUaKS", 2),
    KeyedReport::new("report-8j2BiWbiRgJ8ko8V", 1),
    KeyedReport::new("report-8tMAlk91hsGoE95s", 2),
    KeyedReport::new("report-9QgRYt2G9bMBZoCM", 5).requiring_click_through_acceptance(),
    KeyedReport::new("report-9RNhIQWolrSBhJxz", 23),
    KeyedReport::new("report-9ohI1VfLJP8UQQAt", 1),
    KeyedReport::new("report-9rOuhxSq0oC1FJho", 3),
    KeyedReport::new("report-A3jx4mv7vqyL3ocP", 1),
    KeyedReport::new("report-AJT6BTPRtqzJZcI8", 3).requiring_click_through_acceptance(),
    KeyedReport::new("report-B4mFXVKnwRbIzvqy", 2),
    KeyedReport::new("report-BVAV6AAjv9T7d4ab", 4),
    KeyedReport::new("report-BX6Qx9htxRicefQJ", 2),
    KeyedReport::new("report-BunjwWEmIz0uBKZG", 2),
    KeyedReport::new("report-CEVi8nHE9HNRoa7i", 1),
    KeyedReport::new("report-CZRF1twa94yeXLbu", 2),
    KeyedReport::new("report-ClfCtG1RHbGJOXYi", 3),
    KeyedReport::new("report-CpMpZKkg0hZvBho8", 2),
    KeyedReport::new("report-Cz5P9ecUeFN9nshB", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-DD1SyYGWGoJxCIQv", 1),
    KeyedReport::new("report-DG7RK1e6cHgUh0Ss", 2),
    KeyedReport::new("report-DHoJ12xBoTEJ8UAv", 3),
    KeyedReport::new("report-Dp6XRFDdEkdWzThH", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-DqSUP2IRJj2cKe6w", 1),
    KeyedReport::new("report-DqaUidbAUEASpTan", 1),
    KeyedReport::new("report-EBdwoTy2hKP5yBsL", 1),
    KeyedReport::new("report-EDeEjVGX4MLA2dAZ", 1),
    KeyedReport::new("report-EF7AoY17ksDEe5Ig", 2),
    KeyedReport::new("report-EYlrJkQrqRbZFHs9", 1),
    KeyedReport::new("report-EbeSHrwSFD35VSPj", 6).requiring_click_through_acceptance(),
    KeyedReport::new("report-EbkRyg8ZrFKqELAE", 1),
    KeyedReport::new("report-Ee4EtE8iql0L2lvY", 1),
    KeyedReport::new("report-Ej5ZeunrMGbkLr44", 5),
    KeyedReport::new("report-Ek8gUzpBx0XsvGXi", 2),
    KeyedReport::new("report-EqmQhOuWvrxgehaj", 6),
    KeyedReport::new("report-F4SvcHaoI6BDjNk7", 7),
    KeyedReport::new("report-F8MUiGlrespwdMAP", 2),
    KeyedReport::new("report-FafQSyPAGQGN01IS", 2),
    KeyedReport::new("report-GPgCvOpdYAXj0Dhs", 1),
    KeyedReport::new("report-GUjPwj5aoYBp5bmz", 2),
    KeyedReport::new("report-H54AWYvvCyD2eg3u", 5),
    KeyedReport::new("report-H7LJssDJFhd4CyDX", 1),
    KeyedReport::new("report-HDnyY89Xu5CWmbG1", 19),
    KeyedReport::new("report-HGvDhm69Sixsb6i5", 7).requiring_click_through_acceptance(),
    KeyedReport::new("report-HIIDfXs8KNQp29dd", 1),
    KeyedReport::new("report-HQCgRQx66KQ5cWZP", 2),
    KeyedReport::new("report-HWd27Vwo1kAuzBe9", 2),
    KeyedReport::new("report-HZw1r3Ecaki6VSJ3", 1),
    KeyedReport::new("report-HbTPKmdoXsXJHDub", 2),
    KeyedReport::new("report-IIj9QiLe6GaK4wVM", 1),
    KeyedReport::new("report-J5ppzAs19et6dOR0", 5).requiring_click_through_acceptance(),
    KeyedReport::new("report-JIE5Y57zGd662kkX", 2),
    KeyedReport::new("report-JTBYALnB4EUTTl3l", 2),
    KeyedReport::new("report-JUiEHe1YLyokvmOT", 7).requiring_click_through_acceptance(),
    KeyedReport::new("report-K2mlT6jJvst0H25i", 2),
    KeyedReport::new("report-KI3Zsvr52MEXAVlz", 1),
    KeyedReport::new("report-KTqi76HDRY1fHhy6", 1),
    KeyedReport::new("report-KWVJzcrPHzKJhwab", 7).requiring_click_through_acceptance(),
    KeyedReport::new("report-Kf03HDbkLHLXcfA4", 2),
    KeyedReport::new("report-Ki98xlDeQ6UO5xPL", 2),
    KeyedReport::new("report-KtuQZIUoTnZq8MOi", 5),
    KeyedReport::new("report-LDd0By2OZSsD1Nqj", 3),
    KeyedReport::new("report-LIE0oFai46aosWjf", 61),
    KeyedReport::new("report-LJQxjAd6H3rJu35l", 2),
    KeyedReport::new("report-LbEfCUQNhNArdDB6", 2),
    KeyedReport::new("report-LefDR4dJ4lJEmzjG", 3),
    KeyedReport::new("report-Lp48Ohx8OLFSTTWT", 16),
    KeyedReport::new("report-Lq21PTxTKoffz9dx", 1),
    KeyedReport::new("report-LqJU7iEXG3nJwhUz", 3),
    KeyedReport::new("report-MBGyvhVdl463zGof", 1),
    KeyedReport::new("report-MRIuy1WmVmqjrux8", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-MXvCagfD6qCK5pNM", 1),
    KeyedReport::new("report-MdhLgcBQiscT8hml", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-MeHokp29POlUzMnK", 1),
    KeyedReport::new("report-MthAhY4cKE5QA8HX", 2),
    KeyedReport::new("report-N48y6n8tIBuRI8Ej", 1),
    KeyedReport::new("report-NIOYxJahsTrC5WMf", 2),
    KeyedReport::new("report-NL2fTxSlrjqznJHU", 1),
    KeyedReport::new("report-NLA8MHchjPXwUepK", 4),
    KeyedReport::new("report-NLRDCoa1e9TWSmU0", 16),
    KeyedReport::new("report-NOTJxZ7TZTfPgmPR", 1),
    KeyedReport::new("report-NY8wUqBmuSKmLgcn", 3),
    KeyedReport::new("report-NYqi5FLTSQAAMj0V", 3),
    KeyedReport::new("report-Nh3K6O7k01l695OG", 2),
    KeyedReport::new("report-O7LQJpryTmkr6u0c", 1),
    KeyedReport::new("report-OFftmmcKOnaBCVxb", 3),
    KeyedReport::new("report-Ob7TiHQQaUgYUB0H", 2),
    KeyedReport::new("report-OszIdbbOGw9P6tRD", 3),
    KeyedReport::new("report-P4znPOcS3jytpZrX", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-P70QCzswAHRD2Jj8", 1),
    KeyedReport::new("report-PNCmhRXJDTe5l0na", 1),
    KeyedReport::new("report-PQ50Z4y13n1sj4s9", 1),
    KeyedReport::new("report-PTdYK3WweXDcW7W5", 2),
    KeyedReport::new("report-PaRtRcGNsYau1Rrt", 3),
    KeyedReport::new("report-PayOnUkvk9Y2XAZi", 2),
    KeyedReport::new("report-PbK908vvJuKyJKk2", 2),
    KeyedReport::new("report-PwXC5myJ6mNqc6v0", 7),
    KeyedReport::new("report-QCDzgwqwIbbNNKdK", 2),
    KeyedReport::new("report-QTrovNMeJT8Zlg0b", 2),
    KeyedReport::new("report-QjrDZyWBNdeRQc4f", 2),
    KeyedReport::new("report-Qkuzy9w83mWdvBdQ", 2),
    KeyedReport::new("report-QsSAxv9WCa68SIyV", 12).requiring_click_through_acceptance(),
    KeyedReport::new("report-RY5JIU5pTHNnvOje", 1),
    KeyedReport::new("report-Rc5aqCV2uF6KMfiX", 2),
    KeyedReport::new("report-RjDQnj7Q7S3NFknv", 2),
    KeyedReport::new("report-RnPJYy3ZfXeCO9tx", 5),
    KeyedReport::new("report-Rv5133Q0g5Ze0eVs", 2),
    KeyedReport::new("report-RyIfVM32zPhZMGzp", 2),
    KeyedReport::new("report-S4E5EGfz4cX6aH7D", 1),
    KeyedReport::new("report-S7DWZKRNsZRr2XhM", 5),
    KeyedReport::new("report-SCV12VPg8gC1fEjW", 2),
    KeyedReport::new("report-SKRnQ7WHSwhC3efI", 10).requiring_click_through_acceptance(),
    KeyedReport::new("report-SWA5kcRC9fnNZcSg", 2),
    KeyedReport::new("report-T4ECGzOigCheipJH", 2),
    KeyedReport::new("report-TBRRKNR4C1BYqnmT", 4),
    KeyedReport::new("report-TSkTnyWEGCcAHsjv", 3),
    KeyedReport::new("report-TcvSGRnPZceYZUwY", 4),
    KeyedReport::new("report-ThIlbrCitE0sFjof", 2),
    KeyedReport::new("report-TlGE8aucf2QFHn8k", 2),
    KeyedReport::new("report-TtBg0vUvRlVfQh7H", 3),
    KeyedReport::new("report-TydM32Slo2Jj0FsW", 1).requiring_click_through_acceptance(),
    KeyedReport::new("report-U1PowM2ecV8Zfzqr", 2),
    KeyedReport::new("report-U8hPICAumbq7a9u4", 3),
    KeyedReport::new("report-UKMojZFx3nADqRcA", 2),
    KeyedReport::new("report-UWYeZiCCOjSozoHp", 1),
    KeyedReport::new("report-Uwv3bgJchwOtKyff", 6),
    KeyedReport::new("report-V4EkrY5Sxp39dwOR", 3),
    KeyedReport::new("report-VSxyOnartQVOqW85", 4),
    KeyedReport::new("report-Vfr8Y45ouKtQdt1V", 3),
    KeyedReport::new("report-VlH1oWduNuG7ncL5", 3),
    KeyedReport::new("report-VzFxwQ4ogqmEqb3W", 3).requiring_click_through_acceptance(),
    KeyedReport::new("report-W3Ooqt5BJESdzbDL", 2),
    KeyedReport::new("report-W5B93hxouET9lzMw", 8),
    KeyedReport::new("report-WJRmOxo8GPEGkiZJ", 2),
    KeyedReport::new("report-WS9XVhH5hrmfOtJS", 1).requiring_click_through_acceptance(),
    KeyedReport::new("report-WoflnbjUdczWV2lA", 2),
    KeyedReport::new("report-WpMe61lYrdTd0doV", 2),
    KeyedReport::new("report-WtNGJncJd5dJfots", 1),
    KeyedReport::new("report-XTDmcJKsXVA71RG8", 8),
    KeyedReport::new("report-XTE5UzgaEMA0LjI3", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-XZHr3C8afZMRNzdZ", 2),
    KeyedReport::new("report-XmUk0xwijRcp70wr", 2),
    KeyedReport::new("report-YEEV1IRVnOBI1AMM", 1),
    KeyedReport::new("report-YMcWWdJZGqYM33LG", 3),
    KeyedReport::new("report-YdblcvOwIeTB27cu", 2),
    KeyedReport::new("report-YfGXyiyqNPLxI5OA", 1),
    KeyedReport::new("report-YiPben2dA7qVux4U", 2),
    KeyedReport::new("report-YqH0I3h2duVCCe5N", 3),
    KeyedReport::new("report-YxuubDeDGHzEupWw", 2),
    KeyedReport::new("report-Z7bOphnVM1r4jQTl", 1),
    KeyedReport::new("report-Z7s3iVXIVIOI1JEe", 3),
    KeyedReport::new("report-ZUNeHKqF0G8fRjwL", 2),
    KeyedReport::new("report-ZZ9Qlzf0gWAWHWzD", 6).requiring_click_through_acceptance(),
    KeyedReport::new("report-ZbRrnc3OiKd3FVHO", 2),
    KeyedReport::new("report-a0ZbPJTGOMtrezay", 16),
    KeyedReport::new("report-a6tS156TXTsXrGrO", 2),
    KeyedReport::new("report-aDU2C0cHl35Is7Db", 2),
    KeyedReport::new("report-aMXBoQYPOwR8MSII", 2),
    KeyedReport::new("report-aiCTCNzFJWsF42OF", 2),
    KeyedReport::new("report-bA0mmMy7nszywnJT", 1),
    KeyedReport::new("report-bELGA86nBZdR8443", 3),
    KeyedReport::new("report-bNpznyxweZ6YwBxz", 2),
    KeyedReport::new("report-bOqOjh9leLi5O4r9", 4),
    KeyedReport::new("report-bRypYjLJGeJaYATH", 3),
    KeyedReport::new("report-bq8kQk7PjUuQ9G3G", 1),
    KeyedReport::new("report-bvgfoMFqmW48CORY", 4),
    KeyedReport::new("report-bvilcWbCieSZtPYD", 3),
    KeyedReport::new("report-c47eIZCNC0FV1mUn", 2),
    KeyedReport::new("report-cHvmaq85alGukOmY", 2),
    KeyedReport::new("report-cJBUbCHDn2xqsdFX", 1),
    KeyedReport::new("report-cLy1LmDP9oRbihcU", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-cXAInZUUNiaQrHi3", 3),
    KeyedReport::new("report-cffbCyy2FKTkaVF5", 2),
    KeyedReport::new("report-ch0pyOPuewNjmPUT", 7).requiring_click_through_acceptance(),
    KeyedReport::new("report-chLp9VMjfQ72a76K", 2),
    KeyedReport::new("report-ciB6EKvuFl1nyjJ1", 3),
    KeyedReport::new("report-ciUunXV5IQ3z0nzu", 2),
    KeyedReport::new("report-cnqPDbH0i4NqaVQX", 2),
    KeyedReport::new("report-cp74W78yBO03AJAw", 1),
    KeyedReport::new("report-d62sCvqV7p7hBZMh", 2),
    KeyedReport::new("report-dM2DyqRxFw8lMM3f", 3),
    KeyedReport::new("report-dOnbHSbqi1Wpco4F", 3),
    KeyedReport::new("report-dST6fl4NKBPmkCrx", 1),
    KeyedReport::new("report-dUtenFtM6pDO6Nkm", 1),
    KeyedReport::new("report-dgOaKJIrRelnvZi6", 3).requiring_click_through_acceptance(),
    KeyedReport::new("report-dnvDmaVUXFt5N4ZJ", 20),
    KeyedReport::new("report-dtu65Skvph7SOGMV", 15),
    KeyedReport::new("report-dv7twXv4bDeclrTV", 14).requiring_click_through_acceptance(),
    KeyedReport::new("report-dy6YBt6IcR3Dp8bS", 2),
    KeyedReport::new("report-e0iuVnJbqV4xoUo5", 1),
    KeyedReport::new("report-e6IIVwXArAieqo1R", 4),
    KeyedReport::new("report-eIy4YWoJYS44gAf3", 2),
    KeyedReport::new("report-eLdiFo07BpfbFcoF", 7).requiring_click_through_acceptance(),
    KeyedReport::new("report-eYzT3bFdWL0cjypK", 4).requiring_click_through_acceptance(),
    KeyedReport::new("report-eZCJpd5Z7RyNC7ww", 2),
    KeyedReport::new("report-ebEd6KxeRf8EqWWL", 1).requiring_click_through_acceptance(),
    KeyedReport::new("report-edRfnZ0cm4xfP7vZ", 5).requiring_click_through_acceptance(),
    KeyedReport::new("report-ef4hmg0zJwZJDi2w", 5),
    KeyedReport::new("report-evp1RHMtP7kWiyL9", 1),
    KeyedReport::new("report-eyxwI5MsHW5pBw0e", 3),
    KeyedReport::new("report-f5YazP77z5C7Urto", 1),
    KeyedReport::new("report-fJd7KDIX67raRM6m", 3),
    KeyedReport::new("report-fKrDN0SZZokcr6rx", 32),
    KeyedReport::new("report-fPCrq8zz10tV0q4v", 3),
    KeyedReport::new("report-fgGU7JtUdC1LckyN", 2),
    KeyedReport::new("report-fxSOclIRTU683LRi", 2),
    KeyedReport::new("report-fxSrVMtvq9NlyCIR", 1),
    KeyedReport::new("report-fyoHzfcXsPFLYZnu", 3),
    KeyedReport::new("report-fzA2AVhGtk9xjo9H", 3),
    KeyedReport::new("report-g87fnPBB9F1JEfOd", 2),
    KeyedReport::new("report-gBumuZ1bvkVDzIO5", 3),
    KeyedReport::new("report-gSP5hSyf4UVfY9ZG", 1),
    KeyedReport::new("report-gXkH7vPXbN3U1No2", 3),
    KeyedReport::new("report-gszYQeECtaIXtmyy", 2),
    KeyedReport::new("report-h5fNSvlRyleMft3K", 13).requiring_click_through_acceptance(),
    KeyedReport::new("report-has7JrJVGDNSzPbH", 2),
    KeyedReport::new("report-hicO7wX1GjQpguhJ", 2),
    KeyedReport::new("report-hogbvRkN8Ctp7UD0", 2),
    KeyedReport::new("report-hsfkDDH4Iw1Kfl9Z", 3),
    KeyedReport::new("report-i4jo4KVME4jx2nx6", 1),
    KeyedReport::new("report-iEn6LmqFJHTBUFQO", 2),
    KeyedReport::new("report-iJDVwy3MOW8H3l8t", 1),
    KeyedReport::new("report-iV304fa7ojz5Z7gO", 1),
    KeyedReport::new("report-iaJlwLidh8G7FH1l", 5).requiring_click_through_acceptance(),
    KeyedReport::new("report-iaXV1sJeCqyrCFW6", 2),
    KeyedReport::new("report-ig8j78ju8n2l2d3o", 16),
    KeyedReport::new("report-j0IQG0qI30ZZWbGE", 2),
    KeyedReport::new("report-j0njCWKzIkitsQH4", 2),
    KeyedReport::new("report-j4aW4jFhIwjKYdJY", 1).requiring_click_through_acceptance(),
    KeyedReport::new("report-jCh7Eg7KBex9mjkd", 1),
    KeyedReport::new("report-jE6IF2pkPGlN2v2d", 3),
    KeyedReport::new("report-jKuc2m68IArKzq0t", 4),
    KeyedReport::new("report-jMbBltPB32I0CMCb", 2),
    KeyedReport::new("report-jP6wls2qHFheonvr", 2),
    KeyedReport::new("report-jSxnAo3tUDNxKzdH", 3).requiring_click_through_acceptance(),
    KeyedReport::new("report-jWMOCMsgPKDuwUPz", 1),
    KeyedReport::new("report-ji0rGbHrPdVL4vjp", 1),
    KeyedReport::new("report-jrqsTcQxraZpWrYi", 2),
    KeyedReport::new("report-jxN7ZDUbzVt6KMrh", 2),
    KeyedReport::new("report-kAP0NjviekruXzgl", 1).requiring_click_through_acceptance(),
    KeyedReport::new("report-kOqYq4G23tSP0n6r", 8),
    KeyedReport::new("report-kXjtxMhAeiPyykZR", 2),
    KeyedReport::new("report-kXmFhY73ctDidFSw", 1),
    KeyedReport::new("report-kx9mwMUQVlBamPKC", 3),
    KeyedReport::new("report-kyxa7LsVsBRY8crK", 3),
    KeyedReport::new("report-lOMjvvfRJ1znCKLl", 3),
    KeyedReport::new("report-lgKSOxcQ8pkaIw9m", 1),
    KeyedReport::new("report-lmozjOdaizHOT94L", 2),
    KeyedReport::new("report-lmqxOlRdugJGbixe", 1),
    KeyedReport::new("report-ltS2629UQyndPYrl", 2),
    KeyedReport::new("report-mS2tONnKyQGI1IEQ", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-mWujhqAOVVVzc4wh", 3),
    KeyedReport::new("report-mu1k0RToQyZW1lYQ", 10).requiring_click_through_acceptance(),
    KeyedReport::new("report-mzgi7ShXDDs84cGv", 2),
    KeyedReport::new("report-n0igy4PijhPKnsIF", 22),
    KeyedReport::new("report-n3ZlzplAztH4qEFe", 7).requiring_click_through_acceptance(),
    KeyedReport::new("report-n6NbQLqKfiylKXEs", 1),
    KeyedReport::new("report-nJT0Z2WinD3RjVSx", 3),
    KeyedReport::new("report-nM059OeyEiopTrYI", 2),
    KeyedReport::new("report-ncuaYT2mcXKxxRdd", 3),
    KeyedReport::new("report-noCL0PToBiV4yiU8", 2),
    KeyedReport::new("report-ntMbELYfqBgPj1e7", 5),
    KeyedReport::new("report-nxC25NXo3fOkPSG3", 1),
    KeyedReport::new("report-oCQtM7woxojqqtHO", 2),
    KeyedReport::new("report-oCcjqXBIWHy3KSWK", 1),
    KeyedReport::new("report-oCvIwaMbY3AkM3rz", 1),
    KeyedReport::new("report-oSb1cpkvkB2w1GDc", 1),
    KeyedReport::new("report-oYcgbv1seQVrp9tX", 1),
    KeyedReport::new("report-ocpEEFGK4WGYbaB7", 1),
    KeyedReport::new("report-olr58rqzAJGiy8o7", 3),
    KeyedReport::new("report-omCU3goUJ2zDtjbO", 1),
    KeyedReport::new("report-osDtLEuv40bG48JG", 1),
    KeyedReport::new("report-p3ufgDXkGFzJ2s7N", 2),
    KeyedReport::new("report-pMuIoxgVQUTXLcGa", 31),
    KeyedReport::new("report-ph0cHJ4iwVA7T85N", 2),
    KeyedReport::new("report-pq2I8OA5RgrnaQkZ", 3),
    KeyedReport::new("report-pwbZf2sc9XK0z0qE", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-pxnobLX5ReD3dQcR", 1),
    KeyedReport::new("report-qMaSmeX6tU9KQazK", 2),
    KeyedReport::new("report-qepmWWhWrw1X97PF", 3),
    KeyedReport::new("report-qiAAqaGiwmthtqrj", 7).requiring_click_through_acceptance(),
    KeyedReport::new("report-qixceEBYcpYqTCDM", 6),
    KeyedReport::new("report-qrgIcVpyheC5OcAs", 1),
    KeyedReport::new("report-qvOkjsXFQGG1qjU8", 2),
    KeyedReport::new("report-rMDWmYBjORsOeLLy", 1),
    KeyedReport::new("report-rRDulIpGxIDiNo9G", 2),
    KeyedReport::new("report-rY5fYsZpmJFEYyJP", 2),
    KeyedReport::new("report-rYgmKfdUALFPNLpH", 2),
    KeyedReport::new("report-rdeQ9sV6KVvQXAm0", 2),
    KeyedReport::new("report-s6TqIZNr392ei837", 2),
    KeyedReport::new("report-sOIQDUOtbMZ0CPVT", 2),
    KeyedReport::new("report-stmcllz3DAmjFOho", 2),
    KeyedReport::new("report-tLlIyjyC6gj9G8WO", 7),
    KeyedReport::new("report-tLlazxXSKkYGcjfr", 1),
    KeyedReport::new("report-tM4OILzSqSvXmk06", 3),
    KeyedReport::new("report-tNs9IIrc6Quo61yh", 9).requiring_click_through_acceptance(),
    KeyedReport::new("report-tQN2Z2hlb3pFUHXb", 6),
    KeyedReport::new("report-tauPTaW6WL8GJVpe", 1).requiring_click_through_acceptance(),
    KeyedReport::new("report-tbDAQKWwlqkR5FSH", 2),
    KeyedReport::new("report-tkDkkennACJyo947", 2),
    KeyedReport::new("report-tkZCYZo2EFRvN4CQ", 2),
    KeyedReport::new("report-tlvhUR7XnEIeWl5g", 2),
    KeyedReport::new("report-tnOKge442rb7NsU3", 2),
    KeyedReport::new("report-toXMAUq5hU4Vur08", 14),
    KeyedReport::new("report-tomrQHgeEhawiQES", 1),
    KeyedReport::new("report-tpsd0m7A0hj5wbti", 2),
    KeyedReport::new("report-u6z31Y4IJvELnSLj", 3),
    KeyedReport::new("report-u9fg024i17r0xdQR", 1),
    KeyedReport::new("report-u9ocM6OwYB2G0LY2", 1),
    KeyedReport::new("report-uF1bHH25VdfArhco", 2),
    KeyedReport::new("report-uPg7m70RzvxYIyCb", 2),
    KeyedReport::new("report-ufEN8CjKPMfO8LgV", 2),
    KeyedReport::new("report-uknD6G2Ryi8r3st1", 2),
    KeyedReport::new("report-urV2duY1cYNSkKNA", 2),
    KeyedReport::new("report-uu2aZjKAVFFl5eiS", 2),
    KeyedReport::new("report-uv1MakxlmH2o2hLO", 2),
    KeyedReport::new("report-uxerNzS4DB5rdPCo", 2),
    KeyedReport::new("report-vAguRu6AEdVKkSIk", 1),
    KeyedReport::new("report-vByqiLBXq4SVZ8ka", 2),
    KeyedReport::new("report-vStMy6lNdLhFpIQP", 1),
    KeyedReport::new("report-vWopFcAfHagL7JeS", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-vZ3odsbqWC8qmaHo", 13),
    KeyedReport::new("report-vgfbgyx4XYCEhanh", 15),
    KeyedReport::new("report-vsFjS1j7sKj9Laad", 15),
    KeyedReport::new("report-vxrKwgkgZyQh2VCm", 2),
    KeyedReport::new("report-w8DRpEhX3kWgaAQ6", 1),
    KeyedReport::new("report-wS0zhF1QtjE85yeg", 2),
    KeyedReport::new("report-wlhEcjoLMHAllcG8", 1),
    KeyedReport::new("report-wmHAjleJinaIRSYe", 4),
    KeyedReport::new("report-x8ojj9tNHOu9dp75", 5),
    KeyedReport::new("report-xiW5xMAuxgIpGA7j", 3),
    KeyedReport::new("report-xpzAaTTcNdkl5Unu", 2),
    KeyedReport::new("report-xsVIjIsKCgd6wiaU", 1),
    KeyedReport::new("report-xwQFCodDSiTDhGD5", 1),
    KeyedReport::new("report-xyc0nJFcDsfKvSV7", 9),
    KeyedReport::new("report-yAXlZy0I5WGmD1TV", 1),
    KeyedReport::new("report-yIOqFlLpFxE5im0M", 1),
    KeyedReport::new("report-yKLSWTooYgxo02rF", 2),
    KeyedReport::new("report-yLlybNTKIYnku6KT", 1),
    KeyedReport::new("report-yO6Kzy3KtcJ0I7fr", 2).requiring_click_through_acceptance(),
    KeyedReport::new("report-yZz0ZTvWGSn0WlX2", 3),
    KeyedReport::new("report-yfCv2903JMsRkyEi", 2),
    KeyedReport::new("report-zFn3ydDJOyL8kJ96", 1),
    KeyedReport::new("report-zPO5YApHRAVa3Rwl", 1),
    KeyedReport::new("report-zwmfu2DoodFPZ4bY", 5).requiring_click_through_acceptance(),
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
        // The category the record for this key discloses, or the one the class states for a
        // key whose record discloses none — see [`KeyedReport::category`].
        category: key.category,
        // The acceptance class the record for this key fixes, or the one the class states
        // for a key whose record discloses none — see [`KeyedReport::acceptance_type`]. It
        // gates nothing either way: `GetReport` requires the receipt of an acceptance of
        // every published report whatever this says
        // ([`super::ComAmazonawsArtifactArtifactState::download_authorised`]).
        acceptance_type: key.acceptance_type,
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

    /// The keys whose recorded entry STATES that its document is published under a term a
    /// downloader accepts by a click-through.
    ///
    /// Source: the `$.reports[arn="arn:aws:artifact:us-east-1::report/<id>:<version>"]
    /// .acceptanceType` divergence keys a replay of the recorded `ListReports` body reports,
    /// quoted in the issue reports under `issues/` that name them. Such a key says the
    /// recorded entry's acceptance disagrees with the `PASSTHROUGH` this class states, and
    /// `AcceptanceType` has exactly two values
    /// (`smithy_query(query="shape",shape="AcceptanceType")`), so the published value is
    /// `EXPLICIT`.
    ///
    /// Transcribed here independently of [`KEYED`], so a row that loses the acceptance class
    /// its record states — or one that claims a class no record states — fails this test
    /// rather than serving the class's value again. The ids span what the rule generalises
    /// over: publication runs from a single version to sixteen.
    const STATED_CLICK_THROUGH: &[&str] = &[
        "report-2qxiJVQcB8Y6i4h4",
        "report-3LgCBR1UcBMJrgZQ",
        "report-3WVRBLePOhJq9Ps2",
        "report-4Ti2BohPRQ2orMGi",
        "report-6an5Mwl7c0aIcuMW",
        "report-6kppaB7Xqr53biLL",
        "report-9QgRYt2G9bMBZoCM",
        "report-AJT6BTPRtqzJZcI8",
        "report-Cz5P9ecUeFN9nshB",
        "report-Dp6XRFDdEkdWzThH",
        "report-EbeSHrwSFD35VSPj",
        "report-HGvDhm69Sixsb6i5",
        "report-J5ppzAs19et6dOR0",
        "report-JUiEHe1YLyokvmOT",
        "report-KWVJzcrPHzKJhwab",
        "report-MRIuy1WmVmqjrux8",
        "report-MdhLgcBQiscT8hml",
        "report-P4znPOcS3jytpZrX",
        "report-QsSAxv9WCa68SIyV",
        "report-SKRnQ7WHSwhC3efI",
        "report-TydM32Slo2Jj0FsW",
        "report-VzFxwQ4ogqmEqb3W",
        "report-WS9XVhH5hrmfOtJS",
        "report-XTE5UzgaEMA0LjI3",
        "report-ZZ9Qlzf0gWAWHWzD",
        "report-cLy1LmDP9oRbihcU",
        "report-ch0pyOPuewNjmPUT",
        "report-dgOaKJIrRelnvZi6",
        "report-dv7twXv4bDeclrTV",
        "report-eLdiFo07BpfbFcoF",
        "report-eYzT3bFdWL0cjypK",
        "report-ebEd6KxeRf8EqWWL",
        "report-edRfnZ0cm4xfP7vZ",
        "report-h5fNSvlRyleMft3K",
        "report-iaJlwLidh8G7FH1l",
        "report-j4aW4jFhIwjKYdJY",
        "report-jSxnAo3tUDNxKzdH",
        "report-kAP0NjviekruXzgl",
        "report-mS2tONnKyQGI1IEQ",
        "report-mu1k0RToQyZW1lYQ",
        "report-n3ZlzplAztH4qEFe",
        "report-pwbZf2sc9XK0z0qE",
        "report-qiAAqaGiwmthtqrj",
        "report-tNs9IIrc6Quo61yh",
        "report-tauPTaW6WL8GJVpe",
        "report-vWopFcAfHagL7JeS",
        "report-yO6Kzy3KtcJ0I7fr",
        "report-zwmfu2DoodFPZ4bY",
    ];

    /// The keys whose recorded entry states the `category` its document is published in,
    /// quoted from the issue report that names it. `category` targets
    /// `ShortStringAttribute`, not an enum, so such a value is transcribed where a report
    /// quotes it and nowhere else — a reported divergence alone says only that the published
    /// category is some other text.
    const STATED_CATEGORY: &[(&str, &str)] = &[("report-2qxiJVQcB8Y6i4h4", ALIGNMENT_CATEGORY)];

    /// RULE: every member of a catalog entry is the value the published record states for
    /// THAT document, so a key whose record states its acceptance class or its category
    /// carries that value and a key whose record states neither carries the one this class
    /// states for such a key — never the other way round.
    #[test]
    fn a_keyed_row_carries_the_members_its_own_record_states() {
        for id in STATED_CLICK_THROUGH.iter().chain(
            STATED_CATEGORY
                .iter()
                .map(|(id, _)| id),
        ) {
            assert!(
                KEYED.iter().any(|key| key.id == *id),
                "case {id:?}: the recorded key must be a row of this class for its stated \
                 members to be served"
            );
        }

        for key in KEYED {
            let case = key.id;
            let acceptance_type = if STATED_CLICK_THROUGH.contains(&key.id) {
                ACCEPTANCE_TYPE_EXPLICIT
            } else {
                ACCEPTANCE_TYPE_PASSTHROUGH
            };
            let category = STATED_CATEGORY
                .iter()
                .find(|(id, _)| *id == key.id)
                .map_or(CERTIFICATIONS_CATEGORY, |(_, category)| *category);
            assert_eq!(
                key.acceptance_type, acceptance_type,
                "case {case:?}: acceptanceType is the value the record states for this \
                 document, expected {acceptance_type:?}, got {:?}",
                key.acceptance_type
            );
            assert_eq!(
                key.category, category,
                "case {case:?}: category is the value the record states for this document, \
                 expected {category:?}, got {:?}",
                key.category
            );
            assert!(
                !key.category.is_empty() && key.category.chars().count() <= 256,
                "case {case:?}: category targets ShortStringAttribute (@length 1..256), got \
                 {:?}",
                key.category
            );
        }
    }

    /// RULE, over the materialised rows: what the class holds per row is what the store holds
    /// for that report, so the projections read the stated value rather than a constant of
    /// the class.
    #[test]
    fn the_stored_record_of_a_keyed_row_holds_the_members_its_record_states() {
        for key in KEYED {
            let case = key.id;
            let report = keyed_row(key);
            assert_eq!(
                report.acceptance_type, key.acceptance_type,
                "case {case:?}: the stored record holds this row's acceptance class, got {:?}",
                report.acceptance_type
            );
            assert_eq!(
                report.category, key.category,
                "case {case:?}: the stored record holds this row's category, got {:?}",
                report.category
            );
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
