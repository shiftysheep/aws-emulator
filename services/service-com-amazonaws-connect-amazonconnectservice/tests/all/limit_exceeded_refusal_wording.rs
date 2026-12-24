// SPDX-License-Identifier: CC0-1.0

//! Which sentence a Connect `LimitExceededException` carries, driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! RULE: a Connect `LimitExceededException` (HTTP 429) states ONE fixed sentence, whichever limit
//! of this service the request broke — it names neither the bound, nor the resource the bound is
//! about, nor anything the request carried — and that sentence is the one the service states on
//! the wire, never the error shape's own documentation
//! (`smithy_query(query="shape",shape="LimitExceededException")` -> doc "The allowed limit for the
//! resource has been exceeded.", whose `Message` member is documented only as "The message about
//! the limit.").
//!
//! The rows span the limit classes this service refuses for: the endpoints ONE CONTACT streams to,
//! the concurrent chats of ONE INSTANCE, and the creates bounded by what a collection of an
//! instance keeps (three different collections, reached by three different operations). Every row
//! is a real refusal of a real operation, so what is pinned is the reply a caller sees.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state;

use super::harness::{connect_managed, Connect};

/// The sentence every `LimitExceededException` of this service carries, written out here rather
/// than read off the implementation so the suite pins the text itself.
const LIMIT_EXCEEDED: &str = "The API has throttled due to throttling limit exceeded";

/// The error shape's own DOCUMENTATION — API-reference prose about the class, which no reply
/// states. Written out so a row that regressed to it says so by name.
const SHAPE_DOCUMENTATION: &str = "The allowed limit for the resource has been exceeded.";

/// One refusal a row drove: what it was, the reply it got, and the values the request carried
/// that the sentence must not quote back.
struct Refused {
    case: &'static str,
    status: u16,
    error_code: String,
    message: String,
    body: String,
    quoted: Vec<String>,
}

/// Hold every row to the rule: the status and the code of the class, and the one fixed sentence.
fn assert_one_fixed_sentence(refused: &Refused) {
    let Refused {
        case,
        status,
        error_code,
        message,
        body,
        quoted,
    } = refused;
    assert_eq!(
        *status, 429,
        "case {case:?}: expected HTTP 429, got {status} {body}"
    );
    assert_eq!(
        error_code, "LimitExceededException",
        "case {case:?}: expected error code LimitExceededException, got {error_code:?} {body}"
    );
    assert_ne!(
        message, SHAPE_DOCUMENTATION,
        "case {case:?}: the reply states the wire sentence, not the shape's documentation"
    );
    assert_eq!(
        message, LIMIT_EXCEEDED,
        "case {case:?}: expected message {LIMIT_EXCEEDED:?}, got {message:?}"
    );
    // The sentence has no variable part, so nothing the request carried and no bound is quoted
    // back.
    for value in quoted {
        assert!(
            !body.contains(value.as_str()),
            "case {case:?}: this refusal quotes nothing the request carried, got {value:?} in {body}"
        );
    }
}

/// Fill `map` with clones of a record it already holds until it is `quota` records large — the
/// bound is what is under test, not the thousand creates that would reach it, so the records that
/// fill it go straight into the SHARED store the handlers read.
fn fill_to_quota<V: Clone>(map: &mut BTreeMap<String, V>, quota: usize) {
    let seed = map
        .values()
        .next()
        .cloned()
        .expect("the collection holds a record to fill it with");
    let mut serial = 0_usize;
    while map.len() < quota {
        map.insert(format!("ffffffff-0000-4000-8000-{serial:012}"), seed.clone());
        serial += 1;
    }
    assert_eq!(map.len(), quota, "the collection is filled to its bound");
}

/// The identifier of the first `CONTACT_FLOW` of `instance_id` — the flow a chat is started
/// through.
async fn first_contact_flow(connect: &Connect, instance_id: &str) -> String {
    let flows = connect
        .send_answer(
            "GET",
            &format!("/contact-flows-summary/{instance_id}?contactFlowTypes=CONTACT_FLOW"),
            None,
        )
        .await;
    assert_eq!(
        flows.status, 200,
        "setup: ListContactFlows got {} {}",
        flows.status, flows.body
    );
    flows.body["ContactFlowSummaryList"][0]["Id"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "setup: the instance holds a CONTACT_FLOW flow, got {}",
                flows.body
            )
        })
        .to_string()
}

/// One chat of `instance_id`, started through `flow_id`.
async fn start_chat(connect: &Connect, instance_id: &str, flow_id: &str) -> super::harness::Answer {
    connect
        .send_answer(
            "PUT",
            "/contact/chat",
            Some(json!({
                "InstanceId": instance_id,
                "ContactFlowId": flow_id,
                "ParticipantDetails": { "DisplayName": "Customer Pat" },
            })),
        )
        .await
}

