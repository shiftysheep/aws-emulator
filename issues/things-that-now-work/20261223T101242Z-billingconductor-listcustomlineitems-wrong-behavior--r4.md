Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: 2accf9b3c323cd03545f884cf35a996da61ec6b3

# The custom-line-item listings report ProductCode absent, although the crate derives the item's product in one place and reports it as the cost report's PRODUCT_NAME

_Filed: 2026-12-23T10:12:42Z_
_Operation: ListCustomLineItems | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2accf9b3c323cd03545f884cf35a996da61ec6b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate holds ONE rule for "what product is a custom line item's charge presented under" — `crate::state::custom_line_item_product_name`, which derives it from the item's stored `PresentationDetails.Service` and falls back to the service's own name — and its doc states outright that the answer is never unknown. `GetBillingGroupCostReport` really does report that value to the caller: it is the key `proforma_custom_line_item_charges` groups the charges by, and the value the `PRODUCT_NAME` breakdown attribute carries.

The two custom-line-item listings of the SAME item nevertheless hard-code `ProductCode: None`, under a comment asserting that nothing in this service's surface sets a product code. So one reader of the item says the product is always known and names it, while the two other readers of the same stored item say no product is known and report the member absent. A client that creates an item with `PresentationDetails.Service` is told by `GetBillingGroupCostReport` that the charge is presented under that product and by `ListCustomLineItems` / `ListCustomLineItemVersions` that the item has no product code at all.

The comment's stated premise — that neither create nor update models a `ProductCode` INPUT member — is true but does not reach the conclusion: the crate does not need an input member, because it already computes the product from a member `CreateCustomLineItem` does model (`PresentationDetails`, whose `Service` is `@required` on `PresentationObject`), and it already serves that computed product on another operation. This is a path that skips a helper the crate already has, not a feature the crate never attempts.

## Evidence

Side A — the crate's one product rule, which states the product is ALWAYS known (services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state.rs:723-735):

```
/// The product a custom line item's charges are presented under in the bill.
///
/// `PresentationDetails.Service` is "the service under which the custom line item
/// charges will be presented", so an item that carries one is presented under it. An
/// item that carries none is presented under the service that raises the charge, which
/// is this one — the name its own model gives it
/// (`smithy_query(query="service_info")`: `AWSBillingConductor`) — so the product of a
/// charge is always known and never invented per request.
pub fn custom_line_item_product_name(item: &CustomLineItemRecord) -> &str {
    item.presentation_service
        .as_deref()
        .unwrap_or(BILLING_CONDUCTOR_PRODUCT_NAME)
}
```

and it is really served to callers — it is the per-product key of the cost report (services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state/charges.rs:44-47):

```
            let product = charges
                .entry(custom_line_item_product_name(item).to_string())
                .or_insert(0.0);
```

which `GetBillingGroupCostReport` turns into the `PRODUCT_NAME` attribute value (services/service-com-amazonaws-billingconductor-awsbillingconductor/src/ops/get_billing_group_cost_report.rs:389-406):

```
        for billing_period in &reported_periods {
            for (product_name, charge) in
                state.proforma_custom_line_item_charges(&group.arn, billing_period)
            {
...
                            value: Some(if *attribute == GROUP_BY_BILLING_PERIOD {
                                crate::state::reported_billing_period(billing_period)
                            } else {
                                product_name.clone()
                            }),
```

Side B — the same crate, for the same stored item, says no product is known (services/service-com-amazonaws-billingconductor-awsbillingconductor/src/ops/list_custom_line_items.rs:220-223):

```
        // Nothing in this service's surface sets a product code — neither
        // `CreateCustomLineItem` nor `UpdateCustomLineItem` models a `ProductCode`
        // member — so it is reported absent rather than invented.
        product_code: None,
```

and the identical copy at services/service-com-amazonaws-billingconductor-awsbillingconductor/src/ops/list_custom_line_item_versions.rs:208-211.

The member the listings blank is modelled as exactly that fact — `smithy_query(query="shape",shape="CustomLineItemVersionListElement")`: `"ProductCode": {"target": "CustomLineItemProductCode", "length": {"min": 1, "max": 29}, "doc": "<p>The product code that’s associated with the custom line item.</p>"}` — and the input member the product is derived from IS modelled on the create: `smithy_query(query="operation",operation="CreateCustomLineItem")`: `"PresentationDetails": "PresentationObject"`, whose `Service` is `required: true`, documented "The service under which the custom line item charges will be presented".

Test coverage: `tests/all/list_custom_line_items.rs` and `tests/all/list_custom_line_item_versions.rs` cover the listing elements; `tests/all/billing_group_cost_report.rs` and `tests/all/cost_report_token_breakdown_scope.rs` cover the PRODUCT_NAME breakdown that serves the derived product. No test states a reason for reporting `ProductCode` absent while the breakdown names the product.

## Steps to Reproduce

1. CreatePricingPlan, then CreateBillingGroup naming that plan (so a group exists to hold the item).
2. CreateCustomLineItem on that billing group with ChargeDetails {"Type": "FEE", "Flat": {"ChargeValue": 10.0}} and PresentationDetails {"Service": "AmazonS3"}.
3. GetBillingGroupCostReport with Arn = the billing group and GroupBy = ["PRODUCT_NAME"]: the row's Attributes carry {"Key": "PRODUCT_NAME", "Value": "AmazonS3"} — the crate knows the item's product.
4. ListCustomLineItems (same billing period): the element for that same item carries no ProductCode at all.
5. ListCustomLineItemVersions with Arn = the item: every version element likewise carries no ProductCode, though the same elements report PresentationDetails.Service = "AmazonS3".
