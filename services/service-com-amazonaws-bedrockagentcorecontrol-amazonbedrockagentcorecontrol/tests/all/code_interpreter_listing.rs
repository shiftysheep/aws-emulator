// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListCodeInterpreters`.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised. The store is the one shared
//! engine, so what `CreateCodeInterpreter` writes is what the listing reads.
//!
//! The rule under test: a paginated listing of a resource family reports the resources the
//! store holds — each exactly once, in ascending id order, projected onto the summary shape
//! the list declares and agreeing member for member with a read of the same resource — in
//! pages of at most the caller's `maxResults` (absent, the ceiling that member's own
//! documentation gives, which for `ListCodeInterpreters` is only its modelled range 1..100),
//! each page resumed strictly after the entry the `nextToken` it handed back was issued for,
//! with `type` narrowing WHICH owner's resources a page holds (`SYSTEM` the tool the service
//! provides, `CUSTOM` what this account created) and never how large a page is; a `nextToken`
//! this service never issued, and a `maxResults` outside the modelled range, are the modelled
//! 400.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region every request in this suite signs for.
const REGION: &str = "ap-south-1";

/// The code interpreter tool the SERVICE provides in every account, which `ResourceType`'s
/// `SYSTEM` member names (`smithy_query(query="shape", shape="ResourceType")`). It is listed
/// beside the account's own interpreters whenever the caller filters by no type.
const SYSTEM_CODE_INTERPRETER_ID: &str = "aws.codeinterpreter.v1";

/// The members of `CodeInterpreterSummary` that report a resource's LIFECYCLE
/// (`smithy_query(query="shape", shape="CodeInterpreterSummary")`), which the catalog entry
/// of the sandbox the service provides carries none of.
const LIFECYCLE_MEMBERS: [&str; 2] = ["createdAt", "lastUpdatedAt"];

/// The modelled bounds of `maxResults` (`MaxResults`, range 1..100, from
/// `smithy_query(query="operation", operation="ListCodeInterpreters")`). The member's own
/// documentation ("The maximum number of results to return in the response") states no
/// default and no smaller ceiling, so these bounds are the only source for the page size.
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 100;

/// How many code interpreters this account creates: more than one page of every size the
/// tables below ask for, so a listing always has something left over to resume from.
const CREATED_INTERPRETERS: usize = 7;

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// `ListCodeInterpreters`: `POST /code-interpreters`, with `type`, `maxResults` and
/// `nextToken` on the query string (`smithy_query(query="operation",
/// operation="ListCodeInterpreters")`).
async fn list_interpreters(
    router: &MultiServiceRouter,
    kind: Option<&str>,
    max_results: Option<i64>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut query = Vec::new();
    if let Some(kind) = kind {
        query.push(format!("type={kind}"));
    }
    if let Some(max) = max_results {
        query.push(format!("maxResults={max}"));
    }
    if let Some(token) = next_token {
        query.push(format!("nextToken={token}"));
    }
    let uri = if query.is_empty() {
        "/code-interpreters".to_string()
    } else {
        format!("/code-interpreters?{}", query.join("&"))
    };
    send(router, "POST", &uri, Some(&json!({}))).await
}

/// `CreateCodeInterpreter`: `PUT /code-interpreters`, answering HTTP 202. Hands back the
/// `codeInterpreterId` the create minted.
async fn create_interpreter(
    router: &MultiServiceRouter,
    name: &str,
    description: Option<&str>,
) -> String {
    let mut body = json!({
        "name": name,
        "networkConfiguration": {"networkMode": "SANDBOX"},
    });
    if let Some(description) = description {
        body["description"] = json!(description);
    }
    let (status, created) = send(router, "PUT", "/code-interpreters", Some(&body)).await;
    assert_eq!(
        status, 202,
        "case {name:?}: expected HTTP 202 from CreateCodeInterpreter, got {status} ({created})"
    );
    created
        .get("codeInterpreterId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {name:?}: the create reported no codeInterpreterId ({created})")
        })
        .to_string()
}

/// `GetCodeInterpreter`: `GET /code-interpreters/{codeInterpreterId}`.
async fn get_interpreter(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    send(router, "GET", &format!("/code-interpreters/{id}"), None).await
}

