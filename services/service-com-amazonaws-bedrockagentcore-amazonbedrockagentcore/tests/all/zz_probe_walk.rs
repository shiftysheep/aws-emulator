// SPDX-License-Identifier: CC0-1.0

//! What a `nextToken` of the TOOLS surface's session listings is BOUND to, and where a walk
//! holding one resumes.
//!
//! THE RULES:
//!
//! 1. a token carries the listing it was computed over — the resource the page was read from
//!    and the status the request narrowed it by — so a token replayed against another
//!    selection resumes nothing: it is refused with this surface's unissued-token sentence
//!    rather than served from a page computed for something else;
//! 2. a walk resumes after the ROW its token names, not at a count of rows: a session started
//!    between two pages of one walk therefore shifts none of the sessions that walk has yet to
//!    report, and the walk still reaches a page carrying no token with every session it set
//!    out over reported exactly once.
//!
//! The listings, the resources and the call helpers are the sibling suite's
//! ([`super::tools_session_listing_pages`]), so both suites drive one surface one way.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with.

use serde_json::{json, Value};

use super::tools_session_listing_pages::{
    create_resource, emulator, error_code, list_sessions, start_session, Plane, SESSIONS_HELD,
};

/// The browser the service itself provides, held by every account without anything creating
/// it (source: smithy_query query="shape" shape="BrowserId" on the control plane's model) —
/// a second resource of the browser plane, which a token of the created browser's listing
/// names no page of.
const SYSTEM_BROWSER: &str = "aws.browser.v1";

/// The sentence both listings refuse an unusable `nextToken` with.
const UNISSUED_TOKEN_MESSAGE: &str = "Next token for pagination is invalid";

