// SPDX-License-Identifier: CC0-1.0

//! The per-account store caps, driven over the service's real `restJson1` wire through
//! [`MultiServiceRouter::dispatch`](smithy_server_runtime::MultiServiceRouter::dispatch) —
//! the same path the production router serves.
//!
//! RULE under test: a store cap bounds the resources the store holds NOW, and every
//! capped resource kind of this service has a delete — so a caller that reaches a cap
//! makes room by deleting one of its stored resources and the next create is served. The
//! modelled 402 `ServiceLimitExceededException` a create past a cap earns is RECOVERABLE
//! rather than terminal, it frees room for exactly the resources the delete removed (the
//! cap still holds afterwards), and it never evicts a stored resource to make room.
//!
//! The rows of the first table span the capped per-account stores themselves — pricing
//! plans, pricing rules, billing groups and custom line items — which is what the rule
//! generalises over: each store carries its own cap constant, its own create, its own
//! delete, its own modelled `LimitCode` and `ResourceType` and its own reader, and every
//! row drives all of them. The second table varies how MANY resources one round of
//! deletes removes (1, 2, 3), because the rule is about how far under the cap the store
//! is rather than about a single delete.
//!
//! Every result is read back out of state through the kind's own `List` rather than taken
//! from the answer of the call under test.

use crate::payer_account_gate::{error_code, Emulator};
use serde_json::{json, Value};
use service_com_amazonaws_billingconductor_awsbillingconductor::state::{
    MAX_BILLING_GROUPS, MAX_CUSTOM_LINE_ITEMS, MAX_PRICING_PLANS, MAX_PRICING_RULES,
};

/// One capped per-account store: what fills it, what makes room in it again, what reports
/// what it holds, and the modelled refusal a create past the cap carries.
struct CapCase {
    /// The resource kind, which picks the create body and names every case.
    kind: &'static str,
    /// How many of them the store holds — the crate's own bound, not a number retyped
    /// here.
    cap: usize,
    /// The create that fills the store, at its modelled HTTP binding.
    create_path: &'static str,
    /// The delete that makes room in it again.
    delete_path: &'static str,
    /// The read that reports what the store holds, filtered by ARN.
    list_path: &'static str,
    /// The member of that read's response the resources come back in.
    listed: &'static str,
    /// The `LimitCode` and `ResourceType` of `ServiceLimitExceededException` the refusal
    /// at the cap carries.
    limit_code: &'static str,
    resource_type: &'static str,
}

/// Every store this service caps per account, each with the delete that reclaims an entry
/// of it.
const CASES: &[CapCase] = &[
    CapCase {
        kind: "pricing plan",
        cap: MAX_PRICING_PLANS,
        create_path: "/create-pricing-plan",
        delete_path: "/delete-pricing-plan",
        list_path: "/list-pricing-plans",
        listed: "PricingPlans",
        limit_code: "PricingPlansPerAccount",
        resource_type: "pricingplan",
    },
    CapCase {
        kind: "pricing rule",
        cap: MAX_PRICING_RULES,
        create_path: "/create-pricing-rule",
        delete_path: "/delete-pricing-rule",
        list_path: "/list-pricing-rules",
        listed: "PricingRules",
        limit_code: "PricingRulesPerAccount",
        resource_type: "pricingrule",
    },
    CapCase {
        kind: "billing group",
        cap: MAX_BILLING_GROUPS,
        create_path: "/create-billing-group",
        delete_path: "/delete-billing-group",
        list_path: "/list-billing-groups",
        listed: "BillingGroups",
        limit_code: "BillingGroupsPerAccount",
        resource_type: "billinggroup",
    },
    CapCase {
        kind: "custom line item",
        cap: MAX_CUSTOM_LINE_ITEMS,
        create_path: "/create-custom-line-item",
        delete_path: "/delete-custom-line-item",
        list_path: "/list-custom-line-items",
        listed: "CustomLineItems",
        limit_code: "CustomLineItemsPerAccount",
        resource_type: "customlineitem",
    },
];

/// How many ARNs one `Filters.Arns` may name (`@length` 1..100 on every one of the four
/// list filters, `smithy_query(query="shape",shape="ListPricingPlansFilter")`), which is
/// also how many stored resources one read can be asked to account for.
const FILTER_ARNS: usize = 100;

