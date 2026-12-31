// SPDX-License-Identifier: CC0-1.0

//! Whether the budget a Service Catalog association NAMES is one AWS Budgets holds, driven
//! as awsJson1_1 requests through the same `MultiServiceRouter` the production emulator
//! mounts — with Service Catalog and the service that owns budgets on the one shared engine.
//!
//! The rule under test: a budget is another service's resource, so Service Catalog resolves
//! the `BudgetName` an association names against AWS Budgets' records for the caller's
//! account before it records anything, and a name no budget of that account answers to is
//! refused with the modelled `ResourceNotFoundException` — HTTP 400, a single `Message`
//! member — whose sentence names the budget it could not get, leaving the resource's budget
//! list exactly as it was. The modelled surface is the model's own
//! (`smithy_query query="operation" operation="AssociateBudgetWithResource"`: `BudgetName`
//! length 1..100 and `ResourceId` required, an empty output, and `ResourceNotFoundException`
//! with `httpError` 400).
//!
//! Each row varies what the rule generalises over: the KIND of resource the association
//! hangs off (`ResourceId` is "either a portfolio-id or a product-id", so each kind is a
//! row), the SHAPE of the budget name that fills the one variable part of the sentence
//! (`smithy_query query="shape" shape="BudgetName"`: a bare string of length 1..100 with no
//! pattern, so the rows span the minimum length, a plain name, spaces and punctuation, the
//! maximum length, and non-ASCII text), and WHY the account holds no such budget (never
//! created, or created in AWS Budgets and then deleted there). Every row ends on the
//! positive control: the identical call, once the account really holds that budget, is
//! served and reads back. Every expected sentence is built from that row's own request,
//! never from a literal captured from one run.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_budget, create_portfolio, create_product, delete_budget, emulator_with_budgets,
    error_code, message,
};

/// The kind of resource a row associates its budget with, and the admin reader that reports
/// that kind's `Budgets` (`smithy_query query="operation"
/// operation="DescribePortfolio,DescribeProductAsAdmin"`: both carry a `Budgets` member).
#[derive(Debug, Clone, Copy)]
enum ResourceKind {
    Portfolio,
    Product,
}

impl ResourceKind {
    fn reader(self) -> &'static str {
        match self {
            ResourceKind::Portfolio => "DescribePortfolio",
            ResourceKind::Product => "DescribeProductAsAdmin",
        }
    }
}

/// The budget names the rows draw on, each with the case name that reports it: `BudgetName`
/// is a bare string of length 1..100 with no pattern, so these span the shortest a name may
/// be, a plain one, one carrying spaces and punctuation, one of the maximum modelled length,
/// and one of non-ASCII text — all names AWS Budgets' own naming admits.
fn budget_names() -> Vec<(&'static str, String)> {
    vec![
        ("shortest name", "a".to_string()),
        ("plain name", "monthly-cloud-spend".to_string()),
        (
            "spaces and punctuation",
            "Platform Team (prod) $1,000/mo".to_string(),
        ),
        ("longest name", format!("budget-{}", "x".repeat(93))),
        ("non-ascii name", "予算-プラットフォーム".to_string()),
    ]
}

/// Seed one resource of `kind` and answer the id the emulator minted for it.
async fn seed_resource(router: &MultiServiceRouter, kind: ResourceKind, token: &str) -> String {
    match kind {
        ResourceKind::Portfolio => {
            create_portfolio(router, &format!("portfolio-{token}"), "acme", &[], token).await
        }
        ResourceKind::Product => create_product(router, &format!("product-{token}"), token).await,
    }
}

