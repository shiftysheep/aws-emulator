// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the reserved DB instance offering catalogue as REFERENCE DATA.
//!
//! RULE: a catalogue an operation publishes rather than a caller creates
//! (`DescribeReservedDBInstancesOfferings` "lists available reserved DB instance offerings")
//! is service-published data derived once from the dimensions it is published along — the DB
//! instance class, the product description, the term, the payment option and the deployment
//! shape. So it is COMPLETE over the cross product of those dimensions, it is the SAME in
//! every call and in every run of the emulator, and every row is ADDRESSABLE by the
//! `ReservedDBInstancesOfferingId` it carries, which is what lets a caller read a price in one
//! call and purchase that offering in the next.
//!
//! The sibling suites own the neighbouring halves: `reserved_db_instances` pins the selection
//! members, the pagination bounds, the modelled faults and the purchase that charges an
//! offering's price, `reserved_offering_prices` pins which published dimension moves a price
//! and in which direction, and `reserved_offering_product_catalog` pins which engines the
//! catalogue publishes and how each is spelled. What is pinned HERE is that the catalogue is
//! reference data at all: complete, run-stable and addressable.
//!
//! The table below spans what the rule generalises over — a burstable, a general-purpose and
//! a memory-optimised DB instance class in two sizes and across two processor families,
//! crossed with a community-licensed engine, both Aurora engines, a Marketplace-licensed one,
//! a commercially licensed edition under a licence the account brings and under one the
//! price covers, an engine managed on a customer-owned host and a Developer edition — the
//! two cells the issue that prompted this suite cited among them, and eight it did not.

use std::collections::BTreeSet;

use service_com_amazonaws_rds_amazonrdsv19::state::{
    reserved_product_descriptions, RESERVED_DB_INSTANCE_CLASSES, RESERVED_OFFERING_TYPES,
    RESERVED_TERMS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, optional_text, subtrees, text};

/// One cell of the catalogue's matrix: the DB instance class and the product description every
/// term, payment option and deployment shape is published for.
struct Cell {
    class: &'static str,
    description: &'static str,
}

/// The cells read below.
///
/// Source: the published DB instance classes (`state::RESERVED_DB_INSTANCE_CLASSES`) crossed
/// with the product descriptions the catalogue publishes
/// (`state::reserved_product_descriptions`, which spells each engine of
/// `state::DB_INSTANCE_ENGINES` as the reserved catalogue spells it); the membership of both
/// is asserted by [`the_cells_read_above_are_published_dimensions`], so a drift in either list
/// fails here rather than leaving a read asserting over an empty answer.
const CELLS: &[Cell] = &[
    // The two cells cited by the issue this suite was written for.
    Cell { class: "db.r5.large", description: "aurora-mysql" },
    Cell { class: "db.r5.large", description: "mariadb" },
    // A burstable class, in both of its published sizes and both processor families.
    Cell { class: "db.t3.micro", description: "mysql" },
    Cell { class: "db.t3.medium", description: "db2-se" },
    Cell { class: "db.t4g.micro", description: "postgresql" },
    // General purpose, in two sizes.
    Cell { class: "db.m5.large", description: "aurora-postgresql" },
    Cell { class: "db.m5.xlarge", description: "oracle-se2" },
    Cell { class: "db.m6g.large", description: "oracle-se2(li)" },
    // Memory optimised, on the other processor family.
    Cell { class: "db.r6g.large", description: "custom-oracle-ee(li)" },
    Cell { class: "db.r6g.large", description: "sqlserver-dev-se(li)" },
];

/// One offering, as the report answers it: every member of the shape, so two reads of one
/// offering are compared on the whole row rather than on its id alone.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Row {
    id: String,
    class: String,
    duration: String,
    fixed_price: String,
    usage_price: String,
    currency_code: String,
    description: String,
    offering_type: String,
    multi_az: String,
    recurring_charge_amount: String,
    recurring_charge_frequency: String,
}

impl Row {
    /// The dimensions the catalogue is published along, within one class and description.
    fn dimensions(&self) -> (String, String, String) {
        (self.duration.clone(), self.offering_type.clone(), self.multi_az.clone())
    }
}

/// Every `<ReservedDBInstancesOffering>` of a response body, in the order it was reported.
fn rows(body: &str) -> Vec<Row> {
    subtrees(body, "ReservedDBInstancesOffering")
        .into_iter()
        .map(|entry| Row {
            id: text(&entry, "ReservedDBInstancesOfferingId"),
            class: text(&entry, "DBInstanceClass"),
            duration: text(&entry, "Duration"),
            fixed_price: text(&entry, "FixedPrice"),
            usage_price: text(&entry, "UsagePrice"),
            currency_code: text(&entry, "CurrencyCode"),
            description: text(&entry, "ProductDescription"),
            offering_type: text(&entry, "OfferingType"),
            multi_az: text(&entry, "MultiAZ"),
            recurring_charge_amount: text(&entry, "RecurringChargeAmount"),
            recurring_charge_frequency: text(&entry, "RecurringChargeFrequency"),
        })
        .collect()
}

/// Every page of the report `params` asks for, followed to the end through its `Marker`.
///
/// The catalogue is bounded reference data and a page carries a hundred rows, so the walk is
/// bounded; the cap makes a marker that never clears fail rather than hang.
async fn walk(router: &MultiServiceRouter, case: &str, params: &[(&str, String)]) -> Vec<Row> {
    let mut collected: Vec<Row> = Vec::new();
    let mut marker: Option<String> = None;
    for _ in 0..512 {
        let mut asked: Vec<(&str, String)> = params.to_vec();
        if let Some(marker) = &marker {
            asked.push(("Marker", marker.clone()));
        }
        let body = expect_ok(
            case,
            call(router, "DescribeReservedDBInstancesOfferings", &asked).await,
        );
        collected.extend(rows(&body));
        marker = optional_text(&body, "Marker");
        if marker.is_none() {
            return collected;
        }
    }
    panic!("case {case:?}: the offering report never finished paging");
}

