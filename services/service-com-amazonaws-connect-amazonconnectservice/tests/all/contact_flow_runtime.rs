// SPDX-License-Identifier: CC0-1.0

//! The flow a started contact is RUN through, and the content Amazon Connect refuses to store
//! as a flow at all.
//!
//! Three rules, one table each.
//!
//! 1. **A start that names the flow to run runs that contact through it**: "Initiates a flow to
//!    start a new task contact" (`StartTaskContact`) — so each action of the saved content
//!    executes against the contact, the contact follows the transition each action hands it on
//!    through, and an `UpdateContactAttributes` action writes its attributes onto the contact,
//!    which `GetContactAttributes` then reports. The rows differ along what the rule
//!    generalises over: how many attribute actions the flow chains, whether a parameter is a
//!    literal or a reference into the contact's own attributes, whether the action sets a new
//!    entry or removes one, where the walk ends, and which start recorded the contact.
//! 2. **`GetContactAttributesResponse` always carries its `Attributes` map**: the member is
//!    the whole of that operation's output, so a contact that has no attributes yet is
//!    answered with an empty map rather than with a body carrying no member — a client reading
//!    the documented member gets "no attributes yet" instead of nothing at all.
//! 3. **A published content whose action does not carry a property its own TYPE requires is
//!    refused, and nothing is stored**: `CreateContactFlow` models
//!    `InvalidContactFlowException` (400), whose `problems` name the missing property by its
//!    own path inside the submitted document under Connect's fixed missing-property sentence.
//!    The rows differ along which required property is left out, how deep the absence is,
//!    which action of the document carries it, and whether the write publishes at all —
//!    "[t]he PUBLISHED status will initiate validation on the content. the SAVED status does
//!    not initiate validation of the content".
//!
//! The Customer Profiles blocks of a flow need a second service to answer them, so they are
//! driven from the assembled emulator in
//! `core/router/tests/all/connect_contact_flow_customer_profiles_blocks.rs`; what is asserted
//! here is the runtime every flow walks, whichever blocks it carries.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::harness::{connect_managed, Answer, Connect};

/// The fixed text Connect's flow validation states a MISSING required property in, written out
/// here rather than read off the implementation so the suite pins the sentence itself.
const MISSING_PROPERTY_PREFIX: &str = "Action is missing required property. Path: ";

/// How long a row keeps looking for the attributes a flow sets before giving up, and how long
/// between looks. Generous: what is waited on is the CONDITION — the flow having reached its
/// attribute action — and never a span, so a slow host only looks more times.
const DEADLINE: Duration = Duration::from_secs(30);
/// See [`DEADLINE`].
const LOOK_AGAIN: Duration = Duration::from_millis(20);

impl Connect {
    /// `CreateContactFlow`: `PUT /contact-flows/{InstanceId}`, with `status` exactly as the
    /// row states it.
    async fn create_flow_with_status(
        &self,
        instance_id: &str,
        name: &str,
        content: &str,
        status: Option<&str>,
    ) -> Answer {
        let mut body = json!({
            "Name": name,
            "Type": "CONTACT_FLOW",
            "Content": content,
        });
        if let Some(status) = status {
            body["Status"] = json!(status);
        }
        self.send_answer("PUT", &format!("/contact-flows/{instance_id}"), Some(body))
            .await
    }

    /// The names `ListContactFlows` reports for an instance — what shows whether a refused
    /// create stored anything.
    async fn flow_names(&self, instance_id: &str) -> Vec<String> {
        let listed = self
            .send_answer(
                "GET",
                &format!("/contact-flows-summary/{instance_id}?maxResults=1000"),
                None,
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "setup: ListContactFlows got {} {}",
            listed.status, listed.body
        );
        listed.body["ContactFlowSummaryList"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| entry["Name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `StartTaskContact` / `StartChatContact` on `flow_id`, carrying `attributes`; handed back
    /// as the `ContactId` the start minted.
    async fn start_on_flow(
        &self,
        case: &str,
        instance_id: &str,
        flow_id: &str,
        start: Start,
        attributes: &Value,
    ) -> String {
        let (uri, mut body) = match start {
            Start::Task => (
                "/contact/task",
                json!({
                    "InstanceId": instance_id,
                    "ContactFlowId": flow_id,
                    "Name": "Call the customer back",
                }),
            ),
            Start::Chat => (
                "/contact/chat",
                json!({
                    "InstanceId": instance_id,
                    "ContactFlowId": flow_id,
                    "ParticipantDetails": { "DisplayName": "Customer Pat" },
                }),
            ),
        };
        if !attributes.as_object().expect("a map of attributes").is_empty() {
            body["Attributes"] = attributes.clone();
        }
        let started = self.send_answer("PUT", uri, Some(body.clone())).await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: starting a {start:?} contact with {body} got {} {}",
            started.status, started.body
        );
        started.body["ContactId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a start answers a ContactId, got {}", started.body)
            })
            .to_string()
    }

