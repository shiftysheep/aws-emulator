// SPDX-License-Identifier: CC0-1.0

//! The product a custom line item's charges are presented under, as every read of that
//! item reports it: `CreateCustomLineItem` -> `ListCustomLineItems` /
//! `ListCustomLineItemVersions` / `GetBillingGroupCostReport`.
//!
//! RULE: a custom line item's charges are presented under the service its
//! `PresentationDetails.Service` names, and under the service raising the charge — this
//! one — when it names none; that ONE product is what every read of the item reports,
//! as the `ProductCode` of the item and of each of its versions and as the
//! `PRODUCT_NAME` the cost report breaks the item's charges down by, so no two readers
//! of one stored item name different products for its charge.
//!
//! The rows span what the rule generalises over rather than one call: whether the create
//! named a presentation service at all, which service it named, and how long that name
//! is — one character, a plain service name, exactly as long as a `ProductCode` may be
//! (29), one character longer, and the longest a `Service` may be (128) — since
//! `PresentationObject.Service` admits names longer than the `ProductCode` member holds
//! (`smithy_query(query="shape",shape="CustomLineItemProductCode")` against
//! `smithy_query(query="shape",shape="PresentationObject")`).

use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_billingconductor_awsbillingconductor::{
    ComAmazonawsBillingconductorAwsbillingconductorState as BillingConductorState, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// An AWS-managed pricing plan every billing group here computes with: the
/// `PricingPlanFullArn` pattern enumerates it, so no plan has to be created first
/// (`smithy_query(query="shape",shape="PricingPlanFullArn")`).
const MANAGED_PRICING_PLAN: &str = "arn:aws:billingconductor::aws:pricingplan/BasicPricingPlan";

/// The product a custom line item with no `PresentationDetails` presents its charges
/// under: the name this service's own model gives it
/// (`smithy_query(query="service_info")`: `AWSBillingConductor`).
const OWN_PRODUCT_NAME: &str = "AWSBillingConductor";

/// The longest `ProductCode` the listings' member holds
/// (`smithy_query(query="shape",shape="CustomLineItemProductCode")`: `length` 1..29).
const MAX_PRODUCT_CODE_CHARS: usize = 29;

/// The longest `PresentationObject.Service` a create may name
/// (`smithy_query(query="shape",shape="PresentationObject")`: `length` 1..128), which is
/// longer than a `ProductCode` holds.
const MAX_SERVICE_CHARS: usize = 128;

/// A live emulator holding only this service.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    /// A router over ONE shared engine, with the emulated account designated the
    /// organization's PAYER account.
    ///
    /// Billing Conductor is a payer-account-only API (see the `crate::service` module
    /// docs): the store records no payer account by default, so this harness designates
    /// one — the world in which the reads under test are reachable at all. The denial
    /// every other caller gets is asserted in `tests/all/payer_account_gate.rs`.
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        engine
            .state::<BillingConductorState>()
            .lock()
            .payer_account_id = Some(::engine::emulator_account_id().to_string());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router }
    }

    /// Send a JSON body to one of this service's routes with the method the model binds
    /// that route to, and return the status plus the parsed response body.
    async fn send(&self, method: &str, path: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://billingconductor.us-east-1.amazonaws.com{path}"
            ))
            .header("host", "billingconductor.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/us-east-1/billingconductor/aws4_request, \
                 SignedHeaders=host, Signature=00",
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create a billing group and return its ARN.
    async fn billing_group(&self, case: &str, name: &str) -> String {
        let (status, body) = self
            .send(
                "POST",
                "/create-billing-group",
                &json!({
                    "Name": name,
                    "AccountGrouping": { "LinkedAccountIds": [] },
                    "ComputationPreference": { "PricingPlanArn": MANAGED_PRICING_PLAN },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the billing group create to answer HTTP 200, got {status} \
             with {body}"
        );
        arn_of(&body, case)
    }

    /// Create a custom line item from the members `request` carries, filling in the ones
    /// every create needs, and return its ARN.
    async fn custom_line_item(&self, case: &str, group_arn: &str, request: Value) -> String {
        let mut body = json!({
            "Name": "subject",
            "Description": "the custom line item under test",
            "BillingGroupArn": group_arn,
            "ChargeDetails": { "Type": "FEE", "Flat": { "ChargeValue": 12.5 } },
        });
        for (member, value) in members(&request) {
            body[member] = value;
        }
        let (status, response) = self.send("POST", "/create-custom-line-item", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the custom line item create to answer HTTP 200, got {status} \
             with {response}"
        );
        arn_of(&response, case)
    }

    /// `UpdateCustomLineItem` on `arn`, which this case requires to succeed.
    async fn update_ok(&self, case: &str, arn: &str, request: Value) {
        let mut body = json!({ "Arn": arn });
        for (member, value) in members(&request) {
            body[member] = value;
        }
        let (status, response) = self.send("POST", "/update-custom-line-item", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to answer HTTP 200, got {status} with {response}"
        );
    }

    /// The `CustomLineItems` of a SUCCESSFUL `ListCustomLineItems`.
    async fn listed(&self, case: &str, request: Value) -> Vec<Value> {
        let (status, body) = self.send("POST", "/list-custom-line-items", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to answer HTTP 200, got {status} with {body}"
        );
        body.get("CustomLineItems")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// The `CustomLineItemVersions` of a SUCCESSFUL `ListCustomLineItemVersions`.
    async fn versions(&self, case: &str, arn: &str) -> Vec<Value> {
        let (status, body) = self
            .send(
                "POST",
                "/list-custom-line-item-versions",
                &json!({ "Arn": arn }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the version listing to answer HTTP 200, got {status} with \
             {body}"
        );
        body.get("CustomLineItemVersions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// The `PRODUCT_NAME` breakdown of a SUCCESSFUL `GetBillingGroupCostReport` over the
    /// billing periods `range` names, as the products its rows name in response order.
    async fn reported_products(
        &self,
        case: &str,
        group_arn: &str,
        range: Option<Value>,
    ) -> Vec<String> {
        let mut request = json!({ "Arn": group_arn, "GroupBy": ["PRODUCT_NAME"] });
        if let Some(range) = range {
            request["BillingPeriodRange"] = range;
        }
        let (status, body) = self
            .send("POST", "/get-billing-group-cost-report", &request)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the cost report to answer HTTP 200, got {status} with {body}"
        );
        body.get("BillingGroupCostReportResults")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .flat_map(|row| {
                row.get("Attributes")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
            })
            .filter(|attribute| attribute.get("Key") == Some(&json!("PRODUCT_NAME")))
            .map(|attribute| {
                attribute
                    .get("Value")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }
}

/// The members of a JSON object, or none when it is not one.
fn members(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// The `Arn` a create answered with.
fn arn_of(body: &Value, case: &str) -> String {
    body.get("Arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an Arn member, got {body}"))
        .to_string()
}

/// One element's `ProductCode`, absent reported as `None`.
fn product_code(element: &Value) -> Option<String> {
    element
        .get("ProductCode")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The `BillingPeriod` `months` after the CURRENT billing period (negative for earlier),
/// in the zero-padded spelling the modelled `BillingPeriod` pattern allows.
///
/// A write may be applied only from the current or the previous billing period, which
/// the wall clock decides, so every span here is named relative to the service's own
/// current billing period rather than by a fixed month.
fn period(months: i64) -> String {
    let current =
        service_com_amazonaws_billingconductor_awsbillingconductor::state::current_billing_period();
    let (year, month) = current
        .split_once('-')
        .expect("the current billing period is spelled YYYY-MM");
    let total = year.parse::<i64>().expect("a four-digit year") * 12
        + month.parse::<i64>().expect("a month")
        - 1
        + months;
    format!("{:04}-{:02}", total.div_euclid(12), total.rem_euclid(12) + 1)
}

/// One row of the product table: the case, the `PresentationDetails.Service` the create
/// names (none at all for `None`), and the product the item's charges are presented
/// under.
type ProductRow = (&'static str, Option<String>, String);

/// The table the rule is asserted over: a create that names no presentation service, and
/// creates naming services of every length the member admits, including the lengths past
/// what a `ProductCode` holds.
fn product_rows() -> Vec<ProductRow> {
    vec![
        (
            "no presentation details at all",
            None,
            OWN_PRODUCT_NAME.to_string(),
        ),
        (
            "a service the charges are presented under",
            Some("AmazonS3".to_string()),
            "AmazonS3".to_string(),
        ),
        (
            // A service neither the cited case nor the sibling suites name.
            "another service entirely",
            Some("AmazonDynamoDB".to_string()),
            "AmazonDynamoDB".to_string(),
        ),
        (
            "a one-character service, the bottom of the member's length",
            Some("A".to_string()),
            "A".to_string(),
        ),
        (
            "a service exactly as long as a product code may be",
            Some("a".repeat(MAX_PRODUCT_CODE_CHARS)),
            "a".repeat(MAX_PRODUCT_CODE_CHARS),
        ),
        (
            "a service one character longer than a product code may be",
            Some("b".repeat(MAX_PRODUCT_CODE_CHARS + 1)),
            "b".repeat(MAX_PRODUCT_CODE_CHARS + 1),
        ),
        (
            "a service at the top of its own length",
            Some("c".repeat(MAX_SERVICE_CHARS)),
            "c".repeat(MAX_SERVICE_CHARS),
        ),
    ]
}

/// The `ProductCode` the listings report for a product: the product itself, as far as the
/// member's own modelled length holds it — a product whose name is longer has no code the
/// member can carry, so none is reported rather than a value the model excludes.
fn expected_code(product: &str) -> Option<String> {
    (product.chars().count() <= MAX_PRODUCT_CODE_CHARS).then(|| product.to_string())
}

/// THE RULE on the item itself: `ListCustomLineItems` and `ListCustomLineItemVersions`
/// report the product the item's charges are presented under, and the cost report breaks
/// those same charges down under that same product.
#[tokio::test]
async fn every_read_of_an_item_names_the_product_its_charges_are_presented_under() {
    for (case, service, product) in product_rows() {
        let emulator = Emulator::new();
        let group = emulator.billing_group(case, "home").await;
        let create = match &service {
            Some(service) => json!({ "PresentationDetails": { "Service": service } }),
            None => json!({}),
        };
        let item = emulator.custom_line_item(case, &group, create).await;
        let expected = expected_code(&product);

        let listed = emulator
            .listed(case, json!({ "Filters": { "Arns": [item.clone()] } }))
            .await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: expected exactly the created custom line item, got {listed:?}"
        );
        let element = &listed[0];
        assert_eq!(
            product_code(element),
            expected,
            "case {case:?}: expected the listing to report the product the charges are presented \
             under, got {element}"
        );
        // The presentation details the item carries are reported as they were set, so the
        // product code and they cannot disagree about which service presents the charge.
        assert_eq!(
            element
                .get("PresentationDetails")
                .and_then(|details| details.get("Service"))
                .and_then(Value::as_str)
                .map(str::to_string),
            service,
            "case {case:?}: expected the presentation details the create set, got {element}"
        );

        let versions = emulator.versions(case, &item).await;
        assert_eq!(
            versions.len(),
            1,
            "case {case:?}: expected the one generation the create opened, got {versions:?}"
        );
        for (index, version) in versions.iter().enumerate() {
            assert_eq!(
                product_code(version),
                expected,
                "case {case:?}: expected version {index} to report the same product as the item, \
                 got {version}"
            );
        }

        assert_eq!(
            emulator.reported_products(case, &group, None).await,
            vec![product.clone()],
            "case {case:?}: expected the cost report to present the item's charge under {product:?}"
        );
    }
}

/// THE RULE across the item's history: every generation of one item reports the product
/// its charges are presented under, and the item's own listing in each billing period
/// agrees with the version in effect there — a later write opens a generation but names
/// no presentation details of its own (`UpdateCustomLineItem` models none), so the
/// product a generation presents under is the one the item was created with.
#[tokio::test]
async fn every_generation_of_an_item_reports_the_same_product_as_the_item() {
    for (case, service, product) in product_rows() {
        let emulator = Emulator::new();
        let group = emulator.billing_group(case, "home").await;
        let mut create = members(&json!({
            "BillingPeriodRange": { "InclusiveStartBillingPeriod": period(-1) },
        }));
        if let Some(service) = &service {
            create.insert(
                "PresentationDetails".to_string(),
                json!({ "Service": service }),
            );
        }
        let item = emulator
            .custom_line_item(case, &group, Value::Object(create))
            .await;
        // A write applied from the current billing period on closes the generation the
        // create opened at that period and opens a second one.
        emulator
            .update_ok(
                case,
                &item,
                json!({
                    "Description": "the custom line item as it now stands",
                    "BillingPeriodRange": { "InclusiveStartBillingPeriod": period(0) },
                }),
            )
            .await;
        let expected = expected_code(&product);

        let versions = emulator.versions(case, &item).await;
        assert_eq!(
            versions.len(),
            2,
            "case {case:?}: expected the frozen generation and the newest one, got {versions:?}"
        );
        for (index, version) in versions.iter().enumerate() {
            assert_eq!(
                product_code(version),
                expected,
                "case {case:?}: expected version {index} to report the product the charges are \
                 presented under, got {version}"
            );
        }

        // The item's own listing in each of the two billing periods reports the product
        // of the generation in effect there — the same one, from the same create.
        for billing_period in [period(-1), period(0)] {
            let listed = emulator
                .listed(
                    case,
                    json!({
                        "BillingPeriod": billing_period,
                        "Filters": { "Arns": [item.clone()] },
                    }),
                )
                .await;
            assert_eq!(
                listed.len(),
                1,
                "case {case:?}: expected the item to be reported in {billing_period}, got \
                 {listed:?}"
            );
            assert_eq!(
                product_code(&listed[0]),
                expected,
                "case {case:?}: expected the listing in {billing_period} to report the product \
                 the charges are presented under, got {}",
                listed[0]
            );
        }

        // And the charges of both generations are broken down under that one product.
        let range = json!({
            "InclusiveStartBillingPeriod": period(-1),
            "ExclusiveEndBillingPeriod": period(1),
        });
        assert_eq!(
            emulator.reported_products(case, &group, Some(range)).await,
            vec![product.clone()],
            "case {case:?}: expected every period's charges under {product:?}"
        );
    }
}
