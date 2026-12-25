// SPDX-License-Identifier: CC0-1.0

//! `DismissUserContact`: clearing one contact from an agent's Contact Control Panel, driven
//! over HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! RULE: a dismiss addresses a contact of an instance and an agent of that same instance, and
//! clears that contact from THAT agent's panel whatever the contact is doing: the dismissal is
//! recorded against the agent, so another agent's panel is untouched by it and a repeat of the
//! call leaves the panel as the first dismissal left it, while the contact itself is not
//! changed at all (a dismiss ends nothing). A request that resolves no instance, no agent or
//! no contact clears nothing and is refused as the resource it addressed and could not find —
//! an agent this instance does not hold in the sentence that names the agent, and the rest in
//! the one sentence this service states for a resource it does not hold. Never a 501, which is
//! not a response AWS emits for a published operation.
//!
//! The tables span what the rule generalises over: which kind of start recorded the contact
//! (a chat and a task), what state the contact is in when it is cleared (still live, ended by
//! a call that named a disconnect code, ended by one that named none, and a chat whose own
//! window the clock closed), which agent of the instance the panel belongs to, and each reason
//! a request resolves nothing (an absent agent, an agent in a form no minted identifier takes,
//! another instance's agent, an absent contact, another instance's contact, an absent
//! instance, and each member omitted or past its own modelled `@length` bound).

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state as connect_state;

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// The sentence Connect states for a user account the agent-addressed call could not resolve,
/// written out here rather than read off the implementation so the suite pins the text itself.
const USER_NOT_FOUND: &str = "User not found";

/// The modelled `@length` maxima of the two members this operation bounds
/// (`smithy_query(query="operation",operation="DismissUserContact")` -> `ContactId` len 1..256,
/// `InstanceId` len 1..100): the bounds a row sits past.
const CONTACT_ID_MAX_LENGTH: usize = 256;
/// See [`CONTACT_ID_MAX_LENGTH`].
const INSTANCE_ID_MAX_LENGTH: usize = 100;

/// A password of the form the model's `Password` documents — at least one lowercase letter, one
/// uppercase letter and one digit, 8 to 64 characters
/// (`smithy_query(query="operation",operation="CreateUser")` -> `Password` pattern).
const PASSWORD: &str = "Passw0rdExample";

/// `DismissUserContact`: `POST /users/{InstanceId}/{UserId}/contact`.
async fn dismiss(connect: &Connect, instance_id: &str, user_id: &str, body: Value) -> Answer {
    connect
        .send_answer(
            "POST",
            &format!("/users/{instance_id}/{user_id}/contact"),
            Some(body),
        )
        .await
}

/// `DescribeContact`: `GET /contacts/{InstanceId}/{ContactId}`, asserting the read itself
/// succeeded and handing back the `Contact` it reports — the contact a dismiss must leave
/// exactly as it found it.
async fn contact_read(connect: &Connect, case: &str, instance_id: &str, contact_id: &str) -> Value {
    let answer = connect
        .send_answer("GET", &format!("/contacts/{instance_id}/{contact_id}"), None)
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: DescribeContact expected HTTP 200, got {} {} {}",
        answer.status, answer.error_code, answer.body
    );
    answer.body["Contact"].clone()
}

/// The instant the agent `user_id` of `instance_id` cleared `contact_id` from their panel, read
/// out of the same shared engine the handlers write — `None` when that panel never showed it
/// cleared, which is what a dismiss has to change.
fn dismissed_at(
    connect: &Connect,
    instance_id: &str,
    user_id: &str,
    contact_id: &str,
) -> Option<SystemTime> {
    let store = connect_state::service_state(connect.engine())
        .expect("the shared in-memory engine carries this service's store");
    let state = store.lock();
    state
        .instances
        .get(instance_id)?
        .users
        .get(user_id)?
        .dismissed_contact_at(contact_id)
}

