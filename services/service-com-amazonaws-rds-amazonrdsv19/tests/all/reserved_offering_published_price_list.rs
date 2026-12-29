// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PRICE LIST the reserved DB instance offering catalogue is
//! published from.
//!
//! RULE: `DescribeReservedDBInstancesOfferings` is a pure reference read, so every money member
//! of a row — `FixedPrice` ("the fixed price charged for this offering"), `UsagePrice` and
//! `RecurringCharges` — is the PUBLISHED price of that (DB instance class, product description,
//! term, payment option, deployment shape) tuple, read from the service's price list, and never
//! a figure computed from the request or from the hardware the class happens to carry. The
//! catalogue publishes both reservation terms, each with its own price, so a selection on the
//! three-year term (`Duration` is "the duration of the offering in seconds") answers three-year
//! rows and not one-year rows wearing a three-year label.
//!
//! The sibling suites own the neighbouring halves: `reserved_offering_prices` pins which
//! published dimension moves a price and in which direction, `reserved_offering_product_catalog`
//! pins which engines the catalogue publishes, `reserved_offering_catalog_reference_data` pins
//! that the catalogue is complete and run-stable, and `reserved_db_instances` pins the selection
//! members, the faults and the purchase. What is pinned HERE is the price itself: which figure a
//! named cell answers with.
//!
//! The table below spans what the rule generalises over — a burstable, a general-purpose and a
//! memory-optimised class across two processor families and three sizes, crossed with the two
//! Aurora and community-licensed engines, a commercially licensed edition under a licence the
//! account brings and one whose licence the price covers, an engine managed on a customer-owned
//! host, both published terms, all three payment options and both deployment shapes. Two cells
//! are the ones the issue that prompted this suite cited; seven it did not.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    published_term_price, OFFERING_TYPE_ALL_UPFRONT, OFFERING_TYPE_NO_UPFRONT,
    OFFERING_TYPE_PARTIAL_UPFRONT, RESERVED_CURRENCY_CODE, RESERVED_OFFERING_TERM_PRICE_USD,
    RESERVED_TERM_ONE_YEAR, RESERVED_TERM_THREE_YEARS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, optional_text, subtrees, text};

/// One offering's money members, as the report answers them.
#[derive(Debug, Clone, PartialEq)]
struct Charged {
    description: String,
    duration: i32,
    offering_type: String,
    multi_az: String,
    fixed_price: f64,
    usage_price: f64,
    currency_code: String,
    recurring_charge_amount: f64,
    recurring_charge_frequency: String,
}

/// One numeric member of a reported entry.
fn number(case: &str, entry: &str, member: &str) -> f64 {
    let reported = text(entry, member);
    reported.parse().unwrap_or_else(|_| {
        panic!("case {case:?}: {member} must be a number, got {reported:?} in {entry}")
    })
}

/// Every `<ReservedDBInstancesOffering>` of a response body, in the order it was reported.
fn charged(case: &str, body: &str) -> Vec<Charged> {
    subtrees(body, "ReservedDBInstancesOffering")
        .into_iter()
        .map(|entry| Charged {
            description: text(&entry, "ProductDescription"),
            duration: text(&entry, "Duration").parse().unwrap_or_else(|_| {
                panic!("case {case:?}: Duration must be a count of seconds, got {entry}")
            }),
            offering_type: text(&entry, "OfferingType"),
            multi_az: text(&entry, "MultiAZ"),
            fixed_price: number(case, &entry, "FixedPrice"),
            usage_price: number(case, &entry, "UsagePrice"),
            currency_code: text(&entry, "CurrencyCode"),
            recurring_charge_amount: number(case, &entry, "RecurringChargeAmount"),
            recurring_charge_frequency: text(&entry, "RecurringChargeFrequency"),
        })
        .collect()
}

/// Every page of the report `params` asks for, followed to the end through its `Marker`.
///
/// The catalogue is bounded reference data and a page carries a hundred rows, so the walk is
/// bounded; the cap makes a marker that never clears fail rather than hang.
async fn report(router: &MultiServiceRouter, case: &str, params: &[(&str, String)]) -> Vec<Charged> {
    let mut collected: Vec<Charged> = Vec::new();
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
        collected.extend(charged(case, &body));
        marker = optional_text(&body, "Marker");
        if marker.is_none() {
            return collected;
        }
    }
    panic!("case {case:?}: the offering report never finished paging");
}