/// The rows of one cell: the class and description asked for, with the rows of any other
/// description the containment filter also selected ("the results show offerings that
/// partially match the filter value") dropped.
async fn cell_rows(router: &MultiServiceRouter, case: &str, cell: &Cell) -> Vec<Row> {
    walk(
        router,
        case,
        &[
            ("DBInstanceClass", cell.class.to_string()),
            ("ProductDescription", cell.description.to_string()),
        ],
    )
    .await
    .into_iter()
    .filter(|row| row.description == cell.description)
    .collect()
}

// ---------------------------------------------------------------------------
// Rule 1: the catalogue is the same in every run
// ---------------------------------------------------------------------------

/// Two emulators standing on their OWN engines publish the identical catalogue, row for row
/// and in the same order, and no two rows of it share an offering id.
///
/// This is what tells reference data from a per-response value: a catalogue minted per run
/// would answer a different id — or a different order — from a second emulator, so an id a
/// client cached or a price it quoted would not survive a restart.
#[tokio::test]
async fn the_published_catalogue_is_identical_in_two_independent_runs() {
    let case = "the whole catalogue, from two independent emulators";
    let first = walk(&emulator(), case, &[]).await;
    let second = walk(&emulator(), case, &[]).await;

    assert!(
        !first.is_empty(),
        "case {case:?}: an unfiltered report must answer the published catalogue"
    );
    assert_eq!(
        first.len(),
        second.len(),
        "case {case:?}: expected both runs to publish {} offerings, got {}",
        first.len(),
        second.len()
    );
    for (one, other) in first.iter().zip(second.iter()) {
        assert_eq!(
            one, other,
            "case {case:?}: expected the same offering at the same position in both runs, \
             got {one:?} and {other:?}"
        );
    }

    let ids: BTreeSet<&str> = first.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(
        ids.len(),
        first.len(),
        "case {case:?}: expected {} distinct offering ids, got {}",
        first.len(),
        ids.len()
    );

    // Reference data is the same on every CALL of one run too, which is what a client reading
    // a price twice relies on.
    let router = emulator();
    let once = walk(&router, case, &[]).await;
    let twice = walk(&router, case, &[]).await;
    assert_eq!(
        once, twice,
        "case {case:?}: expected an identical report from two reads of one emulator"
    );
}

// ---------------------------------------------------------------------------
// Rule 2: every cell is complete, and every row is addressable by its own id
// ---------------------------------------------------------------------------

/// Each cell of the table publishes the WHOLE cross product of the dimensions a reservation is
/// bought along — both published terms (one year and three), all three payment options and
/// both deployment shapes — each exactly once, and every row answers itself when it is read
/// back by the `ReservedDBInstancesOfferingId` it carries.
#[tokio::test]
async fn every_published_cell_is_complete_and_resolves_by_its_own_offering_id() {
    let router = emulator();

    // The dimensions one cell is published along, from the published lists themselves.
    let mut expected: BTreeSet<(String, String, String)> = BTreeSet::new();
    for duration in RESERVED_TERMS {
        for offering_type in RESERVED_OFFERING_TYPES {
            for multi_az in ["false", "true"] {
                expected.insert((
                    duration.to_string(),
                    offering_type.to_string(),
                    multi_az.to_string(),
                ));
            }
        }
    }

    for cell in CELLS {
        let case = format!("{} / {}", cell.class, cell.description);
        let reported = cell_rows(&router, &case, cell).await;
        let published: BTreeSet<(String, String, String)> =
            reported.iter().map(Row::dimensions).collect();
        assert_eq!(
            published, expected,
            "case {case:?}: expected every term, payment option and deployment shape of the \
             cell, got {reported:?}"
        );
        assert_eq!(
            reported.len(),
            expected.len(),
            "case {case:?}: expected {} offerings, one per dimension, got {reported:?}",
            expected.len()
        );
        for row in &reported {
            assert_eq!(
                (row.class.as_str(), row.description.as_str()),
                (cell.class, cell.description),
                "case {case:?}: expected the cell asked for, got {row:?}"
            );

            // The id the row carries resolves to that row: "specify this parameter to show
            // only the available offering that matches the specified reservation identifier".
            let by_id = walk(
                &router,
                &case,
                &[("ReservedDBInstancesOfferingId", row.id.clone())],
            )
            .await;
            assert_eq!(
                by_id,
                vec![row.clone()],
                "case {case:?}: expected the offering {:?} to describe on its own, got {by_id:?}",
                row.id
            );
        }
    }
}

/// The cells read above are cells the catalogue publishes, so a drift in either published list
/// fails here rather than leaving the reads above asserting over an empty answer.
#[test]
fn the_cells_read_above_are_published_dimensions() {
    let descriptions = reserved_product_descriptions();
    for cell in CELLS {
        assert!(
            RESERVED_DB_INSTANCE_CLASSES.contains(&cell.class),
            "{:?}: expected a published DB instance class, whose list is \
             {RESERVED_DB_INSTANCE_CLASSES:?}",
            cell.class
        );
        assert!(
            descriptions.iter().any(|published| published == cell.description),
            "{:?}: expected a published product description, whose list is {descriptions:?}",
            cell.description
        );
    }
}