/// A live instance and one of its sample flows: `(InstanceId, the inbound flow's id)`.
async fn live_instance(connect: &Connect, alias: &str) -> (String, String) {
    let (instance_id, _) = connect.create_instance(connect_managed(alias)).await;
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
    let flow_id = flows.body["ContactFlowSummaryList"][0]["Id"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "setup: the instance has a CONTACT_FLOW flow, got {}",
                flows.body
            )
        })
        .to_string();
    (instance_id, flow_id)
}

/// One user account of `instance_id`, created through the surface that owns it — its routing
/// profile and its security profile minted the same way — handing back the identifier
/// `CreateUser` minted.
async fn an_agent(connect: &Connect, instance_id: &str, username: &str) -> String {
    let (outbound_queue_id, _) = connect.born_queue(instance_id).await;
    let routing = connect
        .send_answer(
            "PUT",
            &format!("/routing-profiles/{instance_id}"),
            Some(json!({
                "Name": format!("{username} profile"),
                "Description": "The profile this agent takes contacts under",
                "DefaultOutboundQueueId": outbound_queue_id,
                "MediaConcurrencies": [{ "Channel": "CHAT", "Concurrency": 1 }],
            })),
        )
        .await;
    assert_eq!(
        routing.status, 200,
        "setup: CreateRoutingProfile got {} {}",
        routing.status, routing.body
    );
    let security = connect
        .send_answer(
            "PUT",
            &format!("/security-profiles/{instance_id}"),
            Some(json!({ "SecurityProfileName": format!("{username}-profile") })),
        )
        .await;
    assert_eq!(
        security.status, 200,
        "setup: CreateSecurityProfile got {} {}",
        security.status, security.body
    );
    let created = connect
        .send_answer(
            "PUT",
            &format!("/users/{instance_id}"),
            Some(json!({
                "Username": username,
                "Password": PASSWORD,
                "RoutingProfileId": routing.body["RoutingProfileId"],
                "SecurityProfileIds": [security.body["SecurityProfileId"]],
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateUser {username} got {} {}",
        created.status, created.body
    );
    created.body["UserId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateUser answers a UserId, got {}", created.body))
        .to_string()
}

/// `StartChatContact`: `PUT /contact/chat`, handing back the contact it started.
async fn a_chat_contact(connect: &Connect, instance_id: &str, flow_id: &str) -> String {
    let started = connect
        .send_answer(
            "PUT",
            "/contact/chat",
            Some(json!({
                "InstanceId": instance_id,
                "ContactFlowId": flow_id,
                "ParticipantDetails": { "DisplayName": "Customer Pat" },
            })),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "setup: StartChatContact got {} {}",
        started.status, started.body
    );
    started.body["ContactId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "setup: StartChatContact answers a ContactId, got {}",
                started.body
            )
        })
        .to_string()
}

/// `StartTaskContact`: `PUT /contact/task`, handing back the contact it started.
async fn a_task_contact(connect: &Connect, instance_id: &str, flow_id: &str, name: &str) -> String {
    let started = connect
        .send_answer(
            "PUT",
            "/contact/task",
            Some(json!({
                "InstanceId": instance_id,
                "ContactFlowId": flow_id,
                "Name": name,
            })),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "setup: StartTaskContact got {} {}",
        started.status, started.body
    );
    started.body["ContactId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "setup: StartTaskContact answers a ContactId, got {}",
                started.body
            )
        })
        .to_string()
}

/// `StopContact`: `POST /contact/stop`, asserting the end itself was served.
async fn stop_contact(connect: &Connect, case: &str, instance_id: &str, body: Value) {
    let mut request = json!({ "InstanceId": instance_id });
    for (member, value) in body.as_object().expect("the row's stop members") {
        request[member.as_str()] = value.clone();
    }
    let stopped = connect
        .send_answer("POST", "/contact/stop", Some(request))
        .await;
    assert_eq!(
        stopped.status, 200,
        "case {case:?}: setup StopContact got {} {} {}",
        stopped.status, stopped.error_code, stopped.body
    );
}

