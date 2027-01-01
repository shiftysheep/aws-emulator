// SPDX-License-Identifier: CC0-1.0

//! How the two plan listings (`ListPlans` and `ListPlansInRegion`) treat a `nextToken`.
//!
//! The rule under test, over a SET of values and over BOTH listings rather than one
//! recorded call: a pagination token of this service is an opaque value the service itself
//! serialises — it NAMES the plan the next page resumes after — so a `nextToken` the
//! service cannot recover a plan of its own serialising from is refused as a 400 client
//! error whose message is the fixed text `Failed to decrypt or deserialize the token: `
//! followed by the rejected value exactly as the request carried it, while a token the
//! listing DID issue resumes its walk at the plan the listing reports after the named one.
//! Because the token names a plan rather than a position, each listing resolves it against
//! its OWN selection: the Region-scoped listing resumes after that plan's place in ARN
//! order whether or not the plan itself is one it reports.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::plan_lifecycle::{call, call_in_region, create_plan, error_code, error_message, router};

/// The fixed text of the refusal, written here as a literal so the test pins the wording
/// rather than reading it from the code under test.
const REFUSAL_PREFIX: &str = "Failed to decrypt or deserialize the token: ";

/// The Region pair the plans a Region-scoped case reports from cover.
const HERE: [&str; 2] = ["eu-west-1", "eu-central-1"];

/// The Region a Region-scoped case asks the listing from — one of [`HERE`].
const HERE_REGION: &str = "eu-west-1";

/// The Region pair of the plans stored to show what the narrowing leaves out.
const ELSEWHERE: [&str; 2] = ["us-east-1", "us-west-2"];

/// Call one plan listing: the account-wide one account-scoped, the Region-scoped one from
/// a Region the fixture's plans cover.
async fn list(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    match operation {
        "ListPlansInRegion" => call_in_region(router, HERE_REGION, operation, request).await,
        _ => call(router, operation, request).await,
    }
}

/// Assert that `operation` refuses `token` in this service's one token wording.
async fn assert_refused(
    router: &MultiServiceRouter,
    operation: &str,
    token: &str,
    case: &str,
) {
    let (status, body) = list(router, operation, &json!({"nextToken": token})).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} with {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, "ValidationException",
        "case {case:?}: expected the code a page marker nothing can be resumed from is refused \
         under, got {code:?} in {body}"
    );
    let expected = format!("{REFUSAL_PREFIX}{token}");
    let message = error_message(&body);
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message {expected:?}, got {message:?}"
    );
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

/// Both plan listings refuse a `nextToken` of a form they could not have issued — the
/// rows differ in form and in size, and one of them is the very ARN the store is keyed by,
/// a value that names a plan the listing reports and must still not be read as a token of
/// this service's own serialising.
#[tokio::test]
async fn plan_listings_refuse_a_next_token_of_a_form_they_never_issued() {
    let router = router();
    let stored = create_plan(&router, "paged-here", HERE).await;
    create_plan(&router, "paged-too", HERE).await;
    create_plan(&router, "paged-away", ELSEWHERE).await;

    let tokens: Vec<(&str, String)> = vec![
        (
            "a word no page handed out",
            "forged-page-token-never-issued".to_string(),
        ),
        (
            "an opaque blob of another service's making",
            "eyJvZmZzZXQiOjF9".to_string(),
        ),
        ("the ARN of a plan the account holds", stored.clone()),
        ("a negative position", "-1".to_string()),
        ("a decimal position", "1.5".to_string()),
        ("a position padded with a space", " 1".to_string()),
        ("a hexadecimal position", "0x1".to_string()),
        ("a value that is not ASCII", "jeton-contrôlé".to_string()),
        ("a value 2048 bytes long", "z".repeat(2048)),
        (
            "a position far past the end of either listing",
            "99999".to_string(),
        ),
    ];

    for operation in ["ListPlans", "ListPlansInRegion"] {
        for (token_case, token) in &tokens {
            let case = format!("{operation} with {token_case}");
            assert_refused(&router, operation, token, &case).await;
        }
    }
}

