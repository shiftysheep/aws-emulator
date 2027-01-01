// SPDX-License-Identifier: CC0-1.0

//! HOW the contact media-processing pair reads the instance its `InstanceId` member names, and
//! what each form of that member means for the contact inside it.
//!
//! RULE: a member naming an instance takes either of the two forms the identifier is published in,
//! and the two are scoped differently. The IDENTIFIER is scoped to the account and the Region the
//! call is signed for, so it addresses the instance of that id as given, and what the call then
//! looks for INSIDE that instance is what it reports as missing. The instance's own ARN carries
//! the instance it names in its own resource element, so it addresses an instance only where this
//! account holds the one that element names, and otherwise addresses nothing at all, which
//! is the one case these two operations report as the `InstanceId` member.
//!
//! The rows span what the rule generalises over: both operations of the pair, both forms the
//! instance is addressed in, the ARN of an instance this account does not hold, an ARN that
//! reaches past the instance to a resource inside it, and a label of no identifier form — each
//! checked against what the call DID to the contact, not only against its answer.

use serde_json::json;
use service_com_amazonaws_connect_amazonconnectservice::state as connect_state;

use super::contact_media_processing::instance_with_a_chat;
use super::harness::{Answer, Connect};

/// The Region every request of this suite is signed for, as [`Connect::new`] signs them.
const REGION: &str = "us-east-1";

/// The account id every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// An identifier of the form this service mints that names nothing.
const ABSENT_ID: &str = "11111111-2222-3333-4444-555555555555";

/// One member of `com.amazonaws.connect#ContactMediaProcessingFailureMode`
/// (`smithy_query(query="shape",shape="ContactMediaProcessingFailureMode")`).
const DELIVER_UNPROCESSED: &str = "DELIVER_UNPROCESSED_MESSAGE";

/// `StartContactMediaProcessing` for the pair `(instance, contact)`.
async fn start(connect: &Connect, instance: &str, contact: &str, processor: &str) -> Answer {
    connect
        .send_answer(
            "POST",
            "/contact/start-contact-media-processing",
            Some(json!({
                "InstanceId": instance,
                "ContactId": contact,
                "ProcessorArn": processor,
                "FailureMode": DELIVER_UNPROCESSED,
            })),
        )
        .await
}

/// `StopContactMediaProcessing` for the pair `(instance, contact)`.
async fn stop(connect: &Connect, instance: &str, contact: &str) -> Answer {
    connect
        .send_answer(
            "POST",
            "/contact/stop-contact-media-processing",
            Some(json!({ "InstanceId": instance, "ContactId": contact })),
        )
        .await
}

/// The processor the chat session the Connect Participant Service serves for `contact_id` is
/// handed — the state a start publishes and a stop withdraws, read out of the shared engine both
/// services hold.
fn published_processor(connect: &Connect, contact_id: &str) -> Option<String> {
    let sessions = connect_state::chat_session_state(connect.engine())
        .expect("the shared in-memory engine carries the chat-session store");
    let store = sessions.lock();
    store
        .sessions
        .get(contact_id)
        .unwrap_or_else(|| panic!("the chat-session store holds the session of {contact_id}"))
        .message_processor
        .as_ref()
        .map(|processor| processor.processor_arn.clone())
}

/// RULE: either form of the member addresses the SAME instance, so a start addressed one way and
/// a stop addressed the other act on one contact.
#[tokio::test]
async fn both_forms_of_the_instance_member_address_one_contact() {
    let connect = Connect::new();
    let (instance_id, contact_id) = instance_with_a_chat(&connect, "instance-form").await;
    let processor = format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:message-processor");
    let instance_arn = format!("arn:aws:connect:{REGION}:{ACCOUNT}:instance/{instance_id}");

    // (case, the label the start addresses the instance by, the label the stop addresses it by).
    let rows = [
        ("started and stopped by identifier", &instance_id, &instance_id),
        ("started by identifier, stopped by ARN", &instance_id, &instance_arn),
        ("started by ARN, stopped by identifier", &instance_arn, &instance_id),
        ("started and stopped by ARN", &instance_arn, &instance_arn),
    ];
    for (case, started_by, stopped_by) in rows {
        let started = start(&connect, started_by, &contact_id, &processor).await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: the start is served, got {} {}",
            started.status, started.body
        );
        let armed = published_processor(&connect, &contact_id);
        assert_eq!(
            armed,
            Some(processor.clone()),
            "case {case:?}: the start arms the session of the contact it addressed, got {armed:?}"
        );

        let stopped = stop(&connect, stopped_by, &contact_id).await;
        assert_eq!(
            stopped.status, 200,
            "case {case:?}: the stop is served, got {} {}",
            stopped.status, stopped.body
        );
        let withdrawn = published_processor(&connect, &contact_id);
        assert_eq!(
            withdrawn, None,
            "case {case:?}: the stop withdraws it from that same session, got {withdrawn:?}"
        );
    }
}

/// RULE: only a label that addresses NO instance is reported as the `InstanceId` member — an ARN
/// naming no instance this account holds. A label that is no ARN of an instance of this service
/// is the identifier it arrived as, so the contact inside it is what the call looks for, and the
/// refusal reports the contact. Either way nothing is armed.
#[tokio::test]
async fn a_label_that_addresses_no_instance_is_the_only_one_reported_as_the_member() {
    let connect = Connect::new();
    let (instance_id, contact_id) = instance_with_a_chat(&connect, "instance-form-refusals").await;
    let processor = format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:message-processor");

    // (case, the label the instance is addressed by, the token the 404 names).
    let rows = [
        (
            "the ARN of an instance this account does not hold",
            format!("arn:aws:connect:{REGION}:{ACCOUNT}:instance/{ABSENT_ID}"),
            "InstanceId",
        ),
        (
            "an ARN reaching past the instance to a resource inside it",
            format!("arn:aws:connect:{REGION}:{ACCOUNT}:instance/{instance_id}/queue/q"),
            "InstanceId",
        ),
        (
            "an ARN of another service, which names no instance of this one",
            format!("arn:aws:connectcases:{REGION}:{ACCOUNT}:instance/{instance_id}"),
            "CONTACT",
        ),
        (
            "a label of no identifier form, read as the identifier it arrived as",
            "not-an-instance".to_string(),
            "CONTACT",
        ),
        (
            "an identifier of the minted form this account holds no instance for",
            ABSENT_ID.to_string(),
            "CONTACT",
        ),
    ];
    for (case, label, token) in rows {
        let expected = format!("Resource not found of Type: {token}");
        for (operation, answer) in [
            ("Start", start(&connect, &label, &contact_id, &processor).await),
            ("Stop", stop(&connect, &label, &contact_id).await),
        ] {
            let actual = answer
                .body
                .get("Message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                answer.status, 404,
                "case {operation} {case:?}: expected HTTP 404, got {} {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code, "ResourceNotFoundException",
                "case {operation} {case:?}: expected ResourceNotFoundException, got {:?} {}",
                answer.error_code, answer.body
            );
            assert_eq!(
                actual, expected,
                "case {operation} {case:?}: expected {expected:?}, got {actual:?}"
            );
            let armed = published_processor(&connect, &contact_id);
            assert_eq!(
                armed, None,
                "case {operation} {case:?}: a refused call arms nothing, got {armed:?}"
            );
        }
    }
}
