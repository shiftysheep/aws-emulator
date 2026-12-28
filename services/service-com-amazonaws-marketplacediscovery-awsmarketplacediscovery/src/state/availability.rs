// SPDX-License-Identifier: CC0-1.0

//! The date a catalog record STATES its product became available for fulfillment, and the
//! instant that stated date is stored as.
//!
//! `availableFromTime` is "[t]he date and time when the SaaS product became available for
//! fulfillment" (`smithy_query(query="shape",shape="SaasFulfillmentOption")`), and the arms of
//! the `FulfillmentOption` union that ship a version — a machine image, a CloudFormation
//! template — carry the member under the same documentation. It is therefore a fact about the
//! RECORD: when THAT product became fulfillable.
//!
//! So every seeded record of this catalog states the civil date it became fulfillable
//! ([`super::CatalogRow::available_from`]) and the seeder stores the instant of the stated
//! date ([`available_for_fulfillment_on`]). Neither of the two values that are not facts about
//! the product is used:
//!
//! * a value read off the CLOCK moves with every call and every boot, so a client that sorts
//!   or filters by availability, or renders "available since", would be shown the moment of
//!   its own call;
//! * a value derived from where the record SITS in the catalog moves whenever the catalog is
//!   reordered or another record is seeded before it, and makes a record's date a restatement
//!   of the catalog's layout rather than of the product.
//!
//! The rows written out one by one ([`super::BREADTH_ROWS`] and the hand-written records)
//! state their date beside the rest of what they state. The per-category tier derives its rows
//! ([`super::taxonomy_rows`]), so its date is held here per SUBJECT — the subcategory the
//! record is classified at, of which that tier seeds exactly one record — exactly as its key
//! features are ([`super::taxonomy_features`]).

/// The date the record of one subcategory states it became available for fulfillment, as
/// `(taxonomy key, the date it states)`.
///
/// Keyed by [`super::CATEGORY_TAXONOMY`]'s own key, and covering every subcategory that
/// taxonomy declares (the test below holds the two together), because the per-category tier
/// seeds one record per subcategory: a date stated here is one record's.
const SUBJECT_AVAILABLE_FROM: &[(&str, ::time::Date)] = &[
    ("operating-systems", ::time::macros::date!(2018-03-06)),
    ("storage", ::time::macros::date!(2019-11-12)),
    ("data-analytics", ::time::macros::date!(2020-02-25)),
    ("data-integration", ::time::macros::date!(2018-07-31)),
    ("data-preparation", ::time::macros::date!(2021-04-08)),
    ("data-visualization", ::time::macros::date!(2019-06-18)),
    ("network-infrastructure", ::time::macros::date!(2020-09-01)),
    ("security", ::time::macros::date!(2018-10-23)),
    ("backup-recovery", ::time::macros::date!(2021-01-19)),
    (
        "high-performance-computing",
        ::time::macros::date!(2019-02-07),
    ),
    ("migration", ::time::macros::date!(2020-05-14)),
    ("crm", ::time::macros::date!(2018-12-11)),
    (
        "collaboration-productivity",
        ::time::macros::date!(2021-07-27),
    ),
    ("e-commerce", ::time::macros::date!(2019-09-03)),
    ("human-resources", ::time::macros::date!(2020-11-17)),
    ("it-business-management", ::time::macros::date!(2018-05-29)),
    ("financial-services-data", ::time::macros::date!(2021-10-05)),
    ("market-data", ::time::macros::date!(2019-04-16)),
    ("reference-data", ::time::macros::date!(2020-07-21)),
    (
        "healthcare-life-sciences-data",
        ::time::macros::date!(2018-02-13),
    ),
    ("environmental-data", ::time::macros::date!(2021-03-02)),
    ("public-sector-data", ::time::macros::date!(2019-12-10)),
    ("telecommunications-data", ::time::macros::date!(2020-01-28)),
    ("computer-vision", ::time::macros::date!(2018-08-07)),
    (
        "natural-language-processing",
        ::time::macros::date!(2021-05-25),
    ),
    ("speech-recognition", ::time::macros::date!(2019-07-09)),
    ("structured-data-ml", ::time::macros::date!(2020-10-13)),
    ("application-development", ::time::macros::date!(2018-11-20)),
    (
        "agile-lifecycle-management",
        ::time::macros::date!(2021-02-16),
    ),
    ("monitoring", ::time::macros::date!(2019-03-26)),
    ("source-control", ::time::macros::date!(2020-06-02)),
    ("testing", ::time::macros::date!(2018-01-30)),
    ("infrastructure-as-code", ::time::macros::date!(2021-08-10)),
    ("iot-analytics", ::time::macros::date!(2019-10-22)),
    ("iot-device-management", ::time::macros::date!(2020-12-08)),
    ("iot-edge-computing", ::time::macros::date!(2018-06-19)),
    ("assessments", ::time::macros::date!(2021-11-23)),
    ("implementation", ::time::macros::date!(2019-05-07)),
    ("managed-services", ::time::macros::date!(2020-08-25)),
    ("training", ::time::macros::date!(2018-04-17)),
    ("financial-services", ::time::macros::date!(2021-06-14)),
    ("healthcare", ::time::macros::date!(2019-01-22)),
    ("media-entertainment", ::time::macros::date!(2020-03-31)),
    ("retail", ::time::macros::date!(2018-09-11)),
    ("energy", ::time::macros::date!(2021-09-07)),
    ("telecommunications", ::time::macros::date!(2019-08-27)),
    ("education-research", ::time::macros::date!(2020-04-07)),
    ("public-sector", ::time::macros::date!(2021-12-14)),
];

