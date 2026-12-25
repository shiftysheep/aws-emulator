// SPDX-License-Identifier: CC0-1.0

//! `ListPolicySummaries` — the metadata-only enumeration of one policy engine's policies —
//! end to end over HTTP.
//!
//! RULE under test: **a metadata-only listing reports the policies stored in the policy
//! engine its path names, one row per policy carrying exactly the members the metadata-only
//! read of that policy reports and no customer-encrypted member, in the same deterministic
//! order and a page at a time: `maxResults` rows (that member's modelled ceiling when the
//! request names none), with a `nextToken` only while rows are left, the pages of a walk
//! covering every policy exactly once. An id that holds no row — an engine holding no
//! policy, one whose policies are gone, one the scope filter keeps nothing of, one this
//! account holds no engine for at all — is answered with the modelled EMPTY PAGE rather
//! than a refusal, because this metadata-only projection reports the rows held for the id
//! it is asked about instead of resolving the engine that id names; a `nextToken` this
//! service did not issue is the modelled 400, `targetResourceScope` narrows the listing to
//! the policies whose own statement names that resource, and the listing reports only what
//! the writes persisted — a create the service refused leaves it unchanged.**
//!
//! Why it matters: a client discovers an engine's inventory through the summary listing
//! precisely when it must not touch the customer's key, so a listing that cannot be made, or
//! that leaks the policy definition, or that reports a page for an engine that does not
//! exist, leaves the client unable to inventory anything.
//!
//! The rows differ along what the rule generalises over: how many policies the engine holds
//! against the page size asked for (fewer, exactly as many, more, and a page size of one),
//! whether `maxResults` is named at all, the member of the `definition` union each policy
//! carries, the scope asked for, and the status a policy is in when the listing runs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the tests sign for.
const REGION: &str = "us-east-1";

/// The account every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// How long a clock-owed transition is waited for before the wait is a failure: generously
/// more than the span the policy plane owes, so a loaded host still reaches the condition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The members `PolicySummary` declares, member for member
/// (`smithy_query(query="shape", shape="PolicySummary")`).
const SUMMARY_MEMBERS: [&str; 8] = [
    "policyId",
    "name",
    "policyEngineId",
    "createdAt",
    "updatedAt",
    "policyArn",
    "status",
    "enforcementMode",
];

/// The members a metadata-only summary must NOT carry: the summary "does not include policy
/// definitions, descriptions, or status reasons"
/// (`smithy_query(query="doc", shape="ListPolicySummaries")`).
const WITHHELD_MEMBERS: [&str; 3] = ["definition", "description", "statusReasons"];

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

async fn send(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<&Value>) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

/// The error code `restJson1` puts in the body's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A Cedar definition naming `action`, and — when `resource` is given — scoping the statement
/// to that resource ARN, which is where a policy states the resources it governs.
fn cedar_definition(action: &str, resource: Option<&str>) -> Value {
    let statement = match resource {
        Some(resource) => format!(
            "permit(principal, action == Action::\"{action}\", resource == Resource::\"{resource}\");"
        ),
        None => format!(
            "permit(principal, action == Action::\"{action}\", resource is AgentCore::Gateway);"
        ),
    };
    json!({"cedar": {"statement": statement}})
}

/// A Dogwood definition, the other statement-carrying member of the union
/// (`smithy_query(query="shape", shape="PolicyDefinition")`).
fn dogwood_definition(tool: &str, resource: Option<&str>) -> Value {
    let statement = match resource {
        Some(resource) => format!(
            "forbid(principal, action, resource == Resource::\"{resource}\") when {{ tool == \
             \"{tool}\" }};"
        ),
        None => format!("forbid(principal, action, resource) when {{ tool == \"{tool}\" }};"),
    };
    json!({"policy": {"statement": statement}})
}

/// Create a policy engine and answer its `policyEngineId`.
async fn create_engine(router: &MultiServiceRouter, name: &str) -> String {
    let created = send(router, "POST", "/policy-engines", Some(&json!({"name": name}))).await;
    assert_eq!(
        created.status, 202,
        "setup: expected HTTP 202 from CreatePolicyEngine, got {} ({})",
        created.status, created.body
    );
    text(&created.body, "policyEngineId")
}

