// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of two rules a change batch is held to before any of it is applied:
//! how much of the batch's ELEMENT budget a record set spends, and where a record of a given
//! TYPE may stand in the zone.
//!
//! * The budget: Route 53 publishes one limit per request on the record DATA a batch carries
//!   — "a request cannot contain more than 1,000 `ResourceRecord` elements" — and a record
//!   set that carries no `ResourceRecord` of its own still occupies the budget: an ALIAS
//!   record set is answered from the resource its target names rather than from values it
//!   holds, and counts as ONE element. So a batch is refused whole, writing nothing, exactly
//!   when the elements it carries — values and aliases alike — pass the published cap, and
//!   the same changes split across two requests are served.
//! * The placement: a `DS` record belongs to a DELEGATION, published in the PARENT zone at
//!   the delegated name, where it lets a resolver following that delegation authenticate the
//!   child. A zone's own apex is where its parent's delegation ENDS, so a `DS` there is a
//!   record the zone could never serve as the parent side of anything and is refused, while
//!   a `DS` at a child name of the zone delegates a child OF this zone and is served.
//!
//! The rows span what each rule generalises over: for the budget, how the elements are
//! spread over record sets, how many of them are alias record sets, and the action the batch
//! carries (an `UPSERT`'s elements counting twice, "when the value of the `Action` element is
//! `UPSERT`, each `ResourceRecord` element is counted twice"); for the placement, the
//! spelling of the apex and the action the change carries, against child names that are the
//! caller's to publish.
//!
//! Every test drives the service through the real router, using the same harness the other
//! record-set suites use.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{call, change_batch_body, create_zone_ok, router, Reply};
use crate::refusal_message_rules::message_of;

/// The zone every row below writes its record sets in.
const ZONE: &str = "batch-budget.example.com";

/// The canonical apex of [`ZONE`], the form every name this service reports is in.
const APEX: &str = "batch-budget.example.com.";

/// The published cap on the `ResourceRecord` elements one request may carry.
///
/// Source: Route 53's documented limit on this request, "a request cannot contain more than
/// 1,000 `ResourceRecord` elements" — pinned here rather than read from the crate under
/// test, so the rows are held against the published number.
const MAX_ELEMENTS: usize = 1_000;

/// Submit one batch of already-rendered `<Change>` elements against `zone_id`.
async fn submit(router: &MultiServiceRouter, zone_id: &str, changes: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(changes, None),
    )
    .await
}

/// A `<Change>` creating a plain `A` record set at `label` carrying `values` addresses.
fn values_change(action: &str, label: &str, values: usize) -> String {
    let records: String = (0..values)
        .map(|index| {
            format!(
                "<ResourceRecord><Value>198.51.{}.{}</Value></ResourceRecord>",
                index / 256,
                index % 256
            )
        })
        .collect();
    format!(
        "<Change><Action>{action}</Action><ResourceRecordSet><Name>{label}.{ZONE}</Name>\
         <Type>A</Type><TTL>60</TTL><ResourceRecords>{records}</ResourceRecords>\
         </ResourceRecordSet></Change>"
    )
}

/// A `<Change>` creating an `A` ALIAS record set at `label` that routes to `target` inside
/// the same hosted zone — a record set carrying no `ResourceRecord` of its own.
fn alias_change(action: &str, label: &str, zone_id: &str, target: &str) -> String {
    format!(
        "<Change><Action>{action}</Action><ResourceRecordSet><Name>{label}.{ZONE}</Name>\
         <Type>A</Type><AliasTarget><HostedZoneId>{zone_id}</HostedZoneId>\
         <DNSName>{target}.{ZONE}</DNSName>\
         <EvaluateTargetHealth>false</EvaluateTargetHealth></AliasTarget>\
         </ResourceRecordSet></Change>"
    )
}

