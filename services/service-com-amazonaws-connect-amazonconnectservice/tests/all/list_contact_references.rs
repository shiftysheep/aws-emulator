// SPDX-License-Identifier: CC0-1.0

//! `ListContactReferences`: reporting the references a contact of an instance carries,
//! driven over HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: the operation reports the references the addressed contact of the
//! addressed instance holds whose `Type` the request names, each under the
//! `ReferenceSummary` member the model declares for that type and carrying the fields that
//! member's own shape declares, with the reference's stored key as its `Name` — and it
//! reports no page token, because `ListContactReferencesResponse$NextToken` "is always
//! returned as null in the response". A contact of the instance holding none of the named
//! types reports an empty list, while a contact or an instance that is not there at all is
//! the one not-found sentence this service states for a resource inside an instance.
//!
//! The tables span what the rule generalises over: which types a request names and how many
//! (one, two, all of them, and one nothing is stored under), which reference type a stored
//! reference carries — every member of the modelled `ReferenceType` enum, read off the
//! model's own value list rather than written out here — which channel recorded the contact,
//! and whether the contact carries references at all.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::ops::types::{
    Reference, ReferenceSummary, REFERENCE_TYPE_VALUES,
};
use service_com_amazonaws_connect_amazonconnectservice::state::{
    reference_summary, INVALID_NEXT_TOKEN_MESSAGE,
};

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// The modelled 400 a page token this service never issued is refused under, as the wire
/// names it (`smithy_query(query="operation",operation="ListContactReferences")`).
const INVALID_PARAMETER_SHAPE: &str = "InvalidParameterException";

impl Connect {
    /// `StartTaskContact`: `PUT /contact/task`.
    async fn start_task_with(&self, body: Value) -> Answer {
        self.send_answer("PUT", "/contact/task", Some(body)).await
    }

    /// `StartChatContact`: `PUT /contact/chat`.
    async fn start_chat_with(&self, body: Value) -> Answer {
        self.send_answer("PUT", "/contact/chat", Some(body)).await
    }

    /// `ListContactReferences`: `GET /contact/references/{InstanceId}/{ContactId}`, with the
    /// reference types the request names bound as the repeated `referenceTypes` query
    /// parameter the model binds them to.
    async fn list_references(
        &self,
        instance_id: &str,
        contact_id: &str,
        types: &[&str],
    ) -> Answer {
        let query: Vec<String> = types
            .iter()
            .map(|kind| format!("referenceTypes={kind}"))
            .collect();
        self.send_answer(
            "GET",
            &format!(
                "/contact/references/{instance_id}/{contact_id}?{}",
                query.join("&")
            ),
            None,
        )
        .await
    }

    /// The id of one sample `CONTACT_FLOW` flow of the instance — the flow a contact is
    /// started through, discovered the way a client discovers it.
    async fn some_contact_flow_id(&self, instance_id: &str) -> String {
        let flows = self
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
            .unwrap_or_else(|| panic!("setup: the instance has a flow, got {}", flows.body))
            .to_string()
    }
}

/// A live instance and one of its sample flows.
async fn live_instance(connect: &Connect, alias: &str) -> (String, String) {
    let (instance_id, _) = connect.create_instance(connect_managed(alias)).await;
    let flow_id = connect.some_contact_flow_id(&instance_id).await;
    (instance_id, flow_id)
}

/// The `ContactId` a served start reports.
fn started_contact_id(case: &str, answer: &Answer) -> String {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the start got {} {} {}",
        answer.status, answer.error_code, answer.body
    );
    answer.body["ContactId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ContactId, got {}", answer.body))
        .to_string()
}

/// The reference types a task may be STARTED with
/// (`StartTaskContactRequest$References`: "URL | NUMBER | STRING | DATE | EMAIL"), each
/// with the key it is stored under and the value it carries, so one start puts a reference
/// of every one of them on a contact.
///
/// `(reference key, type, value, the ReferenceSummary member the model declares for it)`.
const TASK_REFERENCES: &[(&str, &str, &str, &str)] = &[
    ("customer-email", "EMAIL", "agent@example.invalid", "Email"),
    // "DATE must be of type Epoch timestamp" (`Reference$Type`).
    ("due-date", "DATE", "1735084800", "Date"),
    ("order-number", "NUMBER", "40711", "Number"),
    ("summary-note", "STRING", "Call the customer back", "String"),
    (
        "ticket-url",
        "URL",
        "https://example.invalid/tickets/40711",
        "Url",
    ),
];

