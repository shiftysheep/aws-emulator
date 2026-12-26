// SPDX-License-Identifier: CC0-1.0

//! The SPAN a clock-owed table transition lasts, as a caller OBSERVES it.
//!
//! `tests/all/table_control_plane.rs` already pins what each transition answers — a
//! second `DeleteTable` on a `DELETING` table conflicts, and the table really
//! disappears afterwards. What it leaves implicit, and what this suite is for, is the
//! span those answers last: a transition the clock owes must outlive a caller's own
//! SEQUENCE of requests. A client that accepts a delete and then retries it — several
//! real round trips, not one — must keep finding the retry refused as a conflict
//! throughout, rather than have the removal fall due between two of its own calls and turn
//! the conflict into a not-found.
//!
//! The span is observed through the calls that report the state AS IT STANDS, which
//! `DescribeTable` is one of: it reports the status the clock holds when the request
//! arrives and never waits a transition out (see that handler), so this suite reads the
//! span off the retried delete and off the reader alike, and the settled state off that
//! same reader once the clock has made the transition due.
//!
//! The property is asserted over the ROUND TRIPS themselves — every retry inside the span
//! must conflict, and at least several must fit — so it holds for whatever the span is
//! rather than for a particular number of milliseconds, and the same loop also pins the
//! other half of the rule: the clock does settle the transition once the span is past.
//!
//! The emulator, the signed request, the success assertion, the error code and the
//! create-then-wait waiter all come from the one harness this test target shares
//! (`crate::emulator`), so nothing about how this crate is driven is restated here.

use serde_json::json;
use service_com_amazonaws_dynamodb_dynamodb_20120810::state::STATUS_TRANSITION;

use crate::emulator::{call, describe_when_active, emulator, error_code, ok, table_when,
                      table_when_gone};

/// How long the loop below pauses between a caller's round trips.
const BETWEEN_ROUND_TRIPS: std::time::Duration = std::time::Duration::from_millis(50);

#[tokio::test]
async fn a_deleting_table_outlasts_the_callers_own_requests() {
    let router = emulator();
    let name = "OutlastingTheCaller";
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "an accepted delete", name).await;

    let started = std::time::Instant::now();
    let accepted = ok(&router, "DeleteTable", json!({"TableName": name})).await;
    assert_eq!(
        accepted["TableDescription"]["TableStatus"],
        json!("DELETING"),
        "case accepted delete: the delete reports DELETING, got {accepted}"
    );

    // Half the span rather than all of it, so the loop cannot race the settling it is
    // asserting is still owed.
    let mut round_trips = 0_u32;
    while started.elapsed() < STATUS_TRANSITION / 2 {
        let (retry_status, retried) = call(&router, "DeleteTable", json!({"TableName": name})).await;
        assert_eq!(
            (retry_status, error_code(&retried).as_str()),
            (400, "ResourceInUseException"),
            "case retry {round_trips}: a second delete still conflicts, got {retry_status} \
             with {retried}"
        );
        round_trips += 1;
        tokio::time::sleep(BETWEEN_ROUND_TRIPS).await;
    }
    assert!(
        round_trips >= 2,
        "case span: the span must outlast several of a caller's round trips, got \
         {round_trips} inside {:?}",
        STATUS_TRANSITION / 2
    );

    // And the clock does settle it: the reader reports the table `DELETING` while the
    // removal is still owed and answers the not-found a completed delete is observed by once
    // it has fallen due, which is what a client's teardown waiter polls for.
    let gone = table_when_gone(&router, "settled", name).await;
    assert_eq!(
        error_code(&gone).as_str(),
        "ResourceNotFoundException",
        "case settled: the removed table answers a not-found, got {gone}"
    );
}