/// Whether the zone holds a record set named `label`.
async fn holds(router: &MultiServiceRouter, zone_id: &str, label: &str) -> bool {
    let listed = call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        "",
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListResourceRecordSets, got {} with body {}",
        listed.status, listed.body
    );
    listed
        .body
        .contains(&format!("<Name>{label}.{APEX}</Name>"))
}

#[tokio::test]
async fn an_alias_record_set_counts_as_one_element_of_the_batch_budget() {
    // The rule: the budget is spent by the ELEMENTS a batch carries, an alias record set
    // being one of them, so a batch is refused exactly when that count passes the published
    // cap — and the refusal writes nothing. The rows differ along how the elements are
    // spread and how many of them are aliases.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "batch-budget-alias").await;
    // The record set every alias of this test routes to, written first so no alias is
    // refused for routing nowhere.
    let seeded = submit(&router, &zone_id, &values_change("CREATE", "target", 1)).await;
    assert_eq!(
        seeded.status, 200,
        "expected 200 seeding the alias target, got {} with body {}",
        seeded.status, seeded.body
    );

    // (case, how many value-carrying record sets, how many values each, how many aliases,
    //  whether the batch is served)
    let rows: &[(&str, usize, usize, usize, bool)] = &[
        (
            "the cap exactly, reached by values alone",
            10,
            MAX_ELEMENTS / 10,
            0,
            true,
        ),
        (
            "one element past the cap, by values alone",
            10,
            MAX_ELEMENTS / 10,
            1,
            false,
        ),
        (
            "the cap exactly, one of its elements an alias",
            9,
            111,
            1,
            true,
        ),
        (
            "one element past the cap, two of them aliases",
            9,
            111,
            2,
            false,
        ),
        ("two aliases well inside the cap", 1, 2, 2, true),
    ];

    for (index, (case, sets, values, aliases, served)) in rows.iter().enumerate() {
        let mut changes = String::new();
        for set in 0..*sets {
            changes.push_str(&values_change(
                "CREATE",
                &format!("vals{index}x{set}"),
                *values,
            ));
        }
        for alias in 0..*aliases {
            changes.push_str(&alias_change(
                "CREATE",
                &format!("alias{index}x{alias}"),
                &zone_id,
                "target",
            ));
        }
        let elements = sets * values + aliases;
        let reply = submit(&router, &zone_id, &changes).await;
        if *served {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: {elements} elements are inside the cap of {MAX_ELEMENTS}, so \
                 the batch is served; got {} with body {}",
                reply.status, reply.body
            );
            continue;
        }
        assert_eq!(
            reply.status, 400,
            "case {case:?}: {elements} elements pass the cap of {MAX_ELEMENTS}, so the batch \
             is refused; got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            "InvalidChangeBatch",
            "case {case:?}: expected InvalidChangeBatch, got {:?} with body {}",
            reply.error_code(),
            reply.body
        );
        let got = message_of(&reply, case);
        assert_eq!(
            got,
            format!("[Number of records limit of {MAX_ELEMENTS} exceeded.]"),
            "case {case:?}: expected the published limit sentence, got {got:?}"
        );
        // Nothing of the refused batch was written.
        for alias in 0..*aliases {
            let label = format!("alias{index}x{alias}");
            assert!(
                !holds(&router, &zone_id, &label).await,
                "case {case:?}: the refused batch must write no record set, yet the zone holds \
                 {label}"
            );
        }
    }
}

