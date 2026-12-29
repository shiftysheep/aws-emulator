// SPDX-License-Identifier: CC0-1.0

//! The PROCESS one agent-runtime session keeps between its invocations.
//!
//! THE RULE under test: a runtime session keeps the process its agent runs in until a
//! `StopRuntimeSession` ends that session, so two invocations carrying the same
//! `runtimeSessionId` reach the same live process and what one of them left in that process's
//! memory — a module-level counter, a cache the agent built — is what the next one finds. A
//! session the stop ENDED keeps nothing: an invocation naming its id afterwards establishes a
//! fresh session, which meets a fresh process. A session of another id is another process.
//!
//! The rows span what the rule generalises over: how many invocations one session has served,
//! which session an invocation names, and whether a stop has ended that session — plus a stop
//! that was REFUSED, which ends nothing, so the session it named keeps the process it had.
//!
//! The agent is a real deployment: its module is stored in object storage, read back out of it
//! by the control plane that owns the artifact, and RUN in the contained interpreter, so the
//! tally asserted here is a number that code counted.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

use super::harness::label;

/// The region every call signs for.
const REGION: &str = "us-east-1";

/// The bucket the agent's code is stored in, and the prefix under it.
const BUCKET: &str = "agent-code";
/// See [`BUCKET`].
const PREFIX: &str = "process-probe/";

/// The prefix the agent that serves its invocations over a server of its own is stored under.
const SERVER_PREFIX: &str = "server-probe/";

/// The `AgentManagedRuntimeType` the deployment names.
const PYTHON_RUNTIME: &str = "PYTHON_3_12";

/// The role the created runtime carries, inside `RoleArn`'s own pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentRuntimeRole";

/// The header the session every call of this suite runs in travels in.
const SESSION_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Runtime-Session-Id";

/// The deployed agent: it counts the invocations its own process has served in a module-level
/// variable and answers with that count, so the answer states what the process remembers.
const AGENT_SOURCE: &str = r#"
"""A probe agent that counts the invocations the process it runs in has served."""

_served = 0
_seen = []


def answer(payload, context):
    global _served
    _served += 1
    if isinstance(payload, dict) and payload.get("note"):
        _seen.append(str(payload.get("note")))
    return {"tally": _served, "seen": list(_seen)}
"#;

/// The same probe written the OTHER way an agent serves its invocations: over a server of its
/// own, counting the POSTs the process it runs in has answered. The count and the notes live in
/// the module that server was stood up from, so they are that process's own memory either way.
const SERVER_AGENT_SOURCE: &str = r#"
"""A probe agent that serves its invocations over the server it stands up."""

import json
from http.server import BaseHTTPRequestHandler, HTTPServer

_served = 0
_seen = []


class Invocations(BaseHTTPRequestHandler):
    def do_POST(self):
        global _served
        _served += 1
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length) if length else b""
        try:
            payload = json.loads(raw.decode("utf-8")) if raw else {}
        except ValueError:
            payload = {}
        if isinstance(payload, dict) and payload.get("note"):
            _seen.append(str(payload.get("note")))
        body = json.dumps({"tally": _served, "seen": list(_seen)}).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        return


if __name__ == "__main__":
    HTTPServer(("0.0.0.0", 8080), Invocations).serve_forever()
"#;

/// The emulator: both AgentCore planes and the object storage the artifact lives in, over one
/// shared engine, exactly as the router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(control::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// One request, signed for `signing_name`.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    host: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> (u16, bytes::Bytes) {
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        );
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router
        .dispatch(
            request
                .body(bytes::Bytes::copy_from_slice(body))
                .expect("build the request"),
        )
        .await;
    (response.status().as_u16(), response.body().clone())
}

/// Store the agent's module in object storage, the way a deployment's artifact is stored.
async fn given_artifact(router: &MultiServiceRouter, prefix: &str, source: &str) {
    let host = format!("s3.{REGION}.amazonaws.com");
    let (created, _) = send(router, "s3", &host, "PUT", &format!("/{BUCKET}"), &[], &[]).await;
    assert!(
        created == 200 || created == 409,
        "setup: expected 200 or 409 from CreateBucket, got {created}"
    );
    let (stored, body) = send(
        router,
        "s3",
        &host,
        "PUT",
        &format!("/{BUCKET}/{prefix}main.py"),
        &[("content-type", "text/x-python")],
        source.as_bytes(),
    )
    .await;
    assert_eq!(
        stored,
        200,
        "setup: expected 200 from PutObject, got {stored} with {:?}",
        String::from_utf8_lossy(&body)
    );
}