/// The one offering of the cell named, read over the wire.
///
/// `ProductDescription` is a CONTAINMENT filter ("the results show offerings that partially
/// match the filter value"), so the row whose description is exactly the one asked for is
/// selected out of the answer.
async fn offering_at(router: &MultiServiceRouter, case: &str, cell: &Cell) -> Charged {
    let reported = report(
        router,
        case,
        &[
            ("DBInstanceClass", cell.class.to_string()),
            ("ProductDescription", cell.description.to_string()),
            ("Duration", cell.duration.to_string()),
            ("OfferingType", cell.offering_type.to_string()),
            ("MultiAZ", cell.multi_az.to_string()),
        ],
    )
    .await;
    let mut exact: Vec<Charged> = reported
        .iter()
        .filter(|row| row.description == cell.description)
        .cloned()
        .collect();
    assert_eq!(
        exact.len(),
        1,
        "case {case:?}: expected exactly one published offering of the cell, got {reported:?}"
    );
    exact.remove(0)
}

/// One named cell of the price list, with the figures the list publishes for it.
struct Cell {
    case: &'static str,
    class: &'static str,
    description: &'static str,
    duration: i32,
    offering_type: &'static str,
    multi_az: bool,
    /// `FixedPrice` — the upfront charge, in whole US dollars.
    fixed_price: f64,
    /// `RecurringCharge$RecurringChargeAmount` — the hourly charge.
    recurring_charge_amount: f64,
}

/// The named cells, written as LITERALS so a drift in the published price list fails this test
/// rather than moving with it.
///
/// Source: the service's published price list (`state::RESERVED_OFFERING_TERM_PRICE_USD`, one
/// price per published class and engine for a one-year Single-AZ reservation) together with the
/// published relations the other dimensions are offered under — the three-year term's multiple
/// of the one-year price, the share of the term each payment option charges upfront and hourly,
/// and the two DB instances a Multi-AZ deployment covers. Each row states the figure the cell
/// answers with, which is what a client prices a reservation against.
const CELLS: &[Cell] = &[
    // The two cells the issue cited: a memory-optimised class running the Aurora MySQL engine
    // and the same class running a community-licensed one.
    Cell {
        case: "the one-year partly prepaid Aurora MySQL offering",
        class: "db.r5.large",
        description: "aurora-mysql",
        duration: RESERVED_TERM_ONE_YEAR,
        offering_type: OFFERING_TYPE_PARTIAL_UPFRONT,
        multi_az: false,
        fixed_price: 707.0,
        recurring_charge_amount: 0.081,
    },
    Cell {
        case: "the prepaid variant of that same offering",
        class: "db.r5.large",
        description: "aurora-mysql",
        duration: RESERVED_TERM_ONE_YEAR,
        offering_type: OFFERING_TYPE_ALL_UPFRONT,
        multi_az: false,
        fixed_price: 1385.0,
        recurring_charge_amount: 0.0,
    },
    Cell {
        case: "the one-year partly prepaid offering of a community-licensed engine",
        class: "db.r5.large",
        description: "mariadb",
        duration: RESERVED_TERM_ONE_YEAR,
        offering_type: OFFERING_TYPE_PARTIAL_UPFRONT,
        multi_az: false,
        fixed_price: 578.0,
        recurring_charge_amount: 0.066,
    },
    Cell {
        case: "the three-year prepaid offering of that same engine",
        class: "db.r5.large",
        description: "mariadb",
        duration: RESERVED_TERM_THREE_YEARS,
        offering_type: OFFERING_TYPE_ALL_UPFRONT,
        multi_az: false,
        fixed_price: 2287.0,
        recurring_charge_amount: 0.0,
    },
    // Cells the issue did not cite: the smallest burstable class billed wholly by the hour,
    // the largest published class on a prepaid-in-part three-year Multi-AZ term, a
    // Graviton-generation class prepaid for a Multi-AZ deployment, a burstable class of the
    // other processor family on the three-year hourly term, and an engine managed on a
    // customer-owned host.
    Cell {
        case: "a burstable class billed wholly by the hour",
        class: "db.t3.micro",
        description: "mysql",
        duration: RESERVED_TERM_ONE_YEAR,
        offering_type: OFFERING_TYPE_NO_UPFRONT,
        multi_az: false,
        fixed_price: 0.0,
        recurring_charge_amount: 0.010,
    },
    Cell {
        case: "the largest published class, three years, Multi-AZ, partly prepaid",
        class: "db.m5.xlarge",
        description: "sqlserver-ee(li)",
        duration: RESERVED_TERM_THREE_YEARS,
        offering_type: OFFERING_TYPE_PARTIAL_UPFRONT,
        multi_az: true,
        fixed_price: 8114.0,
        recurring_charge_amount: 0.309,
    },
    Cell {
        case: "a Graviton-generation class, prepaid, Multi-AZ",
        class: "db.r6g.large",
        description: "postgresql",
        duration: RESERVED_TERM_ONE_YEAR,
        offering_type: OFFERING_TYPE_ALL_UPFRONT,
        multi_az: true,
        fixed_price: 2237.0,
        recurring_charge_amount: 0.0,
    },
    Cell {
        case: "a burstable Graviton class on the three-year hourly term",
        class: "db.t4g.micro",
        description: "oracle-se2",
        duration: RESERVED_TERM_THREE_YEARS,
        offering_type: OFFERING_TYPE_NO_UPFRONT,
        multi_az: false,
        fixed_price: 0.0,
        recurring_charge_amount: 0.008,
    },
    Cell {
        case: "an engine managed on a customer-owned host, Multi-AZ, partly prepaid",
        class: "db.m6g.large",
        description: "custom-oracle-ee(li)",
        duration: RESERVED_TERM_ONE_YEAR,
        offering_type: OFFERING_TYPE_PARTIAL_UPFRONT,
        multi_az: true,
        fixed_price: 1365.0,
        recurring_charge_amount: 0.156,
    },
];