/// `CreatePolicy`, answering whatever the service made of it.
async fn create_policy_call(
    router: &MultiServiceRouter,
    engine_id: &str,
    name: &str,
    definition: &Value,
) -> Answer {
    send(
        router,
        "POST",
        &format!("/policy-engines/{engine_id}/policies"),
        Some(&json!({"name": name, "definition": definition})),
    )
    .await
}

/// Create one policy in `engine_id` and answer its `policyId`.
async fn create_policy(
    router: &MultiServiceRouter,
    engine_id: &str,
    name: &str,
    definition: &Value,
) -> String {
    let created = create_policy_call(router, engine_id, name, definition).await;
    assert_eq!(
        created.status, 202,
        "setup: expected HTTP 202 from CreatePolicy, got {} ({})",
        created.status, created.body
    );
    text(&created.body, "policyId")
}

/// `ListPolicySummaries`: `GET /policy-engines/{policyEngineId}/policy-summaries`, with
/// `maxResults`, `nextToken` and `targetResourceScope` as `@httpQuery` members.
async fn list_summaries(
    router: &MultiServiceRouter,
    engine_id: &str,
    query: &[(&str, String)],
) -> Answer {
    let mut uri = format!("/policy-engines/{engine_id}/policy-summaries");
    for (index, (name, value)) in query.iter().enumerate() {
        uri.push(if index == 0 { '?' } else { '&' });
        uri.push_str(name);
        uri.push('=');
        uri.push_str(&value.replace(':', "%3A").replace('/', "%2F"));
    }
    send(router, "GET", &uri, None).await
}

/// The `policyId`s one page reports, in the order it reported them.
fn page_ids(page: &Value) -> Vec<String> {
    page["policies"]
        .as_array()
        .map(|rows| rows.iter().map(|row| text(row, "policyId")).collect())
        .unwrap_or_default()
}

/// Walk every page of the summary listing with the page size `max_results` names, answering
/// the ids in the order they were reported and how many pages the walk took.
async fn walk(
    router: &MultiServiceRouter,
    case: &str,
    engine_id: &str,
    max_results: Option<usize>,
) -> (Vec<String>, usize) {
    let mut ids = Vec::new();
    let mut pages = 0;
    let mut next_token: Option<String> = None;
    loop {
        let mut query: Vec<(&str, String)> = Vec::new();
        if let Some(size) = max_results {
            query.push(("maxResults", size.to_string()));
        }
        if let Some(token) = &next_token {
            query.push(("nextToken", token.clone()));
        }
        let page = list_summaries(router, engine_id, &query).await;
        assert_eq!(
            page.status, 200,
            "case {case:?}: expected HTTP 200 from ListPolicySummaries, got {} ({})",
            page.status, page.body
        );
        pages += 1;
        ids.extend(page_ids(&page.body));
        match page.body.get("nextToken").and_then(Value::as_str) {
            Some(token) => next_token = Some(token.to_string()),
            None => return (ids, pages),
        }
        assert!(
            pages < 50,
            "case {case:?}: the walk did not end after {pages} pages, got {}",
            page.body
        );
    }
}

/// Look again until `condition` holds or [`SETTLE_DEADLINE`] passes: what a row waits for is
/// a CONDITION the clock makes true, never an elapsed time.
async fn poll_until<F, Fut>(case: &str, waiting_for: &str, mut look: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, String)>,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (held, seen) = look().await;
        if held {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: timed out waiting for {waiting_for}; last saw {seen}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row of the paging table: how many policies the engine holds and the page size the
/// walk asks for.
struct Row {
    case: &'static str,
    engine_name: &'static str,
    policies: usize,
    max_results: Option<usize>,
    expected_pages: usize,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an engine holding no policy at all",
            engine_name: "Empty_engine",
            policies: 0,
            max_results: None,
            expected_pages: 1,
        },
        Row {
            case: "fewer policies than the page size",
            engine_name: "Small_engine",
            policies: 3,
            max_results: Some(5),
            expected_pages: 1,
        },
        Row {
            case: "exactly as many policies as the page size",
            engine_name: "Exact_engine",
            policies: 4,
            max_results: Some(4),
            expected_pages: 1,
        },
        Row {
            case: "more policies than the page size",
            engine_name: "Paged_engine",
            policies: 7,
            max_results: Some(3),
            expected_pages: 3,
        },
        Row {
            case: "a page size of one, the smallest the model admits",
            engine_name: "Single_engine",
            policies: 4,
            max_results: Some(1),
            expected_pages: 4,
        },
        Row {
            case: "no page size named, so the modelled ceiling of a hundred holds",
            engine_name: "Default_engine",
            policies: 6,
            max_results: None,
            expected_pages: 1,
        },
    ]
}