    /// `GetContactAttributes`: `GET /contact/attributes/{InstanceId}/{InitialContactId}`.
    async fn read_contact_attributes(&self, instance_id: &str, contact_id: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/contact/attributes/{instance_id}/{contact_id}"),
            None,
        )
        .await
    }

    /// The attributes `GetContactAttributes` reports, as a plain map, asserting the read was
    /// served and that it carried the documented member at all.
    async fn reported_attributes(
        &self,
        case: &str,
        instance_id: &str,
        contact_id: &str,
    ) -> BTreeMap<String, String> {
        let answer = self.read_contact_attributes(instance_id, contact_id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: GetContactAttributes got {} {} {}",
            answer.status, answer.error_code, answer.body
        );
        let reported = answer.body.get("Attributes").unwrap_or_else(|| {
            panic!(
                "case {case:?}: GetContactAttributes carries its Attributes member, got {}",
                answer.body
            )
        });
        reported
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: Attributes is a map, got {reported}"))
            .iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    value
                        .as_str()
                        .unwrap_or_else(|| panic!("case {case:?}: a value is text, got {value}"))
                        .to_string(),
                )
            })
            .collect()
    }

    /// The attributes the contact holds once the flow has set `expected` on it: looked at again
    /// until they are those, or until [`DEADLINE`] passes.
    async fn attributes_once_the_flow_ran(
        &self,
        case: &str,
        instance_id: &str,
        contact_id: &str,
        expected: &BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        let until = Instant::now() + DEADLINE;
        loop {
            let reported = self.reported_attributes(case, instance_id, contact_id).await;
            if &reported == expected || Instant::now() >= until {
                return reported;
            }
            ::tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
}

/// Which start recorded the contact — both name the flow that runs it, so the rule is blind to
/// which one did.
#[derive(Debug, Clone, Copy)]
enum Start {
    /// `StartTaskContact`.
    Task,
    /// `StartChatContact`.
    Chat,
}

/// `pairs` as the map a read should report.
fn want(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// A flow document of `actions`, entered at the first identifier the row names.
fn flow(start: &str, actions: &str) -> String {
    format!(r#"{{"Version":"2019-10-30","StartAction":"{start}","Actions":[{actions}]}}"#)
}

/// One `UpdateContactAttributes` action: `identifier` writes `attributes` and hands the contact
/// on to `next` (or ends the flow when `next` is empty).
fn attribute_action(identifier: &str, attributes: Value, next: Option<&str>) -> String {
    let transitions = match next {
        Some(next) => format!(r#","Transitions":{{"NextAction":"{next}"}}"#),
        None => String::new(),
    };
    format!(
        r#"{{"Identifier":"{identifier}","Type":"UpdateContactAttributes",
           "Parameters":{{"Attributes":{attributes}}}{transitions}}}"#
    )
}

/// An instance and a flow of it created from `content`, as every row's setup.
async fn given_flow(connect: &Connect, case: &str, alias: &str, content: &str) -> (String, String) {
    let (instance_id, _) = connect.create_instance(connect_managed(alias)).await;
    let created = connect
        .create_flow_with_status(&instance_id, "the flow under test", content, None)
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateContactFlow got {} {} {}",
        created.status, created.error_code, created.body
    );
    let flow_id = created.body["ContactFlowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a create answers a ContactFlowId"))
        .to_string();
    (instance_id, flow_id)
}

/// One row of the runtime table: the case, the flow's content, the attributes the start
/// carried, and what the contact holds once the flow has run.
type RuntimeRow = (
    &'static str,
    String,
    Value,
    Vec<(&'static str, &'static str)>,
);

