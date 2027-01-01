// SPDX-License-Identifier: CC0-1.0

//! Where a `Branch` may fork: `CreateEvent`'s `Branch$rootEventId`, end to end over HTTP.
//!
//! THE RULE: a branch forks the conversation of ONE session, so the `rootEventId` it names
//! has to be an event THAT session holds. A root naming an event of any other session — of
//! the same actor, of another actor — and a well-formed id naming no event at all are the
//! same condition: the fork point does not belong to the session the write addresses, which
//! is the condition `ValidationExceptionReason`'s `EventInOtherSession` classifies (source:
//! `smithy_query(query="shape", shape="Branch,ValidationExceptionReason")`). Such a request
//! is refused HTTP 400 `ValidationException`, carrying that reason and the sentence stating
//! the rule over the two values it was read for — the `rootEventId` the branch named and the
//! session the event is written into — and nothing is stored for it.
//!
//! The rows span WHERE the root resolves (this session, another session of the same actor,
//! the same session of another actor, an id of the modelled form that names nothing, no root
//! at all), which is what the rule generalises over.
//!
//! THE COROLLARY, pinned by the second suite below: a refused fork opens no branch, so a
//! `ListEvents` narrowed to a branch no event of the session is on names no branch of it and
//! is refused `ValidationException` "Branch not found for branch <branchName>" rather than
//! served an empty page.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::harness::{create_memory, label};

/// The memory container every case writes into, created through the shared inventory the
/// CONTROL plane's `CreateMemory` writes.
const MEMORY: &str = "branch-root-memory-0123456789";

/// The actor whose conversation the forks are written for, and a second actor whose own
/// event is one no session of the first actor holds.
const ACTOR: &str = "actor-forking";
const OTHER_ACTOR: &str = "actor-elsewhere";

/// The session the fork points are written into.
const ROOT_SESSION: &str = "session-with-the-fork-point";

/// The emulator: this service alone, with request authentication off so a test signs
/// nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    create_memory(&engine, MEMORY);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// One `restJson1` call to the AgentCore signing name.
async fn call(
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

/// One conversational payload item, the form the memory plane takes a turn in.
fn conversational(text: &str) -> Value {
    json!({"conversational": {"content": {"text": text}, "role": "USER"}})
}

/// `CreateEvent`: `POST /memories/{memoryId}/events`.
async fn create_event(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/memories/{}/events", label(MEMORY)),
        Some(body),
    )
    .await
}

/// The event one actor writes into one session, answering the `eventId` it minted.
async fn write_event(router: &MultiServiceRouter, actor: &str, session: &str, text: &str) -> String {
    let (status, created) = create_event(
        router,
        json!({
            "actorId": actor,
            "sessionId": session,
            "eventTimestamp": 1_700_000_000,
            "payload": [conversational(text)],
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup write({actor}, {session}): expected HTTP 201, got {status} with {created}"
    );
    created["event"]["eventId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup write({actor}, {session}) must mint an eventId"))
        .to_string()
}

/// `ListEvents`: `POST /memories/{memoryId}/actor/{actorId}/sessions/{sessionId}`.
async fn list_events(
    router: &MultiServiceRouter,
    actor: &str,
    session: &str,
    body: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!(
            "/memories/{}/actor/{}/sessions/{}",
            label(MEMORY),
            label(actor),
            label(session)
        ),
        Some(body),
    )
    .await
}

/// How many events one session holds, over every branch of it.
async fn events_held(router: &MultiServiceRouter, actor: &str, session: &str) -> usize {
    let (status, page) = list_events(router, actor, session, json!({})).await;
    assert_eq!(
        status, 200,
        "listing {actor}/{session}: expected HTTP 200, got {status} with {page}"
    );
    page["events"].as_array().map_or(0, Vec::len)
}

