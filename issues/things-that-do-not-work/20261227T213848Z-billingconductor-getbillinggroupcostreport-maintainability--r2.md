Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: a3fa80b779fa3781386864b46583eeb3103558d7

# The product a custom line item's charges are presented under is read from two stored copies: the cost report reads the record, both listings read the generation

_Filed: 2026-12-27T21:38:47Z_
_Operation: GetBillingGroupCostReport | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a3fa80b779fa3781386864b46583eeb3103558d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PresentationDetails.Service` is stored TWICE in this crate — once on `CustomLineItemRecord` and once on every `CustomLineItemVersion` the record freezes — and the readers of "which product is this item's charge presented under in this billing period" are split across the two copies:

* the cost-report charge computation (`state/charges.rs`, reached from `GetBillingGroupCostReport` and `ListBillingGroupCostReports`) keys each per-product amount off the LIVE RECORD's `item.presentation_service`;
* `ListCustomLineItems` and `ListCustomLineItemVersions` both derive `ProductCode` (and `PresentationDetails`) from the GENERATION in force in the period being read, `version.presentation_service`.

That split contradicts what the crate says about itself in two places. `custom_line_item_product_name`'s doc states that EVERY read of an item's product answers from one place so that "no two readers of one stored item can name different products for its charge" — but they answer from the same function over two different stored copies of the value, which is exactly the drift one source would prevent. And `ListCustomLineItemVersions` states outright that the cost report derives its product from the generation's own presentation details, which the cost report does not do.

There is no behavioural difference today, which is why this is a LOW maintainability finding and not a wrong-behavior one: `UpdateCustomLineItemInput` carries no `PresentationDetails`, so no write can make a generation's copy differ from the record's, and `UpdateCustomLineItem::merge` clones the stored record so every generation of an item carries the same value. The defect is that the invariant holding is an accident of the input shape rather than of there being one reader of one value: the moment a generation's presentation service can differ from the record's, a closed billing period's cost report would present that period's charges under the CURRENT product while the same period's `ListCustomLineItems`/`ListCustomLineItemVersions` report the product the generation really carried.

The fix is to have the charge computation read the product off the generation the period holds — it already resolves that generation for the charge VALUES, via `charge_input`'s `item.effective_in(billing_period)` — so the per-product key and the reported `ProductCode` come from one value. Every response and every existing test stays byte-identical, because the two copies are equal for every item any request of this API can create.

## Evidence

The crate's stated rule — `src/state.rs:738-743`:
```
/// EVERY read that reports an item's product answers from here: the per-product key of a
/// billing group's pro forma charges and the `ProductCode` of the item's listings
/// ([`custom_line_item_product_code`]), so no two readers of one stored item can name
/// different products for its charge.
pub fn custom_line_item_product_name(presentation_service: Option<&str>) -> &str {
    presentation_service.unwrap_or(BILLING_CONDUCTOR_PRODUCT_NAME)
}
```

The claim that the cost report reads the GENERATION — `src/ops/list_custom_line_item_versions.rs:209-216`:
```
        // "The product code that's associated with the custom line item": the product
        // the charges of THIS generation are presented under, derived from the
        // generation's own presentation details exactly as the reads of the item and the
        // cost report over it derive theirs
        // (`crate::state::custom_line_item_product_code`).
        product_code: crate::state::custom_line_item_product_code(
            version.presentation_service.as_deref(),
        ),
```

The cost report in fact reads the LIVE RECORD — `src/state/charges.rs:38-49` (reached from `src/ops/get_billing_group_cost_report.rs:391` `state.proforma_custom_line_item_charges(&group.arn, billing_period)` and `src/ops/list_billing_group_cost_reports.rs:246`):
```
        for item in self.custom_line_items.values() {
            if item.billing_group_arn != group_arn || !item.covers(billing_period) {
                continue;
            }
            let charge = charge_sign(&item.charge_type)
                * settled.get(item.arn.as_str()).copied().unwrap_or(0.0);
            let product = charges
                .entry(
                    custom_line_item_product_name(item.presentation_service.as_deref()).to_string(),
                )
```

The sibling item listing, which reads the GENERATION — `src/ops/list_custom_line_items.rs:221-226`:
```
        // "The product code that's associated with the custom line item": the product
        // the item's charges are presented under, which is the one value every read of
        // this item's product answers from (`crate::state::custom_line_item_product_code`).
        product_code: crate::state::custom_line_item_product_code(
            version.presentation_service.as_deref(),
        ),
```

The TWO stored copies the readers are split across — `src/state.rs:2300` on the record:
```
    pub presentation_service: Option<String>,
```
and `src/state.rs:2607-2608` on every generation:
```
    /// `PresentationDetails.Service`.
    pub presentation_service: Option<String>,
```
copied from the record by `current_version()` at `src/state.rs:2489`:
```
            presentation_service: self.presentation_service.clone(),
```

Note that the charge computation beside it DOES resolve the period's generation — `src/state/charges.rs:171` (`charge_input`):
```
    let Some(version) = item.effective_in(billing_period) else {
```
so the generation's copy is already in hand on that path.

Test coverage of the surface a fix must leave unchanged: `tests/all/custom_line_item_product_code.rs`, `tests/all/billing_group_cost_report.rs`, `tests/all/billing_group_cost_report_period_attribute.rs`, `tests/all/list_billing_group_cost_reports.rs`, `tests/all/list_custom_line_items.rs`, `tests/all/list_custom_line_item_versions.rs`.

## Steps to Reproduce

1. Read `custom_line_item_product_name` at `src/state.rs:738-743`: its doc states that every read of an item's product answers from this one place so that "no two readers of one stored item can name different products for its charge".
2. Read `src/state.rs:2300` and `src/state.rs:2607-2608`: `PresentationDetails.Service` is stored on the record AND on every `CustomLineItemVersion`, the latter copied from the former by `current_version()` at `src/state.rs:2489` — two stored copies of one value.
3. Read `src/state/charges.rs:44-47`: `proforma_custom_line_item_charges`, which `GetBillingGroupCostReport` calls at `src/ops/get_billing_group_cost_report.rs:391` and `ListBillingGroupCostReports` at `src/ops/list_billing_group_cost_reports.rs:246`, keys each per-product amount off `item.presentation_service` — the LIVE record's copy — even when the period being reported is one an earlier generation holds.
4. Read `src/ops/list_custom_line_items.rs:224-226` and `src/ops/list_custom_line_item_versions.rs:214-216`: both listings derive `ProductCode` from `version.presentation_service` — the GENERATION's copy.
5. Read the comment at `src/ops/list_custom_line_item_versions.rs:209-213`: it states that "the cost report over it" derives its product "from the generation's own presentation details", which step 3 shows it does not.
6. Note the charge computation already has the period's generation in hand — `src/state/charges.rs:171` resolves `item.effective_in(billing_period)` for the charge values — so the per-product key can be taken from the same generation, leaving every response and every listed test unchanged.