/// One row of the attributes-map table: the case, the attributes the start carried, and the
/// map the read reports.
type MapRow = (&'static str, Value, Vec<(&'static str, &'static str)>);

/// One row of the validation table: the case, the content, the status the write names, and
/// the paths the refusal names.
type ValidationRow = (&'static str, String, Option<&'static str>, Vec<&'static str>);

/// A contact started on a flow is run through it: every action executes, the contact follows the
/// transition it is handed on through, and what an attribute action sets is what the contact
/// then reports.
#[tokio::test]
async fn a_started_contact_is_run_through_the_flow_it_was_started_on() {
    // (case, the start action, the actions, the attributes the start carried, what the contact
    //  holds once the flow has run)
    let cases: Vec<RuntimeRow> = vec![
        (
            "one attribute action",
            flow(
                "set",
                &format!(
                    "{},{}",
                    attribute_action("set", json!({"branch": "success"}), Some("stop")),
                    r#"{"Identifier":"stop","Type":"DisconnectParticipant","Parameters":{}}"#
                ),
            ),
            json!({}),
            vec![("branch", "success")],
        ),
        (
            "two attribute actions chained",
            flow(
                "first",
                &format!(
                    "{},{}",
                    attribute_action("first", json!({"branch": "success"}), Some("second")),
                    attribute_action("second", json!({"step": "2"}), None),
                ),
            ),
            json!({}),
            vec![("branch", "success"), ("step", "2")],
        ),
        (
            "an attribute action reading the contact's own attributes",
            flow(
                "copy",
                &attribute_action("copy", json!({"echo": "$.Attributes.order"}), None),
            ),
            json!({"order": "A-1"}),
            vec![("echo", "A-1"), ("order", "A-1")],
        ),
        (
            "an attribute action removing an entry the start carried",
            flow(
                "drop",
                &attribute_action("drop", json!({"order": "", "branch": "success"}), None),
            ),
            json!({"order": "A-1", "tier": "gold"}),
            vec![("branch", "success"), ("tier", "gold")],
        ),
        (
            "a transition naming an action the document does not declare",
            flow(
                "set",
                &attribute_action("set", json!({"branch": "success"}), Some("nowhere")),
            ),
            json!({}),
            vec![("branch", "success")],
        ),
        (
            "a flow that only ends the contact",
            flow(
                "stop",
                r#"{"Identifier":"stop","Type":"DisconnectParticipant","Parameters":{}}"#,
            ),
            json!({"tier": "gold"}),
            vec![("tier", "gold")],
        ),
        (
            "an action type this emulator takes no step for, in the middle of the walk",
            flow(
                "greet",
                &format!(
                    r#"{{"Identifier":"greet","Type":"MessageParticipant","Parameters":
                       {{"Text":"Hello"}},"Transitions":{{"NextAction":"set"}}}},{}"#,
                    attribute_action("set", json!({"branch": "success"}), None),
                ),
            ),
            json!({}),
            vec![("branch", "success")],
        ),
    ];
    for (case, content, attributes, expected) in cases {
        let connect = Connect::new();
        let (instance_id, flow_id) = given_flow(&connect, case, "flow-runtime", &content).await;
        let contact_id = connect
            .start_on_flow(case, &instance_id, &flow_id, Start::Task, &attributes)
            .await;
        let expected = want(&expected);
        let reported = connect
            .attributes_once_the_flow_ran(case, &instance_id, &contact_id, &expected)
            .await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the flow to leave {expected:?} on the contact, got \
             {reported:?}"
        );
    }
}

/// Both starts that name the flow to run run the contact through it, so a flow's attribute
/// action is observed whichever start recorded the contact.
#[tokio::test]
async fn every_start_that_names_a_flow_runs_the_contact_through_it() {
    for start in [Start::Task, Start::Chat] {
        let case = format!("{start:?}");
        let connect = Connect::new();
        let content = flow(
            "set",
            &attribute_action("set", json!({"branch": "success"}), None),
        );
        let (instance_id, flow_id) = given_flow(&connect, &case, "flow-runtime", &content).await;
        let contact_id = connect
            .start_on_flow(&case, &instance_id, &flow_id, start, &json!({}))
            .await;
        let expected = want(&[("branch", "success")]);
        let reported = connect
            .attributes_once_the_flow_ran(&case, &instance_id, &contact_id, &expected)
            .await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the flow to leave {expected:?} on the contact, got \
             {reported:?}"
        );
    }
}

/// `GetContactAttributes` carries its `Attributes` member whatever the contact holds: an empty
/// map for a contact that has none yet, and the stored map once something has set one.
#[tokio::test]
async fn get_contact_attributes_carries_its_map_whatever_the_contact_holds() {
    let connect = Connect::new();
    let content = flow(
        "stop",
        r#"{"Identifier":"stop","Type":"DisconnectParticipant","Parameters":{}}"#,
    );
    let (instance_id, flow_id) = given_flow(&connect, "empty", "flow-runtime", &content).await;

    // (case, the attributes the start carried, the map the read reports)
    let cases: Vec<MapRow> = vec![
        ("a contact with no attributes at all", json!({}), vec![]),
        (
            "a contact started with one attribute",
            json!({"order": "A-1"}),
            vec![("order", "A-1")],
        ),
        (
            "a contact started with several",
            json!({"order": "A-1", "tier": "gold"}),
            vec![("order", "A-1"), ("tier", "gold")],
        ),
    ];
    for (case, attributes, expected) in cases {
        let contact_id = connect
            .start_on_flow(case, &instance_id, &flow_id, Start::Task, &attributes)
            .await;
        let answer = connect
            .read_contact_attributes(&instance_id, &contact_id)
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: GetContactAttributes got {} {} {}",
            answer.status, answer.error_code, answer.body
        );
        assert!(
            answer.body.get("Attributes").is_some_and(Value::is_object),
            "case {case:?}: expected the Attributes map to be carried, got {}",
            answer.body
        );
        let reported = connect
            .reported_attributes(case, &instance_id, &contact_id)
            .await;
        let expected = want(&expected);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }
}

