// SPDX-License-Identifier: CC0-1.0

//! The SHAPE of every identifier this service mints in UUID form.
//!
//! THE RULE: an identifier this front door hands a caller in the 8-4-4-4-12 UUID form is a
//! CANONICAL RFC 4122 VERSION-4 UUID — the version nibble (the first of the third group) is
//! `4` and the variant nibble (the first of the fourth group) is one of `8`, `9`, `a` or `b`.
//! A UUID carries its version and variant in those two places, so a client that validates an
//! id, or that parses it and writes it back into the member it came from before sending it on
//! (a `ReservedDBInstancesOfferingId` to `PurchaseReservedDBInstancesOffering`, a `LeaseId`
//! into the report's own filter), only round-trips a value whose version is one a generator
//! defines. Raw digest bytes written out as hexadecimal declare whatever the digest happens to
//! spell, which for most seeds is a version no generator defines at all.
//!
//! Two further properties hold with it, and are asserted here because they are what the id is
//! FOR: the id of one resource is STABLE (two reads report the same value), and two resources
//! never share one.
//!
//! The table spans what the rule generalises over — both ways this service mints such an id:
//!
//! * a reference-data id DERIVED from what its row IS (`ReservedDBInstancesOfferingId`), over
//!   rows differing in DB instance class, product description, reservation term, payment option
//!   and deployment shape;
//! * an id minted for a CALLER's new record off the store's own counter
//!   (`ReservedDBInstanceId`), and one derived from that record's ARN (`LeaseId`).
//!
//! Every call goes over the wire through the harness `db_instances.rs` keeps, and every
//! assertion reads the XML the emulator answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, optional_text, subtrees, text};

/// How long the canonical hyphenated form of a UUID is: `8-4-4-4-12` hexadecimal digits with
/// four hyphens.
const HYPHENATED_LENGTH: usize = 36;

/// The version nibble an RFC 4122 version-4 UUID carries, at the head of the third group.
const VERSION_4: char = '4';

/// The variant nibbles RFC 4122 defines, at the head of the fourth group: the two top bits of
/// that nibble are `10`, which is `8`, `9`, `a` or `b` written in hexadecimal.
const RFC_VARIANTS: [char; 4] = ['8', '9', 'a', 'b'];

/// Assert that `value` is a canonical RFC 4122 version-4 UUID, naming the case and the value.
fn assert_version_4_uuid(case: &str, member: &str, value: &str) {
    assert_eq!(
        value.len(),
        HYPHENATED_LENGTH,
        "case {case:?}: expected {member} in the hyphenated 8-4-4-4-12 UUID form, got {value:?}"
    );
    let groups: Vec<&str> = value.split('-').collect();
    assert_eq!(
        groups.iter().map(|group| group.len()).collect::<Vec<_>>(),
        vec![8, 4, 4, 4, 12],
        "case {case:?}: expected {member} in the hyphenated 8-4-4-4-12 UUID form, got {value:?}"
    );
    assert!(
        groups
            .iter()
            .all(|group| group.chars().all(|digit| digit.is_ascii_hexdigit()
                && !digit.is_ascii_uppercase())),
        "case {case:?}: expected {member} in lowercase hexadecimal, got {value:?}"
    );
    let version = groups[2].chars().next().unwrap_or_default();
    assert_eq!(
        version, VERSION_4,
        "case {case:?}: expected {member} to declare UUID version {VERSION_4}, got {version:?} \
         in {value:?}"
    );
    let variant = groups[3].chars().next().unwrap_or_default();
    assert!(
        RFC_VARIANTS.contains(&variant),
        "case {case:?}: expected {member} to declare one of the RFC 4122 variants \
         {RFC_VARIANTS:?}, got {variant:?} in {value:?}"
    );
}

/// One row of the published offering catalogue, reduced to the members this suite reads.
#[derive(Debug, Clone)]
struct Offering {
    id: String,
    class: String,
    description: String,
    duration: String,
    offering_type: String,
    multi_az: String,
}

impl Offering {
    /// The case name an assertion failure names this row by: what the row IS, which is what
    /// its id is derived from.
    fn case(&self) -> String {
        format!(
            "{} {} {}s {} multi-az={}",
            self.class, self.description, self.duration, self.offering_type, self.multi_az
        )
    }
}

/// Every offering the report answers for `params`, followed to the end through its `Marker`.
///
/// The catalogue is bounded reference data, so the walk terminates; the cap makes a marker that
/// never clears fail rather than hang.
async fn offerings(
    router: &MultiServiceRouter,
    case: &str,
    params: &[(&str, String)],
) -> Vec<Offering> {
    let mut collected: Vec<Offering> = Vec::new();
    let mut marker: Option<String> = None;
    for _ in 0..64 {
        let mut asked: Vec<(&str, String)> = params.to_vec();
        if let Some(marker) = &marker {
            asked.push(("Marker", marker.clone()));
        }
        let body = expect_ok(
            case,
            call(router, "DescribeReservedDBInstancesOfferings", &asked).await,
        );
        collected.extend(
            subtrees(&body, "ReservedDBInstancesOffering")
                .into_iter()
                .map(|entry| Offering {
                    id: text(&entry, "ReservedDBInstancesOfferingId"),
                    class: text(&entry, "DBInstanceClass"),
                    description: text(&entry, "ProductDescription"),
                    duration: text(&entry, "Duration"),
                    offering_type: text(&entry, "OfferingType"),
                    multi_az: text(&entry, "MultiAZ"),
                }),
        );
        marker = optional_text(&body, "Marker");
        if marker.is_none() {
            return collected;
        }
    }
    panic!("case {case:?}: the offering report never finished paging");
}