/// The `sessionId` of every item of a listing answer, in the order it reported them.
fn listed_ids(answer: &Value) -> Vec<String> {
    answer["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item["sessionId"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The `nextToken` an answer carries, which has to be there for a row to replay it.
fn token_of(case: &str, answer: &Value) -> String {
    answer["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a nextToken to replay, got {answer}"))
        .to_string()
}

/// RULE 1: the token is bound to the resource and the status its page was computed over.
#[tokio::test]
async fn a_session_listing_token_resumes_only_the_selection_that_issued_it() {
    let router = emulator();
    let browser = create_resource(&router, Plane::Browser).await;
    let interpreter = create_resource(&router, Plane::CodeInterpreter).await;
    for ordinal in 0..SESSIONS_HELD {
        start_session(
            &router,
            Plane::Browser,
            &browser,
            &format!("bound_browser_{ordinal}"),
        )
        .await;
        start_session(
            &router,
            Plane::CodeInterpreter,
            &interpreter,
            &format!("bound_interpreter_{ordinal}"),
        )
        .await;
        // The same plane's OTHER resource holds sessions too, so a token replayed against it
        // names a row that resource's own listing really holds.
        start_session(
            &router,
            Plane::Browser,
            SYSTEM_BROWSER,
            &format!("bound_system_{ordinal}"),
        )
        .await;
    }

    // The page the created browser's READY listing issued a token for.
    let (status, first) = list_sessions(
        &router,
        Plane::Browser,
        &browser,
        json!({"status": "READY", "maxResults": 1}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the first page: expected HTTP 200, got {status} with {first}"
    );
    let token = token_of("the first page", &first);

    // (case, the plane the token is replayed on, the resource, the body it is replayed in)
    let rows: Vec<(&str, Plane, &str, Value)> = vec![
        (
            "another resource of the same plane",
            Plane::Browser,
            SYSTEM_BROWSER,
            json!({"status": "READY", "maxResults": 1}),
        ),
        (
            "the other plane's listing",
            Plane::CodeInterpreter,
            interpreter.as_str(),
            json!({"status": "READY", "maxResults": 1}),
        ),
        (
            "the same listing narrowed by another status",
            Plane::Browser,
            browser.as_str(),
            json!({"status": "TERMINATED", "maxResults": 1}),
        ),
        (
            "the same listing narrowed by no status at all",
            Plane::Browser,
            browser.as_str(),
            json!({"maxResults": 1}),
        ),
    ];

    for (case, plane, resource, mut body) in rows {
        body["nextToken"] = json!(token.clone());
        let (status, refused) = list_sessions(&router, plane, resource, body).await;
        assert_eq!(
            (
                status,
                error_code(&refused),
                refused["message"].as_str().unwrap_or_default()
            ),
            (400, "ValidationException".to_string(), UNISSUED_TOKEN_MESSAGE),
            "case {case:?}: expected the token to resume nothing there, got {status} with \
             {refused}"
        );
    }

    // The selection that ISSUED it still resumes with it, so the binding refuses nothing it
    // should serve.
    let (status, resumed) = list_sessions(
        &router,
        Plane::Browser,
        &browser,
        json!({"status": "READY", "maxResults": 1, "nextToken": token}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the issuing selection: expected the token to resume its own walk, got {status} with \
         {resumed}"
    );
    assert_eq!(
        listed_ids(&resumed).len(),
        1,
        "the issuing selection: expected the page after the first one, got {resumed}"
    );
}

/// RULE 2: the walk resumes after the row its token names, so a session started mid-walk
/// shifts nothing the walk has yet to report.
#[tokio::test]
async fn a_walk_resumes_after_the_row_its_token_names() {
    for plane in [Plane::Browser, Plane::CodeInterpreter] {
        let router = emulator();
        let resource = create_resource(&router, plane).await;
        let mut started: Vec<String> = Vec::new();
        for ordinal in 0..SESSIONS_HELD {
            started.push(start_session(&router, plane, &resource, &format!("walk_{ordinal}")).await);
        }
        // Newest first is the reverse of the order they were started in.
        let newest_first: Vec<String> = started.iter().rev().cloned().collect();

        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let mut body = serde_json::Map::new();
            body.insert("status".to_string(), json!("READY"));
            body.insert("maxResults".to_string(), json!(1));
            if let Some(held) = token.clone() {
                body.insert("nextToken".to_string(), json!(held));
            }
            let (status, answer) =
                list_sessions(&router, plane, &resource, Value::Object(body)).await;
            assert_eq!(
                status, 200,
                "case {plane:?}: expected page {pages} to be served, got {status} with {answer}"
            );
            walked.extend(listed_ids(&answer));
            pages += 1;
            token = answer
                .get("nextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if token.is_none() {
                break;
            }
            // One session MORE is started between every two pages of the walk. It is the
            // newest, so it goes in front of every row the walk is reporting.
            let added = start_session(&router, plane, &resource, &format!("added_{pages}")).await;
            assert!(
                !newest_first.contains(&added),
                "case {plane:?}: the session started mid-walk must be a new one, got {added}"
            );
            assert!(
                pages <= SESSIONS_HELD + 1,
                "case {plane:?}: the walk must reach a page carrying no nextToken, still paging \
                 after {pages} page(s)"
            );
        }
        assert_eq!(
            walked, newest_first,
            "case {plane:?}: expected the walk to report the sessions it set out over exactly \
             once, newest first, and none of the ones started mid-walk, got {walked:?}"
        );

        // A listing taken afresh reports the ones started mid-walk too, so they were stored
        // and the walk simply did not reach back in front of itself.
        let (status, every) = list_sessions(
            &router,
            plane,
            &resource,
            json!({"status": "READY", "maxResults": 100}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {plane:?}: expected the whole listing to be served, got {status} with {every}"
        );
        assert_eq!(
            listed_ids(&every).len(),
            SESSIONS_HELD + pages - 1,
            "case {plane:?}: expected every started session to be held, got {every}"
        );
        assert!(
            every.get("nextToken").is_none(),
            "case {plane:?}: a listing that reported everything issues no token, got {every}"
        );
    }
}
