// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for HOW this service words its refusal of a pagination
//! token it never issued.
//!
//! The rule under test: a `nextToken` within its modelled length that this service
//! never issued is refused, by every listing of this service, with HTTP 400, error
//! code `ValidationException` and ONE fixed message per listing (see
//! [`expected_refusal`]) that echoes neither the offending token nor any other request
//! value and reports no `fieldList`. Which words a listing states is a property of the
//! listing and not of the token: the general listings answer in
//! [`GENERAL_REFUSAL_MESSAGE`], the listing of the account's agent spaces in
//! [`AGENT_SPACE_REFUSAL_MESSAGE`], and the asset plane in its own words, which is why
//! one of its listings rides along as a contrast row rather than as a row of the same
//! table.
//!
//! Each table spans its class rather than one row: every non-asset listing of the
//! service (control plane and data plane, token in the query string and token in the
//! request body) is crossed with tokens that differ in form, in length and in how
//! they fail to be a token this service issued — opaque text, base64 nothing issued,
//! the version marker alone, the marker over a non-hexadecimal body, an unknown
//! marker, hexadecimal with no marker, and tokens sitting exactly on either
//! published bound of the member's length.
//!
//! A token can also be WELL formed and still name no position in the listing it is
//! presented to: each listing resumes on a cursor of its own kind, so a token whose
//! cursor names a resource another listing walks is as unreadable there as an
//! invented one, and is refused in the very same words. That cross-listing table is
//! the second dimension of the same rule.
//!
//! The refusal is also checked not to disturb the pagination contract: a token the
//! service DID issue still resumes the walk after a forged one was refused.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which is
/// how the router resolves which service claims a request. Signature verification is
/// switched off for these tests, so the signature is a placeholder.
const AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// The words the listings of this service outside the asset plane refuse a `nextToken`
/// they never issued in: wholly fixed text, written out here so the suite pins the
/// wording itself rather than whatever the service's constant happens to hold.
const GENERAL_REFUSAL_MESSAGE: &str = "Invalid pagination token format";

/// The words the listing of the account's agent SPACES refuses such a token in, which
/// is NOT the message above: that one listing words this refusal its own way.
const AGENT_SPACE_REFUSAL_MESSAGE: &str = "Invalid `nextToken` provided.";

/// The operation whose refusal carries those words.
const AGENT_SPACE_LISTING: &str = "ListAgentSpaces";

/// The words `operation` refuses a token it never issued in.
fn expected_refusal(operation: &str) -> &'static str {
    if operation == AGENT_SPACE_LISTING {
        AGENT_SPACE_REFUSAL_MESSAGE
    } else {
        GENERAL_REFUSAL_MESSAGE
    }
}

/// The words the asset plane's catalogue listing refuses such a token in, which is
/// NOT the message above — the contrast row keeps the two apart.
const ASSET_TYPE_REFUSAL_MESSAGE: &str = "Invalid pagination token";

/// The published bounds of `NextToken` (`@length(min: 1, max: 2048)`), from
/// `smithy_query(query="operation", operation="ListAgentSpaces")`.
const NEXT_TOKEN_MIN_LEN: usize = 1;
const NEXT_TOKEN_MAX_LEN: usize = 2048;

/// One emulator: a single shared engine behind the production router.
fn new_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(engine),
    );
    router
}