/// The `References` map a start carries to put every row of [`TASK_REFERENCES`] on its
/// contact.
fn every_task_reference() -> Value {
    Value::Object(
        TASK_REFERENCES
            .iter()
            .map(|(key, kind, value, _)| {
                ((*key).to_string(), json!({ "Type": kind, "Value": value }))
            })
            .collect(),
    )
}

/// The summary the row `key` of [`TASK_REFERENCES`] is reported as: its member, carrying the
/// stored key as `Name` and the stored value as `Value`.
fn want_summary(key: &str) -> Value {
    let (_, _, value, member) = TASK_REFERENCES
        .iter()
        .find(|(row, _, _, _)| *row == key)
        .unwrap_or_else(|| panic!("{key} is a row of the reference table"));
    Value::Object(
        [(
            (*member).to_string(),
            json!({ "Name": key, "Value": value }),
        )]
        .into_iter()
        .collect(),
    )
}

/// The `ReferenceSummaryList` of a served answer.
fn summary_list<'answer>(case: &str, answer: &'answer Answer) -> &'answer Vec<Value> {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: ListContactReferences got {} {} {}",
        answer.status, answer.error_code, answer.body
    );
    answer.body["ReferenceSummaryList"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a ReferenceSummaryList, got {}",
                answer.body
            )
        })
}

/// RULE: a read reports the contact's references of the types the request names, each under
/// the member the model declares for its type, in stored-key order — and names no further
/// page.
#[tokio::test]
async fn the_named_reference_types_of_a_contact_are_reported() {
    let connect = Connect::new();
    let (instance_id, flow_id) = live_instance(&connect, "references-by-type").await;

    let started = connect
        .start_task_with(json!({
            "InstanceId": instance_id,
            "ContactFlowId": flow_id,
            "Name": "Follow up on the order",
            "References": every_task_reference(),
        }))
        .await;
    let contact_id = started_contact_id("a task carrying every creatable reference", &started);

    // (case, the types the request names, the reference keys the answer must report).
    let rows: Vec<(&str, Vec<&str>, Vec<&str>)> = vec![
        ("one type", vec!["URL"], vec!["ticket-url"]),
        ("one other type", vec!["DATE"], vec!["due-date"]),
        (
            "two types",
            vec!["EMAIL", "NUMBER"],
            vec!["customer-email", "order-number"],
        ),
        (
            "every type the contact carries",
            vec!["URL", "NUMBER", "STRING", "DATE", "EMAIL"],
            vec![
                "customer-email",
                "due-date",
                "order-number",
                "summary-note",
                "ticket-url",
            ],
        ),
        (
            "a type the contact carries none of",
            vec!["ATTACHMENT"],
            vec![],
        ),
        (
            "a type it carries beside one it does not",
            vec!["ATTACHMENT", "STRING"],
            vec!["summary-note"],
        ),
    ];

    for (case, types, keys) in rows {
        let answer = connect
            .list_references(&instance_id, &contact_id, &types)
            .await;
        let want: Vec<Value> = keys.iter().map(|key| want_summary(key)).collect();
        assert_eq!(
            summary_list(case, &answer),
            &want,
            "case {case:?}: expected the references of {types:?} in stored-key order, got {}",
            answer.body
        );
        assert_eq!(
            answer.body.get("NextToken"),
            None,
            "case {case:?}: this operation names no further page, got {}",
            answer.body
        );
    }

    // A read changes nothing a later caller sees: the same request answers the same list.
    let first = connect
        .list_references(&instance_id, &contact_id, &["URL"])
        .await;
    let again = connect
        .list_references(&instance_id, &contact_id, &["URL"])
        .await;
    assert_eq!(
        summary_list("a repeated read", &again),
        summary_list("a repeated read", &first),
        "case a repeated read: expected the same list, got {} then {}",
        first.body,
        again.body
    );
}