/// The error code `restJson1` puts in `__type` / `x-amzn-errortype`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The summaries a listing reported, in the order it reported them.
fn summaries(body: &Value) -> Vec<Value> {
    body["codeInterpreterSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `codeInterpreterId`s a listing reported, in the order it reported them.
fn listed_ids(body: &Value) -> Vec<String> {
    summaries(body)
        .iter()
        .map(|summary| {
            summary["codeInterpreterId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Create `count` interpreters under `prefix` and hand back every `codeInterpreterId` the
/// account then holds — the ones it created and, beside them, the service's own tool — each
/// in the ascending order a listing reports them.
///
/// `SandboxName` is `^[a-zA-Z][a-zA-Z0-9_]{0,47}$`, so the names built here are inside it.
async fn seed(
    router: &MultiServiceRouter,
    prefix: &str,
    count: usize,
) -> (Vec<String>, Vec<String>) {
    let mut custom = Vec::new();
    for index in 1..=count {
        custom.push(
            create_interpreter(
                router,
                &format!("{prefix}{index:02}"),
                Some(&format!("interpreter {index:02} of this account's own")),
            )
            .await,
        );
    }
    custom.sort();
    let mut everything = custom.clone();
    everything.push(SYSTEM_CODE_INTERPRETER_ID.to_string());
    everything.sort();
    (custom, everything)
}

/// The account most of these tests page over.
async fn seeded(router: &MultiServiceRouter) -> (Vec<String>, Vec<String>) {
    seed(router, "pagedInterp", CREATED_INTERPRETERS).await
}

/// Walk the listing from its first page to its last, following the `nextToken` each page
/// hands back, and report the ids in the order the pages reported them together with how
/// many pages the walk took. `held` is how many interpreters the account holds, which bounds
/// how many pages even the smallest page size can take.
async fn walk(
    router: &MultiServiceRouter,
    case: &str,
    kind: Option<&str>,
    max_results: Option<i64>,
    held: usize,
) -> (Vec<String>, usize) {
    let mut walked: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0_usize;
    loop {
        let (status, page) = list_interpreters(router, kind, max_results, token.as_deref()).await;
        assert_eq!(
            status, 200,
            "case {case:?} (page {pages}): expected HTTP 200 from ListCodeInterpreters, got \
             {status} ({page})"
        );
        let ids = listed_ids(&page);
        let allowed = max_results
            .map_or(MAX_RESULTS_MAX, |max| max.min(MAX_RESULTS_MAX))
            .max(MAX_RESULTS_MIN);
        assert!(
            i64::try_from(ids.len()).unwrap_or(i64::MAX) <= allowed,
            "case {case:?} (page {pages}): a page holds at most {allowed} summaries, got {} \
             ({page})",
            ids.len()
        );
        walked.extend(ids);
        pages += 1;
        // The smallest page the model admits is one entry, so even that walk cannot take
        // more pages than the account holds interpreters, plus the empty page a cursor
        // sitting exactly on the last of them would answer.
        assert!(
            pages <= held + 2,
            "case {case:?}: the walk must terminate, got {pages} pages and {walked:?}"
        );
        match page["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    (walked, pages)
}

/// Every summary a listing reports is the record a read of the same interpreter reports,
/// member for member on the members `CodeInterpreterSummary` declares — so the listing and
/// the read cannot disagree about an id, an ARN, a name, a description, a status or an
/// instant. The one member set that differs is the tool the SERVICE provides: its row is a
/// catalog entry and carries no lifecycle instant at all
/// (`all/built_in_code_interpreter_catalog.rs`).
///
/// The rows differ along what a created interpreter carries: a description and none, which is
/// the optional member of the summary.
#[tokio::test]
async fn every_summary_is_what_a_read_of_that_interpreter_reports() {
    let router = router();
    let described = create_interpreter(&router, "matchDescribed", Some("a described tool")).await;
    let bare = create_interpreter(&router, "matchBare", None).await;

    let (status, listed) = list_interpreters(&router, None, Some(MAX_RESULTS_MAX), None).await;
    assert_eq!(
        status, 200,
        "case \"the whole listing\": expected HTTP 200, got {status} ({listed})"
    );
    let mut reported = listed_ids(&listed);
    reported.sort();
    let mut expected = vec![
        described.clone(),
        bare.clone(),
        SYSTEM_CODE_INTERPRETER_ID.to_string(),
    ];
    expected.sort();
    assert_eq!(
        reported, expected,
        "case \"the whole listing\": expected every interpreter the account holds, got {listed}"
    );

    // The members `CodeInterpreterSummary` declares (`smithy_query(query="shape",
    // shape="CodeInterpreterSummary")`); each one is also a member of
    // `GetCodeInterpreterResponse`, so the two answers are compared on exactly these.
    let members = [
        "codeInterpreterId",
        "codeInterpreterArn",
        "name",
        "description",
        "status",
        "createdAt",
        "lastUpdatedAt",
    ];

    for (case, id) in [
        ("an interpreter carrying a description", described.as_str()),
        ("an interpreter carrying none", bare.as_str()),
        ("the tool the service provides", SYSTEM_CODE_INTERPRETER_ID),
    ] {
        let summary = summaries(&listed)
            .into_iter()
            .find(|summary| summary["codeInterpreterId"] == json!(id))
            .unwrap_or_else(|| panic!("case {case:?}: the listing reported no {id} ({listed})"));
        let (status, read) = get_interpreter(&router, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetCodeInterpreter, got {status} ({read})"
        );
        // The sandbox the SERVICE provides is reported as a catalog entry: it carries no
        // lifecycle instant at all, because nothing created it and nothing updates it. An
        // interpreter the ACCOUNT created carries both, and the listing reports them as the
        // read does.
        let service_provided = id == SYSTEM_CODE_INTERPRETER_ID;
        for member in members {
            if service_provided && LIFECYCLE_MEMBERS.contains(&member) {
                assert!(
                    summary[member].is_null(),
                    "case {case:?}: the catalog entry of a sandbox nothing created carries \
                     no {member}, got {}",
                    summary[member]
                );
                continue;
            }
            assert_eq!(
                summary[member], read[member],
                "case {case:?}: the listing and the read must agree on {member}, got {} and {}",
                summary[member], read[member]
            );
        }
        // Every summary carries the three members the model marks required.
        for member in ["codeInterpreterId", "codeInterpreterArn", "status"] {
            assert!(
                summary[member].is_string(),
                "case {case:?}: {member} is required of every summary, got {summary}"
            );
        }
    }
}

/// For every page size the modelled range admits, the pages concatenate to the whole
/// listing: each interpreter once, in ascending `codeInterpreterId` order, with no page
/// holding more than `maxResults` summaries.
///
/// The rows differ along the page size, which is what paging generalises over: one entry per
/// page, sizes that leave a part-full last page, the size that ends exactly on the last
/// interpreter, one past the number held, and each modelled bound.
#[tokio::test]
async fn pages_of_every_size_concatenate_to_the_whole_listing() {
    let router = router();
    let (_, everything) = seeded(&router).await;
    let held = i64::try_from(everything.len()).unwrap_or(i64::MAX);

    // (case, maxResults)
    let rows: [(&str, Option<i64>); 7] = [
        ("the modelled minimum, one interpreter per page", Some(MAX_RESULTS_MIN)),
        ("two interpreters per page", Some(2)),
        ("a size leaving a part-full last page", Some(3)),
        ("exactly as many as the account holds", Some(held)),
        ("one more than the account holds", Some(held + 1)),
        ("the modelled maximum", Some(MAX_RESULTS_MAX)),
        ("no maxResults at all", None),
    ];

    for (case, max_results) in rows {
        let (walked, pages) = walk(&router, case, None, max_results, everything.len()).await;
        assert_eq!(
            walked, everything,
            "case {case:?}: the pages must concatenate to the whole listing {everything:?}, got \
             {walked:?}"
        );
        assert!(
            pages >= 1,
            "case {case:?}: a listing is served in at least one page, got {pages}"
        );
    }

    // A page that holds every interpreter left carries no token at all, and one that leaves
    // something over always does.
    let (status, whole) = list_interpreters(&router, None, Some(held), None).await;
    assert_eq!(
        (status, whole["nextToken"].clone()),
        (200, Value::Null),
        "case \"a page holding every interpreter\": expected no nextToken, got {whole}"
    );
    let (status, partial) = list_interpreters(&router, None, Some(held - 1), None).await;
    assert_eq!(
        status, 200,
        "case \"a page one short of the listing\": expected HTTP 200, got {status} ({partial})"
    );
    assert!(
        partial["nextToken"].as_str().is_some(),
        "case \"a page one short of the listing\": one interpreter is left over, so the page \
         hands back a token, got {partial}"
    );
}

/// One row of the filtered-paging table: the case, the `type` the listing filters by, the
/// `maxResults` each page asks for, and the `codeInterpreterId`s the walk must report.
type FilteredRow = (
    &'static str,
    Option<&'static str>,
    Option<i64>,
    Vec<String>,
);

/// The `type` filter narrows what a page holds, not how big a page is: paging over the
/// interpreters this account created reports exactly those, and the service's own tool is the
/// whole of the `SYSTEM` listing however small the page.
#[tokio::test]
async fn paging_a_filtered_listing_reports_exactly_that_type() {
    let router = router();
    let (custom, everything) = seeded(&router).await;

    // (case, the type filter, maxResults, the ids the walk must report)
    let rows: Vec<FilteredRow> = vec![
        ("what this account created, one per page", Some("CUSTOM"), Some(1), custom.clone()),
        ("what this account created, three per page", Some("CUSTOM"), Some(3), custom.clone()),
        ("what this account created, no maxResults", Some("CUSTOM"), None, custom.clone()),
        (
            "what the service provides, one per page",
            Some("SYSTEM"),
            Some(1),
            vec![SYSTEM_CODE_INTERPRETER_ID.to_string()],
        ),
        (
            "what the service provides, no maxResults",
            Some("SYSTEM"),
            None,
            vec![SYSTEM_CODE_INTERPRETER_ID.to_string()],
        ),
        ("every type, two per page", None, Some(2), everything.clone()),
    ];

    for (case, kind, max_results, expected) in rows {
        let (walked, _) = walk(&router, case, kind, max_results, everything.len()).await;
        assert_eq!(
            walked, expected,
            "case {case:?}: expected the walk to report {expected:?}, got {walked:?}"
        );
    }

    // A single `SYSTEM` page leaves nothing over, so it carries no token at all.
    let (status, listed) =
        list_interpreters(&router, Some("SYSTEM"), Some(MAX_RESULTS_MIN), None).await;
    assert_eq!(
        (status, listed["nextToken"].clone()),
        (200, Value::Null),
        "case \"the only SYSTEM interpreter\": a page holding every match carries no nextToken, \
         got {listed}"
    );
}

/// `maxResults` outside its modelled range (1..100) is refused at the boundary with the
/// modelled 400, and each modelled bound itself is served.
#[tokio::test]
async fn max_results_outside_the_modelled_range_is_refused() {
    let router = router();
    let (_, everything) = seeded(&router).await;

    // (case, maxResults, expected status, how many summaries a served page holds)
    let rows: [(&str, i64, u16, usize); 4] = [
        ("one below the modelled minimum", MAX_RESULTS_MIN - 1, 400, 0),
        (
            "the modelled minimum",
            MAX_RESULTS_MIN,
            200,
            usize::try_from(MAX_RESULTS_MIN).unwrap_or(1),
        ),
        ("the modelled maximum", MAX_RESULTS_MAX, 200, everything.len()),
        ("one above the modelled maximum", MAX_RESULTS_MAX + 1, 400, 0),
    ];

    for (case, max_results, expected_status, expected_len) in rows {
        let (status, answered) = list_interpreters(&router, None, Some(max_results), None).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status} for maxResults={max_results}, got \
             {status} ({answered})"
        );
        if expected_status == 200 {
            assert_eq!(
                listed_ids(&answered),
                everything[..expected_len].to_vec(),
                "case {case:?}: expected the first {expected_len} interpreters held, got \
                 {answered}"
            );
        } else {
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected the modelled ValidationException, got {answered}"
            );
        }
    }
}

/// A `nextToken` this service did not issue is the modelled 400 naming that member, while one
/// it could have issued is served — walking off the end of the store is an empty page, not a
/// refusal — and the token a page DID hand back resumes strictly after the entry it was
/// issued for.
#[tokio::test]
async fn a_next_token_this_service_did_not_issue_is_refused() {
    let router = router();
    let (_, everything) = seeded(&router).await;

    for (case, token) in [
        ("a word outside the token's alphabet", "notatoken"),
        ("a pair of characters outside it", "zz"),
        ("a token truncated to an odd length", "616"),
        ("a codeInterpreterId handed over unencoded", "pagedInterp01"),
    ] {
        let (status, answered) = list_interpreters(&router, None, None, Some(token)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for nextToken={token:?}, got {status} ({answered})"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected the modelled ValidationException, got {answered}"
        );
        assert_eq!(
            answered["fieldList"][0]["name"],
            json!("nextToken"),
            "case {case:?}: expected the refusal to name nextToken, got {}",
            answered["fieldList"]
        );
    }

    // `7a7a7a7a` is the token form this service issues (the hex of the store key a page ended
    // on) for the key `zzzz`, which sorts after every codeInterpreterId the account holds —
    // so it resumes past the last of them.
    let (status, beyond) = list_interpreters(&router, None, None, Some("7a7a7a7a")).await;
    assert_eq!(
        (status, listed_ids(&beyond)),
        (200, Vec::<String>::new()),
        "case \"a token that resumes past every interpreter\": expected the required \
         codeInterpreterSummaries present and empty, got {beyond}"
    );
    assert!(
        beyond["nextToken"].is_null(),
        "case \"a token that resumes past every interpreter\": nothing is left over, got {}",
        beyond["nextToken"]
    );

    let (status, first) = list_interpreters(&router, None, Some(MAX_RESULTS_MIN), None).await;
    assert_eq!(
        status, 200,
        "case \"the first single-entry page\": expected HTTP 200, got {status} ({first})"
    );
    let token = first["nextToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case \"the first single-entry page\": expected a token ({first})")
        })
        .to_string();
    let (status, second) =
        list_interpreters(&router, None, Some(MAX_RESULTS_MIN), Some(&token)).await;
    assert_eq!(
        (status, listed_ids(&second)),
        (200, vec![everything[1].clone()]),
        "case \"the page the token resumes\": expected the interpreter after {}, got {second}",
        everything[0]
    );
}

/// A listing is a REPORT: it writes nothing, so a second identical listing reports exactly
/// what the first did, and a read of every interpreter still answers after the walk.
#[tokio::test]
async fn listing_changes_nothing_a_later_caller_sees() {
    let router = router();
    let (_, everything) = seeded(&router).await;

    let (status, before) = list_interpreters(&router, None, Some(MAX_RESULTS_MAX), None).await;
    assert_eq!(
        status, 200,
        "case \"the first listing\": expected HTTP 200, got {status} ({before})"
    );
    // Page the whole listing one entry at a time, then list again.
    let (walked, _) = walk(&router, "the paged walk", None, Some(1), everything.len()).await;
    assert_eq!(
        walked, everything,
        "case \"the paged walk\": expected every interpreter once, got {walked:?}"
    );
    let (status, after) = list_interpreters(&router, None, Some(MAX_RESULTS_MAX), None).await;
    assert_eq!(
        (status, after.clone()),
        (200, before.clone()),
        "case \"the listing after the walk\": a read changes nothing, expected {before}, got \
         {after}"
    );

    for id in &everything {
        let (status, read) = get_interpreter(&router, id).await;
        assert_eq!(
            status, 200,
            "case \"a read after the walk\": expected HTTP 200 for {id}, got {status} ({read})"
        );
    }
}

/// An account holding no interpreters of its own still reports the tool the service provides,
/// and a `CUSTOM` listing of it is the required member present and empty — never an absent
/// member and never a refusal.
#[tokio::test]
async fn an_account_with_nothing_of_its_own_reports_the_service_tool_alone() {
    let router = router();

    // (case, the type filter, the ids expected)
    let rows: [(&str, Option<&str>, Vec<String>); 3] = [
        (
            "no filter",
            None,
            vec![SYSTEM_CODE_INTERPRETER_ID.to_string()],
        ),
        ("only this account's own", Some("CUSTOM"), Vec::new()),
        (
            "only the service's own",
            Some("SYSTEM"),
            vec![SYSTEM_CODE_INTERPRETER_ID.to_string()],
        ),
    ];

    for (case, kind, expected) in rows {
        let (status, listed) = list_interpreters(&router, kind, None, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} ({listed})"
        );
        assert!(
            listed["codeInterpreterSummaries"].is_array(),
            "case {case:?}: codeInterpreterSummaries is required, got {listed}"
        );
        assert_eq!(
            listed_ids(&listed),
            expected,
            "case {case:?}: expected {expected:?}, got {listed}"
        );
        assert!(
            listed["nextToken"].is_null(),
            "case {case:?}: nothing is left over, got {}",
            listed["nextToken"]
        );
    }
}