// ---------------------------------------------------------------------------
// Rule 1: a cell answers the price the list publishes for it
// ---------------------------------------------------------------------------

/// Every named cell answers with the published figures: the upfront charge, the hourly charge,
/// the currency it is quoted in, and the zero `UsagePrice` of capacity the reservation has
/// already paid for.
#[tokio::test]
async fn every_named_cell_answers_the_published_price() {
    let router = emulator();

    for cell in CELLS {
        let case = format!(
            "{}: {} / {} / {}s / {} / MultiAZ {}",
            cell.case, cell.class, cell.description, cell.duration, cell.offering_type, cell.multi_az
        );
        let reported = offering_at(&router, &case, cell).await;
        assert_eq!(
            reported.fixed_price, cell.fixed_price,
            "case {case:?}: expected the published upfront charge {}, got {}",
            cell.fixed_price, reported.fixed_price
        );
        assert_eq!(
            reported.recurring_charge_amount, cell.recurring_charge_amount,
            "case {case:?}: expected the published hourly charge {}, got {}",
            cell.recurring_charge_amount, reported.recurring_charge_amount
        );
        assert_eq!(
            reported.usage_price, 0.0,
            "case {case:?}: expected a zero UsagePrice, got {reported:?}"
        );
        assert_eq!(
            reported.currency_code, RESERVED_CURRENCY_CODE,
            "case {case:?}: expected the published currency, got {reported:?}"
        );
        assert_eq!(
            reported.recurring_charge_frequency, "Hourly",
            "case {case:?}: expected the recurring charge to be billed hourly, got {reported:?}"
        );
    }
}