/// Send one request and return its status and parsed body (`Value::Null` for an empty
/// body).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|b| Bytes::from(serde_json::to_vec(b).expect("serialize request body")))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "aidevops.us-west-2.amazonaws.com")
        .header("authorization", AUTHORIZATION);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("build request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code (`__type`) of an error response.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` of an error response.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// Create an agent space and return its id.
async fn create_space(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(router, "POST", "/v1/agentspaces", Some(json!({"name": name}))).await;
    assert_eq!(
        status, 201,
        "case create {name:?}: expected 201, got {status} with {body}"
    );
    body["agentSpace"]["agentSpaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("case create {name:?}: no agentSpaceId in {body}"))
        .to_string()
}

/// The kinds of resource this service's listings resume on, one label per kind: two
/// listings sharing a label walk the same resources, so a cursor is readable to both
/// of them and to no listing of another label.
const AGENT_SPACE_CURSOR: &str = "an agent space";
const GOAL_CURSOR: &str = "a goal";
const CHAT_CURSOR: &str = "a chat execution";
const TASK_CURSOR: &str = "a backlog task";
const JOURNAL_CURSOR: &str = "a journal record";

/// One listing of this service, addressed as its HTTP binding lays it out: the
/// request body it needs (`None` when the token rides in the query string, as the
/// model's `httpQuery` on `nextToken` puts it there).
struct Listing {
    operation: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The kind of resource a cursor of THIS listing names, as a label shared by the
    /// listings that walk the same resources.
    cursor_kind: &'static str,
}

/// Every listing of this service outside the asset plane, addressed inside `space`
/// where the binding names an agent space — from
/// `smithy_query(query="operation", operation="ListAgentSpaces,ListGoals,ListChats,\
/// ListBacklogTasks,ListAssociations,ListTriggers,ListJournalRecords")`. Each states
/// the words [`expected_refusal`] gives for it.
fn non_asset_listings(space: &str) -> Vec<Listing> {
    vec![
        Listing {
            operation: "ListAgentSpaces",
            method: "POST",
            path: "/v1/agentspaces/list".to_string(),
            body: None,
            cursor_kind: AGENT_SPACE_CURSOR,
        },
        Listing {
            operation: "ListAssociations",
            method: "POST",
            path: format!("/v1/agentspaces/{space}/associations/list"),
            body: None,
            // An association is listed by the agent space it attaches, so this
            // listing resumes on the same cursor kind as the space listing.
            cursor_kind: AGENT_SPACE_CURSOR,
        },
        Listing {
            operation: "ListTriggers",
            method: "GET",
            path: format!("/trigger/agent-space/{space}/triggers"),
            body: None,
            // A Trigger is named by the goal it schedules, so this listing resumes
            // on the same cursor kind as the goal listing.
            cursor_kind: GOAL_CURSOR,
        },
        Listing {
            operation: "ListChats",
            method: "GET",
            path: format!("/agents/agent-space/{space}/chat/list"),
            body: None,
            cursor_kind: CHAT_CURSOR,
        },
        Listing {
            operation: "ListGoals",
            method: "POST",
            path: format!("/backlog/agent-space/{space}/goals/list"),
            body: Some(json!({})),
            cursor_kind: GOAL_CURSOR,
        },
        Listing {
            operation: "ListBacklogTasks",
            method: "POST",
            path: format!("/backlog/agent-space/{space}/tasks/list"),
            body: Some(json!({})),
            cursor_kind: TASK_CURSOR,
        },
        Listing {
            operation: "ListJournalRecords",
            method: "POST",
            path: format!("/journal/agent-space/{space}/journalRecords"),
            // `executionId` is required and constrained to `^[a-zA-Z0-9_.-]+$`; the
            // journal of an execution nothing recorded under is simply empty, so this
            // value reaches the token check rather than being refused ahead of it.
            body: Some(json!({"executionId": "execution-not-recorded"})),
            cursor_kind: JOURNAL_CURSOR,
        },
    ]
}

/// Call `listing` with `token` as its `nextToken`, where the binding puts it.
async fn list_with_token(
    router: &MultiServiceRouter,
    listing: &Listing,
    token: &str,
) -> (u16, Value) {
    match &listing.body {
        None => {
            // The path may already carry the listing's other query members, so the
            // token joins whatever query string is there rather than starting one.
            let separator = if listing.path.contains('?') { '&' } else { '?' };
            let uri = format!("{}{separator}nextToken={token}", listing.path);
            call(router, listing.method, &uri, None).await
        }
        Some(base) => {
            let mut body = base.clone();
            body["nextToken"] = json!(token);
            call(router, listing.method, &listing.path, Some(body)).await
        }
    }
}

/// The tokens a client can present that this service never issued, differing in form
/// and in length: each satisfies the modelled length of `nextToken`, so the boundary
/// validator passes it and the handler is what refuses it.
fn forged_tokens(space: &str) -> Vec<(&'static str, String)> {
    vec![
        ("opaque text", "not-a-token".to_string()),
        (
            "base64 of a marker nothing issued",
            "Zm9yZ2VkLXBhZ2UtbWFya2VyLTAwMDE".to_string(),
        ),
        ("the version marker alone", "v1:".to_string()),
        ("the marker over a non-hex body", "v1:zzzz".to_string()),
        (
            "an unknown marker over valid hex",
            format!("v2:{}", hex::encode(space.as_bytes())),
        ),
        (
            "hex of a real cursor with no marker",
            hex::encode(space.as_bytes()),
        ),
        (
            "a token on the lower length bound",
            "a".repeat(NEXT_TOKEN_MIN_LEN),
        ),
        (
            "a token on the upper length bound",
            format!("v1:{}", "a".repeat(NEXT_TOKEN_MAX_LEN - "v1:".len())),
        ),
    ]
}

#[tokio::test]
async fn a_token_this_service_never_issued_is_refused_in_one_fixed_wording() {
    let router = new_router();
    let space = create_space(&router, "pagination-token-wording").await;

    for listing in non_asset_listings(&space) {
        for (form, token) in forged_tokens(&space) {
            let case = format!("{} / {form}", listing.operation);
            let (status, body) = list_with_token(&router, &listing, &token).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {body}"
            );
            let expected = expected_refusal(listing.operation);
            assert_eq!(
                error_message(&body),
                expected,
                "case {case:?}: expected the refusal message {expected:?}, got {:?}",
                error_message(&body)
            );
            assert!(
                body.get("fieldList").is_none_or(Value::is_null),
                "case {case:?}: a token that violates no modelled constraint reports no fieldList, got {body}"
            );
        }
    }

    // The asset plane words the same refusal its own way, so its catalogue listing is
    // the contrast: the same forged tokens there are refused in ITS words.
    for (form, token) in forged_tokens(&space) {
        let case = format!("ListAssetTypes / {form}");
        let (status, body) = call(
            &router,
            "GET",
            &format!("/asset/types?nextToken={token}"),
            None,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            ASSET_TYPE_REFUSAL_MESSAGE,
            "case {case:?}: expected the asset plane's own wording {ASSET_TYPE_REFUSAL_MESSAGE:?}, got {:?}",
            error_message(&body)
        );
    }
}

#[tokio::test]
async fn refusing_a_forged_token_leaves_an_issued_one_resuming() {
    let router = new_router();
    let first = create_space(&router, "pagination-token-wording-one").await;
    let second = create_space(&router, "pagination-token-wording-two").await;
    let mut created = [first, second];
    // The listing is ordered by `agentSpaceId`, so that is the order the walk serves.
    created.sort();

    let (status, page) = call(&router, "POST", "/v1/agentspaces/list?maxResults=1", None).await;
    assert_eq!(
        status, 200,
        "case first page: expected 200, got {status} with {page}"
    );
    assert_eq!(
        page["agentSpaces"][0]["agentSpaceId"],
        json!(created[0]),
        "case first page: expected the first space of the order, got {page}"
    );
    let issued = page["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case first page: a page with more to follow offers a token: {page}"))
        .to_string();

    // A forged token between the pages is refused, and refusing it is not a step in
    // the walk: the issued token still resumes where it left off.
    let (status, refused) = call(
        &router,
        "POST",
        "/v1/agentspaces/list?maxResults=1&nextToken=forged-page-marker-0001",
        None,
    )
    .await;
    assert_eq!(
        status, 400,
        "case forged token mid-walk: expected 400, got {status} with {refused}"
    );
    assert_eq!(
        error_message(&refused),
        AGENT_SPACE_REFUSAL_MESSAGE,
        "case forged token mid-walk: expected {AGENT_SPACE_REFUSAL_MESSAGE:?}, got {:?}",
        error_message(&refused)
    );

    for attempt in ["first resume", "second resume"] {
        let (status, resumed) = call(
            &router,
            "POST",
            &format!("/v1/agentspaces/list?maxResults=1&nextToken={issued}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {attempt}: expected 200, got {status} with {resumed}"
        );
        assert_eq!(
            resumed["agentSpaces"][0]["agentSpaceId"],
            json!(created[1]),
            "case {attempt}: the issued token resumes after the space it names, got {resumed}"
        );
        assert!(
            resumed["nextToken"].is_null(),
            "case {attempt}: the last page carries no token, got {resumed}"
        );
    }
}

/// Create a chat execution in `space` and return its minted `executionId`.
async fn create_chat(router: &MultiServiceRouter, space: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        &format!("/agents/agent-space/{space}/chat/create"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case create chat: expected 200, got {status} with {body}"
    );
    body["executionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case create chat: no executionId in {body}"))
        .to_string()
}

