// SPDX-License-Identifier: CC0-1.0

//! What `ListCredentialProviderPools` REPORTS, over the same `MultiServiceRouter` the
//! emulator serves with.
//!
//! The rules under test, each over a TABLE of inputs rather than one case:
//!
//! * paging partitions the account's pools: whatever page size a caller asks for, the
//!   pages concatenated are exactly the unpaged listing, each pool appears once, no
//!   page is empty while a further page exists, and the last page carries no token —
//!   with or without a `nameContains` filter narrowing the set being paged;
//! * an entry is a SUMMARY of a pool as the store holds it: every member it carries
//!   agrees with what `GetCredentialProviderPool` answers for the same pool, including
//!   after a rename, and the pool's encryption and IAM Identity Center configuration
//!   are omitted from it even though the read reports them;
//! * a `nextToken` this service did not issue, or that no longer names a pool of this
//!   account, is refused as a validation failure naming the member;
//! * a `maxResults` outside the range the model publishes for the member is refused,
//!   and each published bound is served.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_credentialbrokercontrol_awstesseracontrolplane::state::{
    self, ComAmazonawsCredentialbrokercontrolAwstesseracontrolplaneState as BrokerState,
};
use service_com_amazonaws_credentialbrokercontrol_awstesseracontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and the one the ARNs carry.
const REGION: &str = "us-east-1";

/// The endpoint an SDK addresses this service at (its `endpointPrefix`).
const BROKER_HOST: &str = "credentialbroker-control.us-east-1.amazonaws.com";

/// How long a poll waits for a condition the clock owes before giving up.
/// Generous: it bounds a condition, never the speed of the host.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);

/// How long each look in such a poll loop waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The one sentence this service refuses a `nextToken` it is not paging on with,
/// whichever listing was asked for and however the token fails to be current.
///
/// Reached from the provider-listing suite too (`crate::pool_provider_lifecycle`), so
/// the two suites cannot drift about what "one service, one sentence" means.
pub(crate) const INVALID_NEXT_TOKEN_MESSAGE: &str =
    "The provided nextToken is invalid or expired. Restart pagination from the first page, and \
     keep all other request parameters unchanged across pages.";

/// The members a `CredentialProviderPoolSummary` is modelled with
/// (`smithy_query(query="shape",shape="CredentialProviderPoolSummary")`), which is
/// every member an entry of this listing may carry.
const SUMMARY_MEMBERS: [&str; 6] = [
    "credentialProviderPoolArn",
    "credentialProviderPoolId",
    "name",
    "status",
    "createdAt",
    "updatedAt",
];

/// A SigV4 credential scope naming `service`, which is how the router resolves a
/// request to it. Request authentication is off in the fixture, so the signature
/// itself is never verified.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATORTEST/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=00"
    )
}

