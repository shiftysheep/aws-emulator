// SPDX-License-Identifier: CC0-1.0

//! `ListIngressPoints` — the inventory of the ingress endpoints this service holds, driven end
//! to end over its `awsJson1_0` surface.
//!
//! RULE: the listing reports one `IngressPoint` summary per endpoint the account holds, in one
//! stable order by `IngressPointId`, each carrying the same id, name, status, type, published
//! address and attachments the single-endpoint read reports; `PageSize` bounds one page, the
//! `NextToken` a bounded page answers resumes at the endpoint that page stopped before, and a
//! token this service did not issue is refused with the modelled `ValidationException`.
//!
//! The rows span what the rule generalises over: the number of endpoints held (none, one,
//! several), the page size (unbounded, every size from one to the whole inventory), and both
//! sides of the status an endpoint's provisioning passes through.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::state::{
    self, INGRESS_POINT_STATUS_ACTIVE, INGRESS_POINT_STATUS_PROVISIONING,
};
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region the suite signs for.
const REGION: &str = "eu-central-1";

/// One emulator holding one MailManager service on one shared engine.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below is
        // not this process's signing key.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Call one operation signed for [`REGION`] and return `(http status, parsed body)`.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            json!({})
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create the rule set and traffic policy the endpoints attach, and answer their ids.
    async fn attachments(&self) -> (String, String) {
        let (status, out) = self
            .call(
                "CreateRuleSet",
                json!({ "RuleSetName": "listing-rules", "Rules": [] }),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateRuleSet must answer 200, got {status} {out:?}"
        );
        let rule_set_id = out["RuleSetId"].as_str().unwrap_or_default().to_string();

        let (status, out) = self
            .call(
                "CreateTrafficPolicy",
                json!({
                    "TrafficPolicyName": "listing-policy",
                    "PolicyStatements": [],
                    "DefaultAction": "ALLOW",
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateTrafficPolicy must answer 200, got {status} {out:?}"
        );
        let traffic_policy_id = out["TrafficPolicyId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        (rule_set_id, traffic_policy_id)
    }

    /// Create one ingress endpoint and answer its `IngressPointId`.
    async fn create(&self, name: &str, rule_set_id: &str, traffic_policy_id: &str) -> String {
        let (status, out) = self
            .call(
                "CreateIngressPoint",
                json!({
                    "IngressPointName": name,
                    "Type": "OPEN",
                    "RuleSetId": rule_set_id,
                    "TrafficPolicyId": traffic_policy_id,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {name:?}: CreateIngressPoint must answer 200, got {status} {out:?}"
        );
        out["IngressPointId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: no IngressPointId in {out:?}"))
            .to_string()
    }

    /// One page of the listing: `(the endpoints it reports, the token it answers)`.
    async fn page(&self, case: &str, body: Value) -> (Vec<Value>, Option<String>) {
        let (status, out) = self.call("ListIngressPoints", body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListIngressPoints must answer 200, got {status} {out:?}"
        );
        let endpoints = out["IngressPoints"].as_array().cloned().unwrap_or_default();
        let token = out["NextToken"].as_str().map(str::to_string);
        (endpoints, token)
    }

    /// Place the instant `ingress_point_id`'s `ACTIVE` status falls due, so both sides of the
    /// transition can be read without waiting for either.
    fn set_active_at(&self, ingress_point_id: &str, active_at_millis: i64) {
        let store = state::service_state(&*self.engine).expect("this service's store");
        let mut store = store.lock();
        let record = store
            .ingress_points
            .get_mut(ingress_point_id)
            .unwrap_or_else(|| panic!("the store holds ingress point {ingress_point_id}"));
        record.active_at_millis = active_at_millis;
    }
}

/// The wire error code of a failure body: the `__type` member, without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// RULE: the listing reports every endpoint the account holds, in one stable order, and nothing
/// at all for an account holding none.
#[tokio::test]
async fn the_listing_reports_every_endpoint_the_account_holds() {
    let harness = Harness::new();
    let (empty, token) = harness.page("an account holding no endpoint", json!({})).await;
    assert!(
        empty.is_empty() && token.is_none(),
        "an account holding no endpoint must be reported as holding none, got {empty:?} and \
         {token:?}"
    );

    let (rule_set_id, traffic_policy_id) = harness.attachments().await;
    let mut created = Vec::new();
    for index in 0..4 {
        created.push(
            harness
                .create(&format!("listed-{index}"), &rule_set_id, &traffic_policy_id)
                .await,
        );
    }
    created.sort();

    let (listed, token) = harness.page("every endpoint", json!({})).await;
    let reported: Vec<String> = listed
        .iter()
        .map(|row| row["IngressPointId"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        reported, created,
        "the listing must report every endpoint held, by id and in id order, got {listed:?}"
    );
    assert!(
        token.is_none(),
        "a page holding the whole inventory carries no NextToken, got {token:?}"
    );
}

/// RULE: each summary carries the endpoint's id, name, type, status, published address and
/// attachments — the same values the single-endpoint read reports, on both sides of the status
/// its provisioning passes through.
#[tokio::test]
async fn a_summary_reports_what_the_single_endpoint_read_reports() {
    let harness = Harness::new();
    let (rule_set_id, traffic_policy_id) = harness.attachments().await;
    let ingress_point_id = harness
        .create("summarised", &rule_set_id, &traffic_policy_id)
        .await;

    // (case, the instant the `ACTIVE` status falls due, the status the endpoint then reports)
    let rows: [(&str, i64, &str); 2] = [
        (
            "while the endpoint is still provisioning",
            i64::MAX,
            INGRESS_POINT_STATUS_PROVISIONING,
        ),
        (
            "once that status has fallen due",
            0,
            INGRESS_POINT_STATUS_ACTIVE,
        ),
    ];
    for (case, active_at_millis, expected_status) in rows {
        harness.set_active_at(&ingress_point_id, active_at_millis);

        let (listed, _) = harness.page(case, json!({})).await;
        let [summary] = listed.as_slice() else {
            panic!("case {case:?}: expected exactly one endpoint, got {listed:?}");
        };
        let (status, read) = harness
            .call(
                "GetIngressPoint",
                json!({ "IngressPointId": ingress_point_id }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetIngressPoint must answer 200, got {status} {read:?}"
        );

        assert_eq!(
            summary["Status"].as_str(),
            Some(expected_status),
            "case {case:?}: expected the status {expected_status}, got {summary:?}"
        );
        for member in [
            "IngressPointId",
            "IngressPointName",
            "Status",
            "Type",
            "ARecord",
            "RuleSetId",
            "TrafficPolicyId",
        ] {
            assert_eq!(
                summary.get(member),
                read.get(member),
                "case {case:?}: the summary's {member} must be what the read reports, got {:?} \
                 against {:?}",
                summary.get(member),
                read.get(member)
            );
        }
    }
}

/// RULE: `PageSize` bounds one page and the `NextToken` it answers resumes at the endpoint that
/// page stopped before, so walking the pages of any size reports the whole inventory exactly
/// once.
#[tokio::test]
async fn paging_walks_the_whole_inventory_at_every_page_size() {
    let harness = Harness::new();
    let (rule_set_id, traffic_policy_id) = harness.attachments().await;
    let mut held = Vec::new();
    for index in 0..5 {
        held.push(
            harness
                .create(&format!("paged-{index}"), &rule_set_id, &traffic_policy_id)
                .await,
        );
    }
    held.sort();

    for page_size in 1..=held.len() {
        let case = format!("a page size of {page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut body = json!({ "PageSize": page_size });
            if let Some(next) = &token {
                body["NextToken"] = json!(next);
            }
            let (page, next) = harness.page(&case, body).await;
            assert!(
                !page.is_empty() && page.len() <= page_size,
                "case {case:?}: a page must hold between one and {page_size} endpoints, got \
                 {page:?}"
            );
            walked.extend(
                page.iter()
                    .map(|row| row["IngressPointId"].as_str().unwrap_or_default().to_string()),
            );
            token = next;
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, held,
            "case {case:?}: walking the pages must report the whole inventory exactly once"
        );
    }
}

/// RULE: a `NextToken` this service did not issue names no position in the inventory, so it is
/// refused with the modelled `ValidationException` rather than answered with a page the caller
/// never asked for.
#[tokio::test]
async fn a_token_this_service_did_not_issue_is_refused() {
    let harness = Harness::new();
    let (rule_set_id, traffic_policy_id) = harness.attachments().await;
    let ingress_point_id = harness
        .create("token-holder", &rule_set_id, &traffic_policy_id)
        .await;

    // A value nothing minted, one shaped like an id of this service, and the id of a resource of
    // ANOTHER kind — none of which names an endpoint of this account.
    let mut tampered = ingress_point_id.clone();
    tampered.replace_range(0..1, "z");
    for token in [
        "not-a-token".to_string(),
        tampered,
        rule_set_id.clone(),
    ] {
        let (status, out) = harness
            .call("ListIngressPoints", json!({ "NextToken": token }))
            .await;
        assert_eq!(
            status, 400,
            "case {token:?}: a token this service did not issue must be refused with HTTP 400, \
             got {status} {out:?}"
        );
        assert_eq!(
            error_code(&out),
            "ValidationException",
            "case {token:?}: expected the ValidationException code, got {out:?}"
        );
    }
}
