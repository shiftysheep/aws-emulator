// SPDX-License-Identifier: CC0-1.0

//! Which billing period `UpdateCustomLineItem` counts its answer's `AssociationSize`
//! for, end to end over the wire: `CreateBillingGroup` -> `CreateCustomLineItem` ->
//! `BatchAssociateResourcesToCustomLineItem` -> `DeleteCustomLineItem` /
//! `UpdateCustomLineItem` -> `UpdateCustomLineItem`, `ListCustomLineItemVersions` and
//! `ListCustomLineItems`.
//!
//! RULE: the `AssociationSize` a write's answer reports is counted for the billing period
//! the generation that write LEAVES takes effect in — the first billing period that
//! generation applies in — and never for the period the call happens to land in. A request
//! naming a `BillingPeriodRange` leaves a generation applying over that range bounded to
//! the periods the item applies in; a request naming none leaves it applying over exactly
//! the periods the generation in effect already held, which need not include the period
//! the call lands in. So the count such an answer reports is the one
//! `ListCustomLineItemVersions` reports for that very generation and the one
//! `ListCustomLineItems` reports for that very period: one generation of one item is never
//! reported with two different counts.
//!
//! The rows span what the rule generalises over rather than one recorded call: whether the
//! request names a range at all, where a named range starts relative to the item's own
//! first period, which periods the generation in effect applies in when the call lands
//! (never narrowed, narrowed out of the current period by a bounded delete, narrowed by a
//! bounded update), and how many resources are associated over which periods.
//!
//! The counts a read scoped to a billing period reports are
//! `tests/all/association_size_is_billing_period_scoped.rs`'s rule; this suite is about
//! which period a WRITE's answer is scoped to.

use crate::association_size_is_billing_period_scoped::{
    associate_ok, association_size, range, update_ok, versions_ok,
};
use crate::percentage_custom_line_item_resource_associations::{period, Emulator};
use serde_json::{json, Value};

/// The bounded write a row applies BEFORE the update under test, to narrow the periods
/// the generation in effect applies in.
#[derive(Clone, Copy, Debug)]
enum Narrow {
    /// `DeleteCustomLineItem` bounded to a billing period range: it takes those periods
    /// out of every generation of the item.
    Delete,
    /// `UpdateCustomLineItem` bounded to a billing period range: the generation it leaves
    /// applies over exactly that range, bounded to the periods the item applies in.
    Update,
}

/// One row: how the item, its associations and the generation in effect were built, the
/// range the update under test names, and the billing period and count its answer must
/// report.
struct Row {
    case: &'static str,
    /// The `InclusiveStartBillingPeriod` the item is created with, as an offset in months
    /// from the current billing period — `None` for a create naming no range at all,
    /// which applies from the period it lands in on.
    item_from: Option<i64>,
    /// One entry per associating call: how many resources it names and the
    /// `[inclusive start, exclusive end)` offsets of its `BillingPeriodRange`.
    associations: &'static [(usize, i64, Option<i64>)],
    /// The bounded write applied before the update under test: its kind and the
    /// `[inclusive start, exclusive end)` offsets of its range.
    narrow: Option<(Narrow, i64, Option<i64>)>,
    /// The `BillingPeriodRange` the update under test names, as offsets — `None` for the
    /// request that names none.
    update_range: Option<(i64, Option<i64>)>,
    /// The billing period the answer must be scoped to, as an offset, and the
    /// `AssociationSize` it must report there.
    expected: (i64, i64),
}