/// The `Message` member of an answered error — the member name the model gives it.
fn message_of(body: &Value) -> String {
    body["Message"].as_str().unwrap_or_default().to_string()
}

/// The refusal a THIRD streaming endpoint on one chat gets: a contact streams to as many endpoints
/// as it may hold (`state::STREAMING_ENDPOINTS_PER_CONTACT_QUOTA`) and no more.
async fn a_streaming_endpoint_past_the_contact_bound() -> Refused {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("limit-streams")).await;
    let flow_id = first_contact_flow(&connect, &instance_id).await;
    let started = start_chat(&connect, &instance_id, &flow_id).await;
    assert_eq!(
        started.status, 200,
        "setup: StartChatContact got {} {}",
        started.status, started.body
    );
    let contact_id = started.body["ContactId"]
        .as_str()
        .expect("setup: StartChatContact answers a ContactId")
        .to_string();

    let endpoint = |index: usize| {
        format!(
            "arn:aws:sns:us-east-1:{}:chat-stream-{index}",
            engine::emulator_account_id()
        )
    };
    let start_streaming = |index: usize| {
        let body = json!({
            "InstanceId": instance_id,
            "ContactId": contact_id,
            "ChatStreamingConfiguration": { "StreamingEndpointArn": endpoint(index) },
            "ClientToken": format!("limit-token-{index}"),
        });
        connect.send_answer("POST", "/contact/start-streaming", Some(body))
    };
    for index in 0..state::STREAMING_ENDPOINTS_PER_CONTACT_QUOTA {
        let armed = start_streaming(index).await;
        assert_eq!(
            armed.status, 200,
            "setup: StartContactStreaming {index} got {} {}",
            armed.status, armed.body
        );
    }
    let answer = start_streaming(state::STREAMING_ENDPOINTS_PER_CONTACT_QUOTA).await;
    Refused {
        case: "StartContactStreaming, one endpoint past what a contact streams to",
        status: answer.status,
        error_code: answer.error_code.clone(),
        message: message_of(&answer.body),
        body: answer.body.to_string(),
        quoted: vec![
            instance_id,
            contact_id,
            endpoint(state::STREAMING_ENDPOINTS_PER_CONTACT_QUOTA),
            state::STREAMING_ENDPOINTS_PER_CONTACT_QUOTA.to_string(),
        ],
    }
}

/// The refusal another chat gets once an instance holds as many running chats as it keeps
/// (`state::CHAT_CONTACTS_PER_INSTANCE_QUOTA`).
async fn a_chat_past_the_instance_bound() -> Refused {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("limit-chats")).await;
    let flow_id = first_contact_flow(&connect, &instance_id).await;
    let started = start_chat(&connect, &instance_id, &flow_id).await;
    assert_eq!(
        started.status, 200,
        "setup: StartChatContact got {} {}",
        started.status, started.body
    );
    {
        let held = state::service_state(connect.engine()).expect("the Amazon Connect store");
        let mut store = held.lock();
        let instance = store
            .instances
            .get_mut(&instance_id)
            .expect("the created instance");
        fill_to_quota(
            &mut instance.chat_contacts,
            state::CHAT_CONTACTS_PER_INSTANCE_QUOTA,
        );
    }

    let answer = start_chat(&connect, &instance_id, &flow_id).await;
    Refused {
        case: "StartChatContact, one chat past what an instance runs at once",
        status: answer.status,
        error_code: answer.error_code.clone(),
        message: message_of(&answer.body),
        body: answer.body.to_string(),
        quoted: vec![
            instance_id,
            flow_id,
            state::CHAT_CONTACTS_PER_INSTANCE_QUOTA.to_string(),
        ],
    }
}

/// Which collection of an instance a create row fills, and how it addresses the create that is
/// then one past that bound.
struct CollectionRow {
    case: &'static str,
    alias: &'static str,
    /// `PUT <uri_prefix>/{InstanceId}` — the `http` binding of that create
    /// (`smithy_query(query="operation",operation="<Name>")`).
    uri_prefix: &'static str,
    body: fn() -> Value,
    /// Fill the collection the create is bounded by, and report the bound it was filled to.
    fill: fn(&mut state::InstanceRecord) -> usize,
}