/// One answered call: the HTTP status and the parsed body.
#[derive(Debug)]
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The string member `name` carries, or the empty string when it carries none.
    fn text(&self, name: &str) -> String {
        self.at(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The member at the `/`-separated path `path`, if the body carries it. A numeric
    /// segment indexes an array, so a path can reach into a list.
    fn at(&self, path: &str) -> Option<&Value> {
        let mut here = &self.body;
        for segment in path.split('/').filter(|segment| !segment.is_empty()) {
            here = match segment.parse::<usize>() {
                Ok(index) => here.get(index)?,
                Err(_) => here.get(segment)?,
            };
        }
        Some(here)
    }

    /// The wire error code (`__type`), as a client matches on it.
    fn error_code(&self) -> String {
        self.text("__type")
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The entries of a listing, in the order it reported them.
    fn items(&self) -> Vec<Value> {
        self.at("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// The pool ids of a listing, in the order it reported them.
    fn item_ids(&self) -> Vec<String> {
        self.items()
            .iter()
            .map(|item| {
                item.get("credentialProviderPoolId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }

    /// The `nextToken` this response hands back for a further page, if any.
    fn next_token(&self) -> Option<String> {
        self.at("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// One emulator holding this service, over its own engine — as `router/src/lib.rs`
/// mounts it. No pool below names a customer-managed key or holds a provider, so no
/// other service is reached.
struct Broker {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Broker {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { engine, router }
    }

    /// The same store the handlers reach.
    fn state(&self) -> engine::ServiceState<BrokerState> {
        state::service_state(&*self.engine).expect("the credential broker store is reachable")
    }

    /// Make every transition the clock owes due now, so a test observes a settled
    /// record without waiting the span out.
    fn settle_now(&self) {
        self.state().lock().settle_now();
    }

    /// One `restJson1` call to this service.
    async fn post(&self, route: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method(http::Method::POST)
            .uri(format!("https://{BROKER_HOST}{route}"))
            .header("host", BROKER_HOST)
            .header("content-type", "application/json")
            .header("authorization", authorization("credentialbroker"))
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answer { status, body }
    }

    async fn list_pools(&self, request: &Value) -> Answer {
        self.post("/ListCredentialProviderPools", request).await
    }

    async fn get_pool(&self, identifier: &str) -> Answer {
        self.post(
            "/GetCredentialProviderPool",
            &json!({"credentialProviderPoolIdentifier": identifier}),
        )
        .await
    }

    /// A pool created from `request` and settled to its terminal status, with the
    /// create's answer.
    async fn ready_pool(&self, request: &Value) -> Answer {
        let created = self.post("/CreateCredentialProviderPool", request).await;
        assert_eq!(
            created.status, 202,
            "the fixture pool must be accepted, got {created:?}"
        );
        self.settle_now();
        created
    }

    /// The id of a pool named `name`, created and settled.
    async fn ready_pool_id(&self, name: &str) -> String {
        self.ready_pool(&json!({"name": name}))
            .await
            .text("credentialProviderPoolId")
    }

    /// Delete the pool `pool_id` and look again until the store no longer holds it, or
    /// the generous [`CLOCK_DEADLINE`] passes. The CONDITION is waited for, never a
    /// fixed time.
    async fn delete_pool_and_wait(&self, case: &str, pool_id: &str) {
        let deleted = self
            .post(
                "/DeleteCredentialProviderPool",
                &json!({"credentialProviderPoolIdentifier": pool_id}),
            )
            .await;
        assert_eq!(
            deleted.status, 202,
            "case {case:?}: the delete must be accepted, got {deleted:?}"
        );
        let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
        loop {
            self.settle_now();
            if self.state().lock().pool(pool_id).is_none() {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: the pool {pool_id} must leave the store once its deletion \
                 finishes"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// Page through the whole listing with `request` as the base request, following every
/// `nextToken` the service hands back, and return the ids in the order the pages
/// reported them.
async fn paged_ids(broker: &Broker, case: &str, request: &Value, page_size: usize) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    // A page carries at least one pool while a token is handed back, so paging a
    // handful of pools one at a time cannot need anywhere near this many calls: the
    // bound is here only so a listing that never stops fails the case instead of
    // hanging it.
    let mut pages_left = 64;
    loop {
        let mut page_request = request.clone();
        let members = page_request
            .as_object_mut()
            .expect("the page request is an object");
        members.insert("maxResults".to_string(), json!(page_size));
        if let Some(next) = token.as_deref() {
            members.insert("nextToken".to_string(), json!(next));
        }
        let page = broker.list_pools(&page_request).await;
        assert_eq!(
            page.status, 200,
            "case {case:?}: the listing must be served, got {page:?}"
        );
        let ids = page.item_ids();
        assert!(
            ids.len() <= page_size,
            "case {case:?}: a page must carry at most {page_size} pools, got {page:?}"
        );
        token = page.next_token();
        assert!(
            !(ids.is_empty() && token.is_some()),
            "case {case:?}: a page that hands back a token must carry at least one pool, \
             got {page:?}"
        );
        seen.extend(ids);
        pages_left -= 1;
        assert!(
            pages_left > 0,
            "case {case:?}: paging must terminate, and it reported {seen:?}"
        );
        if token.is_none() {
            return seen;
        }
    }
}

/// RULE: paging partitions the listing — for any page size, the pages concatenated are
/// exactly the unpaged listing, with each pool reported once and a token handed back
/// only while a further page exists.
///
/// The rows differ along the page size, from one pool per page up to the largest
/// `maxResults` the member's modelled range admits (1..20, from
/// `smithy_query(query="operation",operation="ListCredentialProviderPools")`), over a
/// set of pools that is not a multiple of most of them.
#[tokio::test]
async fn every_page_size_covers_the_unpaged_pool_list_exactly() {
    let broker = Broker::new();
    for index in 0..7 {
        broker.ready_pool_id(&format!("paged-pool-{index}")).await;
    }

    let unpaged = broker.list_pools(&json!({})).await;
    assert_eq!(
        unpaged.status, 200,
        "the unpaged listing must be served, got {unpaged:?}"
    );
    let all_ids = unpaged.item_ids();
    assert_eq!(
        all_ids.len(),
        7,
        "the unpaged listing must report every pool of the account, got {unpaged:?}"
    );
    assert!(
        unpaged.next_token().is_none(),
        "a listing that reported every pool must hand back no token, got {unpaged:?}"
    );

    for page_size in [1_usize, 2, 3, 7, 20] {
        let case = format!("{page_size} pools per page");
        let seen = paged_ids(&broker, &case, &json!({}), page_size).await;
        assert_eq!(
            seen, all_ids,
            "case {case:?}: paging must cover the unpaged listing exactly, got {seen:?}"
        );
    }

    // The same rule holds over a filtered set: paging a filter pages only its matches.
    let narrowed = broker
        .list_pools(&json!({"nameContains": "paged-pool-1"}))
        .await;
    let narrowed_ids = narrowed.item_ids();
    assert_eq!(
        narrowed_ids.len(),
        1,
        "case \"a filter one pool matches\": expected one match, got {narrowed:?}"
    );
    for page_size in [1_usize, 20] {
        let case = format!("a filter one pool matches, {page_size} per page");
        let seen = paged_ids(
            &broker,
            &case,
            &json!({"nameContains": "paged-pool-1"}),
            page_size,
        )
        .await;
        assert_eq!(
            seen, narrowed_ids,
            "case {case:?}: paging a filter must cover its matches exactly, got {seen:?}"
        );
    }
}

/// RULE: a listing entry is a summary of the pool the store holds — every member it
/// carries is the one `GetCredentialProviderPool` answers for that pool, and the pool's
/// encryption and IAM Identity Center configuration are omitted from the summary
/// although the read reports them.
///
/// The rows differ along what the pool carries: nothing but a name, an explicit
/// service-managed encryption configuration, an Identity Center binding, tags, and a
/// pool whose name was changed after creation.
#[tokio::test]
async fn a_pool_summary_agrees_with_the_pool_read_and_omits_the_detail_members() {
    let broker = Broker::new();
    let rows: Vec<(&str, Value)> = vec![
        ("nothing but a name", json!({"name": "summary-plain"})),
        (
            "an explicit service-managed configuration",
            json!({
                "name": "summary-service-managed",
                "encryptionConfiguration": {"serviceManaged": {}},
            }),
        ),
        (
            "an Identity Center binding",
            json!({
                "name": "summary-identity-center",
                "identityCenterConfiguration": {
                    "idcInstanceArn": "arn:aws:sso:::instance/ssoins-0123456789abcdef",
                },
            }),
        ),
        (
            "tags",
            json!({"name": "summary-tagged", "tags": {"team": "identity"}}),
        ),
    ];

    let mut pools: Vec<(String, String)> = Vec::new();
    for (case, request) in &rows {
        let created = broker.ready_pool(request).await;
        pools.push((
            case.to_string(),
            created.text("credentialProviderPoolId"),
        ));
    }

    // A pool renamed after creation: the summary must follow the rename, which is what
    // makes the listing agree with the read for the whole life of the pool.
    let renamed_id = broker.ready_pool_id("summary-before-rename").await;
    let renamed = broker
        .post(
            "/UpdateCredentialProviderPool",
            &json!({
                "credentialProviderPoolIdentifier": renamed_id,
                "name": "summary-after-rename",
            }),
        )
        .await;
    assert_eq!(
        renamed.status, 202,
        "case \"a pool renamed after creation\": the rename must be accepted, got {renamed:?}"
    );
    broker.settle_now();
    pools.push((
        "a pool renamed after creation".to_string(),
        renamed_id.clone(),
    ));

    let listed = broker.list_pools(&json!({})).await;
    assert_eq!(
        listed.status, 200,
        "the listing must be served, got {listed:?}"
    );

    for (case, pool_id) in &pools {
        let summary = listed
            .items()
            .into_iter()
            .find(|item| {
                item.get("credentialProviderPoolId").and_then(Value::as_str) == Some(pool_id)
            })
            .unwrap_or_else(|| {
                panic!("case {case:?}: the listing must report the pool {pool_id}, got {listed:?}")
            });
        let read = broker.get_pool(pool_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the pool must read back, got {read:?}"
        );

        let members = summary
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: an entry is a structure, got {summary:?}"));
        for name in members.keys() {
            assert!(
                SUMMARY_MEMBERS.contains(&name.as_str()),
                "case {case:?}: a summary carries only the members the model declares for it, \
                 got {name:?} in {summary:?}"
            );
        }
        for name in ["credentialProviderPoolArn", "credentialProviderPoolId", "name", "status"] {
            assert_eq!(
                members.get(name),
                read.at(name),
                "case {case:?}: the summary's {name} must be what the read reports, got \
                 {summary:?} against {read:?}"
            );
        }
        for name in ["createdAt", "updatedAt"] {
            assert_eq!(
                members.get(name),
                read.at(name),
                "case {case:?}: the summary's {name} must be what the read reports, got \
                 {summary:?} against {read:?}"
            );
            assert!(
                members.get(name).is_some(),
                "case {case:?}: the summary must report when the pool was created and updated, \
                 got {summary:?}"
            );
        }
        // "Omits the pool's encryption and IAM Identity Center configuration; call
        // GetCredentialProviderPool for a single pool's full detail."
        for name in [
            "encryptionConfiguration",
            "identityCenterConfiguration",
            "identityCenterApplicationArn",
        ] {
            assert!(
                members.get(name).is_none(),
                "case {case:?}: a summary omits {name}, got {summary:?}"
            );
        }
        assert!(
            read.at("encryptionConfiguration").is_some(),
            "case {case:?}: the read must report the detail the summary omits, got {read:?}"
        );
    }
}

/// RULE: a `nextToken` this service did not issue, or that no longer names a pool of
/// this account, is refused as a validation failure naming the member — there is no
/// dedicated error for a token that is invalid or no longer current.
///
/// The rows differ along how the token is not one the service is currently paging on:
/// text that is no token at all, text of a token's form that names nothing, and a token
/// the service really issued for a pool that has since been deleted.
#[tokio::test]
async fn a_pagination_token_this_service_did_not_issue_is_refused() {
    let broker = Broker::new();
    let first = broker.ready_pool_id("token-pool-one").await;
    broker.ready_pool_id("token-pool-two").await;

    // A token the service really issued, for the pool the first page ended on.
    let page = broker.list_pools(&json!({"maxResults": 1})).await;
    assert_eq!(
        page.status, 200,
        "the fixture page must be served, got {page:?}"
    );
    assert_eq!(
        page.item_ids(),
        vec![first.clone()],
        "the fixture page must report the first pool, got {page:?}"
    );
    let issued = page
        .next_token()
        .expect("a further page exists, so a token is handed back");
    let resumed = broker
        .list_pools(&json!({"maxResults": 1, "nextToken": issued}))
        .await;
    assert_eq!(
        resumed.status, 200,
        "case \"a token the service issued\": the next page must be served, got {resumed:?}"
    );

    // The pool that token resumes after is deleted, so the token is no longer current.
    broker
        .delete_pool_and_wait("a token for a pool since deleted", &first)
        .await;

    let rows: Vec<(&str, String)> = vec![
        ("text that is no token at all", "not-a-token".to_string()),
        ("text of a token's form that names nothing", state::encode_page_token("cpp0000000000zzz")),
        ("a token for a pool since deleted", issued.clone()),
    ];

    for (case, token) in &rows {
        let answered = broker
            .list_pools(&json!({"maxResults": 1, "nextToken": token}))
            .await;
        assert_eq!(
            answered.status, 400,
            "case {case:?}: expected HTTP 400, got {answered:?}"
        );
        assert_eq!(
            answered.error_code(),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {answered:?}"
        );
        assert_eq!(
            answered.text("reason"),
            "INVALID_FIELD_VALUE",
            "case {case:?}: expected the invalid-field reason, got {answered:?}"
        );
        assert_eq!(
            answered.text("message"),
            INVALID_NEXT_TOKEN_MESSAGE,
            "case {case:?}: expected the refusal this service states for a token it is not \
             paging on, got {answered:?}"
        );
        // The sentence is fixed: a token is opaque and is a value the caller already
        // holds, so nothing of the request is quoted back into it.
        assert!(
            !answered.text("message").contains(token.as_str()),
            "case {case:?}: the refusal must quote nothing of the request, got {answered:?}"
        );
    }
}

/// RULE: a `maxResults` outside the range the model publishes for the member is
/// refused, and each published bound is served.
///
/// The rows are the published bounds of `ListCredentialProviderPoolsRequest$maxResults`
/// (`@range` 1..20, from
/// `smithy_query(query="operation",operation="ListCredentialProviderPools")`) and one
/// value past each of them.
#[tokio::test]
async fn a_max_results_outside_the_modelled_range_is_refused() {
    let broker = Broker::new();
    for index in 0..3 {
        broker.ready_pool_id(&format!("bounded-pool-{index}")).await;
    }

    let rows: [(&str, i64, u16); 5] = [
        ("one below the low bound", 0, 400),
        ("a negative page size", -1, 400),
        ("the low bound itself", 1, 200),
        ("the high bound itself", 20, 200),
        ("one past the high bound", 21, 400),
    ];

    for (case, max_results, expected_status) in rows {
        let answered = broker.list_pools(&json!({"maxResults": max_results})).await;
        assert_eq!(
            answered.status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {answered:?}"
        );
        if expected_status == 400 {
            assert_eq!(
                answered.error_code(),
                "ValidationException",
                "case {case:?}: expected a ValidationException, got {answered:?}"
            );
        } else {
            let asked = usize::try_from(max_results).unwrap_or_default();
            assert_eq!(
                answered.item_ids().len(),
                asked.min(3),
                "case {case:?}: a served page carries as many pools as were asked for, or as \
                 many as the account holds, got {answered:?}"
            );
            assert_eq!(
                answered.next_token().is_some(),
                asked < 3,
                "case {case:?}: a token is handed back exactly while a further page exists, \
                 got {answered:?}"
            );
        }
    }
}