/// The budget names `ListBudgetsForResource` reports for `resource_id`.
async fn listed_names(router: &MultiServiceRouter, case: &str, resource_id: &str) -> Vec<String> {
    let (status, listed) = call(
        router,
        "ListBudgetsForResource",
        &json!({"ResourceId": resource_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListBudgetsForResource({resource_id}) must succeed, got {status} with \
         {listed}"
    );
    reported_names(case, &listed)
}

/// The budget names the admin reader of `kind` reports for `resource_id`.
async fn described_names(
    router: &MultiServiceRouter,
    case: &str,
    kind: ResourceKind,
    resource_id: &str,
) -> Vec<String> {
    let (status, described) = call(router, kind.reader(), &json!({"Id": resource_id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {}({resource_id}) must succeed, got {status} with {described}",
        kind.reader()
    );
    reported_names(case, &described)
}

/// The `BudgetName`s of a reported `Budgets` list, in the order the answer carried them.
fn reported_names(case: &str, body: &Value) -> Vec<String> {
    body["Budgets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|detail: &Value| {
            detail["BudgetName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a BudgetDetail has no name: {detail}"))
                .to_string()
        })
        .collect()
}

/// Drive `AssociateBudgetWithResource` for a budget the account does not hold and assert the
/// modelled refusal, with its one variable part taken from the request this row sent.
async fn assert_budget_not_found(
    router: &MultiServiceRouter,
    case: &str,
    resource_id: &str,
    budget: &str,
) {
    let (status, refused) = call(
        router,
        "AssociateBudgetWithResource",
        &json!({"ResourceId": resource_id, "BudgetName": budget}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a budget AWS Budgets does not hold must be refused, got {status} with \
         {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {refused}"
    );
    assert_eq!(
        message(&refused),
        format!("Unable to get budget: {budget} - the budget doesn't exist."),
        "case {case:?}: the refusal must name the budget it could not get, got {refused}"
    );
}

#[tokio::test]
async fn a_budget_the_account_does_not_hold_is_refused_and_recorded_nowhere() {
    let router = emulator_with_budgets();
    // A budget the account DOES hold, associated with nothing: the refusals below must come
    // from the named budget being absent, not from AWS Budgets holding nothing at all.
    create_budget(&router, "unrelated-cost-budget").await;

    for (kind, token) in [
        (ResourceKind::Portfolio, "absentp"),
        (ResourceKind::Product, "absentr"),
    ] {
        for (index, (row, budget)) in budget_names().into_iter().enumerate() {
            let case = format!("{kind:?} / {row}");
            let resource_id = seed_resource(&router, kind, &format!("{token}{index}")).await;

            // Never created in AWS Budgets.
            assert_budget_not_found(&router, &case, &resource_id, &budget).await;

            // Created there and then deleted there: the account held it and holds it no
            // longer, so the same name is the same refusal.
            create_budget(&router, &budget).await;
            delete_budget(&router, &budget).await;
            assert_budget_not_found(&router, &case, &resource_id, &budget).await;

            // Neither refusal recorded anything: both readers of this resource report no
            // budget at all.
            let listed = listed_names(&router, &case, &resource_id).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: a refused association must record nothing, got {listed:?}"
            );
            let described = described_names(&router, &case, kind, &resource_id).await;
            assert!(
                described.is_empty(),
                "case {case:?}: a refused association must leave {} reporting none, got \
                 {described:?}",
                kind.reader()
            );

            // The positive control: once the account holds that budget, the IDENTICAL call
            // is served with the modelled empty output and the association reads back
            // through both readers.
            create_budget(&router, &budget).await;
            let (status, body) = call(
                &router,
                "AssociateBudgetWithResource",
                &json!({"ResourceId": &resource_id, "BudgetName": &budget}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: a budget the account holds must be associated, got {status} with \
                 {body}"
            );
            assert_eq!(
                body,
                json!({}),
                "case {case:?}: the modelled output carries no member, got {body}"
            );
            let listed = listed_names(&router, &case, &resource_id).await;
            assert_eq!(
                listed,
                vec![budget.clone()],
                "case {case:?}: the stored association must read back, got {listed:?}"
            );
            let described = described_names(&router, &case, kind, &resource_id).await;
            assert_eq!(
                described, listed,
                "case {case:?}: {} must report the budgets ListBudgetsForResource does \
                 ({listed:?}), got {described:?}",
                kind.reader()
            );

            // And the budget going away in AWS Budgets afterwards does not un-record the
            // association already made: what this service holds is the pair it stored.
            delete_budget(&router, &budget).await;
            let listed = listed_names(&router, &case, &resource_id).await;
            assert_eq!(
                listed,
                vec![budget.clone()],
                "case {case:?}: the stored association must stand, got {listed:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_budget_of_the_account_is_resolved_whatever_resource_names_it() {
    let router = emulator_with_budgets();
    let held = "shared-monthly-budget";
    let absent = "never-created-budget";
    create_budget(&router, held).await;

    let portfolio_id = seed_resource(&router, ResourceKind::Portfolio, "resolvep").await;
    let product_id = seed_resource(&router, ResourceKind::Product, "resolver").await;

    for (case, kind, resource_id) in [
        ("portfolio", ResourceKind::Portfolio, &portfolio_id),
        ("product", ResourceKind::Product, &product_id),
    ] {
        // One budget reaches every resource that names it: resolving it for one resource
        // does not consume it for the next.
        let (status, body) = call(
            &router,
            "AssociateBudgetWithResource",
            &json!({"ResourceId": resource_id, "BudgetName": held}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a budget the account holds must be associated, got {status} with \
             {body}"
        );
        let described = described_names(&router, case, kind, resource_id).await;
        assert_eq!(
            described,
            vec![held.to_string()],
            "case {case:?}: {} must report the stored association, got {described:?}",
            kind.reader()
        );
    }

    // A second resource of each kind, asked for a name the account does not hold: the one
    // budget that exists is not what the request named, so it is refused.
    for (case, kind, token) in [
        ("portfolio", ResourceKind::Portfolio, "absent2p"),
        ("product", ResourceKind::Product, "absent2r"),
    ] {
        let resource_id = seed_resource(&router, kind, token).await;
        assert_budget_not_found(&router, case, &resource_id, absent).await;
        let listed = listed_names(&router, case, &resource_id).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused association must record nothing, got {listed:?}"
        );
    }
}