/// How a row's contact was recorded, and what state it is in when the dismiss reaches it.
enum Recorded {
    /// A chat nothing has ended: still live when it is cleared from the panel.
    LiveChat,
    /// A task nothing has ended.
    LiveTask,
    /// A chat a call ended, carrying the `DisconnectReason$Code` named here.
    ChatEndedByCall(Option<&'static str>),
    /// A chat whose own window the clock closed, which ends it with no call at all.
    ChatWindowClosed,
    /// A task a call ended, carrying the code named here.
    TaskEndedByCall(Option<&'static str>),
}

/// Record a contact of `instance_id` in the state `recorded` describes, handing back its id.
async fn contact_in_state(
    connect: &Connect,
    case: &str,
    instance_id: &str,
    flow_id: &str,
    recorded: &Recorded,
) -> String {
    match recorded {
        Recorded::LiveChat => a_chat_contact(connect, instance_id, flow_id).await,
        Recorded::LiveTask => a_task_contact(connect, instance_id, flow_id, case).await,
        Recorded::ChatEndedByCall(code) => {
            let contact_id = a_chat_contact(connect, instance_id, flow_id).await;
            end_contact(connect, case, instance_id, &contact_id, *code).await;
            contact_id
        }
        Recorded::TaskEndedByCall(code) => {
            let contact_id = a_task_contact(connect, instance_id, flow_id, case).await;
            end_contact(connect, case, instance_id, &contact_id, *code).await;
            contact_id
        }
        Recorded::ChatWindowClosed => {
            let contact_id = a_chat_contact(connect, instance_id, flow_id).await;
            // The chat's own window is moved into the past, which is a close the clock owes it
            // whether or not anybody calls: no request can choose a window this short, so the
            // row is seeded rather than waited for.
            let store = connect_state::service_state(connect.engine())
                .expect("the shared in-memory engine carries this service's store");
            let mut state = store.lock();
            let chat = state
                .instances
                .get_mut(instance_id)
                .expect("the created instance")
                .chat_contacts
                .get_mut(&contact_id)
                .expect("the started chat");
            chat.ends_at = SystemTime::now() - Duration::from_secs(60 * 60);
            contact_id
        }
    }
}

/// `StopContact` of `contact_id`, carrying `code` as its `DisconnectReason$Code` where the row
/// names one.
async fn end_contact(
    connect: &Connect,
    case: &str,
    instance_id: &str,
    contact_id: &str,
    code: Option<&str>,
) {
    let mut body = json!({ "ContactId": contact_id });
    if let Some(code) = code {
        body["DisconnectReason"] = json!({ "Code": code });
    }
    stop_contact(connect, case, instance_id, body).await;
}

/// RULE: a dismiss clears the contact it names from the panel of the agent it names, whatever
/// the contact is doing — recorded against that agent, so another agent's panel is untouched,
/// a repeat of the call leaves the panel as the first dismissal left it, and the contact itself
/// is not changed at all.
///
/// The rows differ in which kind of start recorded the contact and what state it is in, which
/// is what the rule generalises over.
#[tokio::test]
async fn a_dismiss_clears_the_contact_from_the_agents_panel() {
    let connect = Connect::new();
    let (instance_id, flow_id) = live_instance(&connect, "contact-dismissals").await;
    let agent = an_agent(&connect, &instance_id, "agent-pat").await;
    let other_agent = an_agent(&connect, &instance_id, "agent-sam").await;

    let rows: Vec<(&str, Recorded)> = vec![
        ("a chat nothing has ended", Recorded::LiveChat),
        ("a task nothing has ended", Recorded::LiveTask),
        (
            "a chat a call ended naming a disconnect code",
            Recorded::ChatEndedByCall(Some("CUSTOMER_DISCONNECT")),
        ),
        (
            "a chat a call ended naming no code at all",
            Recorded::ChatEndedByCall(None),
        ),
        (
            "a chat whose own window the clock closed",
            Recorded::ChatWindowClosed,
        ),
        (
            "a task a call ended naming a disconnect code",
            Recorded::TaskEndedByCall(Some("AGENT_DISCONNECT")),
        ),
        (
            "a task a call ended naming no code at all",
            Recorded::TaskEndedByCall(None),
        ),
    ];

    for (case, recorded) in &rows {
        let contact_id = contact_in_state(&connect, case, &instance_id, &flow_id, recorded).await;
        let before = contact_read(&connect, case, &instance_id, &contact_id).await;
        assert_eq!(
            dismissed_at(&connect, &instance_id, &agent, &contact_id),
            None,
            "case {case:?}: the panel has not cleared this contact before the dismiss"
        );

        let answer = dismiss(
            &connect,
            &instance_id,
            &agent,
            json!({ "ContactId": contact_id }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} {} {}",
            answer.status, answer.error_code, answer.body
        );

        let cleared = dismissed_at(&connect, &instance_id, &agent, &contact_id);
        assert!(
            cleared.is_some(),
            "case {case:?}: expected the contact cleared from this agent's panel, got {cleared:?}"
        );
        // The dismissal is the AGENT's: the other agent of the same instance has cleared
        // nothing.
        assert_eq!(
            dismissed_at(&connect, &instance_id, &other_agent, &contact_id),
            None,
            "case {case:?}: another agent's panel is untouched by this dismissal, got {:?}",
            dismissed_at(&connect, &instance_id, &other_agent, &contact_id)
        );
        // A dismiss ends nothing: the contact reads back exactly as it did before.
        let after = contact_read(&connect, case, &instance_id, &contact_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a dismiss leaves the contact as it found it; got {after} against \
             {before}"
        );

        // Repeating the dismiss is served and leaves the panel as the first one left it: the
        // panel no longer shows the contact, so there is nothing further to clear.
        let again = dismiss(
            &connect,
            &instance_id,
            &agent,
            json!({ "ContactId": contact_id }),
        )
        .await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: expected a repeated dismiss to be served, got {} {} {}",
            again.status, again.error_code, again.body
        );
        assert_eq!(
            dismissed_at(&connect, &instance_id, &agent, &contact_id),
            cleared,
            "case {case:?}: a repeated dismiss keeps the instant the first one cleared it at"
        );
    }
}

/// RULE (the refusal half): a request that resolves no instance, no agent or no contact clears
/// nothing. An agent this instance does not hold is named as the kind of resource that is
/// missing (`ResourceNotFoundException`, HTTP 404, `User not found`), the instance and the
/// contact state the one sentence this service states for a resource it does not hold, and a
/// member the request did not carry, or carried outside the bound its own model declares, is
/// refused by the boundary validator before the handler runs.
///
/// The rows differ in WHY the request resolves nothing, and every one of them leaves the panel
/// of the agent beside them showing the ended contact it was never asked about.
#[tokio::test]
async fn a_dismiss_that_resolves_nothing_clears_nothing() {
    let connect = Connect::new();
    let (instance_id, flow_id) = live_instance(&connect, "contact-dismiss-refusals").await;
    let (other_instance, other_flow) =
        live_instance(&connect, "contact-dismiss-refusals-other").await;
    let agent = an_agent(&connect, &instance_id, "agent-here").await;
    let other_agent = an_agent(&connect, &other_instance, "agent-elsewhere").await;

    let ended = contact_in_state(
        &connect,
        "the ended contact",
        &instance_id,
        &flow_id,
        &Recorded::ChatEndedByCall(Some("CUSTOMER_DISCONNECT")),
    )
    .await;
    let other_contact = contact_in_state(
        &connect,
        "another instance's ended contact",
        &other_instance,
        &other_flow,
        &Recorded::ChatEndedByCall(None),
    )
    .await;

    // (case, the instance label, the agent label, the body, expected status, expected error
    // code, the sentence it carries — empty where the refusal is the boundary validator's
    // envelope, whose text names the member path rather than a resource).
    let rows: Vec<(&str, String, String, Value, u16, &str, &str)> = vec![
        (
            "an agent this instance does not hold",
            instance_id.clone(),
            ABSENT_ID.to_string(),
            json!({ "ContactId": ended }),
            404,
            "ResourceNotFoundException",
            USER_NOT_FOUND,
        ),
        (
            "an agent in a form no minted identifier takes",
            instance_id.clone(),
            "not-an-agent".to_string(),
            json!({ "ContactId": ended }),
            404,
            "ResourceNotFoundException",
            USER_NOT_FOUND,
        ),
        (
            "another instance's agent",
            instance_id.clone(),
            other_agent.clone(),
            json!({ "ContactId": ended }),
            404,
            "ResourceNotFoundException",
            USER_NOT_FOUND,
        ),
        (
            "a contact this instance does not hold",
            instance_id.clone(),
            agent.clone(),
            json!({ "ContactId": ABSENT_ID }),
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "neither an agent nor a contact this instance holds",
            instance_id.clone(),
            ABSENT_ID.to_string(),
            json!({ "ContactId": ABSENT_ID }),
            404,
            "ResourceNotFoundException",
            // The agent is the resource the panel belongs to, so it is the one named when
            // neither resolves.
            USER_NOT_FOUND,
        ),
        (
            "another instance's contact",
            instance_id.clone(),
            agent.clone(),
            json!({ "ContactId": other_contact }),
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "an instance this account does not hold",
            ABSENT_ID.to_string(),
            agent.clone(),
            json!({ "ContactId": ended }),
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "an instance in a form no minted identifier takes",
            "not-an-instance".to_string(),
            agent.clone(),
            json!({ "ContactId": ended }),
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "no contact at all",
            instance_id.clone(),
            agent.clone(),
            json!({}),
            400,
            "ValidationException",
            "",
        ),
        (
            "a contact carrying nothing",
            instance_id.clone(),
            agent.clone(),
            json!({ "ContactId": "" }),
            400,
            "ValidationException",
            "",
        ),
        (
            "a contact past the bound its member admits",
            instance_id.clone(),
            agent.clone(),
            json!({ "ContactId": "k".repeat(CONTACT_ID_MAX_LENGTH + 1) }),
            400,
            "ValidationException",
            "",
        ),
        (
            "an instance past the bound its label admits",
            "k".repeat(INSTANCE_ID_MAX_LENGTH + 1),
            agent.clone(),
            json!({ "ContactId": ended }),
            400,
            "ValidationException",
            "",
        ),
    ];

    for (case, instance_label, agent_label, body, status, error_code, sentence) in rows {
        let answer = dismiss(&connect, &instance_label, &agent_label, body.clone()).await;
        assert_eq!(
            answer.status, status,
            "case {case:?} ({body}): expected HTTP {status}, got {} {}",
            answer.status, answer.body
        );
        assert!(
            answer.error_code.starts_with(error_code),
            "case {case:?}: expected {error_code:?}, got {:?} {}",
            answer.error_code,
            answer.body
        );
        if !sentence.is_empty() {
            assert_eq!(
                sentence_of(&answer),
                sentence,
                "case {case:?}: expected {sentence:?}, got {}",
                answer.body
            );
        }
        // A refused dismiss clears nothing: neither agent's panel has cleared the contact.
        assert_eq!(
            dismissed_at(&connect, &instance_id, &agent, &ended),
            None,
            "case {case:?}: a refused dismiss clears nothing from the addressed agent's panel"
        );
        assert_eq!(
            dismissed_at(&connect, &other_instance, &other_agent, &ended),
            None,
            "case {case:?}: and nothing from another instance's agent's panel"
        );
    }

    // The resolvable request is served: what the rows above were refused for is each one's own
    // broken rule, not the shape of the request.
    let served = dismiss(
        &connect,
        &instance_id,
        &agent,
        json!({ "ContactId": ended }),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "the resolvable request is served, got {} {} {}",
        served.status, served.error_code, served.body
    );
    assert!(
        dismissed_at(&connect, &instance_id, &agent, &ended).is_some(),
        "and clears the contact from the agent's panel"
    );
}

/// The `Message` a refusal carries, or the whole body when it carries none.
fn sentence_of(answer: &Answer) -> String {
    answer
        .body
        .get("Message")
        .or_else(|| answer.body.get("message"))
        .and_then(Value::as_str)
        .map_or_else(|| answer.body.to_string(), str::to_string)
}