/// The price is the LIST's and not the hardware's: two DB instance classes of the same size in
/// the same family generation but on different processor families are priced apart, for every
/// engine the list prices — which a price computed from the class's vCPU count could not be.
#[test]
fn classes_of_equal_size_carry_their_own_published_prices() {
    for (processor, other) in [("db.t3.micro", "db.t4g.micro"), ("db.m5.large", "db.m6g.large")] {
        for (description, _) in RESERVED_OFFERING_TERM_PRICE_USD {
            let case = format!("{processor} against {other} for {description}");
            let one = published_term_price(processor, description, RESERVED_TERM_ONE_YEAR, false);
            let two = published_term_price(other, description, RESERVED_TERM_ONE_YEAR, false);
            assert!(
                one.is_some() && two.is_some(),
                "case {case:?}: both classes are priced, got {one:?} and {two:?}"
            );
            assert_ne!(
                one, two,
                "case {case:?}: expected each class its own published price, got {one:?} for both"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 2: both published terms are priced, and a term selection answers that term
// ---------------------------------------------------------------------------

/// A selection on the three-year term answers three-year rows only, a selection on the one-year
/// term answers one-year rows only, and the three-year row of a cell is priced above its
/// one-year row — so the longer term exists in the catalogue as a term of its own rather than
/// as a one-year price wearing another label. Both spellings of a term, "in years or seconds",
/// select the same rows.
#[tokio::test]
async fn each_published_term_is_selectable_and_priced_on_its_own() {
    let router = emulator();

    for (class, description) in [
        ("db.r5.large", "mariadb"),
        ("db.r5.large", "aurora-mysql"),
        ("db.m6g.large", "sqlserver-se(li)"),
    ] {
        for (duration, years) in [
            (RESERVED_TERM_ONE_YEAR, "1"),
            (RESERVED_TERM_THREE_YEARS, "3"),
        ] {
            let case = format!("{class} / {description} / {duration}s");
            let in_seconds = report(
                &router,
                &case,
                &[
                    ("DBInstanceClass", class.to_string()),
                    ("ProductDescription", description.to_string()),
                    ("Duration", duration.to_string()),
                ],
            )
            .await;
            let in_years = report(
                &router,
                &case,
                &[
                    ("DBInstanceClass", class.to_string()),
                    ("ProductDescription", description.to_string()),
                    ("Duration", years.to_string()),
                ],
            )
            .await;
            assert_eq!(
                in_seconds, in_years,
                "case {case:?}: a term spelled in years selects the rows the same term in \
                 seconds selects"
            );
            assert!(
                !in_seconds.is_empty(),
                "case {case:?}: the catalogue publishes this term"
            );
            for row in &in_seconds {
                assert_eq!(
                    row.duration, duration,
                    "case {case:?}: expected the term asked for, got {row:?}"
                );
            }
        }

        // The three-year row of one cell is a price of its own, above the one-year row it is
        // compared against.
        for offering_type in [OFFERING_TYPE_PARTIAL_UPFRONT, OFFERING_TYPE_ALL_UPFRONT] {
            let case = format!("{class} / {description} / {offering_type}");
            let mut terms: Vec<f64> = Vec::new();
            for duration in [RESERVED_TERM_ONE_YEAR, RESERVED_TERM_THREE_YEARS] {
                let cell = Cell {
                    case: "",
                    class,
                    description,
                    duration,
                    offering_type,
                    multi_az: false,
                    fixed_price: 0.0,
                    recurring_charge_amount: 0.0,
                };
                let row = offering_at(&router, &case, &cell).await;
                terms.push(row.fixed_price);
            }
            assert!(
                terms[1] > terms[0],
                "case {case:?}: expected the three-year commitment to carry the larger upfront \
                 charge, got {} against {}",
                terms[1],
                terms[0]
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 3: the price is the cell's, not the request's
// ---------------------------------------------------------------------------

/// One cell answers the same money however the request narrowed to it — by the exact product
/// description or by a value it only partially matches, with the deployment shape filtered or
/// left out, and with the term spelled in years or in seconds.
#[tokio::test]
async fn one_cell_is_priced_the_same_however_the_request_asks_for_it() {
    let router = emulator();
    let case = "db.r5.large / aurora-mysql / one year / Partial Upfront / Single-AZ";

    let narrowed = offering_at(
        &router,
        case,
        &Cell {
            case,
            class: "db.r5.large",
            description: "aurora-mysql",
            duration: RESERVED_TERM_ONE_YEAR,
            offering_type: OFFERING_TYPE_PARTIAL_UPFRONT,
            multi_az: false,
            fixed_price: 0.0,
            recurring_charge_amount: 0.0,
        },
    )
    .await;

    // Asked for by a filter value the description only partially matches, with no deployment
    // filter and the term spelled in years.
    let partially_matched = report(
        &router,
        case,
        &[
            ("DBInstanceClass", "db.r5.large".to_string()),
            ("ProductDescription", "aurora".to_string()),
            ("Duration", "1".to_string()),
            ("OfferingType", OFFERING_TYPE_PARTIAL_UPFRONT.to_string()),
        ],
    )
    .await;
    let same: Vec<Charged> = partially_matched
        .into_iter()
        .filter(|row| row.description == "aurora-mysql" && row.multi_az == "false")
        .collect();
    assert_eq!(
        same,
        vec![narrowed],
        "case {case:?}: expected the same published row however the request narrowed to it"
    );
}

/// Every published price is quoted at the published granularity: an upfront charge in whole US
/// dollars and an hourly charge in thousandths of a dollar, across a whole class of the
/// catalogue rather than one row.
#[tokio::test]
async fn every_published_price_is_quoted_at_the_published_granularity() {
    let router = emulator();
    let case = "every offering of db.r5.large";
    let reported = report(
        &router,
        case,
        &[("DBInstanceClass", "db.r5.large".to_string())],
    )
    .await;
    assert!(
        reported.len() > 100,
        "case {case:?}: expected the whole published catalogue of one class, got {} rows",
        reported.len()
    );

    for row in &reported {
        assert_eq!(
            row.fixed_price.fract(),
            0.0,
            "case {case:?}: an upfront charge is quoted in whole dollars, got {row:?}"
        );
        let thousandths = row.recurring_charge_amount * 1_000.0;
        assert!(
            (thousandths - thousandths.round()).abs() < 1e-6,
            "case {case:?}: an hourly charge is quoted in thousandths of a dollar, got {row:?}"
        );
        assert!(
            row.fixed_price >= 0.0 && row.recurring_charge_amount >= 0.0,
            "case {case:?}: no published charge is negative, got {row:?}"
        );
    }
}
