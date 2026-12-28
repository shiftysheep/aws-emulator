// SPDX-License-Identifier: CC0-1.0

//! The LEXICAL FORM a floating-point member of a response is carried in.
//!
//! The rule under test: every `double` this service answers with reaches the wire as a
//! decimal carrying a fractional part — a whole amount reads `0.0`, `1146.0`, never `0`,
//! `1146` — while an INTEGER member keeps the digits it has. It is a property of the wire
//! rather than of any one operation, so it is asserted over several operations and over
//! every money member each of them reports: a reservation's `FixedPrice`, its `UsagePrice`
//! and its `RecurringCharges[].RecurringChargeAmount`, which are whole amounts for exactly
//! the payment options that charge nothing in that slot.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts (the shared harness in [`crate::harness`]), so the text inspected is the text a
//! client reads.

use crate::harness::{params, Emulator, Reply};

/// The money members a reservation and an offering report, every one of them a modelled
/// `double` (`smithy_query(query="shape",shape="ReservedCacheNodesOffering,RecurringCharge")`:
/// `FixedPrice`, `UsagePrice` and `RecurringChargeAmount` all target `Double`).
const MONEY_MEMBERS: [&str; 3] = ["FixedPrice", "UsagePrice", "RecurringChargeAmount"];

/// `Duration`, the member that pins the other half of the rule: it targets `Integer`
/// (`smithy_query(query="shape",shape="ReservedCacheNodesOffering")`), so it is reported as
/// the digits of its value and is NOT given a fractional part.
const INTEGER_MEMBER: &str = "Duration";

/// Whether `text` is a decimal with a fractional part: a number, a point, and at least one
/// digit after it. This is the form AWS renders a `double` in an XML body as, and the one
/// Rust's own rendering of a whole value drops.
fn carries_a_fractional_part(text: &str) -> bool {
    text.parse::<f64>().is_ok()
        && text
            .split_once('.')
            .is_some_and(|(_, fraction)| !fraction.is_empty())
}

/// Assert the rule over one reply: every money member carries a fractional part, the
/// integer member carries none, and the reply reported some priced record at all.
fn assert_decimal_form(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the call must succeed, got {} {}",
        reply.status, reply.body
    );
    for member in MONEY_MEMBERS {
        let values = reply.all(member);
        assert!(
            !values.is_empty(),
            "case {case:?}: expected the reply to report {member}, got {}",
            reply.body
        );
        for value in values {
            assert!(
                carries_a_fractional_part(value),
                "case {case:?}: expected {member} as a decimal with a fractional part, got \
                 {value:?}"
            );
        }
    }
    for value in reply.all(INTEGER_MEMBER) {
        assert!(
            value.parse::<i64>().is_ok(),
            "case {case:?}: expected {INTEGER_MEMBER} as the digits of an integer, got {value:?}"
        );
    }
}

/// Every price the published offering catalog reports is a decimal with a fractional part,
/// whichever slot of the catalog it comes from.
#[tokio::test]
async fn every_published_price_carries_a_fractional_part() {
    let emulator = Emulator::new();
    // The rows differ along what the rule generalises over: the PAYMENT OPTION (which
    // decides which of the three amounts is the whole value zero — nothing up front, or
    // nothing recurring), the node type (so the amounts differ in magnitude and in how many
    // fractional digits they already have), the cache engine the offering is sold for, and
    // the reservation term.
    let rows: [(&str, &[(&str, &str)]); 7] = [
        (
            "nothing paid up front, so FixedPrice is the whole value zero",
            &[
                ("CacheNodeType", "cache.r6g.large"),
                ("ProductDescription", "redis"),
                ("OfferingType", "No Upfront"),
            ],
        ),
        (
            "the whole term paid up front, so the recurring charge is the whole value zero",
            &[
                ("CacheNodeType", "cache.r6g.large"),
                ("ProductDescription", "redis"),
                ("OfferingType", "All Upfront"),
            ],
        ),
        (
            "half up front, so both amounts are charged",
            &[
                ("CacheNodeType", "cache.r6g.large"),
                ("ProductDescription", "redis"),
                ("OfferingType", "Partial Upfront"),
            ],
        ),
        (
            "the smallest node type, whose amounts are the smallest the catalog prices",
            &[
                ("CacheNodeType", "cache.t3.micro"),
                ("ProductDescription", "redis"),
            ],
        ),
        (
            "the Memcached catalog",
            &[
                ("CacheNodeType", "cache.m5.large"),
                ("ProductDescription", "memcached"),
            ],
        ),
        (
            "the Valkey catalog over the one-year term",
            &[
                ("CacheNodeType", "cache.m7g.xlarge"),
                ("ProductDescription", "valkey"),
                ("Duration", "1"),
            ],
        ),
        (
            "the three-year term",
            &[
                ("CacheNodeType", "cache.r5.2xlarge"),
                ("ProductDescription", "redis"),
                ("Duration", "94608000"),
            ],
        ),
    ];

    for (case, filter) in rows {
        let reply = emulator
            .call("DescribeReservedCacheNodesOfferings", &params(filter))
            .await;
        assert_decimal_form(case, &reply);
    }
}

/// The rule is the WIRE's, not one handler's: a reservation bought from the catalog reports
/// its prices in the same form, from two further operations.
#[tokio::test]
async fn a_purchased_reservation_reports_its_prices_in_the_same_form() {
    let emulator = Emulator::new();
    let catalog = emulator
        .call(
            "DescribeReservedCacheNodesOfferings",
            &params(&[
                ("CacheNodeType", "cache.r6g.large"),
                ("ProductDescription", "redis"),
                ("OfferingType", "No Upfront"),
            ]),
        )
        .await;
    assert_decimal_form("the offering a reservation is bought from", &catalog);
    let offering_id = catalog
        .text("ReservedCacheNodesOfferingId")
        .expect("the catalog reports an offering id")
        .to_string();

    let purchased = emulator
        .call(
            "PurchaseReservedCacheNodesOffering",
            &params(&[
                ("ReservedCacheNodesOfferingId", offering_id.as_str()),
                ("ReservedCacheNodeId", "decimal-form-reservation"),
            ]),
        )
        .await;
    assert_decimal_form("the purchase's own answer", &purchased);

    let read_back = emulator
        .call(
            "DescribeReservedCacheNodes",
            &params(&[("ReservedCacheNodeId", "decimal-form-reservation")]),
        )
        .await;
    assert_decimal_form("the reservation read back", &read_back);
}