/// RULE, the other side of the same rule: a contact the instance HOLDS that carries none of
/// the named references reports an empty list — whichever channel recorded it — while a
/// contact or an instance that is not there at all is the one not-found sentence.
#[tokio::test]
async fn a_contact_carrying_no_such_reference_reports_an_empty_list() {
    let connect = Connect::new();
    let (instance_id, flow_id) = live_instance(&connect, "references-empty").await;

    let task = started_contact_id(
        "a task started with no references",
        &connect
            .start_task_with(json!({
                "InstanceId": instance_id,
                "ContactFlowId": flow_id,
                "Name": "Nothing attached",
            }))
            .await,
    );
    let chat = started_contact_id(
        "a chat contact of the same instance",
        &connect
            .start_chat_with(json!({
                "InstanceId": instance_id,
                "ContactFlowId": flow_id,
                "ParticipantDetails": { "DisplayName": "Customer" },
            }))
            .await,
    );

    for (case, contact_id) in [
        ("a task started with no references", task.as_str()),
        ("a chat contact, which records none", chat.as_str()),
    ] {
        let answer = connect
            .list_references(&instance_id, contact_id, &["URL", "ATTACHMENT"])
            .await;
        assert!(
            summary_list(case, &answer).is_empty(),
            "case {case:?}: expected an empty list, got {}",
            answer.body
        );
    }

    // (case, the instance addressed, the contact addressed).
    let missing: Vec<(&str, &str, &str)> = vec![
        ("a contact the instance holds none of", &instance_id, ABSENT_ID),
        ("an instance this account does not hold", ABSENT_ID, &task),
        ("neither of them", ABSENT_ID, ABSENT_ID),
    ];
    for (case, instance, contact) in missing {
        let answer = connect.list_references(instance, contact, &["URL"]).await;
        assert_eq!(
            answer.status, 404,
            "case {case:?}: expected HTTP 404, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["Message"].as_str(),
            Some(RESOURCE_NOT_FOUND),
            "case {case:?}: expected the not-found sentence, got {}",
            answer.body
        );
    }
}

/// RULE: this operation issues no page token at all, so a `NextToken` a request carries
/// names no position it could resume from and is refused HTTP 400 under the modelled
/// invalid-parameter shape, in the one sentence this service states for that cause.
#[tokio::test]
async fn a_page_token_this_operation_never_issued_is_refused() {
    let connect = Connect::new();
    let (instance_id, flow_id) = live_instance(&connect, "references-token").await;
    let contact_id = started_contact_id(
        "a task to read the references of",
        &connect
            .start_task_with(json!({
                "InstanceId": instance_id,
                "ContactFlowId": flow_id,
                "Name": "Follow up",
                "References": every_task_reference(),
            }))
            .await,
    );

    // The forms a value that names no position takes: text no cursor of this service is,
    // and hex of the form this service's own cursors take.
    for token in ["not-a-token", "7469636b65742d75726c"] {
        let answer = connect
            .send_answer(
                "GET",
                &format!(
                    "/contact/references/{instance_id}/{contact_id}\
                     ?referenceTypes=URL&nextToken={token}"
                ),
                None,
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, INVALID_PARAMETER_SHAPE),
            "case the token {token:?}: expected HTTP 400 {INVALID_PARAMETER_SHAPE}, got {} {}",
            answer.status,
            answer.body
        );
        assert_eq!(
            answer.body["Message"].as_str(),
            Some(INVALID_NEXT_TOKEN_MESSAGE),
            "case the token {token:?}: expected the invalid-NextToken sentence, got {}",
            answer.body
        );
    }
}