/// The other transitional statuses a table can be in, over the same rule: a
/// `DeleteTable` inside the span of a CHANGE already in flight is a conflict with the work
/// the clock still owes, and it leaves the table exactly where it was — while the span a
/// table's own CREATION is still owed in is no conflict for a delete at all, because the
/// delete discards the table rather than changing it
/// (`tests/all/delete_table_admits_a_table_being_created.rs` holds that rule).
///
/// `table_control_plane.rs` pins the `DELETING` case and `table_items.rs` the `CREATING`
/// one; the row here that neither covers is `UPDATING` — a capacity move in flight —
/// and the table spans all three so the rule is stated once over the whole class rather
/// than per status.
#[tokio::test]
async fn a_delete_inside_a_change_in_flight_conflicts_and_changes_nothing() {
    /// Which call puts the table into the transition a row is about.
    #[derive(Debug, Clone, Copy)]
    enum Starts {
        /// The create itself: the table is `CREATING` until the span is past.
        Create,
        /// A capacity move on a settled table: `UPDATING` until the span is past.
        CapacityMove,
        /// An accepted delete: `DELETING` until the removal falls due.
        Delete,
    }

    for (case, starts, expected) in [
        ("a fresh create", Starts::Create, "CREATING"),
        ("a capacity move", Starts::CapacityMove, "UPDATING"),
        ("an accepted delete", Starts::Delete, "DELETING"),
    ] {
        let router = emulator();
        let name = "TransitionalDelete";
        let created = ok(
            &router,
            "CreateTable",
            json!({
                "TableName": name,
                "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {"ReadCapacityUnits": 5, "WriteCapacityUnits": 5},
            }),
        )
        .await;
        let description = match starts {
            Starts::Create => created["TableDescription"].clone(),
            Starts::CapacityMove => {
                describe_when_active(&router, case, name).await;
                ok(
                    &router,
                    "UpdateTable",
                    json!({
                        "TableName": name,
                        "ProvisionedThroughput": {
                            "ReadCapacityUnits": 11,
                            "WriteCapacityUnits": 12,
                        },
                    }),
                )
                .await["TableDescription"]
                    .clone()
            }
            Starts::Delete => {
                describe_when_active(&router, case, name).await;
                ok(&router, "DeleteTable", json!({"TableName": name})).await
                    ["TableDescription"]
                    .clone()
            }
        };
        assert_eq!(
            description["TableStatus"],
            json!(expected),
            "case {case}: the call that starts the transition reports {expected}, got \
             {description}"
        );

        let (status, body) = call(&router, "DeleteTable", json!({"TableName": name})).await;
        match starts {
            // A creation still owed is no conflict for a delete: it is served, and the
            // table it discarded goes.
            Starts::Create => {
                assert_eq!(
                    (status, body["TableDescription"]["TableStatus"].clone()),
                    (200, json!("DELETING")),
                    "case {case}: a delete inside the span is served, got {status} with {body}"
                );
                let gone = table_when_gone(&router, case, name).await;
                assert_eq!(
                    error_code(&gone).as_str(),
                    "ResourceNotFoundException",
                    "case {case}: the accepted delete released the name, got {gone}"
                );
                continue;
            }
            Starts::CapacityMove | Starts::Delete => assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ResourceInUseException"),
                "case {case}: a delete inside the span is refused as a conflict, got {status} \
                 with {body}"
            ),
        }
        // The refusal changed nothing: the transition the starting call opened is still the
        // one the clock settles, and the reader reports the status it holds — so for a
        // capacity move the table is still THERE in the transient status it was left
        // in, and for a delete the refused retry left the accepted removal to complete, which
        // is the not-found a completed delete is observed by.
        match starts {
            Starts::Delete => {
                let gone = table_when_gone(&router, case, name).await;
                assert_eq!(
                    error_code(&gone).as_str(),
                    "ResourceNotFoundException",
                    "case {case}: the refused retry left the accepted delete to complete, got \
                     {gone}"
                );
            }
            Starts::Create | Starts::CapacityMove => {
                let described = ok(&router, "DescribeTable", json!({"TableName": name})).await;
                assert_eq!(
                    described["Table"]["TableStatus"],
                    json!(expected),
                    "case {case}: the refused delete left the table where it was, got \
                     {described}"
                );
                // ...and the clock still settles it, which is what the waiter polls for.
                table_when(&router, case, crate::emulator::REGION, name, |table| {
                    table["TableStatus"] == json!("ACTIVE")
                })
                .await;
            }
        }
    }
}