/// The modelled error code an answer carries, with the shape namespace stripped.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// THE RULE, over every placement a `rootEventId` can have.
#[tokio::test]
async fn a_branch_forks_only_at_an_event_of_its_own_session() {
    let router = emulator();

    // The fork point, and an event of ANOTHER actor in the very same session.
    let root_id = write_event(&router, ACTOR, ROOT_SESSION, "the fork point").await;
    let other_actors_id = write_event(&router, OTHER_ACTOR, ROOT_SESSION, "another turn").await;

    // (case, the session the fork is written into, the rootEventId it names, whether served)
    let rows: Vec<(&str, &str, Option<String>, bool)> = vec![
        (
            "rooted at an event of this very session",
            ROOT_SESSION,
            Some(root_id.clone()),
            true,
        ),
        (
            "rooted at an event of another session of the same actor",
            "session-without-the-fork-point",
            Some(root_id.clone()),
            false,
        ),
        (
            "rooted at another actor's event of the same session name",
            ROOT_SESSION,
            Some(other_actors_id.clone()),
            false,
        ),
        (
            // `EventId` is `^[0-9]+#[a-fA-F0-9]+$` (source: smithy_query query="shape"
            // shape="Branch"), so each of these is a well-formed id naming nothing.
            "rooted at a well-formed id that names nothing",
            ROOT_SESSION,
            Some("0000001700000000000#deadbeef".to_string()),
            false,
        ),
        (
            "rooted at a well-formed id of another width that names nothing",
            "another-empty-session",
            Some("17#AB".to_string()),
            false,
        ),
        (
            "rooted at the fork point's own id, with the digits of the instant kept",
            "yet-another-empty-session",
            Some(root_id.clone()),
            false,
        ),
        ("naming no root at all", "session-with-no-root", None, true),
    ];

    for (case, session, root_event_id, served) in rows {
        let mut branch = json!({"name": "forked"});
        if let Some(root_event_id) = root_event_id.as_deref() {
            branch["rootEventId"] = json!(root_event_id);
        }
        let held_before = events_held(&router, ACTOR, session).await;
        let (status, answer) = create_event(
            &router,
            json!({
                "actorId": ACTOR,
                "sessionId": session,
                "eventTimestamp": 1_700_000_500,
                "payload": [conversational(case)],
                "branch": branch.clone(),
            }),
        )
        .await;

        if served {
            assert_eq!(
                status, 201,
                "case {case:?}: expected HTTP 201 from CreateEvent, got {status} with {answer}"
            );
            // ROUND TRIP: the branch the fork was created on reads back through `GetEvent`.
            let event_id = answer["event"]["eventId"].as_str().unwrap_or_default();
            let (read_status, read) = call(
                &router,
                "GET",
                &format!(
                    "/memories/{}/actor/{}/sessions/{}/events/{}",
                    label(MEMORY),
                    label(ACTOR),
                    label(session),
                    label(event_id)
                ),
                None,
            )
            .await;
            assert_eq!(
                read_status, 200,
                "case {case:?}: expected HTTP 200 from GetEvent, got {read_status} with {read}"
            );
            assert_eq!(
                read["event"]["branch"], branch,
                "case {case:?}: expected the stored event to report the branch it was created \
                 on, got {read}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from CreateEvent, got {status} with {answer}"
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case:?}: expected the modelled input failure, got {answer}"
        );
        let said = answer["message"].as_str().unwrap_or_default();
        let expected = format!(
            "Branch rootEventId must belong to the same session as the event being created. \
             Root event '{}' does not belong to session '{session}'.",
            root_event_id.clone().unwrap_or_default()
        );
        assert_eq!(
            said, expected,
            "case {case:?}: expected {expected:?}, got {said:?}"
        );
        assert_eq!(
            answer["reason"].as_str(),
            Some("EventInOtherSession"),
            "case {case:?}: expected the modelled reason for a root event of another session, \
             got {answer}"
        );
        // Nothing of the refused write is stored.
        assert_eq!(
            events_held(&router, ACTOR, session).await,
            held_before,
            "case {case:?}: expected the refused write to store nothing, got one more event"
        );
    }
}