/// The member of a `ReferenceSummary` and the fields it carries:
/// `(member, Name, Value, Status, Arn)`, with a field the member's own shape does not
/// declare answered as `None`.
fn summarised(
    summary: &ReferenceSummary,
) -> (
    &'static str,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    match summary {
        ReferenceSummary::Url(it) => ("Url", it.name.clone(), it.value.clone(), None, None),
        ReferenceSummary::Attachment(it) => (
            "Attachment",
            it.name.clone(),
            it.value.clone(),
            it.status.clone(),
            it.arn.clone(),
        ),
        ReferenceSummary::EmailMessage(it) => {
            ("EmailMessage", it.name.clone(), None, None, it.arn.clone())
        }
        ReferenceSummary::EmailMessageRedacted(it) => (
            "EmailMessageRedacted",
            it.name.clone(),
            None,
            None,
            it.arn.clone(),
        ),
        ReferenceSummary::EmailMessagePlainText(it) => (
            "EmailMessagePlainText",
            it.name.clone(),
            None,
            None,
            it.arn.clone(),
        ),
        ReferenceSummary::EmailMessagePlainTextRedacted(it) => (
            "EmailMessagePlainTextRedacted",
            it.name.clone(),
            None,
            None,
            it.arn.clone(),
        ),
        ReferenceSummary::String(it) => ("String", it.name.clone(), it.value.clone(), None, None),
        ReferenceSummary::Number(it) => ("Number", it.name.clone(), it.value.clone(), None, None),
        ReferenceSummary::Date(it) => ("Date", it.name.clone(), it.value.clone(), None, None),
        ReferenceSummary::Email(it) => ("Email", it.name.clone(), it.value.clone(), None, None),
        ReferenceSummary::ContactAnalysis(it) => (
            "ContactAnalysis",
            it.name.clone(),
            it.value.clone(),
            it.status.clone(),
            it.arn.clone(),
        ),
        ReferenceSummary::VoicemailRecording(it) => (
            "VoicemailRecording",
            it.name.clone(),
            it.value.clone(),
            it.status.clone(),
            it.arn.clone(),
        ),
        ReferenceSummary::VoicemailRecordingRedacted(it) => (
            "VoicemailRecordingRedacted",
            it.name.clone(),
            it.value.clone(),
            it.status.clone(),
            it.arn.clone(),
        ),
        ReferenceSummary::VoicemailAnalysis(it) => (
            "VoicemailAnalysis",
            it.name.clone(),
            it.value.clone(),
            it.status.clone(),
            it.arn.clone(),
        ),
        ReferenceSummary::VoicemailAnalysisRedacted(it) => (
            "VoicemailAnalysisRedacted",
            it.name.clone(),
            it.value.clone(),
            it.status.clone(),
            it.arn.clone(),
        ),
    }
}

/// The `ReferenceSummary` member the model declares for each member of `ReferenceType`,
/// from the union's own member list
/// (`smithy_query(query="shape",shape="ReferenceSummary")`), written out here so the suite
/// pins the pairing rather than reading it off the projection under test.
const SUMMARY_MEMBER_OF_TYPE: &[(&str, &str)] = &[
    ("ATTACHMENT", "Attachment"),
    ("CONTACT_ANALYSIS", "ContactAnalysis"),
    ("DATE", "Date"),
    ("EMAIL", "Email"),
    ("EMAIL_MESSAGE", "EmailMessage"),
    ("EMAIL_MESSAGE_PLAIN_TEXT", "EmailMessagePlainText"),
    (
        "EMAIL_MESSAGE_PLAIN_TEXT_REDACTED",
        "EmailMessagePlainTextRedacted",
    ),
    ("EMAIL_MESSAGE_REDACTED", "EmailMessageRedacted"),
    ("NUMBER", "Number"),
    ("STRING", "String"),
    ("URL", "Url"),
    ("VOICEMAIL_ANALYSIS", "VoicemailAnalysis"),
    ("VOICEMAIL_ANALYSIS_REDACTED", "VoicemailAnalysisRedacted"),
    ("VOICEMAIL_RECORDING", "VoicemailRecording"),
    ("VOICEMAIL_RECORDING_REDACTED", "VoicemailRecordingRedacted"),
];

