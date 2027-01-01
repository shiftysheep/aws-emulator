// SPDX-License-Identifier: CC0-1.0

//! How the TOOLS surface's session listings page: `ListBrowserSessions`
//! (`POST /browsers/{browserIdentifier}/sessions/list`) and `ListCodeInterpreterSessions`
//! (`POST /code-interpreters/{codeInterpreterIdentifier}/sessions/list`).
//!
//! THE RULES:
//!
//! 1. both listings refuse a `nextToken` they never issued with the modelled
//!    `ValidationException` (HTTP 400) and the sentence THIS surface publishes for an
//!    unusable token — "Next token for pagination is invalid" — whatever makes the token
//!    unusable, and with no part of the request echoed back;
//! 2. following the chain terminates: `nextToken` is "The token to use in a subsequent
//!    request to get the next set of results" (source: `smithy_query(query="operation",
//!    operation="ListBrowserSessions,ListCodeInterpreterSessions")`), so it is handed out
//!    only while results remain — a walk that starts with no token and follows each one it
//!    is handed reaches a page carrying none, and reports every session of the resource
//!    exactly once, each summary naming the session, its status and the resource it was
//!    started on.
//!
//! The rows span what the rules generalise over: WHY a token is unusable, WHICH of the two
//! planes serves the listing, and the page size a walk asks for (one at a time, a size that
//! does not divide the list, exactly the list, and more than the list).
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, over one engine carrying the AgentCore data plane and the control plane that owns
//! the browsers and code interpreters the sessions run on.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;

use super::harness::label;

/// How many sessions each case starts on its resource: more than one page of every size the
/// walk below asks for, and few enough that the whole suite stays cheap.
pub(crate) const SESSIONS_HELD: usize = 3;

/// The emulator: the AgentCore data plane and the control plane that owns the resources the
/// sessions run on, over ONE engine.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcorecontrol::EmulatedService::new(engine));
    router
}

/// One `restJson1` call to the AgentCore signing name, which is what routes it to whichever
/// plane binds the route.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |held| {
        bytes::Bytes::from(held.to_string())
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Which session plane a case drives: the two differ in the resource a session runs on, the
/// path it is addressed at and the members that name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Plane {
    Browser,
    CodeInterpreter,
}

impl Plane {
    /// The first URI segment both planes bind this tool's routes under.
    pub(crate) fn segment(self) -> &'static str {
        match self {
            Plane::Browser => "browsers",
            Plane::CodeInterpreter => "code-interpreters",
        }
    }

    /// The member the control plane's create answers this tool's minted id in.
    pub(crate) fn created_id_member(self) -> &'static str {
        match self {
            Plane::Browser => "browserId",
            Plane::CodeInterpreter => "codeInterpreterId",
        }
    }

    /// The output member of a session summary naming the resource it was started on.
    pub(crate) fn identifier_member(self) -> &'static str {
        match self {
            Plane::Browser => "browserIdentifier",
            Plane::CodeInterpreter => "codeInterpreterIdentifier",
        }
    }

    /// The `networkMode` the control plane's create takes for this tool: a code interpreter
    /// runs in a sandbox, a browser on the public network.
    pub(crate) fn network_mode(self) -> &'static str {
        match self {
            Plane::Browser => "PUBLIC",
            Plane::CodeInterpreter => "SANDBOX",
        }
    }

    /// The `name` a case creates its resource under. `CreateBrowser$name` and
    /// `CreateCodeInterpreter$name` are `SandboxName`, pattern
    /// `^[a-zA-Z][a-zA-Z0-9_]{0,47}$` (source: smithy_query query="operation"
    /// operation="CreateBrowser,CreateCodeInterpreter" on the control plane's model).
    pub(crate) fn resource_name(self) -> &'static str {
        match self {
            Plane::Browser => "paged_browser",
            Plane::CodeInterpreter => "paged_interpreter",
        }
    }
}