/// RULE: a walk of the summary listing reports every policy of the engine exactly once,
/// paged by the size the request asked for.
#[tokio::test]
async fn a_summary_listing_pages_over_every_policy_of_its_engine() {
    for row in rows() {
        let router = router();
        let case = row.case;
        let engine_id = create_engine(&router, row.engine_name).await;

        let mut created = Vec::new();
        for index in 0..row.policies {
            // Two definition unions across the rows, so a row is rendered off whichever
            // member the policy carries — and neither is reported by the summary.
            let definition = if index % 2 == 0 {
                cedar_definition(&format!("invokeTool{index}"), None)
            } else {
                dogwood_definition(&format!("search{index}"), None)
            };
            created.push(
                create_policy(&router, &engine_id, &format!("Policy_{index}"), &definition).await,
            );
        }
        created.sort();

        let first = list_summaries(
            &router,
            &engine_id,
            &row.max_results
                .map(|size| vec![("maxResults", size.to_string())])
                .unwrap_or_default(),
        )
        .await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: expected HTTP 200 from ListPolicySummaries, got {} ({})",
            first.status, first.body
        );
        // An absent `maxResults` stands for `MaxResults`' own modelled ceiling of a hundred
        // (`smithy_query(query="operation", operation="ListPolicySummaries")`), so every row
        // of this table that names none fits on one page.
        let page_size = row.max_results.unwrap_or(100);
        assert_eq!(
            page_ids(&first.body).len(),
            row.policies.min(page_size),
            "case {case:?}: expected a first page of {} rows, got {}",
            row.policies.min(page_size),
            first.body
        );
        assert_eq!(
            first.body.get("nextToken").is_some(),
            row.policies > page_size,
            "case {case:?}: a nextToken is reported only while rows are left, got {}",
            first.body
        );

        let (walked, pages) = walk(&router, case, &engine_id, row.max_results).await;
        assert_eq!(
            pages, row.expected_pages,
            "case {case:?}: expected the walk to take {} pages, got {pages}",
            row.expected_pages
        );
        assert_eq!(
            walked, created,
            "case {case:?}: expected the walk to report every policy exactly once, in id order, \
             got {walked:?}"
        );
    }
}