/// A published content whose action does not carry a property its type requires is refused,
/// naming that property's own path inside the submitted document — and the flow is not stored.
#[tokio::test]
async fn a_published_action_missing_a_required_property_is_refused_and_stored_nowhere() {
    let complete = r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":
        {"ProfileRequestData":{"ProfileId":"$.Customer.ProfileId","ObjectType":"CTR",
        "UseLatest":"true"}}}"#;
    // (case, the content, the status the write names, the paths the refusal names)
    let cases: Vec<ValidationRow> = vec![
        (
            "an action carrying everything its type requires",
            flow("read", complete),
            None,
            vec![],
        ),
        (
            "no ProfileId",
            flow(
                "read",
                r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":
                   {"ProfileRequestData":{"ObjectType":"CTR","UseLatest":"true"}}}"#,
            ),
            None,
            vec!["Actions[0].Parameters.ProfileRequestData.ProfileId"],
        ),
        (
            "no ObjectType",
            flow(
                "read",
                r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":
                   {"ProfileRequestData":{"ProfileId":"abc","UseLatest":"true"}}}"#,
            ),
            None,
            vec!["Actions[0].Parameters.ProfileRequestData.ObjectType"],
        ),
        (
            "no ProfileRequestData at all",
            flow(
                "read",
                r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":{}}"#,
            ),
            None,
            vec![
                "Actions[0].Parameters.ProfileRequestData.ProfileId",
                "Actions[0].Parameters.ProfileRequestData.ObjectType",
            ],
        ),
        (
            "a LATER action missing one",
            flow(
                "first",
                &format!(
                    "{},{}",
                    attribute_action("first", json!({"branch": "success"}), Some("read")),
                    r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":
                       {"ProfileRequestData":{"ProfileId":"abc"}}}"#
                ),
            ),
            None,
            vec!["Actions[1].Parameters.ProfileRequestData.ObjectType"],
        ),
        (
            "the same content SAVED rather than published",
            flow(
                "read",
                r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":
                   {"ProfileRequestData":{"ObjectType":"CTR"}}}"#,
            ),
            Some("SAVED"),
            vec![],
        ),
        (
            "an explicitly published content missing one",
            flow(
                "read",
                r#"{"Identifier":"read","Type":"GetCustomerProfileObject","Parameters":
                   {"ProfileRequestData":{"ObjectType":"CTR"}}}"#,
            ),
            Some("PUBLISHED"),
            vec!["Actions[0].Parameters.ProfileRequestData.ProfileId"],
        ),
    ];
    for (case, content, status, expected) in cases {
        let connect = Connect::new();
        let (instance_id, _) = connect
            .create_instance(connect_managed("flow-validation"))
            .await;
        let name = format!("flow for {case}");
        let answer = connect
            .create_flow_with_status(&instance_id, &name, &content, status)
            .await;
        let listed = connect.flow_names(&instance_id).await;
        if expected.is_empty() {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the content to be accepted, got {} {} {}",
                answer.status, answer.error_code, answer.body
            );
            assert!(
                listed.contains(&name),
                "case {case:?}: an accepted flow is listed, got {listed:?}"
            );
            continue;
        }
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected a 400 refusal, got {} {} {}",
            answer.status, answer.error_code, answer.body
        );
        assert!(
            answer.error_code.contains("InvalidContactFlowException"),
            "case {case:?}: expected InvalidContactFlowException, got {:?} {}",
            answer.error_code,
            answer.body
        );
        assert!(
            answer.body.get("Message").is_none(),
            "case {case:?}: the refusal carries no Message, got {}",
            answer.body
        );
        let reported: Vec<String> = answer.body["problems"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: a refusal carries problems, got {}", answer.body))
            .iter()
            .map(|problem| problem["message"].as_str().unwrap_or_default().to_string())
            .collect();
        let wanted: Vec<String> = expected
            .iter()
            .map(|path| format!("{MISSING_PROPERTY_PREFIX}{path}"))
            .collect();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the problems {wanted:?}, got {reported:?}"
        );
        assert!(
            !listed.contains(&name),
            "case {case:?}: a refused flow is stored nowhere, got {listed:?}"
        );
    }
}
