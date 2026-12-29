// SPDX-License-Identifier: CC0-1.0

//! What a walk of a plan listing serves when the store CHANGES between two of its pages.
//!
//! The rule under test, over a set of changes rather than one recorded walk: a pagination
//! token of this service names the plan the next page resumes AFTER, so where a walk goes
//! next is decided by the store as it stands at that moment and not by how far into an
//! earlier snapshot of it the walk had got. Every plan stored for the whole of a walk is
//! therefore served exactly once, in ARN order, whatever the store gains or loses in the
//! meantime — a plan deleted mid-walk takes no other plan's turn with it, and a plan
//! created mid-walk is served when the walk has not passed its place yet and left alone
//! when it has.
//!
//! The rows span what the store can do between two pages (the named plan deleted, the next
//! plan deleted, a later plan deleted, a plan created, several changes at once, nothing at
//! all), and every row is driven through both listings that page the plan store:
//! `ListPlans` and `ListPlansInRegion`.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::plan_lifecycle::{call, call_in_region, create_plan, router};

/// The Region pair every plan in this suite covers, so both listings report all of them.
const REGIONS: [&str; 2] = ["eu-west-1", "eu-central-1"];

/// The Region a Region-scoped case asks the listing from — one of [`REGIONS`].
const REGION: &str = "eu-west-1";

/// How many plans a walk in this suite starts out over: enough for a page to end before
/// the list does and for a change to reach a plan behind, at and ahead of the walk.
const PLANS: usize = 4;

/// Call one plan listing: the account-wide one account-scoped, the Region-scoped one from
/// a Region the fixture's plans cover.
async fn list(router: &MultiServiceRouter, operation: &str, request: &Value) -> Value {
    let (status, body) = match operation {
        "ListPlansInRegion" => call_in_region(router, REGION, operation, request).await,
        _ => call(router, operation, request).await,
    };
    assert_eq!(
        status, 200,
        "case {operation:?}: expected 200 from the listing, got {status} with {body}"
    );
    body
}

/// The ARNs a page carries, in the order it carried them.
fn arns_of(page: &Value) -> Vec<String> {
    page["plans"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| entry["arn"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Every plan `operation` reports right now, in the order it reports them: an absent
/// `maxResults` asks for as many as the member's range allows, which is more than this
/// suite ever stores.
async fn whole_listing(router: &MultiServiceRouter, operation: &str) -> Vec<String> {
    let page = list(router, operation, &json!({})).await;
    assert!(
        page["nextToken"].is_null(),
        "case {operation:?}: the whole listing was expected on one page, got {page}"
    );
    arns_of(&page)
}

/// RULE: a walk resumes after the PLAN its token names, so every plan stored throughout
/// the walk is served exactly once in ARN order however the store changes between pages.
#[tokio::test]
async fn a_plan_walk_serves_every_plan_stored_throughout_it() {
    // Each row says what happens to the store after the walk's first page: which of the
    // stored plans, by their place in ARN order, are deleted, and how many plans are
    // created. A created plan's ARN carries a minted suffix, so where it sorts is not the
    // case's to choose — which is why what the walk must serve is read back out of the
    // store rather than written here.
    let rows: Vec<(&str, &[usize], usize)> = vec![
        ("nothing changes", &[], 0),
        ("the plan the token names is deleted", &[0], 0),
        ("the plan the next page would serve is deleted", &[1], 0),
        ("a plan further down the listing is deleted", &[3], 0),
        ("the named plan and the one after it are deleted", &[0, 1], 0),
        ("every plan the walk has not served is deleted", &[1, 2, 3], 0),
        ("a plan is created", &[], 1),
        ("plans are created and deleted at once", &[0, 2], 2),
    ];

    for (case, deleted, created) in rows {
        for operation in ["ListPlans", "ListPlansInRegion"] {
            let case = format!("{operation} where {case}");
            let router = router();
            let mut stored: Vec<String> = Vec::new();
            for index in 0..PLANS {
                stored.push(create_plan(&router, &format!("walked-{index}"), REGIONS).await);
            }
            // The store is keyed by ARN, so each listing reports in ascending ARN order.
            stored.sort();

            // The walk's first page: one plan, and a token naming it.
            let page = list(&router, operation, &json!({"maxResults": 1})).await;
            let served = arns_of(&page);
            assert_eq!(
                served,
                stored[..1].to_vec(),
                "case {case:?}: expected the first page to carry the first plan in ARN \
                 order, got {served:?}"
            );
            let token = page["nextToken"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| panic!("case {case:?}: expected a token on a partial page"));
            let resumed_after = served[0].clone();

            // The store changes under the walk.
            for index in deleted {
                let doomed = &stored[*index];
                let (status, body) = call(&router, "DeletePlan", &json!({"arn": doomed})).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: DeletePlan {doomed:?} expected 200, got {status} with \
                     {body}"
                );
            }
            for index in 0..created {
                create_plan(&router, &format!("arrived-{index}"), REGIONS).await;
            }

            // What the walk still owes: every plan the listing holds NOW that the listing
            // reports after the plan the token named.
            let expected: Vec<String> = whole_listing(&router, operation)
                .await
                .into_iter()
                .filter(|arn| *arn > resumed_after)
                .collect();

            // The rest of the walk, a page at a time, until the listing hands out no
            // further token. One look per plan it could still serve, plus one.
            let mut walked: Vec<String> = Vec::new();
            let mut token = Some(token);
            for _ in 0..=expected.len() {
                let Some(resume) = token.clone() else {
                    break;
                };
                let page = list(
                    &router,
                    operation,
                    &json!({"maxResults": 1, "nextToken": resume}),
                )
                .await;
                walked.extend(arns_of(&page));
                token = page["nextToken"].as_str().map(str::to_string);
            }
            assert!(
                token.is_none(),
                "case {case:?}: expected the walk to end, got a further token {token:?}"
            );
            assert_eq!(
                walked, expected,
                "case {case:?}: expected the walk to serve {expected:?} after \
                 {resumed_after:?}, got {walked:?}"
            );
            assert!(
                !walked.contains(&resumed_after),
                "case {case:?}: expected the plan the token named not to be served twice, \
                 got {walked:?}"
            );
        }
    }
}

/// RULE, read the other way round: a plan stored for the whole of a walk is served by it
/// even when the plan served on the page before it is deleted mid-walk — the skip the
/// walk of a positional token performs.
#[tokio::test]
async fn a_plan_is_not_skipped_when_the_plan_before_it_is_deleted_mid_walk() {
    for operation in ["ListPlans", "ListPlansInRegion"] {
        let router = router();
        let mut stored: Vec<String> = Vec::new();
        for index in 0..3 {
            stored.push(create_plan(&router, &format!("kept-{index}"), REGIONS).await);
        }
        stored.sort();

        let first = list(&router, operation, &json!({"maxResults": 1})).await;
        assert_eq!(
            arns_of(&first),
            stored[..1].to_vec(),
            "case {operation:?}: expected the first plan in ARN order, got {first}"
        );
        let token = first["nextToken"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| panic!("case {operation:?}: expected a token, got {first}"));

        let (status, body) = call(&router, "DeletePlan", &json!({"arn": stored[0]})).await;
        assert_eq!(
            status, 200,
            "case {operation:?}: DeletePlan expected 200, got {status} with {body}"
        );

        let second = list(
            &router,
            operation,
            &json!({"maxResults": 1, "nextToken": token}),
        )
        .await;
        let served = arns_of(&second);
        assert_eq!(
            served,
            stored[1..2].to_vec(),
            "case {operation:?}: expected the plan stored right after the deleted one, got \
             {served:?}"
        );
    }
}