/// RULE: every row carries exactly what the metadata-only read of that policy reports, and
/// none of the customer-encrypted members — whatever status the policy is in when the
/// listing runs.
#[tokio::test]
async fn each_row_is_what_the_summary_read_of_that_policy_reports() {
    let router = router();
    let case = "one engine, policies in three statuses";
    let engine_id = create_engine(&router, "Mixed_engine").await;

    let transient = create_policy(
        &router,
        &engine_id,
        "StillCreating",
        &cedar_definition("invokeTool", None),
    )
    .await;
    let settled = create_policy(
        &router,
        &engine_id,
        "Settled",
        &dogwood_definition("search", None),
    )
    .await;
    let deleting = create_policy(
        &router,
        &engine_id,
        "OnItsWayOut",
        &cedar_definition("readMemory", None),
    )
    .await;

    // The create is asynchronous, so a policy reports `CREATING` until the clock owes it
    // `ACTIVE`: the listing reports whichever status the policy is in at the instant it runs.
    let listed = list_summaries(&router, &engine_id, &[]).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected HTTP 200 from ListPolicySummaries, got {} ({})",
        listed.status, listed.body
    );
    assert_eq!(
        page_ids(&listed.body).len(),
        3,
        "case {case:?}: expected the three policies of the engine, got {}",
        listed.body
    );

    for policy_id in [&transient, &settled] {
        poll_until(case, "the policy to settle into ACTIVE", || async {
            let read = send(
                &router,
                "GET",
                &format!("/policy-engines/{engine_id}/policy-summaries/{policy_id}"),
                None,
            )
            .await;
            let status = text(&read.body, "status");
            (status == "ACTIVE", format!("{} ({})", read.status, read.body))
        })
        .await;
    }
    let accepted = send(
        &router,
        "DELETE",
        &format!("/policy-engines/{engine_id}/policies/{deleting}"),
        None,
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "case {case:?}: expected HTTP 202 from DeletePolicy, got {} ({})",
        accepted.status, accepted.body
    );

    let listed = list_summaries(&router, &engine_id, &[]).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected HTTP 200 from ListPolicySummaries, got {} ({})",
        listed.status, listed.body
    );
    let rows = listed.body["policies"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for row in &rows {
        let policy_id = text(row, "policyId");
        let read = send(
            &router,
            "GET",
            &format!("/policy-engines/{engine_id}/policy-summaries/{policy_id}"),
            None,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?} ({policy_id}): the listed policy resolves through GetPolicySummary, \
             got {} ({})",
            read.status, read.body
        );
        // `PolicySummary` declares the same members as `GetPolicySummaryResponse`, so each
        // row reports what the summary read of the same policy reports, in the same wire
        // form. `status` alone is left out of the comparison: it is the clock's, so the two
        // calls may straddle the transition the create owes.
        for member in SUMMARY_MEMBERS.iter().filter(|member| **member != "status") {
            assert_eq!(
                row.get(member),
                read.body.get(member),
                "case {case:?} ({policy_id}): expected the listing's {member} to be what the \
                 summary read reports, got {:?} against {:?}",
                row.get(member),
                read.body.get(member)
            );
        }
        for member in WITHHELD_MEMBERS {
            assert!(
                row.get(member).is_none(),
                "case {case:?} ({policy_id}): a metadata-only row carries no {member}, got {row}"
            );
        }
        assert_eq!(
            row["policyArn"].as_str(),
            Some(
                format!(
                    "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:policy-engine/{engine_id}/policy/{policy_id}"
                )
                .as_str()
            ),
            "case {case:?} ({policy_id}): expected the modelled PolicyArn, got {row}"
        );
    }
    assert!(
        rows.iter()
            .any(|row| text(row, "policyId") == deleting && text(row, "status") == "DELETING"),
        "case {case:?}: a policy whose deletion was accepted is still listed, in DELETING, got \
         {rows:?}"
    );
}