/// The date the record classified at `subject` states it became available for fulfillment.
///
/// Fails loudly for a subcategory this table does not state a date for, the way the features
/// of a subject do ([`super::taxonomy_features`]): a record seeded with another subject's date
/// would make a false statement about when its product became fulfillable rather than leave
/// one out.
pub(crate) fn available_from_of_subject(subject: &str) -> ::time::Date {
    SUBJECT_AVAILABLE_FROM
        .iter()
        .find(|(candidate, _)| *candidate == subject)
        .map(|(_, date)| *date)
        .expect("every subcategory of the taxonomy states the date its record became available")
}

/// The instant a record that states the civil date `date` became available for fulfillment:
/// midnight UTC of that date, as seconds since the Unix epoch.
pub(crate) fn available_for_fulfillment_on(date: ::time::Date) -> i64 {
    date.midnight().assume_utc().unix_timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use ::time::macros::date;
    use ::time::OffsetDateTime;

    /// RULE: the instant a record is stored with for a stated civil date is midnight UTC of
    /// that date — it falls on a whole day, it reads back as the very date that was stated,
    /// one date is always stored as one instant, and a later date is stored as a later
    /// instant.
    ///
    /// Rows: dates spanning what the rule generalises over — the Unix epoch day itself, a leap
    /// day and the day after it, the last day of a year and the first of the next, and a date
    /// each seeding tier of this catalog states.
    #[test]
    fn a_stated_date_is_stored_as_midnight_utc_of_that_date() {
        let dates = [
            date!(1970-01-01),
            date!(2000-02-29),
            date!(2000-03-01),
            // One date from each tier of the seeded catalog: a row of the per-category tier, a
            // hand-written record and a breadth row.
            available_from_of_subject("data-preparation"),
            date!(2021-12-31),
            date!(2022-01-01),
            date!(2022-05-17),
            date!(2024-03-29),
        ];
        let mut previous: Option<(::time::Date, i64)> = None;
        for stated in dates {
            let instant = available_for_fulfillment_on(stated);
            assert_eq!(
                instant % super::super::DAY,
                0,
                "case {stated}: a stated date is stored as midnight UTC, got {instant}"
            );
            let read_back = OffsetDateTime::from_unix_timestamp(instant)
                .unwrap_or_else(|error| panic!("case {stated}: {instant} is an instant: {error}"));
            assert_eq!(
                read_back.date(),
                stated,
                "case {stated}: the stored instant must read back as the stated date, got {}",
                read_back.date()
            );
            if let Some((earlier, earlier_instant)) = previous {
                assert!(
                    earlier_instant < instant,
                    "case {stated}: a date after {earlier} must be stored as a later instant, \
                     got {earlier_instant} and {instant}"
                );
            }
            previous = Some((stated, instant));
        }
    }

    /// RULE: every record the per-category tier seeds states a date of its own — the tier seeds
    /// one record per subcategory of the taxonomy, so every subcategory states a date, and no
    /// two of them state the same one.
    ///
    /// Rows: every subcategory [`super::super::CATEGORY_TAXONOMY`] declares, which spans the
    /// three levels of the taxonomy and all of its top-level subtrees.
    #[test]
    fn every_subject_states_a_date_of_its_own() {
        let mut stated_by: BTreeMap<::time::Date, &str> = BTreeMap::new();
        let mut subjects = 0_usize;
        for (subject, _, parent) in super::super::CATEGORY_TAXONOMY {
            if parent.is_none() {
                continue;
            }
            subjects += 1;
            let stated = available_from_of_subject(subject);
            if let Some(held) = stated_by.insert(stated, subject) {
                panic!("case {subject}: {held} already states {stated}");
            }
        }
        assert_eq!(
            subjects,
            SUBJECT_AVAILABLE_FROM.len(),
            "case the whole taxonomy: every subcategory states a date and this table states no \
             date for anything else, got {subjects} subcategories against {} stated dates",
            SUBJECT_AVAILABLE_FROM.len()
        );
    }
}