/// THE SAME RULE where the request names NO session: the event opens one, and a session a
/// call opens holds no event at all, so a fork point named for it belongs to no session of
/// this event — the refusal names the session the event would have been written into.
#[tokio::test]
async fn a_fork_in_a_session_the_call_opens_belongs_to_no_session() {
    let router = emulator();
    const ROOT: &str = "0000001700000000000#deadbeef";

    let (status, refused) = create_event(
        &router,
        json!({
            "actorId": ACTOR,
            "eventTimestamp": 1_700_000_500,
            "payload": [conversational("a fork with no session named")],
            "branch": {"name": "forked", "rootEventId": ROOT},
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "expected HTTP 400 from CreateEvent, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "expected the modelled input failure, got {refused}"
    );
    let said = refused["message"].as_str().unwrap_or_default();
    let opening = format!(
        "Branch rootEventId must belong to the same session as the event being created. Root \
         event '{ROOT}' does not belong to session '"
    );
    assert!(
        said.starts_with(&opening) && said.ends_with("'."),
        "expected the rule stated over the root and the session the event would open, got \
         {said:?}"
    );
    // The session named is the one this call would have opened — a `SessionId` of the
    // modelled form, `^[a-zA-Z0-9][a-zA-Z0-9-_]*$` with length 1..100 (source: smithy_query
    // query="shape" shape="SessionId").
    let named = said
        .trim_start_matches(&opening)
        .trim_end_matches("'.")
        .to_string();
    assert!(
        (1..=100).contains(&named.len())
            && named
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'),
        "expected a session of the modelled form to be named, got {named:?}"
    );
}

/// THE COROLLARY: a refused fork opens no branch. A `ListEvents` narrowed to a branch no
/// event of the session is on names no branch of it, so it is refused rather than served the
/// empty page a caller would read as a branch with nothing on it; a branch an ACCEPTED write
/// opened is served.
///
/// The rows differ along WHERE the name came from: the session's default thread, a branch an
/// accepted fork opened, the branch a refused fork asked for, and a name nothing ever wrote.
#[tokio::test]
async fn a_listing_narrowed_to_a_branch_nothing_opened_is_refused() {
    let router = emulator();
    const SESSION: &str = "session-of-the-branches";

    // The default thread of the session, and a fork accepted at it.
    let root_id = write_event(&router, ACTOR, SESSION, "the fork point").await;
    let (status, forked) = create_event(
        &router,
        json!({
            "actorId": ACTOR,
            "sessionId": SESSION,
            "eventTimestamp": 1_700_000_500,
            "payload": [conversational("on the accepted fork")],
            "branch": {"name": "kept-fork", "rootEventId": root_id},
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "the accepted fork: expected HTTP 201, got {status} with {forked}"
    );

    // A fork the session's own events give no root for opens nothing.
    let (status, refused) = create_event(
        &router,
        json!({
            "actorId": ACTOR,
            "sessionId": SESSION,
            "eventTimestamp": 1_700_000_600,
            "payload": [conversational("on a fork that was refused")],
            "branch": {"name": "orphan-fork", "rootEventId": "0000001700000000000#deadbeef"},
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "the refused fork: expected HTTP 400, got {status} with {refused}"
    );

    // (case, the branch the listing is narrowed to, how many events it reports, or None when
    // the branch names nothing)
    let rows: [(&str, &str, Option<usize>); 4] = [
        ("the session's default thread", "main", Some(1)),
        (
            "the branch an accepted fork opened, with the history it forked from",
            "kept-fork",
            Some(2),
        ),
        ("the branch a refused fork asked for", "orphan-fork", None),
        ("a name nothing ever wrote", "never-written", None),
    ];

    for (case, branch, reported) in rows {
        let (status, page) = list_events(
            &router,
            ACTOR,
            SESSION,
            json!({"filter": {"branch": {"name": branch, "includeParentBranches": true}}}),
        )
        .await;
        match reported {
            Some(count) => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200, got {status} with {page}"
                );
                assert_eq!(
                    page["events"].as_array().map_or(0, Vec::len),
                    count,
                    "case {case:?}: expected {count} event(s) on {branch:?}, got {page}"
                );
            }
            None => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} with {page}"
                );
                assert_eq!(
                    error_code(&page),
                    "ValidationException",
                    "case {case:?}: expected the modelled input failure, got {page}"
                );
                let expected = format!("Branch not found for branch {branch}");
                assert_eq!(
                    page["message"].as_str().unwrap_or_default(),
                    expected,
                    "case {case:?}: expected {expected:?}, got {page}"
                );
            }
        }
    }
}