/// `PUT /runtimes/` on the CONTROL plane, and the ARN it minted.
async fn create_runtime(
    router: &MultiServiceRouter,
    name: &str,
    prefix: &str,
    entry_point: Value,
) -> String {
    let (status, body) = send(
        router,
        "bedrock-agentcore",
        &format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        "PUT",
        "/runtimes/",
        &[("content-type", "application/json")],
        json!({
            "agentRuntimeName": name,
            "roleArn": ROLE_ARN,
            "agentRuntimeArtifact": {
                "codeConfiguration": {
                    "code": {"s3": {"bucket": BUCKET, "prefix": prefix}},
                    "runtime": PYTHON_RUNTIME,
                    "entryPoint": entry_point,
                }
            },
            "networkConfiguration": {"networkMode": "PUBLIC"},
        })
        .to_string()
        .as_bytes(),
    )
    .await;
    let created: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    assert_eq!(
        status, 202,
        "setup: CreateAgentRuntime({name:?}) must be accepted, got {status} with {created:?}"
    );
    created["agentRuntimeArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateAgentRuntime answered no ARN: {created:?}"))
        .to_string()
}

/// `POST /runtimes/{agentRuntimeArn}/invocations`: the tally the agent answered with.
async fn tally(
    case: &str,
    router: &MultiServiceRouter,
    runtime: &str,
    session: &str,
    note: &str,
) -> (i64, Vec<String>) {
    let (status, body) = send(
        router,
        "bedrock-agentcore",
        &format!("bedrock-agentcore.{REGION}.amazonaws.com"),
        "POST",
        &format!("/runtimes/{}/invocations", label(runtime)),
        &[
            ("content-type", "application/json"),
            (SESSION_HEADER, session),
        ],
        json!({ "note": note }).to_string().as_bytes(),
    )
    .await;
    let answered: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the invocation, got {status} with {answered:?}"
    );
    let seen = answered["seen"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| row.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    (
        answered["tally"].as_i64().unwrap_or_else(|| {
            panic!("case {case:?}: expected the agent's own tally, got {answered:?}")
        }),
        seen,
    )
}

/// `POST /runtimes/{agentRuntimeArn}/stopruntimesession`, with the qualifier a case names.
async fn stop_session(
    router: &MultiServiceRouter,
    runtime: &str,
    session: &str,
    qualifier: Option<&str>,
) -> (u16, Value) {
    let path = match qualifier {
        Some(qualifier) => format!(
            "/runtimes/{}/stopruntimesession?qualifier={}",
            label(runtime),
            label(qualifier)
        ),
        None => format!("/runtimes/{}/stopruntimesession", label(runtime)),
    };
    let (status, body) = send(
        router,
        "bedrock-agentcore",
        &format!("bedrock-agentcore.{REGION}.amazonaws.com"),
        "POST",
        &path,
        &[
            ("content-type", "application/json"),
            (SESSION_HEADER, session),
        ],
        &[],
    )
    .await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

/// Two invocations of one session reach the same process; another session is another process;
/// and a session a stop ended meets a fresh one.
#[tokio::test]
async fn a_session_keeps_its_process_until_a_stop_ends_the_session() {
    let router = emulator();
    given_artifact(&router, PREFIX, AGENT_SOURCE).await;
    let runtime = create_runtime(
        &router,
        "sessionProcessProbe",
        PREFIX,
        json!(["main.py", "answer"]),
    )
    .await;
    let session = "session-process-probe-0123456789ab";
    let other = "session-process-other-0123456789ab";

    // (case, the session the invocation names, the note it carries, the tally it must answer,
    //  the notes the process it reached must remember)
    let rows: [(&str, &str, &str, i64, &str); 4] = [
        ("the first invocation of the session", session, "one", 1, "one"),
        (
            "the second invocation of the same session",
            session,
            "two",
            2,
            "one,two",
        ),
        (
            "the first invocation of another session",
            other,
            "elsewhere",
            1,
            "elsewhere",
        ),
        (
            "a third invocation of the first session",
            session,
            "three",
            3,
            "one,two,three",
        ),
    ];
    for (case, named, note, expected, remembered) in rows {
        let (counted, seen) = tally(case, &router, &runtime, named, note).await;
        assert_eq!(
            (counted, seen.join(",").as_str()),
            (expected, remembered),
            "case {case:?}: expected the process of session {named:?} to have served \
             {expected} invocations remembering {remembered:?}, got tally {counted} with \
             {seen:?}"
        );
    }

    // A stop ENDS the session, so the next invocation naming that id establishes a fresh
    // session and meets a fresh process.
    let (status, stopped) = stop_session(&router, &runtime, session, None).await;
    assert_eq!(
        status, 200,
        "the stop of a running session must be served, got {status} with {stopped:?}"
    );
    let (counted, seen) = tally(
        "the first invocation after the stop",
        &router,
        &runtime,
        session,
        "after",
    )
    .await;
    assert_eq!(
        (counted, seen.join(",").as_str()),
        (1, "after"),
        "expected a stopped session to keep nothing of the process it had, got tally {counted} \
         with {seen:?}"
    );
}

/// A stop naming an endpoint the runtime does not have is REFUSED, and ends nothing: the
/// session it named keeps the process it had, so the next invocation of it goes on counting.
#[tokio::test]
async fn a_refused_stop_leaves_the_sessions_process_running() {
    let router = emulator();
    given_artifact(&router, PREFIX, AGENT_SOURCE).await;
    let runtime = create_runtime(
        &router,
        "sessionStopProbe",
        PREFIX,
        json!(["main.py", "answer"]),
    )
    .await;
    let session = "session-stop-probe-00000123456789ab";

    let (first, _) = tally("the first invocation", &router, &runtime, session, "one").await;
    assert_eq!(first, 1, "expected the first invocation to count one, got {first}");

    // (case, the qualifier the stop names)
    for (case, qualifier) in [
        ("an endpoint the runtime does not have", "nosuchendpoint"),
        ("an endpoint of another spelling", "PROD"),
    ] {
        let (status, refused) = stop_session(&router, &runtime, session, Some(qualifier)).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the modelled 404, got {status} with {refused:?}"
        );
        assert_eq!(
            refused
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException, got {refused:?}"
        );
    }

    // The session was never stopped, so its process is the one the next invocation reaches.
    let (counted, seen) = tally(
        "the invocation after the refused stops",
        &router,
        &runtime,
        session,
        "two",
    )
    .await;
    assert_eq!(
        (counted, seen.join(",").as_str()),
        (2, "one,two"),
        "expected the refused stops to have ended nothing, got tally {counted} with {seen:?}"
    );
}