/// A `nextToken` this service really ISSUED, with the kind of resource its cursor
/// names and the listing that handed it out.
struct IssuedToken {
    /// The listing that issued it, which is the one it names a position in.
    issuer: &'static str,
    /// The label of `Listing::cursor_kind` the cursor belongs to.
    cursor_kind: &'static str,
    token: String,
}

/// Ask `listing` for a page of one and return the `nextToken` it issues over the rest.
async fn issued_token(
    router: &MultiServiceRouter,
    listing: &Listing,
    issuer: &'static str,
    cursor_kind: &'static str,
) -> IssuedToken {
    let uri = format!("{}?maxResults=1", listing.path);
    let (status, page) = call(router, listing.method, &uri, listing.body.clone()).await;
    assert_eq!(
        status, 200,
        "case {issuer} first page: expected 200, got {status} with {page}"
    );
    let token = page["nextToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {issuer} first page: a page with more to follow offers a token: {page}")
        })
        .to_string();
    IssuedToken {
        issuer,
        cursor_kind,
        token,
    }
}

/// A token can be one this service issued and still name no position in the listing
/// it is presented to: each listing resumes on a cursor of its own kind. Such a token
/// is refused in the very same words as an invented one, which is the same rule seen
/// along a second dimension — the token is well formed, and still unreadable here.
#[tokio::test]
async fn a_token_issued_over_another_listing_is_refused_in_the_same_wording() {
    let router = new_router();
    let space = create_space(&router, "pagination-token-wording-cross-listing").await;
    // A second space makes the space listing hand out a token, and two chats make the
    // chat listing hand out one: both are tokens this service really issued, each
    // over a different kind of resource.
    create_space(&router, "pagination-token-wording-cross-listing-two").await;
    create_chat(&router, &space).await;
    create_chat(&router, &space).await;

    let listings = non_asset_listings(&space);
    let space_listing = listings
        .iter()
        .find(|listing| listing.operation == AGENT_SPACE_LISTING)
        .expect("the space listing is one of the listings under test");
    let chat_listing = listings
        .iter()
        .find(|listing| listing.operation == "ListChats")
        .expect("the chat listing is one of the listings under test");
    let issued = [
        issued_token(&router, space_listing, AGENT_SPACE_LISTING, AGENT_SPACE_CURSOR).await,
        issued_token(&router, chat_listing, "ListChats", CHAT_CURSOR).await,
    ];

    for token in &issued {
        for listing in &listings {
            let case = format!(
                "{} / a token {} issued over {}",
                listing.operation, token.issuer, token.cursor_kind
            );
            let (status, body) = list_with_token(&router, listing, &token.token).await;

            if listing.cursor_kind == token.cursor_kind {
                // This listing walks the very resources the cursor names, so the
                // token names a position in it and the walk goes on. Only the listing
                // that ISSUED it is asserted on: whether another listing of the same
                // resources reads it is a different question from this rule.
                if listing.operation == token.issuer {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: the listing that issued the token resumes on it, got {status} with {body}"
                    );
                }
                continue;
            }

            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {body}"
            );
            let expected = expected_refusal(listing.operation);
            assert_eq!(
                error_message(&body),
                expected,
                "case {case:?}: expected the refusal message {expected:?}, got {:?}",
                error_message(&body)
            );
            assert!(
                body.get("fieldList").is_none_or(Value::is_null),
                "case {case:?}: a token that violates no modelled constraint reports no fieldList, got {body}"
            );
        }
    }
}

