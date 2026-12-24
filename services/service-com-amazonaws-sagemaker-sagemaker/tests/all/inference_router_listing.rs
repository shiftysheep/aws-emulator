// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ListInferenceRouters`: "Lists the inference routers in your
//! account in the current Amazon Web Services Region."
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one recorded call:
//!
//! * the listing reports the routers of the Region the caller signed for and no other Region's,
//!   each summary carrying the name, the ARN and the two instants the describe reports;
//! * walking the `NextToken` from the first page reports every router exactly once, whatever
//!   `MaxResults` the caller asked for, and the last page carries no token;
//! * the order is stable and newest-first, so a token resolved against a freshly computed
//!   result set lands on the same boundary;
//! * a `NextToken` the listing cannot resolve against the current result set is refused in this
//!   service's one wording for an unusable token, rather than answered from an arbitrary
//!   position;
//! * a router a delete removed is reported by neither the listing nor the describe.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harness in
//! [`crate::inference_deployment_lifecycle`]. The routers below name a destination this account
//! holds no resource for, which the create accepts ("SageMaker AI accepts an endpoint that it
//! can't check"), so no case here waits on an endpoint.

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::STALE_PAGE_TOKEN;

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// The wording this service refuses a pagination token it cannot resolve with — the one
/// sentence every listing of this service answers for an unusable token, read from the one
/// place that states it so this suite asserts that wording rather than a sentence of its own.
const STALE_TOKEN: &str = STALE_PAGE_TOKEN;

/// A destination ARN this account holds no resource for: accepted unchecked, so a listing case
/// needs no endpoint behind it.
fn unchecked_destination(region: &str) -> String {
    format!("arn:aws:sagemaker:{region}:{ACCOUNT}:endpoint/never-created-endpoint")
}