#[tokio::test]
async fn an_upsert_spends_twice_the_budget_an_alias_of_the_same_batch_does() {
    // The weighting the same documented sentence states, read over an alias too: an UPSERT's
    // elements count twice, so the alias record set of an UPSERT spends two of the budget —
    // which is what makes a batch of exactly half the cap in UPSERT aliases its last served
    // one.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "batch-budget-upsert").await;
    let seeded = submit(&router, &zone_id, &values_change("CREATE", "upsert-target", 1)).await;
    assert_eq!(
        seeded.status, 200,
        "expected 200 seeding the alias target, got {} with body {}",
        seeded.status, seeded.body
    );

    // 500 UPSERT aliases spend the whole budget; 501 pass it.
    for (case, aliases, served) in [
        ("half the cap in UPSERT aliases", MAX_ELEMENTS / 2, true),
        ("one UPSERT alias past it", MAX_ELEMENTS / 2 + 1, false),
    ] {
        let changes: String = (0..aliases)
            .map(|alias| {
                alias_change(
                    "UPSERT",
                    &format!("up{aliases}x{alias}"),
                    &zone_id,
                    "upsert-target",
                )
            })
            .collect();
        let reply = submit(&router, &zone_id, &changes).await;
        let expected = if served { 200 } else { 400 };
        assert_eq!(
            reply.status, expected,
            "case {case:?}: expected HTTP {expected} for {aliases} UPSERT aliases, got {} with \
             body {}",
            reply.status, reply.body
        );
    }
}

#[tokio::test]
async fn a_ds_record_set_is_refused_at_the_apex_and_served_at_a_child_name() {
    // The rule: a DS belongs to a delegation in the PARENT zone, so it cannot stand at the
    // apex of the zone being delegated — while the same change at a child name of the zone
    // delegates a child OF it and is served. The rows span the spellings of the apex and the
    // actions a change may carry.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "batch-budget-ds").await;
    // A DS record's data: the key tag, the algorithm, the digest type and the digest
    // (`RRType`'s "Supported DNS Resource Record Types").
    const DS_VALUE: &str = "60485 13 2 \
                            d4b7d520e7bb5f0f67674a0ccebc3fcb5ff3c3fa1a9eaa0a5d7f0a0a4b0a5d7f";

    let ds_change = |action: &str, name: &str| {
        format!(
            "<Change><Action>{action}</Action><ResourceRecordSet><Name>{name}</Name>\
             <Type>DS</Type><TTL>3600</TTL><ResourceRecords>\
             <ResourceRecord><Value>{DS_VALUE}</Value></ResourceRecord></ResourceRecords>\
             </ResourceRecordSet></Change>"
        )
    };

    for spelling in [ZONE, APEX, "BATCH-BUDGET.EXAMPLE.COM", "Batch-Budget.Example.Com."] {
        for action in ["CREATE", "UPSERT"] {
            let case = format!("a DS at the apex spelled {spelling:?} ({action})");
            let refused = submit(&router, &zone_id, &ds_change(action, spelling)).await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected HTTP 400, got {} with body {}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                "InvalidChangeBatch",
                "case {case:?}: expected InvalidChangeBatch, got {:?} with body {}",
                refused.error_code(),
                refused.body
            );
            let got = message_of(&refused, &case);
            assert_eq!(
                got,
                format!("[RRSet of type DS with DNS name {APEX} is not permitted in zone {APEX}]"),
                "case {case:?}: expected the placement sentence, got {got:?}"
            );
        }
    }

    // The apex holds exactly the zone's own records: nothing of the refused batches landed.
    let listed = call(
        &router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        "",
    )
    .await;
    assert!(
        !listed.body.contains("<Type>DS</Type>"),
        "the refused batches must leave no DS behind, got body {}",
        listed.body
    );

    // The SAME change at a child name of the zone delegates a child of it and is served.
    for child in ["signed", "deep.signed", "another-child"] {
        let case = format!("a DS at the child name {child:?}");
        let served = submit(
            &router,
            &zone_id,
            &ds_change("UPSERT", &format!("{child}.{ZONE}")),
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {}",
            served.status, served.body
        );
        let listed = call(
            &router,
            "GET",
            &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
            "",
        )
        .await;
        assert!(
            listed.body.contains(&format!("<Name>{child}.{APEX}</Name>")),
            "case {case:?}: the served DS must be readable back, got body {}",
            listed.body
        );
    }
}
