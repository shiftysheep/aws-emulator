// SPDX-License-Identifier: CC0-1.0

//! What `AgenticRetrieveStream`'s `memoryConfiguration` does, end to end over HTTP against the
//! Amazon Bedrock AgentCore planes that own a memory resource.
//!
//! THE RULES UNDER TEST — a modelled member whose resource this emulator SERVES is resolved
//! against the planes that own it rather than refused:
//!
//! * the memory a retrieval names is resolved in those planes, and a `memoryId` those planes
//!   do not resolve to a usable container is a fault in the MEMBER: one the account holds and
//!   the control plane reports `ACTIVE` is served, and one it never created, one it has
//!   accepted the deletion of and one still being created are each the modelled
//!   `ValidationException` (400) — the first two naming the account the container was looked
//!   for in, the third the state it is really in;
//! * the AgentCore reads and writes the leg makes are authorized as AgentCore's OWN actions on
//!   the memory container: a read or a write the caller's grant does not cover does not make
//!   the request wrong, so the retrieval is served with what it could read and the step that
//!   read or write belongs to reports the failure it was — the session is restored only where
//!   `bedrock-agentcore:ListEvents` allows it, the long-term namespaces are read only where
//!   `bedrock-agentcore:RetrieveMemoryRecords` does, and the turn is persisted only where
//!   `bedrock-agentcore:CreateEvent` does;
//! * a bound session is RESTORED before the agent begins work, reported as the
//!   `SessionHistoryLoad` step naming the memory as its source and how much it restored;
//! * `persistenceMode` decides what the retrieval leaves behind: `DEFAULT` (which is also what
//!   a configuration naming no mode resolves to) appends the question and the generated answer
//!   to the bound session as ONE event, visible through the AgentCore data plane's own
//!   `ListEvents`, and `NONE` leaves the session unchanged;
//! * a long-term configuration makes the memory a planned ACTION and a reported SOURCE of the
//!   retrieval whatever came of the read, and its records are reported beside the knowledge
//!   bases' own items.
//!
//! The tables span what those rules generalise over: the state of the memory the request names,
//! the grant the caller holds, which leg the configuration carries, and which persistence mode
//! it asks for.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};

use crate::agent_and_flow_invocations::{frame_names, Frame, EVENT_STREAM};
use crate::agent_memory::{allow, Emulator, ACCOUNT_KEY, REGION};
use crate::streaming_retrieval::{agentic_request, retriever, stream_post_as, StreamReply};

/// The question every retrieval below is run for.
const QUESTION: &str = "What event are we planning?";

/// The actor and the session the retrievals bind, inside `AgentCoreMemoryActorId`'s and
/// `AgentCoreMemorySessionId`'s patterns.
const ACTOR: &str = "actor-1";
const SESSION: &str = "session-1";

/// The two turns every seeded session already holds, as `(role, text)` — the history a
/// restore reads.
const SEEDED_TURNS: [(&str, &str); 2] = [
    ("USER", "We are planning the spring volunteer day."),
    ("ASSISTANT", "Noted: the spring volunteer day."),
];

/// The `AgenticRetrieveStreamResponseOutput` members this suite reads off the stream
/// (`smithy_query(query="shape",shape="AgenticRetrieveStreamResponseOutput")`).
const TRACE_EVENT: &str = "traceEvent";
const RESULT_EVENT: &str = "result";

/// The `AgenticRetrieveStep` a restore of the bound session is reported under, and the step the
/// read itself is reported under
/// (`smithy_query(query="shape",shape="AgenticRetrieveStep")`).
const SESSION_HISTORY_LOAD_STEP: &str = "SessionHistoryLoad";
const RETRIEVAL_STEP: &str = "Retrieval";
const PLANNING_STEP: &str = "Planning";

/// The `AgenticRetrieveStatus` of a step that ran to completion and of one that failed
/// (`smithy_query(query="shape",shape="AgenticRetrieveStatus")`).
const STEP_SUCCEEDED: &str = "SUCCEEDED";
const STEP_FAILED: &str = "FAILED";

/// The `AgenticRetrieveType` an AgentCore memory is reported as
/// (`smithy_query(query="shape",shape="AgenticRetrieveType")`).
const MEMORY_SOURCE: &str = "BedrockAgentCoreMemory";

/// The IAM action that authorizes this operation itself, which every caller below holds: the
/// rows differ along the AGENTCORE grants beside it.
const RETRIEVAL_ACTION: &str = "bedrock:AgenticRetrieveStream";

/// The AgentCore actions the memory leg performs, each named `<arn namespace>:<Operation>`.
const LIST_EVENTS_ACTION: &str = "bedrock-agentcore:ListEvents";
const CREATE_EVENT_ACTION: &str = "bedrock-agentcore:CreateEvent";
const RETRIEVE_RECORDS_ACTION: &str = "bedrock-agentcore:RetrieveMemoryRecords";

/// How long a poll waits for the transition the AgentCore control plane's clock owes a memory
/// it created: far above the span that plane states, so a loaded host converges too.
const ACTIVE_DEADLINE: Duration = Duration::from_secs(60);

/// How long one poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The emulator this suite drives: the retrieval plane, the services a principal is made with
/// and the two AgentCore planes — the CONTROL plane that owns a memory resource and the DATA
/// plane that owns its sessions, events and long-term records — all on one shared engine, so
/// what the retrieval reads is what those planes serve.
struct Plane {
    emulator: Emulator,
    /// The service-managed knowledge base every retrieval reads, which is the kind this
    /// operation serves.
    knowledge_base_id: String,
}