/// One SELECTION of the catalogue the rule is asserted over: a slice differing along the
/// dimensions a row's id is derived from.
struct Selection {
    case: &'static str,
    params: &'static [(&'static str, &'static str)],
}

/// The slices read below. Each selects a different part of the published matrix, so the rows
/// the rule is checked on differ in class, engine, term, payment option and deployment shape
/// rather than being one row read five times.
const SELECTIONS: &[Selection] = &[
    Selection {
        case: "every offering of one memory-optimised class",
        params: &[("DBInstanceClass", "db.r5.large")],
    },
    Selection {
        case: "every offering of one burstable class",
        params: &[("DBInstanceClass", "db.t3.micro")],
    },
    Selection {
        case: "the three-year, all-upfront offerings of every class and engine",
        params: &[("Duration", "3"), ("OfferingType", "All Upfront")],
    },
    Selection {
        case: "the one-year, no-upfront Multi-AZ offerings",
        params: &[
            ("Duration", "31536000"),
            ("OfferingType", "No Upfront"),
            ("MultiAZ", "true"),
        ],
    },
];

#[tokio::test]
async fn every_published_offering_id_is_a_version_4_uuid() {
    let router = emulator();

    let mut seen: Vec<(String, String)> = Vec::new();
    for selection in SELECTIONS {
        let params: Vec<(&str, String)> = selection
            .params
            .iter()
            .map(|(name, value)| (*name, (*value).to_string()))
            .collect();
        let rows = offerings(&router, selection.case, &params).await;
        assert!(
            !rows.is_empty(),
            "case {:?}: the catalogue must publish offerings for this selection",
            selection.case
        );
        for row in &rows {
            let case = format!("{}: {}", selection.case, row.case());
            assert_version_4_uuid(&case, "ReservedDBInstancesOfferingId", &row.id);
            // Two rows of the catalogue never share one id, and the id of one row is the same
            // value whichever selection reported it.
            if let Some((_, other)) = seen
                .iter()
                .find(|(id, other)| *id == row.id && *other != row.case())
            {
                panic!(
                    "case {case:?}: the id {:?} is also published for a different offering \
                     ({other:?})",
                    row.id
                );
            }
            seen.push((row.id.clone(), row.case()));
        }
    }

    // The same row read a second time reports the same id: a derived id is what lets a caller
    // keep one.
    let first = offerings(
        &router,
        "one class, read twice",
        &[("DBInstanceClass", "db.m5.large".to_string())],
    )
    .await;
    let again = offerings(
        &router,
        "one class, read twice",
        &[("DBInstanceClass", "db.m5.large".to_string())],
    )
    .await;
    let ids = |rows: &[Offering]| -> Vec<String> { rows.iter().map(|row| row.id.clone()).collect() };
    assert_eq!(
        ids(&first),
        ids(&again),
        "case \"one class, read twice\": a published offering id is the same on every read"
    );
}

#[tokio::test]
async fn a_purchased_reservation_mints_version_4_lease_and_reservation_ids() {
    let router = emulator();

    // Two purchases, so the ids minted for two records of the same kind are compared against
    // each other as well as against the rule: one off a one-year offering, one off a
    // three-year offering of another class and engine.
    let picked = offerings(
        &router,
        "the offerings a purchase is made from",
        &[("OfferingType", "All Upfront".to_string())],
    )
    .await;
    let one_year = picked
        .iter()
        .find(|row| row.duration == "31536000")
        .expect("the catalogue publishes a one-year offering");
    let three_year = picked
        .iter()
        .find(|row| row.duration == "94608000" && row.class != one_year.class)
        .expect("the catalogue publishes a three-year offering of another class");

    let mut minted: Vec<String> = Vec::new();
    for offering in [one_year, three_year] {
        let case = format!("a purchase of {}", offering.case());
        // The purchase names no `ReservedDBInstanceId`, so the service mints the reservation's
        // own identifier.
        let purchased = expect_ok(
            &case,
            call(
                &router,
                "PurchaseReservedDBInstancesOffering",
                &[("ReservedDBInstancesOfferingId", offering.id.clone())],
            )
            .await,
        );
        let reservation_id = text(&purchased, "ReservedDBInstanceId");
        assert_version_4_uuid(&case, "ReservedDBInstanceId", &reservation_id);
        let lease_id = text(&purchased, "LeaseId");
        assert_version_4_uuid(&case, "LeaseId", &lease_id);
        assert_ne!(
            reservation_id, lease_id,
            "case {case:?}: a reservation and its lease are two identities"
        );
        for id in [&reservation_id, &lease_id] {
            assert!(
                !minted.contains(id),
                "case {case:?}: the id {id:?} was already minted for another record"
            );
            minted.push(id.clone());
        }

        // The ids a purchase reported are the ids the report keeps reporting for that
        // reservation: both are derived rather than drawn anew per read.
        let reported = expect_ok(
            &case,
            call(
                &router,
                "DescribeReservedDBInstances",
                &[("ReservedDBInstanceId", reservation_id.clone())],
            )
            .await,
        );
        assert_eq!(
            text(&reported, "LeaseId"),
            lease_id,
            "case {case:?}: expected the report to keep the lease id the purchase minted, got \
             {reported}"
        );
        assert_eq!(
            text(&reported, "ReservedDBInstanceId"),
            reservation_id,
            "case {case:?}: expected the report to keep the reservation id the purchase minted, \
             got {reported}"
        );
    }
}