/// The process one session keeps is its process whichever way the deployed agent SERVES its
/// invocations: an agent that stands a server of its own up answers the second call of a session
/// from the process the first call started, exactly as one whose entry point is a callable does.
#[tokio::test]
async fn a_session_keeps_its_process_whichever_way_the_agent_serves_invocations() {
    let router = emulator();
    given_artifact(&router, SERVER_PREFIX, SERVER_AGENT_SOURCE).await;
    // The deployment names the FILE alone: the invocation is delivered to the server that code
    // stands up, so no callable of the module is named for it to be handed to instead.
    let runtime = create_runtime(
        &router,
        "sessionServerProbe",
        SERVER_PREFIX,
        json!(["main.py"]),
    )
    .await;
    let session = "session-server-probe-00000123456789";
    let other = "session-server-other-00000123456789";

    // (case, the session the invocation names, the note it carries, the tally it must answer,
    //  the notes the process it reached must remember)
    let rows: [(&str, &str, &str, i64, &str); 4] = [
        (
            "the first invocation of the session",
            session,
            "one",
            1,
            "one",
        ),
        (
            "the second invocation of the same session",
            session,
            "two",
            2,
            "one,two",
        ),
        (
            "the first invocation of another session",
            other,
            "elsewhere",
            1,
            "elsewhere",
        ),
        (
            "a third invocation of the first session",
            session,
            "three",
            3,
            "one,two,three",
        ),
    ];
    for (case, named, note, expected, remembered) in rows {
        let (counted, seen) = tally(case, &router, &runtime, named, note).await;
        assert_eq!(
            (counted, seen.join(",").as_str()),
            (expected, remembered),
            "case {case:?}: expected the process of session {named:?} to have served \
             {expected} invocations remembering {remembered:?}, got tally {counted} with \
             {seen:?}"
        );
    }

    // And the stop ends that process here too: the next invocation naming the id meets a fresh
    // one.
    let (status, stopped) = stop_session(&router, &runtime, session, None).await;
    assert_eq!(
        status, 200,
        "the stop of a running session must be served, got {status} with {stopped:?}"
    );
    let (counted, seen) = tally(
        "the first invocation after the stop",
        &router,
        &runtime,
        session,
        "after",
    )
    .await;
    assert_eq!(
        (counted, seen.join(",").as_str()),
        (1, "after"),
        "expected a stopped session to keep nothing of the process it had, got tally {counted} \
         with {seen:?}"
    );
}