impl Plane {
    async fn new() -> Self {
        let mut emulator = Emulator::new();
        emulator.router.register_service(
            service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::service::
                emulated_service(Arc::clone(&emulator.engine)),
        );
        emulator.router.register_service(
            service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore::service::
                emulated_service(Arc::clone(&emulator.engine)),
        );
        let reply = emulator
            .bedrock(
                ACCOUNT_KEY,
                "PUT",
                "/knowledgebases/",
                Some(json!({
                    "name": "memory-managed",
                    "roleArn": format!(
                        "arn:aws:iam::{}:role/service-role/AmazonBedrockExecutionRoleForKnowledgeBase",
                        engine::EMULATOR_ACCOUNT_ID
                    ),
                    "knowledgeBaseConfiguration": {
                        "type": "MANAGED",
                        "managedKnowledgeBaseConfiguration": { "embeddingModelType": "MANAGED" },
                    },
                })),
            )
            .await;
        assert_eq!(
            reply.status, 202,
            "setup: CreateKnowledgeBase must answer 202, got {} {:?}",
            reply.status,
            reply.json("setup")
        );
        let knowledge_base_id = reply.json("setup")["knowledgeBase"]["knowledgeBaseId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: no knowledgeBaseId in {:?}", reply.json("setup")))
            .to_string();
        Self {
            emulator,
            knowledge_base_id,
        }
    }

    /// One call of an AgentCore plane, signed in that service's own credential scope — which
    /// is what routes it to the AgentCore endpoint rather than to this one.
    async fn agentcore(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(&value).expect("the test body serializes"))
        });
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/\
                     bedrock-agentcore/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("the test request builds");
        let response = self.emulator.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create a memory through the CONTROL plane's own `CreateMemory` and read it back until
    /// that plane reports it `ACTIVE` — the CONDITION the member requires, polled for rather
    /// than waited out.
    async fn active_memory(&self, name: &str) -> String {
        let memory_id = self.created_memory(name).await;
        let deadline = Instant::now() + ACTIVE_DEADLINE;
        loop {
            let status = self.memory_status(&memory_id).await;
            if status == "ACTIVE" {
                return memory_id;
            }
            assert!(
                Instant::now() < deadline,
                "setup: the memory {memory_id} never reached ACTIVE, last status {status:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Create a memory and answer the id the control plane minted, without waiting for the
    /// transition that plane's clock owes it.
    async fn created_memory(&self, name: &str) -> String {
        let (status, body) = self
            .agentcore(
                "POST",
                "/memories/create",
                Some(json!({ "name": name, "eventExpiryDuration": 7 })),
            )
            .await;
        assert_eq!(
            status, 202,
            "setup: CreateMemory must answer 202, got {status} {body:?}"
        );
        body["memory"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: CreateMemory answered no memory id: {body:?}"))
            .to_string()
    }

    /// The status the control plane reports for one memory.
    async fn memory_status(&self, memory_id: &str) -> String {
        let (status, body) = self
            .agentcore("GET", &format!("/memories/{memory_id}/details"), None)
            .await;
        assert_eq!(
            status, 200,
            "setup: GetMemory must answer 200, got {status} {body:?}"
        );
        body["memory"]["status"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// Accept the deletion of one memory through the control plane's own `DeleteMemory`.
    async fn delete_memory(&self, memory_id: &str) {
        let (status, body) = self
            .agentcore("DELETE", &format!("/memories/{memory_id}/delete"), None)
            .await;
        assert_eq!(
            status, 202,
            "setup: DeleteMemory must answer 202, got {status} {body:?}"
        );
    }

    /// Seed the bound session with `turns`, through the AgentCore data plane's own
    /// `CreateEvent` — so the history a restore reads is the history that plane holds.
    async fn seed_session(&self, memory_id: &str, turns: &[(&str, &str)]) {
        let payload: Vec<Value> = turns
            .iter()
            .map(|(role, text)| json!({ "conversational": { "role": role, "content": { "text": text } } }))
            .collect();
        let (status, body) = self
            .agentcore(
                "POST",
                &format!("/memories/{memory_id}/events"),
                Some(json!({
                    "actorId": ACTOR,
                    "sessionId": SESSION,
                    "eventTimestamp": 1_700_000_000,
                    "payload": payload,
                })),
            )
            .await;
        assert_eq!(
            status, 201,
            "setup: CreateEvent must answer 201, got {status} {body:?}"
        );
    }

    /// Store one long-term memory record under `namespace`, through the data plane's own
    /// `BatchCreateMemoryRecords`.
    async fn seed_record(&self, memory_id: &str, namespace: &str, text: &str) {
        let (status, body) = self
            .agentcore(
                "POST",
                &format!("/memories/{memory_id}/memoryRecords/batchCreate"),
                Some(json!({
                    "records": [{
                        "requestIdentifier": "seed-1",
                        "namespaces": [namespace],
                        "content": { "text": text },
                        "timestamp": 1_700_000_000,
                    }],
                })),
            )
            .await;
        assert_eq!(
            status, 201,
            "setup: BatchCreateMemoryRecords must answer 201, got {status} {body:?}"
        );
    }

    /// The events the bound session holds, as the data plane's own `ListEvents` reports them
    /// (newest first).
    async fn session_events(&self, memory_id: &str) -> Vec<Value> {
        let (status, body) = self
            .agentcore(
                "POST",
                &format!("/memories/{memory_id}/actor/{ACTOR}/sessions/{SESSION}"),
                Some(json!({ "includePayloads": true })),
            )
            .await;
        assert_eq!(
            status, 200,
            "ListEvents must answer 200, got {status} {body:?}"
        );
        body["events"].as_array().cloned().unwrap_or_default()
    }

    /// One `AgenticRetrieveStream` call as the principal `key`, with `extra` merged into the
    /// request body.
    async fn agentic(&self, key: &str, extra: Value) -> StreamReply {
        stream_post_as(
            &self.emulator.router,
            key,
            "/agenticRetrieveStream",
            agentic_request(
                QUESTION,
                json!([retriever(&self.knowledge_base_id, None)]),
                extra,
            ),
        )
        .await
    }
}

/// The `memoryConfiguration` of a retrieval bound to the seeded session, with `extra` merged
/// in.
fn bound(memory_id: &str, extra: Value) -> Value {
    let mut configuration = json!({
        "memoryId": memory_id,
        "sessionBinding": { "actorId": ACTOR, "sessionId": SESSION },
    });
    for (member, value) in extra.as_object().expect("a JSON object") {
        configuration[member] = value.clone();
    }
    configuration
}

/// The attributes of the one trace event of `frames` reporting `step` with `status`, asserting
/// the stream carries exactly one.
fn step_attributes<'frames>(
    case: &str,
    frames: &'frames [Frame],
    step: &str,
    status: &str,
) -> &'frames Value {
    let matching: Vec<&Frame> = frames
        .iter()
        .filter(|frame| {
            frame.name == TRACE_EVENT
                && frame.payload["attributes"]["step"] == json!(step)
                && frame.payload["attributes"]["status"] == json!(status)
        })
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "case {case:?}: expected exactly one {status} {step} step, got {:?}",
        frames
            .iter()
            .filter(|frame| frame.name == TRACE_EVENT)
            .map(|frame| frame.payload["attributes"].clone())
            .collect::<Vec<Value>>()
    );
    &matching[0].payload["attributes"]
}

/// The one `result` event of a stream, asserting the stream ENDS on it.
fn single_result<'frames>(case: &str, frames: &'frames [Frame]) -> &'frames Value {
    assert_eq!(
        frames.last().map(|frame| frame.name.as_str()),
        Some(RESULT_EVENT),
        "case {case:?}: the stream must end on its result event, got {:?}",
        frame_names(frames)
    );
    &frames[frames.len() - 1].payload
}