/// Every non-asset listing, each crossed with the inputs it accepts BESIDE the token:
/// the page size it asks for, the order it sorts in and the filters it narrows by —
/// the members `smithy_query(query="operation", operation="ListAgentSpaces,\
/// ListAssociations,ListTriggers,ListChats,ListGoals,ListBacklogTasks,\
/// ListJournalRecords")` lists for each, with values taken from the enums that
/// query names (`TaskSortOrder`, `TaskSortField`, `TaskStatus`, `GoalStatus`,
/// `GoalType`, `OrderType`, `ChatArchiveStatus`, `IncludedData`).
///
/// Each row carries the case label naming those inputs.
fn listings_with_other_inputs(space: &str) -> Vec<(&'static str, Listing)> {
    let general = |operation, method, path, body| Listing {
        operation,
        method,
        path,
        body,
        // This table is about the refusal's wording only, so no row resumes a walk.
        cursor_kind: "",
    };
    vec![
        (
            "a page size and METADATA_ONLY",
            general(
                "ListAgentSpaces",
                "POST",
                "/v1/agentspaces/list?maxResults=1&includedData=METADATA_ONLY".to_string(),
                None,
            ),
        ),
        (
            "a page size and a service-type filter",
            general(
                "ListAssociations",
                "POST",
                format!(
                    "/v1/agentspaces/{space}/associations/list?maxResults=1\
                     &filterServiceTypes=CLOUDWATCH"
                ),
                None,
            ),
        ),
        (
            "a page size",
            general(
                "ListTriggers",
                "GET",
                format!("/trigger/agent-space/{space}/triggers?maxResults=1"),
                None,
            ),
        ),
        (
            "a status filter",
            general(
                "ListTriggers",
                "GET",
                format!("/trigger/agent-space/{space}/triggers?status=ENABLED"),
                None,
            ),
        ),
        (
            "a page size and an archive-status filter",
            general(
                "ListChats",
                "GET",
                format!("/agents/agent-space/{space}/chat/list?maxResults=1&archiveStatus=ARCHIVED"),
                None,
            ),
        ),
        (
            "order ASC",
            general(
                "ListBacklogTasks",
                "POST",
                format!("/backlog/agent-space/{space}/tasks/list"),
                Some(json!({"limit": 1, "order": "ASC"})),
            ),
        ),
        (
            "order DESC",
            general(
                "ListBacklogTasks",
                "POST",
                format!("/backlog/agent-space/{space}/tasks/list"),
                Some(json!({"limit": 1, "order": "DESC"})),
            ),
        ),
        (
            "sorted by PRIORITY",
            general(
                "ListBacklogTasks",
                "POST",
                format!("/backlog/agent-space/{space}/tasks/list"),
                Some(json!({"sortField": "PRIORITY", "order": "ASC"})),
            ),
        ),
        (
            "a status filter",
            general(
                "ListBacklogTasks",
                "POST",
                format!("/backlog/agent-space/{space}/tasks/list"),
                Some(json!({"filter": {"status": ["IN_PROGRESS"]}})),
            ),
        ),
        (
            "a status filter",
            general(
                "ListGoals",
                "POST",
                format!("/backlog/agent-space/{space}/goals/list"),
                Some(json!({"limit": 1, "status": "ACTIVE"})),
            ),
        ),
        (
            "a goal-type filter",
            general(
                "ListGoals",
                "POST",
                format!("/backlog/agent-space/{space}/goals/list"),
                Some(json!({"goalType": "CUSTOMER_DEFINED"})),
            ),
        ),
        (
            "both filters at once",
            general(
                "ListGoals",
                "POST",
                format!("/backlog/agent-space/{space}/goals/list"),
                Some(json!({"limit": 1, "status": "COMPLETE", "goalType": "ONCALL_REPORT"})),
            ),
        ),
        (
            "order ASC and a page size",
            general(
                "ListJournalRecords",
                "POST",
                format!("/journal/agent-space/{space}/journalRecords"),
                Some(json!({"executionId": "execution-not-recorded", "limit": 1, "order": "ASC"})),
            ),
        ),
        (
            "order DESC and a record-type filter",
            general(
                "ListJournalRecords",
                "POST",
                format!("/journal/agent-space/{space}/journalRecords"),
                Some(json!({
                    "executionId": "execution-not-recorded",
                    "order": "DESC",
                    "recordType": "TOOL_INVOCATION"
                })),
            ),
        ),
    ]
}