/// RULE: `targetResourceScope` narrows the summary listing to the policies whose own
/// statement names that resource.
///
/// The rows differ along the scope asked for: the resource one policy names, the resource
/// another names, a resource no policy of the engine names, and no scope at all.
#[tokio::test]
async fn a_scope_narrows_the_summary_listing_to_the_policies_that_name_it() {
    let router = router();
    let engine_id = create_engine(&router, "Scoped_engine").await;

    let gateway = format!("arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/scoped-0123456789");
    let runtime =
        format!("arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:runtime/scoped_rt-0123456789");
    let unnamed = format!("arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:memory/other-0123456789");

    let on_the_gateway = create_policy(
        &router,
        &engine_id,
        "OnTheGateway",
        &cedar_definition("invokeTool", Some(&gateway)),
    )
    .await;
    let on_the_runtime = create_policy(
        &router,
        &engine_id,
        "OnTheRuntime",
        &dogwood_definition("search", Some(&runtime)),
    )
    .await;
    let unscoped = create_policy(
        &router,
        &engine_id,
        "Unscoped",
        &cedar_definition("readMemory", None),
    )
    .await;

    // (case, the scope asked for, the policies the listing must report)
    let rows: Vec<(&str, Option<&str>, Vec<&String>)> = vec![
        (
            "no scope at all, so every policy of the engine",
            None,
            vec![&on_the_gateway, &on_the_runtime, &unscoped],
        ),
        (
            "the gateway one policy's statement names",
            Some(&gateway),
            vec![&on_the_gateway],
        ),
        (
            "the runtime the other policy's statement names",
            Some(&runtime),
            vec![&on_the_runtime],
        ),
        (
            "a resource no policy of the engine names",
            Some(&unnamed),
            Vec::new(),
        ),
        (
            "the gateway ARN with its resource part extended, which no statement names",
            Some("arn:aws:bedrock-agentcore:us-east-1:000000000000:gateway/scoped-0123456789x"),
            Vec::new(),
        ),
    ];

    for (case, scope, expected) in rows {
        let query = scope
            .map(|scope| vec![("targetResourceScope", scope.to_string())])
            .unwrap_or_default();
        let listed = list_summaries(&router, &engine_id, &query).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200 from ListPolicySummaries, got {} ({})",
            listed.status, listed.body
        );
        let mut reported = page_ids(&listed.body);
        reported.sort();
        let mut wanted: Vec<String> = expected.into_iter().cloned().collect();
        wanted.sort();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the listing to report {wanted:?}, got {reported:?}"
        );
    }
}

/// RULE: the summary listing reports only what the writes persisted — a create the service
/// refused leaves it exactly as it was, and reading it again changes nothing either.
#[tokio::test]
async fn a_refused_create_leaves_the_summary_listing_unchanged() {
    let router = router();
    let case = "a duplicate policy name, refused";
    let engine_id = create_engine(&router, "Unchanged_engine").await;
    create_policy(
        &router,
        &engine_id,
        "TheOnlyOne",
        &cedar_definition("invokeTool", None),
    )
    .await;

    let before = list_summaries(&router, &engine_id, &[]).await;
    assert_eq!(
        before.status, 200,
        "case {case:?}: expected HTTP 200 from ListPolicySummaries, got {} ({})",
        before.status, before.body
    );

    let refused = create_policy_call(
        &router,
        &engine_id,
        "TheOnlyOne",
        &cedar_definition("readMemory", None),
    )
    .await;
    assert_eq!(
        (refused.status, error_code(&refused.body).as_str()),
        (409, "ConflictException"),
        "case {case:?}: expected the modelled conflict for a name the engine already holds, got \
         {} ({})",
        refused.status,
        refused.body
    );

    let after = list_summaries(&router, &engine_id, &[]).await;
    assert_eq!(
        after.status, 200,
        "case {case:?}: expected HTTP 200 from ListPolicySummaries, got {} ({})",
        after.status, after.body
    );
    assert_eq!(
        page_ids(&after.body),
        page_ids(&before.body),
        "case {case:?}: expected the refused create to leave the listing unchanged, got {} \
         against {}",
        after.body,
        before.body
    );
    assert_eq!(
        page_ids(&after.body).len(),
        1,
        "case {case:?}: expected the one policy the engine holds, got {}",
        after.body
    );
}