/// THE RULE: an update's answer counts the associations in effect in the billing period
/// the generation it leaves takes effect in, and that count is the one the version
/// listing of that generation and the read of the item for that period report.
#[tokio::test]
async fn an_update_answer_counts_the_period_the_generation_it_leaves_starts_in() {
    let rows: Vec<Row> = vec![
        Row {
            case: "an unbounded update after a bounded delete took the current period",
            item_from: Some(-1),
            associations: &[(1, -1, None)],
            narrow: Some((Narrow::Delete, 0, None)),
            update_range: None,
            // The generation left applies in the previous period only, where the
            // association the delete narrowed with it is still in effect.
            expected: (-1, 1),
        },
        Row {
            case: "an unbounded update after a bounded update took the current period",
            item_from: Some(-1),
            associations: &[(1, -1, None)],
            narrow: Some((Narrow::Update, -1, Some(0))),
            update_range: None,
            expected: (-1, 1),
        },
        Row {
            case: "an unbounded update of two resources associated only in the period left",
            item_from: Some(-1),
            associations: &[(2, -1, None)],
            narrow: Some((Narrow::Delete, 0, None)),
            update_range: None,
            expected: (-1, 2),
        },
        Row {
            case: "an unbounded update of an item whose association ended before this period",
            item_from: Some(-1),
            associations: &[(1, -1, Some(0))],
            narrow: None,
            // Nothing narrowed the item, so the generation in effect still applies from
            // the previous period on — the period its one association is in effect in.
            update_range: None,
            expected: (-1, 1),
        },
        Row {
            case: "an update applied from the current billing period",
            item_from: Some(-1),
            associations: &[(1, -1, Some(0))],
            narrow: None,
            update_range: Some((0, None)),
            // The generation this update leaves starts in the current period, which the
            // association is no longer in effect in.
            expected: (0, 0),
        },
        Row {
            case: "an update applied from a period earlier than the item's own first one",
            item_from: None,
            associations: &[(1, 0, None)],
            narrow: None,
            update_range: Some((-1, None)),
            // The range is bounded up to the item's first period, so the generation it
            // leaves starts in the current one.
            expected: (0, 1),
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let group = emulator.billing_group("home").await;
        let target = percentage_item(&emulator, case, &group, "target", row.item_from).await;

        // The resources the associations name: custom line items of the same billing
        // group, applying from the earliest period any row counts them in — an
        // association is in effect only in periods the resource it names applies in too.
        let wanted: usize = row.associations.iter().map(|(count, _, _)| count).sum();
        let mut pool: Vec<String> = Vec::new();
        while pool.len() < wanted {
            let name = format!("child{}", pool.len());
            pool.push(percentage_item(&emulator, case, &group, &name, Some(-1)).await);
        }

        let mut next = 0;
        for (count, start, end) in row.associations {
            let batch = pool[next..next + count].to_vec();
            next += count;
            associate_ok(
                &emulator,
                case,
                &target,
                &batch,
                Some(offsets_range(*start, *end)),
            )
            .await;
        }

        if let Some((kind, start, end)) = row.narrow {
            let narrowed = offsets_range(start, end);
            match kind {
                Narrow::Delete => delete_ok(&emulator, case, &target, &narrowed).await,
                Narrow::Update => {
                    update_ok(
                        &emulator,
                        case,
                        &target,
                        json!({
                            "Description": "narrowed to its earlier periods",
                            "BillingPeriodRange": narrowed,
                        }),
                    )
                    .await;
                }
            }
        }

        // The update under test: it names a member, so it leaves the item holding
        // something other than what it held and really does write a generation.
        let mut request = json!({ "Description": "the update under test" });
        if let Some((start, end)) = row.update_range {
            request["BillingPeriodRange"] = offsets_range(start, end);
        }
        let answered = update_ok(&emulator, case, &target, request).await;
        let counted = answered
            .get("AssociationSize")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case:?}: expected an AssociationSize, got {answered}"));

        let (expected_offset, expected_size) = row.expected;
        let expected_period = period(expected_offset);
        assert_eq!(
            counted, expected_size,
            "case {case:?}: expected the answer to count the {expected_size} associations in \
             effect in {expected_period}, got {counted}"
        );

        // The SAME generation, read back through the version listing: the newest one is
        // the generation this update left, and it is reported for the period the answer
        // was scoped to, with the count the answer reported.
        let versions = versions_ok(&emulator, case, &target).await;
        let newest = versions
            .last()
            .unwrap_or_else(|| panic!("case {case:?}: expected a version, got {versions:?}"));
        assert_eq!(
            newest.get("StartBillingPeriod").and_then(Value::as_str),
            Some(expected_period.as_str()),
            "case {case:?}: expected the generation the update left to start in \
             {expected_period}, got {newest}"
        );
        assert_eq!(
            newest.get("AssociationSize").and_then(Value::as_i64),
            Some(counted),
            "case {case:?}: expected the version listing of the generation the update left to \
             count the {counted} associations the answer did, got {newest}"
        );

        // And the read of the ITEM for that same billing period reports it too.
        let listed = association_size(&emulator, case, &target, &expected_period).await;
        assert_eq!(
            listed, counted,
            "case {case:?}: expected the read of {expected_period} to count the {counted} \
             associations the answer did, got {listed}"
        );
    }
}

/// A `CustomLineItemBillingPeriodRange` over billing periods named as offsets in months
/// from the current one.
fn offsets_range(inclusive_start: i64, exclusive_end: Option<i64>) -> Value {
    let end = exclusive_end.map(period);
    range(&period(inclusive_start), end.as_deref())
}

/// A PERCENTAGE custom line item — the only kind resources can be associated to —
/// applying from the billing period `from` names on, or from the period the create lands
/// in when it names none.
async fn percentage_item(
    emulator: &Emulator,
    case: &str,
    group: &str,
    name: &str,
    from: Option<i64>,
) -> String {
    let mut body = json!({
        "Name": name,
        "Description": "an item whose answers are counted",
        "BillingGroupArn": group,
        "ChargeDetails": { "Type": "FEE", "Percentage": { "PercentageValue": 10.0 } },
    });
    if let Some(from) = from {
        body["BillingPeriodRange"] = range(&period(from), None);
    }
    let (status, answered) = emulator
        .send("POST", "/create-custom-line-item", &body)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the create of {name:?} to answer HTTP 200, got {status} with \
         {answered}"
    );
    answered
        .get("Arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an Arn for {name:?}, got {answered}"))
        .to_string()
}

/// `DeleteCustomLineItem` bounded to `billing_period_range`, asserted to succeed.
async fn delete_ok(emulator: &Emulator, case: &str, arn: &str, billing_period_range: &Value) {
    let (status, answered) = emulator
        .send(
            "POST",
            "/delete-custom-line-item",
            &json!({ "Arn": arn, "BillingPeriodRange": billing_period_range }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the bounded delete to answer HTTP 200, got {status} with \
         {answered}"
    );
}