/// The members whose summary shape declares no `Value` at all
/// (`EmailMessageReference`: `Name` and `Arn`), so a reference of one of those types is
/// reported without the stored value.
const MEMBERS_WITHOUT_VALUE: &[&str] = &[
    "EmailMessage",
    "EmailMessageRedacted",
    "EmailMessagePlainText",
    "EmailMessagePlainTextRedacted",
];

/// The members whose summary shape declares a `Status`, so a reference of one of those
/// types reports the status it was stored with.
const MEMBERS_WITH_STATUS: &[&str] = &[
    "Attachment",
    "ContactAnalysis",
    "VoicemailRecording",
    "VoicemailRecordingRedacted",
    "VoicemailAnalysis",
    "VoicemailAnalysisRedacted",
];

/// The members whose summary shape declares an `Arn`: the ones above, and the email-message
/// members, whose message IS the resource the ARN names.
const MEMBERS_WITH_ARN: &[&str] = &[
    "Attachment",
    "ContactAnalysis",
    "VoicemailRecording",
    "VoicemailRecordingRedacted",
    "VoicemailAnalysis",
    "VoicemailAnalysisRedacted",
    "EmailMessage",
    "EmailMessageRedacted",
    "EmailMessagePlainText",
    "EmailMessagePlainTextRedacted",
];

/// RULE, over the whole catalog: EVERY member of the modelled `ReferenceType` is projected
/// onto the `ReferenceSummary` member the model declares for it, carrying the stored key as
/// `Name` and exactly the fields that member's own shape declares — including the types no
/// start of this emulator records yet, which is what the projection is keyed on rather than
/// on which operation stored the reference.
#[test]
fn every_modelled_reference_type_picks_its_own_summary_member() {
    assert_eq!(
        SUMMARY_MEMBER_OF_TYPE.len(),
        REFERENCE_TYPE_VALUES.len(),
        "case the catalog: expected a row per modelled ReferenceType, got {} for {:?}",
        SUMMARY_MEMBER_OF_TYPE.len(),
        REFERENCE_TYPE_VALUES
    );

    for kind in REFERENCE_TYPE_VALUES {
        let (_, member) = SUMMARY_MEMBER_OF_TYPE
            .iter()
            .find(|(row, _)| row == kind)
            .unwrap_or_else(|| panic!("case {kind:?}: the table names every modelled type"));
        let stored = Reference {
            value: Some("the stored value".to_string()),
            r#type: (*kind).to_string(),
            status: Some("AVAILABLE".to_string()),
            arn: Some("arn:aws:connect:us-east-1:123456789012:thing/1".to_string()),
            status_reason: None,
        };
        let summary = reference_summary("the-key", &stored)
            .unwrap_or_else(|| panic!("case {kind:?}: expected a summary, got none"));
        let (answered, name, value, status, arn) = summarised(&summary);

        assert_eq!(
            answered, *member,
            "case {kind:?}: expected the {member} member, got {answered}"
        );
        assert_eq!(
            name.as_deref(),
            Some("the-key"),
            "case {kind:?}: expected the stored key as Name, got {name:?}"
        );
        let wants_value = !MEMBERS_WITHOUT_VALUE.contains(&answered);
        assert_eq!(
            value.is_some(),
            wants_value,
            "case {kind:?}: Value is reported by the members whose shape declares one, got \
             {value:?}"
        );
        assert_eq!(
            (status.is_some(), arn.is_some()),
            (
                MEMBERS_WITH_STATUS.contains(&answered),
                MEMBERS_WITH_ARN.contains(&answered)
            ),
            "case {kind:?}: expected Status and Arn exactly where the member declares them, \
             got {status:?} and {arn:?}"
        );
    }

    // A type the model declares no member for is reported by no summary at all, rather than
    // under a member that describes something else.
    let unmodelled = Reference {
        value: Some("the stored value".to_string()),
        r#type: "NOT_A_MODELLED_TYPE".to_string(),
        status: None,
        arn: None,
        status_reason: None,
    };
    assert!(
        reference_summary("the-key", &unmodelled).is_none(),
        "case an unmodelled type: expected no summary at all"
    );
}