/// Which words a listing refuses an unissuable token in is a property of the LISTING
/// alone: the page size the request asks for, the order it sorts in and the filters it
/// narrows by change neither the status, the code, the wording nor the absence of a
/// `fieldList` — the token is read before any of them is applied.
#[tokio::test]
async fn the_refusal_wording_does_not_depend_on_the_listings_other_inputs() {
    let router = new_router();
    let space = create_space(&router, "pagination-token-wording-other-inputs").await;

    // One token of each class the refusal covers: text in no token form at all, and a
    // plausible-looking one this service never handed out.
    let tokens = [
        ("opaque text", "not-a-token".to_string()),
        (
            "a plausible token nothing issued",
            format!("v1:{}", hex::encode(b"forged-cursor-0001")),
        ),
    ];

    for (inputs, listing) in listings_with_other_inputs(&space) {
        for (form, token) in &tokens {
            let case = format!("{} with {inputs} / {form}", listing.operation);
            let (status, body) = list_with_token(&router, &listing, token).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {body}"
            );
            let expected = expected_refusal(listing.operation);
            assert_eq!(
                error_message(&body),
                expected,
                "case {case:?}: expected the refusal message {expected:?}, got {:?}",
                error_message(&body)
            );
            assert!(
                body.get("fieldList").is_none_or(Value::is_null),
                "case {case:?}: a token that violates no modelled constraint reports no fieldList, got {body}"
            );
        }
    }
}