/// RULE: a summary listing answers only for a `nextToken` this service issued — the fault
/// of the REQUEST, which precedes the rows it would page over.
#[tokio::test]
async fn a_summary_listing_refuses_a_foreign_token() {
    let router = router();
    let engine_id = create_engine(&router, "Refusing_engine").await;
    create_policy(
        &router,
        &engine_id,
        "Listed",
        &cedar_definition("invokeTool", None),
    )
    .await;

    for (case, token) in [
        ("a token this service never issued", "not-a-token"),
        ("a token that is not even hex", "zzzz"),
    ] {
        let refused = list_summaries(&router, &engine_id, &[("nextToken", token.to_string())]).await;
        assert_eq!(
            (refused.status, error_code(&refused.body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the modelled 400 for a foreign token, got {} ({})",
            refused.status,
            refused.body
        );
        // The token is a fault of the REQUEST, so it is stated whatever the id the page
        // would be of holds — including an id this account holds no engine for.
        let refused = list_summaries(
            &router,
            "absent-0123456789",
            &[("nextToken", token.to_string())],
        )
        .await;
        assert_eq!(
            (refused.status, error_code(&refused.body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the modelled 400 for a foreign token on an id holding no \
             row, got {} ({})",
            refused.status,
            refused.body
        );
    }
}

/// One row of the empty-page table: the id the listing is asked about, how it comes to hold
/// no summary row, and the query the request carries.
struct EmptyRow {
    case: &'static str,
    subject: Subject,
    query: Vec<(&'static str, String)>,
}

/// How the id a row asks about comes to hold no summary row.
enum Subject {
    /// An engine this account holds that holds no policy at all.
    EngineHoldingNoPolicy,
    /// An engine holding one policy, asked about with a scope no statement of it names.
    ScopeKeepsNothing,
    /// An engine whose only policy was deleted and whose removal the clock has made due.
    PoliciesGone,
    /// An engine this account held and has deleted, so nothing resolves it any more.
    EngineDeleted,
    /// A well-formed `ResourceId` no policy engine of this account was ever minted under.
    NeverMinted(&'static str),
}

/// Bring `subject` about and answer the `policyEngineId` the listing is then asked about.
///
/// `ResourceId` is 12..59 characters matching `^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$`
/// (`smithy_query(query="operation", operation="ListPolicySummaries")`), so every id named
/// here is inside the modelled constraints and the answer is the handler's.
async fn subject_id(router: &MultiServiceRouter, case: &str, subject: &Subject) -> String {
    match subject {
        Subject::EngineHoldingNoPolicy => create_engine(router, "Holds_nothing").await,
        Subject::ScopeKeepsNothing => {
            let engine_id = create_engine(router, "Holds_one").await;
            create_policy(
                router,
                &engine_id,
                "TheOnlyOne",
                &cedar_definition("invokeTool", None),
            )
            .await;
            engine_id
        }
        Subject::PoliciesGone => {
            let engine_id = create_engine(router, "Emptied_engine").await;
            let policy_id = create_policy(
                router,
                &engine_id,
                "OnItsWayOut",
                &cedar_definition("invokeTool", None),
            )
            .await;
            let accepted = send(
                router,
                "DELETE",
                &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
                None,
            )
            .await;
            assert_eq!(
                accepted.status, 202,
                "case {case:?}: expected HTTP 202 from DeletePolicy, got {} ({})",
                accepted.status, accepted.body
            );
            // The removal the delete ACCEPTED comes due on the clock, so the row is gone
            // from the listing when that instant passes: the test waits for the CONDITION.
            poll_until(case, "the deleted policy to leave the listing", || async {
                let listed = list_summaries(router, &engine_id, &[]).await;
                (
                    page_ids(&listed.body).is_empty(),
                    format!("{} ({})", listed.status, listed.body),
                )
            })
            .await;
            engine_id
        }
        Subject::EngineDeleted => {
            let engine_id = create_engine(router, "Retired_engine").await;
            let accepted = send(router, "DELETE", &format!("/policy-engines/{engine_id}"), None).await;
            assert_eq!(
                accepted.status, 202,
                "case {case:?}: expected HTTP 202 from DeletePolicyEngine, got {} ({})",
                accepted.status, accepted.body
            );
            // The engine's own removal is owed by the clock too: once it has passed,
            // `GetPolicyEngine` — which RESOLVES the engine — refuses the id, which is the
            // state this row asks the summary listing about.
            poll_until(case, "the deleted engine to stop resolving", || async {
                let read = send(router, "GET", &format!("/policy-engines/{engine_id}"), None).await;
                (read.status == 404, format!("{} ({})", read.status, read.body))
            })
            .await;
            engine_id
        }
        Subject::NeverMinted(id) => (*id).to_string(),
    }
}

/// RULE: the metadata-only summary listing reports the rows held FOR the id its path names
/// rather than resolving the engine that id names, so an id holding no row is answered with
/// the modelled empty page — HTTP 200, the `@required` `policies` member as an empty array,
/// and no `nextToken`.
///
/// The rows differ along what the rule generalises over: how the id comes to hold no row (an
/// engine holding nothing, an engine whose policies are gone, an engine this account has
/// deleted, an id never minted at all), whether the scope filter is what keeps nothing, and
/// the page size asked for.
#[tokio::test]
async fn a_summary_listing_answers_an_empty_page_for_an_id_that_holds_no_row() {
    // A scope inside `BedrockAgentcoreResourceArn`'s modelled length (20..1011) that no
    // statement written by this test names.
    let unnamed_scope =
        format!("arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/unnamed-0123456789");

    let rows = vec![
        EmptyRow {
            case: "an engine this account holds that holds no policy",
            subject: Subject::EngineHoldingNoPolicy,
            query: Vec::new(),
        },
        EmptyRow {
            case: "an engine holding a policy, with a scope no statement of it names",
            subject: Subject::ScopeKeepsNothing,
            query: vec![("targetResourceScope", unnamed_scope)],
        },
        EmptyRow {
            case: "an engine whose only policy has been deleted",
            subject: Subject::PoliciesGone,
            query: Vec::new(),
        },
        EmptyRow {
            case: "an engine this account held and has deleted",
            subject: Subject::EngineDeleted,
            query: Vec::new(),
        },
        EmptyRow {
            case: "an id no policy engine of this account was minted under",
            subject: Subject::NeverMinted("absent-0123456789"),
            query: Vec::new(),
        },
        EmptyRow {
            case: "another well-formed id of no engine, with the smallest page size the model \
                   admits",
            subject: Subject::NeverMinted("Engine_none-0123456789"),
            query: vec![("maxResults", "1".to_string())],
        },
        EmptyRow {
            case: "an id of no engine, with the largest page size the model admits",
            subject: Subject::NeverMinted("Nothing_here-0123456789"),
            query: vec![("maxResults", "100".to_string())],
        },
    ];

    for EmptyRow {
        case,
        subject,
        query,
    } in rows
    {
        let router = router();
        let engine_id = subject_id(&router, case, &subject).await;
        let listed = list_summaries(&router, &engine_id, &query).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200 from ListPolicySummaries, got {} ({})",
            listed.status, listed.body
        );
        assert_eq!(
            listed.body.get("policies").and_then(Value::as_array),
            Some(&Vec::new()),
            "case {case:?}: expected the required policies member as an empty array, got {}",
            listed.body
        );
        assert!(
            listed.body.get("nextToken").is_none(),
            "case {case:?}: the last page of a listing reports no nextToken, got {}",
            listed.body
        );
    }
}

/// RULE boundary: the reads that ADDRESS a resource still resolve it, so an id this account
/// holds no engine for is refused by each of them with the modelled 404 — the empty page is
/// the metadata-only LISTING's answer, not this plane's answer to every read.
#[tokio::test]
async fn the_reads_that_address_a_resource_still_refuse_an_id_of_no_engine() {
    let router = router();
    // The id is inside `ResourceId`'s modelled constraints, so each refusal is the
    // handler's rather than the boundary walk's.
    let absent = "absent-0123456789";
    let policy_id = "Policy_none-0123456789";

    for (case, uri, message) in [
        (
            "the engine's own read",
            format!("/policy-engines/{absent}"),
            format!("Policy engine with ID {absent} not found"),
        ),
        (
            "the full listing, which reads the policies themselves",
            format!("/policy-engines/{absent}/policies"),
            format!("Policy engine with ID {absent} not found"),
        ),
        (
            "the metadata-only read of ONE policy of it",
            format!("/policy-engines/{absent}/policy-summaries/{policy_id}"),
            format!("Policy with ID {policy_id} not found"),
        ),
    ] {
        let refused = send(&router, "GET", &uri, None).await;
        assert_eq!(
            (
                refused.status,
                error_code(&refused.body).as_str(),
                text(&refused.body, "message")
            ),
            (404, "ResourceNotFoundException", message.clone()),
            "case {case:?}: expected the modelled 404 naming the resource the route resolves, \
             got {} ({})",
            refused.status,
            refused.body
        );
    }
}
