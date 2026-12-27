// SPDX-License-Identifier: CC0-1.0

//! The ONE narrowing rule for a resource association, driven through the two operations
//! that take billing periods out of one from either side:
//! `BatchDisassociateResourcesFromCustomLineItem` — the request whose whole job is the
//! narrowing — and `DeleteCustomLineItem`, which takes the periods it removes from a custom
//! line item out of every association keyed on it.
//!
//! RULE: taking a half-open range of billing periods out of a resource association keeps
//! whatever of the association lies OUTSIDE that range — the earlier periods it was in
//! effect in and the ones from the range's exclusive end on — leaves an association the
//! range shares no billing period with exactly as it is, and drops the record once it is
//! in effect in no billing period at all. It is one rule, so the association a read
//! reports afterwards is the same whichever operation removed the periods, and
//! `AssociationSize` counts it in exactly the periods the read reports it in.
//!
//! The rows span what the rule generalises over rather than one request: where the removed
//! range falls relative to the periods the association is in effect in (covering them,
//! overlapping their tail, strictly inside them so the association resumes at the
//! exclusive end, disjoint before them, disjoint after them, reaching back past their
//! start), how either range is bounded (open-ended / bounded at both ends), and whether
//! the request names a range at all — never along a renaming.

use crate::bounded_delete_narrows_resource_associations::{
    associated_arns, association_size, range,
};
use crate::percentage_custom_line_item_resource_associations::{period, reported, Emulator};
use serde_json::{json, Value};

/// `BatchAssociateResourcesToCustomLineItem` of ONE resource to `holder`, over the
/// billing period range the row names, asserted to succeed for that resource.
async fn associate_ok(
    emulator: &Emulator,
    case: &str,
    holder: &str,
    resource: &str,
    over: Option<Value>,
) {
    let (status, answered) = emulator
        .associate(holder, &[resource.to_string()], over)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the association of {resource} to answer HTTP 200, got {status} \
         with {answered}"
    );
    assert_eq!(
        answered.get("FailedAssociatedResources"),
        Some(&json!([])),
        "case {case:?}: expected no failed resource associating {resource}, got {answered}"
    );
}

/// `BatchDisassociateResourcesFromCustomLineItem` of ONE resource, with the
/// `BillingPeriodRange` the row names (`None` for the request that names none), asserted
/// to report that resource as disassociated and none as failed.
async fn disassociate_ok(
    emulator: &Emulator,
    case: &str,
    holder: &str,
    resource: &str,
    removed: Option<&Value>,
) {
    let mut body = json!({ "TargetArn": holder, "ResourceArns": [resource] });
    if let Some(removed) = removed {
        body["BillingPeriodRange"] = removed.clone();
    }
    let (status, answered) = emulator
        .send(
            "PUT",
            "/batch-disassociate-resources-from-custom-line-item",
            &body,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the disassociation of {resource} to answer HTTP 200, got \
         {status} with {answered}"
    );
    assert_eq!(
        reported(&answered, "SuccessfullyDisassociatedResources"),
        vec![resource.to_string()],
        "case {case:?}: expected {resource} reported as disassociated, got {answered}"
    );
    assert_eq!(
        reported(&answered, "FailedDisassociatedResources"),
        Vec::<String>::new(),
        "case {case:?}: expected no failed resource, got {answered}"
    );
}

/// `DeleteCustomLineItem` on the resource an association NAMES, with the
/// `BillingPeriodRange` the row names (`None` for the request that names none) — the
/// write that takes those periods out of every association keyed on the item.
async fn delete_item_ok(emulator: &Emulator, case: &str, arn: &str, removed: Option<&Value>) {
    let mut body = json!({ "Arn": arn });
    if let Some(removed) = removed {
        body["BillingPeriodRange"] = removed.clone();
    }
    let (status, answered) = emulator
        .send("POST", "/delete-custom-line-item", &body)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the delete of {arn} to answer HTTP 200, got {status} with \
         {answered}"
    );
}

/// Is the association `holder` holds to `resource` in effect in `billing_period`, as
/// `ListResourcesAssociatedToCustomLineItem` reports it?
async fn in_effect(
    emulator: &Emulator,
    case: &str,
    holder: &str,
    resource: &str,
    billing_period: &str,
) -> bool {
    associated_arns(emulator, case, holder, billing_period)
        .await
        .unwrap_or_default()
        .contains(&resource.to_string())
}