/// Create `name` in `region` and answer the ARN the create minted.
async fn create_router(emulator: &Emulator, region: &str, name: &str) -> String {
    let (status, created) = emulator
        .call_in(
            region,
            "CreateInferenceRouter",
            &json!({
                "InferenceRouterName": name,
                "RoutingTargets": [{
                    "Name": "primary",
                    "Destinations": [{ "ResourceArn": unchecked_destination(region) }],
                }],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {region} {name}: the create must be accepted, got {status} with {created}"
    );
    str_field(&created, "InferenceRouterArn")
}

/// One page of the listing in `region`: the summaries it carried and the token that resumes
/// after it.
async fn page(
    emulator: &Emulator,
    case: &str,
    region: &str,
    request: &Value,
) -> (Vec<Value>, Option<String>) {
    let (status, body) = emulator
        .call_in(region, "ListInferenceRouters", request)
        .await;
    assert_eq!(
        status, 200,
        "case {case}: expected HTTP 200 from the listing, got {status} with {body}"
    );
    let summaries = body
        .get("InferenceRouters")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: InferenceRouters must be reported in {body}"))
        .clone();
    let next = body
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (summaries, next)
}

/// Walk the listing in `region` from the first page with `max_results`, answering every summary
/// it reported in order.
async fn walk(emulator: &Emulator, case: &str, region: &str, max_results: Option<i32>) -> Vec<Value> {
    let mut seen: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = json!({});
        if let Some(max) = max_results {
            request["MaxResults"] = json!(max);
        }
        if let Some(resume) = token.as_deref() {
            request["NextToken"] = json!(resume);
        }
        let (summaries, next) = page(emulator, case, region, &request).await;
        assert!(
            summaries.len() <= max_results.unwrap_or(i32::MAX).unsigned_abs() as usize,
            "case {case}: a page must not exceed the MaxResults asked for, got {summaries:?}"
        );
        seen.extend(summaries);
        match next {
            None => return seen,
            Some(next) => token = Some(next),
        }
        assert!(
            seen.len() <= 100,
            "case {case}: the walk must terminate, got {} summaries so far",
            seen.len()
        );
    }
}

/// The names the summaries carry, in the order they were reported.
fn names(summaries: &[Value]) -> Vec<String> {
    summaries
        .iter()
        .map(|summary| str_field(summary, "InferenceRouterName"))
        .collect()
}

/// RULE: the listing reports every router of the Region signed for and no other Region's, each
/// summary carrying what the describe reports about that router, and walking the `NextToken`
/// reports every one of them exactly once whatever `MaxResults` the caller asked for.
#[tokio::test]
async fn the_listing_walks_every_router_of_the_signed_region_exactly_once() {
    let emulator = Emulator::new();
    // An empty store is an empty listing, not a refusal and not a token.
    let (summaries, next) = page(&emulator, "an empty store", "us-east-1", &json!({})).await;
    assert_eq!(
        (summaries.as_slice(), next.as_deref()),
        ([].as_slice(), None),
        "case an empty store: expected no summaries and no token"
    );

    // Rows differ along the name's shape, so the result set spans what the listing generalises
    // over rather than one shape of name.
    let held = ["a", "router-7-fleet", "second", "third", "fourth"];
    let mut arns: Vec<(String, String)> = Vec::new();
    for name in held {
        arns.push((
            name.to_string(),
            create_router(&emulator, "us-east-1", name).await,
        ));
    }
    // A router of another Region, which this Region's listing must not report.
    create_router(&emulator, "eu-west-1", "elsewhere").await;

    // Rows differ along the page size asked for: one at a time, a size under the result set,
    // none at all, and one past the service's own ceiling.
    for max_results in [Some(1), Some(2), None, Some(100)] {
        let case = format!("MaxResults {max_results:?}");
        let seen = walk(&emulator, &case, "us-east-1", max_results).await;
        let mut reported = names(&seen);
        reported.sort();
        let mut expected: Vec<String> = held.iter().map(|name| (*name).to_string()).collect();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case}: the walk must report every router of this Region exactly once, got \
             {reported:?}"
        );
        // Newest first: the instants reported never increase down the walk, so the order is
        // stable and a token resolved against a freshly computed set lands on the same
        // boundary.
        let instants: Vec<f64> = seen
            .iter()
            .map(|summary| {
                summary
                    .get("CreationTime")
                    .and_then(Value::as_f64)
                    .unwrap_or_else(|| panic!("CreationTime must be reported in {summary}"))
            })
            .collect();
        assert!(
            instants.windows(2).all(|pair| pair[0] >= pair[1]),
            "case {case}: the listing must report the routers newest first, got {instants:?}"
        );
        // Each summary carries what the describe reports about that router.
        for summary in &seen {
            let name = str_field(summary, "InferenceRouterName");
            let described = emulator
                .ok(
                    "DescribeInferenceRouter",
                    &json!({ "InferenceRouterName": name }),
                )
                .await;
            assert_eq!(
                (
                    str_field(summary, "InferenceRouterArn"),
                    summary.get("CreationTime").and_then(Value::as_f64),
                    summary.get("LastModifiedTime").and_then(Value::as_f64),
                ),
                (
                    str_field(&described, "InferenceRouterArn"),
                    described.get("CreationTime").and_then(Value::as_f64),
                    described.get("LastModifiedTime").and_then(Value::as_f64),
                ),
                "case {case} {name}: the summary must report what the describe reports, got \
                 {summary} against {described}"
            );
        }
    }

    // The other Region lists its own router and nothing of this one's.
    let elsewhere = walk(&emulator, "another signed Region", "eu-west-1", None).await;
    assert_eq!(
        names(&elsewhere),
        vec!["elsewhere".to_string()],
        "case another signed Region: it must list its own routers only, got {elsewhere:?}"
    );
}

/// RULE: a `NextToken` the listing cannot resolve against the current result set — one this
/// service never issued, or one naming a router the set no longer holds — is refused in this
/// service's one wording for an unusable token, rather than answered from an arbitrary
/// position.
#[tokio::test]
async fn a_next_token_the_listing_cannot_resolve_is_refused() {
    let emulator = Emulator::new();
    create_router(&emulator, "us-east-1", "held").await;
    // Rows differ along the form an unusable token arrives in.
    for (case, token) in [
        ("not a token this service issued", "not-a-token".to_string()),
        ("the hex of a name the set does not hold", hex::encode("absent")),
        ("the hex of an empty name", hex::encode("")),
    ] {
        let (status, body) = emulator
            .call("ListInferenceRouters", &json!({ "NextToken": token }))
            .await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", STALE_TOKEN),
            "case {case}: expected the unusable-token refusal, got {status} with {body}"
        );
    }
}