/// RULE: a token names the PLAN the next page resumes after, so each listing resolves it
/// against its own selection — the walk of a listing serves every plan it reports exactly
/// once, in ARN order, and a token the ACCOUNT-WIDE listing issued resumes the
/// Region-scoped one after that same plan's place in ARN order even when the named plan is
/// one the Region does not hold.
#[tokio::test]
async fn a_plan_listing_token_names_the_plan_its_next_page_resumes_after() {
    // Rows differ in how many plans the queried Region holds and how many are stored only
    // elsewhere, so the two listings disagree about which plans their lists hold.
    for (available, elsewhere) in [(0usize, 0usize), (0, 2), (1, 2), (3, 1)] {
        let router = router();
        let mut here: Vec<String> = Vec::new();
        for index in 0..available {
            here.push(create_plan(&router, &format!("here-{index}"), HERE).await);
        }
        let mut all = here.clone();
        for index in 0..elsewhere {
            all.push(create_plan(&router, &format!("away-{index}"), ELSEWHERE).await);
        }
        // The store is keyed by ARN, so each listing reports in ascending ARN order.
        here.sort();
        all.sort();

        for (operation, expected) in [("ListPlans", &all), ("ListPlansInRegion", &here)] {
            let total = expected.len();
            // One page per plan: each page carries the plan the listing reports next and
            // hands out a token naming it, until the last one hands out none.
            let mut token: Option<String> = None;
            for (index, resumed_at) in expected.iter().enumerate() {
                let case = format!("{operation} over {total} plans at page {index}");
                let mut request = json!({"maxResults": 1});
                if let Some(token) = &token {
                    request["nextToken"] = json!(token);
                }
                let (status, page) = list(&router, operation, &request).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200, got {status} with {page}"
                );
                let arns = arns_of(&page);
                assert_eq!(
                    arns,
                    vec![resumed_at.clone()],
                    "case {case:?}: expected the plan this listing reports next, got {arns:?}"
                );
                token = page["nextToken"].as_str().map(str::to_string);
                assert_eq!(
                    token.is_some(),
                    index + 1 < total,
                    "case {case:?}: expected a further token only while plans remain, got \
                     {token:?}"
                );
            }

            // A listing with nothing to report serves an empty page and hands out no token
            // to resume from.
            if total == 0 {
                let case = format!("{operation} over no plans at all");
                let (status, page) = list(&router, operation, &json!({"maxResults": 1})).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200, got {status} with {page}"
                );
                assert!(
                    arns_of(&page).is_empty() && page["nextToken"].is_null(),
                    "case {case:?}: expected an empty page and no token, got {page}"
                );
            }
        }

        // A token the account-wide listing issued names a plan; the Region-scoped listing
        // resumes after that plan's place in ARN order, whether or not it reports the plan
        // itself.
        let mut token: Option<String> = None;
        for (index, named) in all.iter().enumerate() {
            let case =
                format!("ListPlansInRegion resuming after the plan at ARN order {index}");
            let mut request = json!({"maxResults": 1});
            if let Some(token) = &token {
                request["nextToken"] = json!(token);
            }
            let (_, page) = list(&router, "ListPlans", &request).await;
            token = page["nextToken"].as_str().map(str::to_string);
            let Some(issued) = &token else {
                break;
            };
            let expected: Vec<String> = here
                .iter()
                .filter(|candidate| *candidate > named)
                .take(1)
                .cloned()
                .collect();
            let (status, resumed) = list(
                &router,
                "ListPlansInRegion",
                &json!({"maxResults": 1, "nextToken": issued}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {resumed}"
            );
            let arns = arns_of(&resumed);
            assert_eq!(
                arns, expected,
                "case {case:?}: expected the plans this Region holds after {named:?}, got \
                 {arns:?}"
            );
        }
    }
}

/// The token each listing DOES issue resumes its walk: every plan the listing reports
/// arrives exactly once, in ARN order, and the walk ends on its own.
#[tokio::test]
async fn the_token_a_plan_listing_issues_resumes_its_walk() {
    let router = router();
    let mut here: Vec<String> = Vec::new();
    for index in 0..3 {
        here.push(create_plan(&router, &format!("walk-here-{index}"), HERE).await);
    }
    let mut all = here.clone();
    for index in 0..2 {
        all.push(create_plan(&router, &format!("walk-away-{index}"), ELSEWHERE).await);
    }
    here.sort();
    all.sort();

    for (operation, expected) in [("ListPlans", &all), ("ListPlansInRegion", &here)] {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One look per entry, plus one for the page that ends the walk.
        for round in 0..=expected.len() {
            let mut request = json!({"maxResults": 1});
            if let Some(token) = &token {
                request["nextToken"] = json!(token);
            }
            let case = format!("{operation} page {round}");
            let (status, page) = list(&router, operation, &request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {page}"
            );
            seen.extend(arns_of(&page));
            token = page["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {operation:?}: expected the walk to end, got a further token {token:?}"
        );
        assert_eq!(
            &seen, expected,
            "case {operation:?}: expected {expected:?} over the walk, got {seen:?}"
        );
    }
}