/// The resource a create of `kind` needs to exist first — a billing group's pricing plan,
/// a custom line item's billing group — or an empty string for a kind that needs none.
async fn dependency(em: &Emulator, kind: &str) -> String {
    match kind {
        "billing group" => {
            created(em, "/create-pricing-plan", &json!({"Name": "CapHolderPlan"})).await
        }
        "custom line item" => {
            let plan = created(em, "/create-pricing-plan", &json!({"Name": "CapHolderPlan"})).await;
            created(
                em,
                "/create-billing-group",
                &json!({
                    "Name": "CapHolderGroup",
                    "AccountGrouping": {"LinkedAccountIds": []},
                    "ComputationPreference": {"PricingPlanArn": plan},
                }),
            )
            .await
        }
        _ => String::new(),
    }
}

/// The body of the `index`-th create of `case.kind`: the members that create requires,
/// with a name of its own so no row is refused for a reason other than the cap.
fn create_body(case: &CapCase, index: usize, dependency: &str) -> Value {
    let name = format!("CapCase{index}");
    match case.kind {
        "pricing plan" => json!({"Name": name}),
        "pricing rule" => json!({
            "Name": name,
            "Scope": "GLOBAL",
            "Type": "MARKUP",
            "ModifierPercentage": 10.0,
        }),
        "billing group" => json!({
            "Name": name,
            "AccountGrouping": {"LinkedAccountIds": []},
            "ComputationPreference": {"PricingPlanArn": dependency},
        }),
        "custom line item" => json!({
            "Name": name,
            "Description": "one of the items the store is filled with",
            "BillingGroupArn": dependency,
            "ChargeDetails": {"Type": "FEE", "Flat": {"ChargeValue": 1.0}},
        }),
        other => unreachable!("no create is known for a {other}"),
    }
}

/// Create one resource that the test's setup needs and hand back its ARN.
async fn created(em: &Emulator, path: &str, body: &Value) -> String {
    let (status, answered, _) = em.post(path, body).await;
    assert_eq!(
        status, 200,
        "setup {path} {body}: expected HTTP 200, got {status} with {answered:?}"
    );
    let arn = answered["Arn"].as_str().unwrap_or_default();
    assert!(
        !arn.is_empty(),
        "setup {path} {body}: expected an Arn in the answer, got {answered:?}"
    );
    arn.to_string()
}

/// The ARNs the kind's own reader reports out of `arns` — how the store is asked what it
/// holds, instead of trusting the answer of the call under test.
async fn reported(em: &Emulator, case: &CapCase, arns: &[String]) -> Vec<String> {
    let (status, body, _) = em
        .post(
            case.list_path,
            &json!({"Filters": {"Arns": arns}, "MaxResults": FILTER_ARNS}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {:?}: {} over {} ARNs: expected HTTP 200, got {status} with {body:?}",
        case.kind,
        case.list_path,
        arns.len()
    );
    body[case.listed]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|resource| resource["Arn"].as_str().map(str::to_string))
        .collect()
}

/// Is `arn` a resource the store still reports?
async fn is_stored(em: &Emulator, case: &CapCase, arn: &str) -> bool {
    !reported(em, case, std::slice::from_ref(&arn.to_string()))
        .await
        .is_empty()
}

/// Assert the create of the `index`-th resource is refused the way a create at the cap is:
/// the modelled 402 `ServiceLimitExceededException`, carrying this store's own limit code
/// and resource type.
async fn assert_refused_at_the_cap(
    em: &Emulator,
    case: &CapCase,
    dependency: &str,
    index: usize,
    situation: &str,
) {
    let (status, body, _) = em
        .post(case.create_path, &create_body(case, index, dependency))
        .await;
    assert_eq!(
        status, 402,
        "case {:?} with {situation}: expected HTTP 402, got {status} with {body:?}",
        case.kind
    );
    assert_eq!(
        error_code(&body),
        "ServiceLimitExceededException",
        "case {:?} with {situation}: expected ServiceLimitExceededException, got {body:?}",
        case.kind
    );
    assert_eq!(
        body["LimitCode"].as_str(),
        Some(case.limit_code),
        "case {:?} with {situation}: expected the limit code {:?}, got {body:?}",
        case.kind,
        case.limit_code
    );
    assert_eq!(
        body["ResourceType"].as_str(),
        Some(case.resource_type),
        "case {:?} with {situation}: expected the resource type {:?}, got {body:?}",
        case.kind,
        case.resource_type
    );
}