/// Create this plane's resource through the CONTROL plane, which owns it, and answer the id
/// it minted. Both creates are `PUT /<segment>`, answering 202.
pub(crate) async fn create_resource(router: &MultiServiceRouter, plane: Plane) -> String {
    let (status, created) = call(
        router,
        "PUT",
        &format!("/{}", plane.segment()),
        Some(json!({
            "name": plane.resource_name(),
            "networkConfiguration": {"networkMode": plane.network_mode()},
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup create({plane:?}): expected HTTP 202, got {status} with {created}"
    );
    created[plane.created_id_member()]
        .as_str()
        .unwrap_or_else(|| panic!("setup create({plane:?}) must mint an id, got {created}"))
        .to_string()
}

/// Start one session on `resource` and answer the `sessionId` the data plane minted.
pub(crate) async fn start_session(
    router: &MultiServiceRouter,
    plane: Plane,
    resource: &str,
    name: &str,
) -> String {
    let (status, started) = call(
        router,
        "PUT",
        &format!("/{}/{}/sessions/start", plane.segment(), label(resource)),
        Some(json!({"name": name, "sessionTimeoutSeconds": 600})),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup start({plane:?}, {name}): expected HTTP 200, got {status} with {started}"
    );
    started["sessionId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup start({plane:?}, {name}) must mint a sessionId"))
        .to_string()
}

/// One listing call on `resource`, with whatever `body` asks for.
pub(crate) async fn list_sessions(
    router: &MultiServiceRouter,
    plane: Plane,
    resource: &str,
    body: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/{}/{}/sessions/list", plane.segment(), label(resource)),
        Some(body),
    )
    .await
}

/// The modelled error code an answer carries, with the shape namespace stripped.
pub(crate) fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// RULE 1: a `nextToken` neither listing ever issued is refused in this surface's own words.
#[tokio::test]
async fn a_token_these_listings_never_issued_is_refused_in_their_own_words() {
    let router = emulator();

    for plane in [Plane::Browser, Plane::CodeInterpreter] {
        let resource = create_resource(&router, plane).await;
        // One live session, so the refusal is not an artefact of an empty listing.
        start_session(&router, plane, &resource, "refused_token_case").await;

        // (why the token is unusable, the token presented). Every row satisfies what
        // `NextToken` itself declares — len 1..2048, pattern ^\S*$ (source: smithy_query
        // query="operation" operation="ListBrowserSessions") — so each one reaches the
        // handler rather than the request boundary.
        let rows: Vec<(&str, String)> = vec![
            ("text that is no base64 value", "not-a-token".to_string()),
            (
                "base64 that is no cursor",
                aws_smithy_types::base64::encode("hello"),
            ),
            (
                "a token of another listing of this service",
                aws_smithy_types::base64::encode("someOtherListing:1:row-1"),
            ),
            (
                // The token the recording presents: a value of the right shape that nothing
                // minted.
                "a token of the shape a cursor has, which nothing issued",
                "c2ltMnJlYWwtY3Vyc29yLW5ldmVyLWlzc3VlZA".to_string(),
            ),
            (
                "a cursor of this very listing with its position rewritten",
                aws_smithy_types::base64::encode("browser-sessions#0000000000000000:7:row-7"),
            ),
        ];

        for (why, token) in rows {
            let case = format!("{plane:?}: {why}");
            let (status, refused) = list_sessions(
                &router,
                plane,
                &resource,
                json!({"status": "READY", "maxResults": 1, "nextToken": token}),
            )
            .await;
            assert_eq!(
                (
                    status,
                    error_code(&refused),
                    refused["message"].as_str().unwrap_or_default()
                ),
                (
                    400,
                    "ValidationException".to_string(),
                    "Next token for pagination is invalid"
                ),
                "case {case:?}: expected the surface's own unissued-token refusal, got {status} \
                 with {refused}"
            );
        }
    }
}

/// RULE 2: the walk terminates and reports every session once, at every page size.
#[tokio::test]
async fn a_walk_of_these_listings_reaches_a_token_less_page() {
    for plane in [Plane::Browser, Plane::CodeInterpreter] {
        let router = emulator();
        let resource = create_resource(&router, plane).await;
        // Started oldest first, so "newest first" is the REVERSE of this order.
        let mut started: Vec<(String, String)> = Vec::new();
        for ordinal in 0..SESSIONS_HELD {
            let name = format!("walked_session_{ordinal}");
            let session_id = start_session(&router, plane, &resource, &name).await;
            started.push((name, session_id));
        }
        let newest_first: Vec<String> = started
            .iter()
            .rev()
            .map(|(_, session_id)| session_id.clone())
            .collect();

        // (case, the page size the walk asks for, how many pages it takes)
        let rows: Vec<(&str, usize, usize)> = vec![
            ("one session at a time", 1, SESSIONS_HELD),
            ("a page size that does not divide the list", 2, 2),
            ("exactly the number held", SESSIONS_HELD, 1),
            ("more than the number held", SESSIONS_HELD + 7, 1),
        ];

        for (case, max_results, expected_pages) in rows {
            let case = format!("{plane:?}: {case}");
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0usize;
            loop {
                let mut body = serde_json::Map::new();
                body.insert("status".to_string(), json!("READY"));
                body.insert("maxResults".to_string(), json!(max_results));
                if let Some(held) = token.clone() {
                    body.insert("nextToken".to_string(), json!(held));
                }
                let (status, answer) =
                    list_sessions(&router, plane, &resource, Value::Object(body)).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected page {pages} to be served, got {status} with {answer}"
                );
                let items = answer["items"].as_array().cloned().unwrap_or_default();
                assert!(
                    items.len() <= max_results,
                    "case {case:?}: expected at most {max_results} summaries on a page, got {}",
                    items.len()
                );
                for item in &items {
                    assert_eq!(
                        item[plane.identifier_member()].as_str(),
                        Some(resource.as_str()),
                        "case {case:?}: expected every summary to name the resource the session \
                         runs on, got {item}"
                    );
                    assert_eq!(
                        item["status"].as_str(),
                        Some("READY"),
                        "case {case:?}: expected the status the walk selected on, got {item}"
                    );
                    let session_id = item["sessionId"].as_str().unwrap_or_default().to_string();
                    let named = started
                        .iter()
                        .find(|(_, held)| *held == session_id)
                        .map(|(name, _)| name.clone());
                    assert_eq!(
                        item["name"].as_str(),
                        named.as_deref(),
                        "case {case:?}: expected the name the start asked for, got {item}"
                    );
                    walked.push(session_id);
                }
                pages += 1;
                token = answer
                    .get("nextToken")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if token.is_none() {
                    break;
                }
                assert!(
                    pages <= SESSIONS_HELD + 1,
                    "case {case:?}: the walk must reach a page carrying no nextToken, still \
                     paging after {pages} page(s) over {SESSIONS_HELD} sessions"
                );
            }
            assert_eq!(
                pages, expected_pages,
                "case {case:?}: expected the walk to take {expected_pages} page(s), got {pages}"
            );
            assert_eq!(
                walked, newest_first,
                "case {case:?}: expected the walk to report every session exactly once, newest \
                 first, got {walked:?}"
            );
        }
    }
}