/// What one row narrows: the range the association is made over, the range the narrowing
/// names, and the billing periods the association is in effect in afterwards.
struct Row {
    case: &'static str,
    /// The `BillingPeriodRange` the associating call names.
    association: Value,
    /// The `BillingPeriodRange` the narrowing names.
    removed: Value,
    /// (the billing period a read asks about, is the association in effect there)
    probes: Vec<(String, bool)>,
}

/// THE RULE: the periods a removal leaves an association in effect in are the periods it
/// was in effect in MINUS the ones the half-open removed range covers — the same
/// association left behind whether `BatchDisassociateResourcesFromCustomLineItem` removed
/// the periods from the association directly or `DeleteCustomLineItem` removed them from
/// the custom line item the association names.
#[tokio::test]
async fn one_narrowing_rule_leaves_the_same_association_whichever_operation_removed_the_periods() {
    let rows: Vec<Row> = vec![
        Row {
            case: "a removal covering every period the association is in effect in",
            association: range(&period(-1), None),
            removed: range(&period(-1), None),
            probes: vec![
                (period(-1), false),
                (period(0), false),
                (period(1), false),
                (period(3), false),
            ],
        },
        Row {
            case: "a removal overlapping the association's tail",
            association: range(&period(-1), None),
            removed: range(&period(0), None),
            probes: vec![
                (period(-1), true),
                (period(0), false),
                (period(1), false),
                (period(3), false),
            ],
        },
        Row {
            case: "a removal strictly inside the association, which resumes after it",
            association: range(&period(-1), None),
            removed: range(&period(0), Some(&period(2))),
            probes: vec![
                (period(-1), true),
                (period(0), false),
                (period(1), false),
                (period(2), true),
                (period(3), true),
            ],
        },
        Row {
            case: "a removal of a period before the association",
            association: range(&period(0), None),
            removed: range(&period(-1), Some(&period(0))),
            probes: vec![
                (period(-1), false),
                (period(0), true),
                (period(1), true),
                (period(3), true),
            ],
        },
        Row {
            case: "a removal of the periods after a bounded association",
            association: range(&period(-1), Some(&period(0))),
            removed: range(&period(0), None),
            probes: vec![
                (period(-1), true),
                (period(0), false),
                (period(1), false),
                (period(3), false),
            ],
        },
        Row {
            case: "a removal reaching back past the association's start",
            association: range(&period(0), None),
            removed: range(&period(-1), Some(&period(1))),
            probes: vec![
                (period(-1), false),
                (period(0), false),
                (period(1), true),
                (period(3), true),
            ],
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let group = emulator.billing_group("payer").await;
        // Each path gets its own holder and its own resource in the one store, so the two
        // narrowings are decided over the same clock and the same billing periods and
        // differ in nothing but the operation asked. Every item applies from the previous
        // billing period on, so an association reaching back there is in effect at all.
        let disassociated_holder = emulator
            .percentage_item_from(&group, "holder-disassociated", &period(-1))
            .await;
        let disassociated_resource = emulator
            .percentage_item_from(&group, "resource-disassociated", &period(-1))
            .await;
        let deleted_holder = emulator
            .percentage_item_from(&group, "holder-deleted", &period(-1))
            .await;
        let deleted_resource = emulator
            .percentage_item_from(&group, "resource-deleted", &period(-1))
            .await;
        associate_ok(
            &emulator,
            case,
            &disassociated_holder,
            &disassociated_resource,
            Some(row.association.clone()),
        )
        .await;
        associate_ok(
            &emulator,
            case,
            &deleted_holder,
            &deleted_resource,
            Some(row.association.clone()),
        )
        .await;

        disassociate_ok(
            &emulator,
            case,
            &disassociated_holder,
            &disassociated_resource,
            Some(&row.removed),
        )
        .await;
        delete_item_ok(&emulator, case, &deleted_resource, Some(&row.removed)).await;

        for (billing_period, expected) in &row.probes {
            let disassociated = in_effect(
                &emulator,
                case,
                &disassociated_holder,
                &disassociated_resource,
                billing_period,
            )
            .await;
            assert_eq!(
                disassociated, *expected,
                "case {case:?}: expected the disassociated association to be in effect in \
                 {billing_period:?}: {expected}, got {disassociated}"
            );

            let deleted = in_effect(
                &emulator,
                case,
                &deleted_holder,
                &deleted_resource,
                billing_period,
            )
            .await;
            assert_eq!(
                deleted, *expected,
                "case {case:?}: expected the association narrowed by the delete to be in effect \
                 in {billing_period:?}: {expected}, got {deleted}"
            );

            // ONE rule: the two operations answer the same association, not merely each
            // its own expectation.
            assert_eq!(
                deleted, disassociated,
                "case {case:?}: the delete and the disassociation must leave the same \
                 association in effect in {billing_period:?}, got {deleted} and {disassociated}"
            );

            // And every read of the holder agrees with it: `AssociationSize` counts the
            // one association exactly where it is in effect.
            for (path, holder) in [
                ("the disassociation", &disassociated_holder),
                ("the delete", &deleted_holder),
            ] {
                let size = association_size(&emulator, case, holder, billing_period).await;
                assert_eq!(
                    size,
                    Some(i64::from(*expected)),
                    "case {case:?}: expected {path} to leave an AssociationSize of \
                     {} in {billing_period:?}, got {size:?}",
                    i64::from(*expected)
                );
            }
        }
    }
}

/// THE RULE where the request names NO billing period range: the removal runs from the
/// billing period the call is made in on, so the association keeps the earlier periods it
/// was in effect in and is dropped when it was in effect in none of them — the same
/// association left behind by the disassociation that names no range and by the delete,
/// naming none either, of the custom line item the association names.
#[tokio::test]
async fn an_unbounded_removal_ends_the_association_at_the_current_period_for_every_operation() {
    // (case, the `BillingPeriodRange` the associating call names, is the association
    // still in effect in the previous billing period afterwards) — an association
    // reaching back to the previous period keeps that period, while one in effect only
    // from the current period on is left in effect nowhere and its record goes.
    let rows: [(&str, Option<Value>, bool); 2] = [
        (
            "an association reaching back to the previous billing period",
            Some(range(&period(-1), None)),
            true,
        ),
        (
            "an association in effect from the current billing period on",
            None,
            false,
        ),
    ];

    for (case, association, keeps_previous) in rows {
        let emulator = Emulator::new();
        let group = emulator.billing_group("payer").await;
        let disassociated_holder = emulator
            .percentage_item_from(&group, "holder-disassociated", &period(-1))
            .await;
        let disassociated_resource = emulator
            .percentage_item_from(&group, "resource-disassociated", &period(-1))
            .await;
        let deleted_holder = emulator
            .percentage_item_from(&group, "holder-deleted", &period(-1))
            .await;
        let deleted_resource = emulator
            .percentage_item_from(&group, "resource-deleted", &period(-1))
            .await;

        for (holder, resource) in [
            (&disassociated_holder, &disassociated_resource),
            (&deleted_holder, &deleted_resource),
        ] {
            associate_ok(&emulator, case, holder, resource, association.clone()).await;
        }

        disassociate_ok(
            &emulator,
            case,
            &disassociated_holder,
            &disassociated_resource,
            None,
        )
        .await;
        delete_item_ok(&emulator, case, &deleted_resource, None).await;

        // (the billing period a read asks about, is the association in effect there)
        let probes = [
            (period(-1), keeps_previous),
            (period(0), false),
            (period(1), false),
            (period(3), false),
        ];
        for (billing_period, expected) in probes {
            let answers = [
                (
                    "the disassociation naming no range",
                    &disassociated_holder,
                    &disassociated_resource,
                ),
                (
                    "the delete of the custom line item naming no range",
                    &deleted_holder,
                    &deleted_resource,
                ),
            ];
            for (path, holder, resource) in answers {
                let held = in_effect(&emulator, case, holder, resource, &billing_period).await;
                assert_eq!(
                    held, expected,
                    "case {case:?}: expected {path} to leave the association in effect in \
                     {billing_period:?}: {expected}, got {held}"
                );
            }
        }
    }
}