/// Delete one stored resource through the kind's own delete, which must answer with the
/// ARN it removed.
async fn delete_one(em: &Emulator, case: &CapCase, arn: &str) {
    let (status, body, _) = em.post(case.delete_path, &json!({"Arn": arn})).await;
    assert_eq!(
        status, 200,
        "case {:?}: {} {arn}: expected HTTP 200, got {status} with {body:?}",
        case.kind, case.delete_path
    );
    assert_eq!(
        body["Arn"].as_str(),
        Some(arn),
        "case {:?}: expected the delete to answer {arn}, got {body:?}",
        case.kind
    );
}

/// RULE: a create refused at a store cap is recoverable — deleting one stored resource of
/// that kind makes room for exactly one more create, which is then served and readable,
/// and the store is back at its cap afterwards without anything having been evicted.
#[tokio::test]
async fn a_delete_makes_room_at_every_store_cap() {
    for case in CASES {
        let em = Emulator::payer();
        let dependency = dependency(&em, case.kind).await;

        // Fill the store to its cap, keeping every ARN so the survivors can be read back.
        let mut stored: Vec<String> = Vec::with_capacity(case.cap);
        for index in 0..case.cap {
            let arn = created(
                &em,
                case.create_path,
                &create_body(case, index, &dependency),
            )
            .await;
            stored.push(arn);
        }

        assert_refused_at_the_cap(&em, case, &dependency, case.cap, "a full store").await;

        // Make room with the kind's own delete. The FIRST resource stored goes, so what
        // is freed is not the entry the cap was reached with.
        let freed = stored
            .first()
            .expect("the filled store holds at least one resource")
            .clone();
        delete_one(&em, case, &freed).await;
        assert!(
            !is_stored(&em, case, &freed).await,
            "case {:?}: expected the deleted {freed} to be out of the store",
            case.kind
        );

        // The create the full store refused is served now, and what it minted is readable.
        let minted = created(
            &em,
            case.create_path,
            &create_body(case, case.cap, &dependency),
        )
        .await;
        assert!(
            is_stored(&em, case, &minted).await,
            "case {:?}: expected the create after the delete to be readable, {minted} is not",
            case.kind
        );

        // One delete made room for exactly one create: the store is at its cap again.
        assert_refused_at_the_cap(&em, case, &dependency, case.cap + 1, "a refilled store").await;

        // Nothing was evicted to make room: of the first ARNs the store was filled with,
        // every one but the deleted one is still reported.
        let sample: Vec<String> = stored.iter().take(FILTER_ARNS).cloned().collect();
        let survivors = reported(&em, case, &sample).await;
        assert!(
            !survivors.contains(&freed),
            "case {:?}: expected {freed} to be gone, the read reports it among {} survivors",
            case.kind,
            survivors.len()
        );
        assert_eq!(
            survivors.len(),
            sample.len() - 1,
            "case {:?}: expected {} of the first {} resources to have survived, got {}",
            case.kind,
            sample.len() - 1,
            sample.len(),
            survivors.len()
        );
    }
}

/// RULE: the room a round of deletes makes is one create per resource removed — after N
/// deletes exactly N creates are served and the next one is refused at the cap again.
#[tokio::test]
async fn deletes_make_room_for_exactly_as_many_creates() {
    let case = &CASES[0];
    let em = Emulator::payer();
    let dependency = dependency(&em, case.kind).await;

    let mut stored: Vec<String> = Vec::with_capacity(case.cap);
    for index in 0..case.cap {
        let arn = created(
            &em,
            case.create_path,
            &create_body(case, index, &dependency),
        )
        .await;
        stored.push(arn);
    }

    // The next name a create takes, and how many of the filled-in resources have been
    // deleted so far: each round deletes the next ones and creates under fresh names.
    let mut next_index = case.cap;
    let mut deleted = 0usize;
    for freed in [1usize, 2, 3] {
        for _ in 0..freed {
            let arn = stored[deleted].clone();
            delete_one(&em, case, &arn).await;
            deleted += 1;
        }

        for served in 0..freed {
            let minted = created(
                &em,
                case.create_path,
                &create_body(case, next_index, &dependency),
            )
            .await;
            next_index += 1;
            assert!(
                is_stored(&em, case, &minted).await,
                "case {freed} deleted, create {served}: expected {minted} to be readable",
            );
        }

        assert_refused_at_the_cap(
            &em,
            case,
            &dependency,
            next_index,
            &format!("{freed} deleted and {freed} created again"),
        )
        .await;
    }
}