/// The refusal a create gets once the collection it writes into holds as many records as it keeps.
async fn a_create_past_a_collection_bound(row: &CollectionRow) -> Refused {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed(row.alias)).await;
    let bound = {
        let held = state::service_state(connect.engine()).expect("the Amazon Connect store");
        let mut store = held.lock();
        let instance = store
            .instances
            .get_mut(&instance_id)
            .expect("the created instance");
        (row.fill)(instance)
    };

    let body = (row.body)();
    let answer = connect
        .send_answer(
            "PUT",
            &format!("{}/{instance_id}", row.uri_prefix),
            Some(body.clone()),
        )
        .await;
    Refused {
        case: row.case,
        status: answer.status,
        error_code: answer.error_code.clone(),
        message: message_of(&answer.body),
        body: answer.body.to_string(),
        quoted: vec![
            instance_id,
            bound.to_string(),
            body["Name"].as_str().unwrap_or_default().to_string(),
        ],
    }
}

/// RULE: every limit this service refuses for states the SAME fixed sentence — the endpoints one
/// contact streams to, the chats one instance runs at once, and three collections of an instance
/// reached by three different creates.
#[tokio::test]
async fn every_limit_refusal_states_one_fixed_sentence() {
    let rows: [CollectionRow; 3] = [
        CollectionRow {
            case: "CreateQueue, one queue past what an instance keeps",
            alias: "limit-queues",
            uri_prefix: "/queues",
            body: || {
                json!({
                    "Name": "one-too-many-queue",
                    "HoursOfOperationId": "11111111-2222-3333-4444-555555555555",
                })
            },
            fill: |instance| {
                fill_to_quota(&mut instance.queues, state::QUEUES_PER_INSTANCE_QUOTA);
                state::QUEUES_PER_INSTANCE_QUOTA
            },
        },
        CollectionRow {
            case: "CreateContactFlow, one flow past what an instance keeps",
            alias: "limit-flows",
            uri_prefix: "/contact-flows",
            body: || {
                json!({
                    "Name": "one-too-many-flow",
                    "Type": "CONTACT_FLOW",
                    "Content": super::harness::FLOW_CONTENT,
                })
            },
            fill: |instance| {
                fill_to_quota(
                    &mut instance.contact_flows,
                    state::CONTACT_FLOWS_PER_INSTANCE_QUOTA,
                );
                state::CONTACT_FLOWS_PER_INSTANCE_QUOTA
            },
        },
        CollectionRow {
            case: "CreateHoursOfOperation, one schedule past what an instance keeps",
            alias: "limit-hours",
            uri_prefix: "/hours-of-operations",
            body: || {
                json!({
                    "Name": "one-too-many-schedule",
                    "TimeZone": "UTC",
                    "Config": [{
                        "Day": "MONDAY",
                        "StartTime": { "Hours": 8, "Minutes": 0 },
                        "EndTime": { "Hours": 17, "Minutes": 0 },
                    }],
                })
            },
            fill: |instance| {
                fill_to_quota(
                    &mut instance.hours_of_operations,
                    state::HOURS_OF_OPERATIONS_PER_INSTANCE_QUOTA,
                );
                state::HOURS_OF_OPERATIONS_PER_INSTANCE_QUOTA
            },
        },
    ];

    let mut refusals = vec![
        a_streaming_endpoint_past_the_contact_bound().await,
        a_chat_past_the_instance_bound().await,
    ];
    for row in &rows {
        refusals.push(a_create_past_a_collection_bound(row).await);
    }

    for refused in &refusals {
        assert_one_fixed_sentence(refused);
    }
}

/// RULE (the other side of the same rule): a request that breaks NO limit is served — the sentence
/// above belongs to the requests that are one past a bound, and the operations themselves still
/// work.
#[tokio::test]
async fn a_request_inside_every_bound_is_served() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("limit-served")).await;
    let flow_id = first_contact_flow(&connect, &instance_id).await;

    let started = start_chat(&connect, &instance_id, &flow_id).await;
    assert_eq!(
        started.status, 200,
        "a chat inside the instance's bound is served, got {} {}",
        started.status, started.body
    );
    let contact_id = started.body["ContactId"]
        .as_str()
        .expect("StartChatContact answers a ContactId")
        .to_string();

    let armed = connect
        .send_answer(
            "POST",
            "/contact/start-streaming",
            Some(json!({
                "InstanceId": instance_id,
                "ContactId": contact_id,
                "ChatStreamingConfiguration": {
                    "StreamingEndpointArn": format!(
                        "arn:aws:sns:us-east-1:{}:chat-transcripts",
                        engine::emulator_account_id()
                    ),
                },
                "ClientToken": "served-token",
            })),
        )
        .await;
    assert_eq!(
        armed.status, 200,
        "a first streaming endpoint is served, got {} {}",
        armed.status, armed.body
    );

    let created = connect
        .send_answer(
            "PUT",
            &format!("/queues/{instance_id}"),
            Some(json!({
                "Name": "inside-the-bound",
                "HoursOfOperationId": "11111111-2222-3333-4444-555555555555",
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "a queue inside the instance's bound is created, got {} {}",
        created.status, created.body
    );
}