/// RULE: a retrieval bound to a short-term memory session restores that session's own history
/// before the agent begins work, and what it leaves behind is what `persistenceMode` says: the
/// default mode — which a configuration naming none resolves to — appends the question and the
/// generated answer to the session as ONE event, and `NONE` leaves it unchanged. The events of
/// the session are read back through the AgentCore data plane's own `ListEvents`, which is the
/// component that owns them.
#[tokio::test]
async fn a_bound_session_is_restored_and_the_turn_persisted_by_the_mode() {
    let plane = Plane::new().await;

    // (case, the persistenceMode the configuration states, whether an answer is asked for,
    // whether the turn is persisted)
    let rows: Vec<(&str, Option<&str>, bool, bool)> = vec![
        ("the default mode, stated", Some("DEFAULT"), true, true),
        ("no mode at all, which resolves to the default", None, true, true),
        ("the mode that leaves the session unchanged", Some("NONE"), true, false),
        (
            "no answer asked for, so there is no turn to persist",
            None,
            false,
            false,
        ),
    ];

    for (index, (case, mode, generate, persisted)) in rows.into_iter().enumerate() {
        let memory_id = plane.active_memory(&format!("persistence_{index}")).await;
        plane.seed_session(&memory_id, &SEEDED_TURNS).await;

        let mut extra = json!({});
        if let Some(mode) = mode {
            extra["persistenceMode"] = json!(mode);
        }
        let reply = plane
            .agentic(
                ACCOUNT_KEY,
                json!({
                    "memoryConfiguration": bound(&memory_id, extra),
                    "generateResponse": generate,
                }),
            )
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected 200, got {} {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        assert_eq!(
            reply.content_type, EVENT_STREAM,
            "case {case:?}: expected an event-stream body, got {:?}",
            reply.content_type
        );
        let frames = reply.frames(case);

        // The restore is reported as its own step, before the planning the agent then did,
        // naming the memory it restored from and how much of the session it read.
        let names = frame_names(&frames);
        assert_eq!(
            names.first(),
            Some(&TRACE_EVENT),
            "case {case:?}: the stream must open on a trace event, got {names:?}"
        );
        let restore = step_attributes(case, &frames, SESSION_HISTORY_LOAD_STEP, STEP_SUCCEEDED);
        // The seeded history is ONE event carrying both messages, and the step counts what a
        // session is made of: its events.
        assert_eq!(
            restore["message"],
            json!("Restored 1 short-term memory event(s)"),
            "case {case:?}: the restore must report what it read, got {:?}",
            restore["message"]
        );
        assert_eq!(
            (
                restore["retrievalResponse"][0]["metadata"]["_memory_event_count"].clone(),
                restore["retrievalResponse"][0]["metadata"]["_memory_message_count"].clone(),
                restore["retrievalResponse"][0]["metadata"]["_memory_session_id"].clone(),
            ),
            (json!(1), json!(SEEDED_TURNS.len()), json!(SESSION)),
            "case {case:?}: the restored session must report its events and messages, got {:?}",
            restore["retrievalResponse"]
        );
        assert_eq!(
            restore["retrievalMetadata"][0]["retrievalType"],
            json!(MEMORY_SOURCE),
            "case {case:?}: the restore must name the AgentCore memory as its source, got {:?}",
            restore["retrievalMetadata"]
        );
        assert_eq!(
            restore["retrievalMetadata"][0]["identifier"],
            json!(memory_id),
            "case {case:?}: the restore must name the memory it read, got {:?}",
            restore["retrievalMetadata"]
        );
        let result = single_result(case, &frames);

        // What the session holds afterwards, from the plane that owns the events.
        let events = plane.session_events(&memory_id).await;
        let expected = if persisted { 2 } else { 1 };
        assert_eq!(
            events.len(),
            expected,
            "case {case:?}: expected {expected} event(s) in the session, got {events:?}"
        );
        if !persisted {
            continue;
        }
        // Newest first: the turn this retrieval appended, carrying the question and the very
        // answer the stream reported, as ONE event.
        let answer = result["generatedResponse"]["answer"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the result carried no answer: {result:?}"));
        let payload = events[0]["payload"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the event carried no payload: {:?}", events[0]));
        let turns: Vec<(String, String)> = payload
            .iter()
            .map(|entry| {
                (
                    entry["conversational"]["role"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    entry["conversational"]["content"]["text"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect();
        assert_eq!(
            turns,
            vec![
                ("USER".to_string(), QUESTION.to_string()),
                ("ASSISTANT".to_string(), answer.to_string()),
            ],
            "case {case:?}: the persisted event must carry the question and the answer, got \
             {turns:?}"
        );
        assert_eq!(
            events[0]["sessionId"],
            json!(SESSION),
            "case {case:?}: the turn must be appended to the bound session, got {:?}",
            events[0]
        );
    }
}

/// RULE: the memory a retrieval names is resolved in the planes that OWN one — the account
/// holds it and the control plane reports it ACTIVE — and a `memoryId` that does not resolve
/// there is a fault in the member: a memory never created and one whose deletion has been
/// accepted are refused on the account they were looked for in, one still being created on the
/// state the member requires, every one of them the modelled `ValidationException` (400), and
/// an ACTIVE one is served.
#[tokio::test]
async fn the_memory_a_retrieval_names_is_resolved_where_it_is_owned() {
    let plane = Plane::new().await;

    let active = plane.active_memory("resolution_active").await;
    plane.seed_session(&active, &SEEDED_TURNS).await;
    let deleted = plane.active_memory("resolution_deleted").await;
    plane.delete_memory(&deleted).await;

    // A memory whose transition the control plane's clock still owes: its own record, as that
    // plane holds it while a create is still under way.
    let creating = plane.created_memory("resolution_creating").await;
    {
        let state = service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::
            state::service_state(&*plane.emulator.engine)
            .expect("the AgentCore control plane store is on this engine");
        let mut store = state.lock();
        let record = store
            .memories
            .get_mut(&creating)
            .expect("the created memory is in the control plane's store");
        record.settles_at = std::time::SystemTime::now() + Duration::from_secs(3_600);
    }

    // (case, the memory the configuration names, the status, the error class, the sentence)
    let rows: Vec<(&str, String, u16, &str, String)> = vec![
        (
            "a memory the account holds, reported ACTIVE",
            active.clone(),
            200,
            "",
            String::new(),
        ),
        (
            "a memory the account never created",
            "absentMemory-9f8e7d6c5b".to_string(),
            400,
            "ValidationException",
            format!(
                "Memory resource absentMemory-9f8e7d6c5b not found in account {}",
                engine::EMULATOR_ACCOUNT_ID
            ),
        ),
        (
            "a memory whose deletion the account has accepted",
            deleted.clone(),
            400,
            "ValidationException",
            format!(
                "Memory resource {deleted} not found in account {}",
                engine::EMULATOR_ACCOUNT_ID
            ),
        ),
        (
            "a memory the control plane still reports CREATING",
            creating.clone(),
            400,
            "ValidationException",
            format!(
                "The AgentCore Memory resource {creating} must exist in your account and be \
                 in the ACTIVE state; it is in the CREATING state."
            ),
        ),
    ];

    for (case, memory_id, status, class, sentence) in rows {
        let reply = plane
            .agentic(
                ACCOUNT_KEY,
                json!({
                    "memoryConfiguration": bound(&memory_id, json!({ "persistenceMode": "NONE" })),
                    "generateResponse": true,
                }),
            )
            .await;
        assert_eq!(
            reply.status,
            status,
            "case {case:?}: expected {status}, got {} {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        if status == 200 {
            let frames = reply.frames(case);
            single_result(case, &frames);
            continue;
        }
        assert_eq!(
            reply.error_code(case),
            class,
            "case {case:?}: expected the modelled {class}, got {:?}",
            reply.message(case)
        );
        assert_eq!(
            reply.message(case),
            sentence,
            "case {case:?}: expected {sentence:?}, got {:?}",
            reply.message(case)
        );
        assert_ne!(
            reply.content_type, EVENT_STREAM,
            "case {case:?}: a refused request must not answer an event stream"
        );
    }
}

/// What one row of the authorization table expects of the call: every one is SERVED — a read
/// or a write the caller's grant does not cover does not make the request wrong — so what
/// differs is the step that reports it among its failures, and the status that step reports.
enum Expect {
    /// The step `0` reports status `1` and names the AgentCore action `2` among its
    /// `failures`: FAILED where the step's own read is the one that did not happen,
    /// SUCCEEDED where the step did its work and something of it did not.
    Failure(&'static str, &'static str, &'static str),
    /// Nothing failed: the retrieval read and wrote what it was asked to.
    Served,
}

/// RULE: the AgentCore reads and writes a memory leg makes are authorized as AgentCore's own
/// actions on the memory container — so the grant the caller holds decides what the leg reads
/// and writes, and a read or write it does not cover is reported as the step that failed
/// while the retrieval is still served with what it could do.
#[tokio::test]
async fn the_agentcore_grants_the_leg_needs_decide_what_it_reads_and_writes() {
    let plane = Plane::new().await;
    let memory_id = plane.active_memory("authorization_memory").await;
    plane.seed_session(&memory_id, &SEEDED_TURNS).await;
    let namespace = "support/facts/actor-1";
    plane
        .seed_record(&memory_id, namespace, "the spring volunteer day is planned for April")
        .await;

    // (case, the actions the caller is granted, the leg the configuration carries, what the
    // call answers, whether the session gains the turn)
    let rows: Vec<(&str, Vec<&str>, Value, Expect, bool)> = vec![
        (
            "a caller granted the retrieval but no session read",
            vec![RETRIEVAL_ACTION],
            json!({ "persistenceMode": "NONE" }),
            Expect::Failure(SESSION_HISTORY_LOAD_STEP, STEP_FAILED, LIST_EVENTS_ACTION),
            false,
        ),
        (
            "a caller granted the session read but not the write",
            vec![RETRIEVAL_ACTION, LIST_EVENTS_ACTION],
            json!({ "persistenceMode": "DEFAULT" }),
            Expect::Failure(
                SESSION_HISTORY_LOAD_STEP,
                STEP_SUCCEEDED,
                CREATE_EVENT_ACTION,
            ),
            false,
        ),
        (
            "a caller granted the session read and the write",
            vec![RETRIEVAL_ACTION, LIST_EVENTS_ACTION, CREATE_EVENT_ACTION],
            json!({ "persistenceMode": "DEFAULT" }),
            Expect::Served,
            true,
        ),
    ];

    for (index, (case, actions, extra, expect, persists)) in rows.into_iter().enumerate() {
        let key = plane
            .emulator
            .assumed_role_key(&format!("memory-caller-{index}"), Some(&allow(&actions)))
            .await;
        let before = plane.session_events(&memory_id).await.len();
        let reply = plane
            .agentic(
                &key,
                json!({
                    "memoryConfiguration": bound(&memory_id, extra),
                    "generateResponse": true,
                }),
            )
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: the admitted retrieval answers 200, got {} {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let frames = reply.frames(case);
        single_result(case, &frames);
        match expect {
            Expect::Failure(step, status, action) => {
                let attributes = step_attributes(case, &frames, step, status);
                assert_eq!(
                    attributes["failures"],
                    json!([{ "message": format!("AccessDeniedException ({action})") }]),
                    "case {case:?}: the {step} step must report the refused {action:?}, got {:?}",
                    attributes["failures"]
                );
            }
            Expect::Served => {
                assert!(
                    !frames.iter().any(|frame| frame.name == TRACE_EVENT
                        && !frame.payload["attributes"]["failures"].is_null()),
                    "case {case:?}: nothing of this retrieval failed, got {:?}",
                    frames
                        .iter()
                        .filter(|frame| frame.name == TRACE_EVENT)
                        .map(|frame| frame.payload["attributes"].clone())
                        .collect::<Vec<Value>>()
                );
            }
        }
        let after = plane.session_events(&memory_id).await.len();
        let expected = if persists { before + 1 } else { before };
        assert_eq!(
            after, expected,
            "case {case:?}: expected {expected} event(s) in the session, got {after}"
        );
    }

    // The long-term leg is decided on its own action: the same caller that may read the
    // session may not search the records until its policy says so, and once it does the
    // memory is a planned action and a reported source of the retrieval.
    let denied_key = plane
        .emulator
        .assumed_role_key("memory-records-denied", Some(&allow(&[RETRIEVAL_ACTION])))
        .await;
    let case = "a long-term read the caller may not perform";
    let reply = plane
        .agentic(
            &denied_key,
            json!({
                "memoryConfiguration": {
                    "memoryId": memory_id,
                    "retrievalConfigs": [{ "namespace": namespace }],
                },
                "generateResponse": true,
            }),
        )
        .await;
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: the admitted retrieval answers 200, got {} {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    let frames = reply.frames(case);
    single_result(case, &frames);
    // The step the refused read belongs to is the retrieval itself, which reports it as the
    // read that did not happen — beside the retriever that read was asked of, because a step
    // names every source its plan asked it to read.
    let failed = step_attributes(case, &frames, RETRIEVAL_STEP, STEP_FAILED);
    assert_eq!(
        failed["failures"],
        json!([{ "message": format!("AccessDeniedException ({RETRIEVE_RECORDS_ACTION})") }]),
        "case {case:?}: the retrieval must report the refused read, got {:?}",
        failed["failures"]
    );
    assert!(
        failed["retrievalMetadata"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .any(|source| source["identifier"] == json!(memory_id)
                && source["retrievalType"] == json!(MEMORY_SOURCE)),
        "case {case:?}: the step carrying the refusal must name the retriever the read was \
         asked of, got {:?}",
        failed["retrievalMetadata"]
    );
    assert!(
        single_result(case, &frames)["results"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .all(|item| item["sourceRetriever"]["identifier"] != json!(memory_id)),
        "case {case:?}: a read the grant did not cover returns no record, got {:?}",
        single_result(case, &frames)["results"]
    );

    let granted_key = plane
        .emulator
        .assumed_role_key(
            "memory-records-granted",
            Some(&allow(&[RETRIEVAL_ACTION, RETRIEVE_RECORDS_ACTION])),
        )
        .await;
    let case = "a long-term read the caller may perform";
    let reply = plane
        .agentic(
            &granted_key,
            json!({
                "memoryConfiguration": {
                    "memoryId": memory_id,
                    "retrievalConfigs": [{ "namespace": namespace }],
                },
                "generateResponse": true,
            }),
        )
        .await;
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: expected 200, got {} {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    let frames = reply.frames(case);
    // The agent planned the memory read beside the knowledge base, and the step that ran it
    // reports the memory as one of its sources.
    let planning = step_attributes(case, &frames, PLANNING_STEP, STEP_SUCCEEDED);
    let planned: Vec<Value> = planning["actions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|action| action["memoryRetrieve"].is_object())
        .collect();
    assert_eq!(
        planned.len(),
        1,
        "case {case:?}: expected one planned memory read, got {:?}",
        planning["actions"]
    );
    assert_eq!(
        planned[0]["memoryRetrieve"]["memoryId"],
        json!(memory_id),
        "case {case:?}: the planned read must name the memory, got {:?}",
        planned[0]
    );
    assert_eq!(
        planned[0]["memoryRetrieve"]["namespace"],
        json!(namespace),
        "case {case:?}: the planned read must name the namespace the request supplied, got {:?}",
        planned[0]
    );
    let read = step_attributes(case, &frames, RETRIEVAL_STEP, STEP_SUCCEEDED);
    assert!(
        read["retrievalMetadata"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .any(|source| source["identifier"] == json!(memory_id)
                && source["retrievalType"] == json!(MEMORY_SOURCE)),
        "case {case:?}: the retrieval must report the memory as a source, got {:?}",
        read["retrievalMetadata"]
    );
    // The record the namespace holds is reported as an item of the retrieval, from the
    // memory it came from.
    let result = single_result(case, &frames);
    let items: Vec<Value> = result["results"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|item| item["sourceRetriever"]["identifier"] == json!(memory_id))
        .collect();
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: expected the one stored record as an item, got {:?}",
        result["results"]
    );
    assert_eq!(
        items[0]["content"]["text"],
        json!("the spring volunteer day is planned for April"),
        "case {case:?}: the item must carry the record's own content, got {:?}",
        items[0]
    );
    assert_eq!(
        items[0]["metadata"]["_memory_namespace"],
        json!(namespace),
        "case {case:?}: the item must name the namespace the request supplied, got {:?}",
        items[0]["metadata"]
    );
    assert_eq!(
        items[0]["metadata"]["_memory_record_count"],
        json!(1),
        "case {case:?}: the item must report how many records the read returned, got {:?}",
        items[0]["metadata"]
    );

    // RULE: the namespace a long-term configuration names is a PREFIX of the namespaces the
    // records are stored under ("the agent retrieves memory records in namespaces that start
    // with the provided prefix"), so a parent of the record's own namespace reads it and a
    // sibling reads nothing.
    //
    // (case, the namespace the configuration names, how many of the memory's records it
    // reads)
    let scopes: [(&str, &str, usize); 4] = [
        ("the record's own namespace", namespace, 1),
        ("the parent of it", "support/facts", 1),
        ("the root of the hierarchy", "support", 1),
        ("a sibling of it", "support/preferences", 0),
    ];
    for (case, scope, expected) in scopes {
        let reply = plane
            .agentic(
                &granted_key,
                json!({
                    "memoryConfiguration": {
                        "memoryId": memory_id,
                        "retrievalConfigs": [{ "namespace": scope }],
                    },
                    "generateResponse": true,
                }),
            )
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected 200, got {} {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let frames = reply.frames(case);
        let result = single_result(case, &frames);
        let read: Vec<Value> = result["results"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item["sourceRetriever"]["identifier"] == json!(memory_id))
            .collect();
        assert_eq!(
            read.len(),
            expected,
            "case {case:?} ({scope}): expected {expected} record(s), got {read:?}"
        );
    }
}

/// The sentence a `memoryId` the owning planes do not resolve is refused with: fixed text
/// around the identifier the request carried and the account the container was looked for in.
fn unresolved_memory_sentence(memory_id: &str) -> String {
    format!(
        "Memory resource {memory_id} not found in account {}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// RULE: a `memoryConfiguration.memoryId` the planes that own a memory do not resolve to a
/// container this account holds is a fault in that MEMBER — the member names "a resource
/// [that] must exist in your account", so the request is wrong whatever the retrieval would
/// have found — and is refused with the modelled `ValidationException` (400) naming the
/// identifier the request carried and the account it was looked for in, before the stream
/// opens, so no event travels ahead of the refusal.
///
/// The rows span what "does not resolve" generalises over — a container never created and one
/// whose deletion the account has accepted — crossed with what the configuration asks of it:
/// the session leg, the long-term leg and both together. An ACTIVE container is the control
/// row, and a container the control plane still reports CREATING keeps its own sentence, which
/// states the state the member requires rather than the account.
#[tokio::test]
async fn a_memory_id_the_owning_planes_do_not_resolve_is_refused_on_the_member() {
    let plane = Plane::new().await;

    let active = plane.active_memory("unresolved_active").await;
    plane.seed_session(&active, &SEEDED_TURNS).await;
    let deleted = plane.active_memory("unresolved_deleted").await;
    plane.delete_memory(&deleted).await;
    // A `memoryId` inside `AgentCoreMemoryId`'s pattern
    // (`^[a-zA-Z][a-zA-Z0-9\-_]{0,99}-[a-zA-Z0-9]{10}$`, source:
    // `smithy_query(query="shape",shape="AgenticRetrieveMemoryConfiguration")`) that no
    // container of this account was ever created for.
    let never = "neverCreatedMemory-0a1b2c3d4e".to_string();

    /// The legs a configuration can ask of the memory it names, each stated as the members
    /// beside `memoryId`: the refusal is about the member, so every leg earns the same one.
    fn legs() -> Vec<(&'static str, Value)> {
        vec![
            (
                "the session leg",
                json!({ "sessionBinding": { "actorId": ACTOR, "sessionId": SESSION } }),
            ),
            (
                "the long-term leg",
                json!({ "retrievalConfigs": [{ "namespace": "support/facts/actor-1" }] }),
            ),
            (
                "both legs",
                json!({
                    "sessionBinding": { "actorId": ACTOR, "sessionId": SESSION },
                    "retrievalConfigs": [{ "namespace": "support/facts/actor-1" }],
                    "persistenceMode": "NONE",
                }),
            ),
        ]
    }

    // (case, the memory the configuration names, whether the call is served)
    let memories: Vec<(&str, String, bool)> = vec![
        ("a container the account holds, reported ACTIVE", active, true),
        ("a container the account never created", never.clone(), false),
        (
            "a container whose deletion the account has accepted",
            deleted.clone(),
            false,
        ),
    ];

    for (memory_case, memory_id, served) in memories {
        for (leg_case, leg) in legs() {
            let case = format!("{memory_case}, asking for {leg_case}");
            let mut configuration = json!({ "memoryId": memory_id });
            for (member, value) in leg.as_object().expect("a JSON object") {
                configuration[member] = value.clone();
            }
            let reply = plane
                .agentic(
                    ACCOUNT_KEY,
                    json!({
                        "memoryConfiguration": configuration,
                        "generateResponse": true,
                    }),
                )
                .await;
            if served {
                assert_eq!(
                    reply.status,
                    200,
                    "case {case:?}: expected 200, got {} {:?}",
                    reply.status,
                    String::from_utf8_lossy(&reply.body)
                );
                let frames = reply.frames(&case);
                single_result(&case, &frames);
                continue;
            }
            assert_eq!(
                reply.status,
                400,
                "case {case:?}: expected 400, got {} {:?}",
                reply.status,
                String::from_utf8_lossy(&reply.body)
            );
            assert_eq!(
                reply.error_code(&case),
                "ValidationException",
                "case {case:?}: expected the modelled ValidationException, got {:?}",
                reply.message(&case)
            );
            assert_eq!(
                reply.message(&case),
                unresolved_memory_sentence(&memory_id),
                "case {case:?}: expected {:?}, got {:?}",
                unresolved_memory_sentence(&memory_id),
                reply.message(&case)
            );
            assert_ne!(
                reply.content_type, EVENT_STREAM,
                "case {case:?}: the refusal is taken before the stream opens, so it must not \
                 answer an event stream"
            );
        }
    }

    // A container the control plane has not finished creating IS held by the account, so it is
    // refused on the state the member requires rather than on the account: the two refusals
    // report different things and are not one sentence.
    let creating = plane.created_memory("unresolved_creating").await;
    {
        let state = service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::
            state::service_state(&*plane.emulator.engine)
            .expect("the AgentCore control plane store is on this engine");
        let mut store = state.lock();
        let record = store
            .memories
            .get_mut(&creating)
            .expect("the created memory is in the control plane's store");
        record.settles_at = std::time::SystemTime::now() + Duration::from_secs(3_600);
    }
    let case = "a container the control plane still reports CREATING";
    let reply = plane
        .agentic(
            ACCOUNT_KEY,
            json!({
                "memoryConfiguration": bound(&creating, json!({ "persistenceMode": "NONE" })),
                "generateResponse": true,
            }),
        )
        .await;
    assert_eq!(
        reply.status,
        400,
        "case {case:?}: expected 400, got {} {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(
        reply.message(case),
        format!(
            "The AgentCore Memory resource {creating} must exist in your account and be in the \
             ACTIVE state; it is in the CREATING state."
        ),
        "case {case:?}: expected the sentence naming the state it is really in, got {:?}",
        reply.message(case)
    );
}

/// One row of the verdict table below: the case, the AgentCore actions the caller is granted
/// beside this operation's own, the `memoryConfiguration` members beside `memoryId`, the step
/// that carries the memory's verdict, the status that step reports, the AgentCore action a
/// refusal of the step names (none where nothing was refused), and how many records the
/// retrieval reports from the memory.
type MemoryVerdictRow = (
    &'static str,
    Vec<&'static str>,
    Value,
    &'static str,
    &'static str,
    Option<String>,
    usize,
);

/// RULE: a trace step names among its sources every retriever its plan asked it to read, and
/// the verdict for one of those reads — what it returned, or the refusal that stopped it — is
/// reported on the step that names it, so a client reads the verdict for a retriever beside the
/// retriever itself.
///
/// The rows span what that generalises over: which leg the memory was asked for (the session's
/// history, the long-term records, both) and whether the caller's grant covers the AgentCore
/// action that read performs — so the one memory retriever is named by the step carrying its
/// verdict whether that verdict is a refusal, an empty read or a record.
#[tokio::test]
async fn the_step_reporting_a_memory_read_names_the_retriever_it_was_asked_of() {
    let plane = Plane::new().await;
    let memory_id = plane.active_memory("verdict_memory").await;
    plane.seed_session(&memory_id, &SEEDED_TURNS).await;
    let namespace = "prefs/actor-1";
    plane
        .seed_record(&memory_id, namespace, "the spring volunteer day is planned for April")
        .await;

    let session_leg = json!({ "actorId": ACTOR, "sessionId": SESSION });
    let long_term_leg = json!([{ "namespace": namespace }]);

    // (case, the actions granted beside this operation's own, the memoryConfiguration members
    // beside memoryId, the step that carries the memory's verdict, the status that step
    // reports, the failures it carries, how many records the retrieval reports from the memory)
    let rows: Vec<MemoryVerdictRow> = vec![
        (
            "a session binding, read by a caller the long-term action is withheld from",
            vec![RETRIEVAL_ACTION, LIST_EVENTS_ACTION, CREATE_EVENT_ACTION],
            json!({ "sessionBinding": session_leg.clone() }),
            SESSION_HISTORY_LOAD_STEP,
            STEP_SUCCEEDED,
            None,
            0,
        ),
        (
            "a long-term read the caller's grant does not cover",
            vec![RETRIEVAL_ACTION],
            json!({ "retrievalConfigs": long_term_leg.clone() }),
            RETRIEVAL_STEP,
            STEP_FAILED,
            Some(RETRIEVE_RECORDS_ACTION.to_string()),
            0,
        ),
        (
            "the same long-term read once that action is granted",
            vec![RETRIEVAL_ACTION, RETRIEVE_RECORDS_ACTION],
            json!({ "retrievalConfigs": long_term_leg.clone() }),
            RETRIEVAL_STEP,
            STEP_SUCCEEDED,
            None,
            1,
        ),
        (
            "both legs, with only the session read granted",
            vec![RETRIEVAL_ACTION, LIST_EVENTS_ACTION],
            json!({
                "sessionBinding": session_leg.clone(),
                "retrievalConfigs": long_term_leg.clone(),
                "persistenceMode": "NONE",
            }),
            RETRIEVAL_STEP,
            STEP_FAILED,
            Some(RETRIEVE_RECORDS_ACTION.to_string()),
            0,
        ),
        (
            "both legs, with the long-term read granted too",
            vec![
                RETRIEVAL_ACTION,
                LIST_EVENTS_ACTION,
                RETRIEVE_RECORDS_ACTION,
            ],
            json!({
                "sessionBinding": session_leg,
                "retrievalConfigs": long_term_leg,
                "persistenceMode": "NONE",
            }),
            RETRIEVAL_STEP,
            STEP_SUCCEEDED,
            None,
            1,
        ),
    ];

    for (index, (case, actions, members, step, status, denied, records)) in
        rows.into_iter().enumerate()
    {
        let key = plane
            .emulator
            .assumed_role_key(&format!("verdict-caller-{index}"), Some(&allow(&actions)))
            .await;
        let mut configuration = json!({ "memoryId": memory_id });
        for (member, value) in members.as_object().expect("a JSON object") {
            configuration[member] = value.clone();
        }
        let reply = plane
            .agentic(
                &key,
                json!({
                    "memoryConfiguration": configuration,
                    "generateResponse": true,
                }),
            )
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: a read the grant does not cover does not make the request wrong, so \
             the call is served; got {} {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let frames = reply.frames(case);
        let result = single_result(case, &frames);
        let attributes = step_attributes(case, &frames, step, status);
        assert!(
            attributes["retrievalMetadata"]
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .any(|source| source["identifier"] == json!(memory_id)
                    && source["retrievalType"] == json!(MEMORY_SOURCE)),
            "case {case:?}: the {step} step must name the memory retriever its verdict is \
             about, got {:?}",
            attributes["retrievalMetadata"]
        );
        let expected_failures = match &denied {
            Some(action) => json!([{ "message": format!("AccessDeniedException ({action})") }]),
            None => Value::Null,
        };
        assert_eq!(
            attributes["failures"], expected_failures,
            "case {case:?}: expected the {step} step to carry {expected_failures:?}, got {:?}",
            attributes["failures"]
        );
        let read: Vec<Value> = result["results"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item["sourceRetriever"]["identifier"] == json!(memory_id))
            .collect();
        assert_eq!(
            read.len(),
            records,
            "case {case:?}: expected {records} record(s) read from the memory, got {read:?}"
        );
    }
}
