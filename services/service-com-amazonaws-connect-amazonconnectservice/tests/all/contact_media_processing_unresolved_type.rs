// SPDX-License-Identifier: CC0-1.0

//! WHICH token the contact media-processing pair names in `Resource not found of Type: <token>`,
//! for every way the pair of identifiers a request carries can fail to name a contact.
//!
//! RULE: these two operations resolve what their two members address — the containing INSTANCE
//! before the contact inside it — and report the token of the resolution that failed: the MEMBER
//! name `InstanceId` for a label that ADDRESSES no instance, which is an ARN of this service
//! naming no instance this account holds (an ARN is a fully qualified name, so it resolves only
//! to the instance it names, while a bare label is the identifier it arrived as and addresses the
//! instance of that id as given); the MEMBER name `ContactId` for a value whose FORM is not one
//! this service could have minted (`state::is_resource_id`), since no contact could carry it; and
//! the KIND of resource (`CONTACT`) when the request addressed an instance, the contact value is
//! readable, and the LOOKUP of that contact finds none — whether the instance holding it is there
//! or not.
//!
//! The rows span what the rule generalises over: both operations, each of the two members, a
//! value of the minted form that names nothing, a value in another case, a value carrying an ARN
//! instead of an identifier (of the instance this account holds, of one it does not, of a resource
//! inside the instance, and of another service), a bare name, and a value past the bound the
//! member publishes — plus the pairs that RESOLVE, in both forms the instance is addressed in, so
//! the table is not satisfied by a handler that refuses everything.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state as connect_state;

use super::contact_media_processing::instance_with_a_chat;
use super::harness::{Answer, Connect};

/// The Region every request of this suite is signed for, as [`Connect::new`] signs them.
const REGION: &str = "us-east-1";

/// The account id every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// An identifier of the form this service mints that names nothing, so a row can address a
/// resource that was never stored.
const ABSENT_ID: &str = "11111111-2222-3333-4444-555555555555";

/// A second one, so a row can get BOTH identifiers wrong at once.
const OTHER_ABSENT_ID: &str = "99999999-8888-7777-6666-555555555555";

/// The modelled `@length` maximum of `com.amazonaws.connect#ContactId`
/// (`smithy_query(query="shape",shape="ContactId")` -> length min 1 max 256).
const CONTACT_ID_MAX_LENGTH: usize = 256;

/// The member name reported for an `InstanceId` whose form is not one this service could have
/// minted.
const INSTANCE_ID_MEMBER: &str = "InstanceId";

/// The member name reported for a `ContactId` that is no identifier this service mints.
const CONTACT_ID_MEMBER: &str = "ContactId";

/// The resource KIND reported for a contact the LOOKUP of a readable pair did not find.
const CONTACT_KIND: &str = "CONTACT";

/// One member of `com.amazonaws.connect#ContactMediaProcessingFailureMode`
/// (`smithy_query(query="shape",shape="ContactMediaProcessingFailureMode")`).
const DO_NOT_DELIVER_UNPROCESSED: &str = "DO_NOT_DELIVER_UNPROCESSED_MESSAGE";

/// Which of the pair's two operations a row is driven through.
#[derive(Debug, Clone, Copy)]
enum Call {
    /// `StartContactMediaProcessing`: `POST /contact/start-contact-media-processing`.
    Start,
    /// `StopContactMediaProcessing`: `POST /contact/stop-contact-media-processing`.
    Stop,
}

impl Call {
    /// This operation's answer to the pair `(instance_id, contact_id)`. The start carries the
    /// processor and failure mode it cannot act without, so a row of this table is refused for
    /// the identifiers it names and never for a parameter it left out.
    async fn answer(self, connect: &Connect, instance_id: &str, contact_id: &str) -> Answer {
        let processor = format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:process-chat");
        match self {
            Self::Start => {
                connect
                    .send_answer(
                        "POST",
                        "/contact/start-contact-media-processing",
                        Some(json!({
                            "InstanceId": instance_id,
                            "ContactId": contact_id,
                            "ProcessorArn": processor,
                            "FailureMode": DO_NOT_DELIVER_UNPROCESSED,
                        })),
                    )
                    .await
            }
            Self::Stop => {
                connect
                    .send_answer(
                        "POST",
                        "/contact/stop-contact-media-processing",
                        Some(json!({
                            "InstanceId": instance_id,
                            "ContactId": contact_id,
                        })),
                    )
                    .await
            }
        }
    }
}

/// The `Message` an answer carries.
fn sentence_of(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE: the token a 404 of either media-processing operation names is the `InstanceId` member
/// when the label it carried addresses no instance at all, the `ContactId` member when that value
/// is no identifier a contact could carry, and the resource KIND when the contact the request
/// addressed is simply not there.
#[tokio::test]
async fn the_unresolved_type_names_the_member_only_when_its_value_addresses_nothing() {
    let connect = Connect::new();
    let (instance_id, contact_id) = instance_with_a_chat(&connect, "unresolved-type").await;

    // Every value of the minted form is READABLE, so the form check cannot be what refuses the
    // rows below that reach the lookup.
    for (case, value) in [
        ("the instance this account holds", instance_id.as_str()),
        ("the contact that instance holds", contact_id.as_str()),
        ("an identifier that names nothing", ABSENT_ID),
    ] {
        assert!(
            connect_state::is_resource_id(value),
            "case {case:?}: {value:?} is of the form this service mints"
        );
    }

    // `(case, the instance addressed, the contact addressed, the token the 404 names)`.
    let rows: Vec<(&str, String, String, &str)> = vec![
        (
            "an instance of the minted form this account does not hold",
            ABSENT_ID.to_string(),
            contact_id.clone(),
            CONTACT_KIND,
        ),
        (
            "neither identifier naming anything, both of the minted form",
            ABSENT_ID.to_string(),
            OTHER_ABSENT_ID.to_string(),
            CONTACT_KIND,
        ),
        (
            "an absent instance of the minted form beside a contact that is no identifier",
            ABSENT_ID.to_string(),
            "pats-chat".to_string(),
            CONTACT_ID_MEMBER,
        ),
        (
            "a contact of the minted form the instance does not hold",
            instance_id.clone(),
            ABSENT_ID.to_string(),
            CONTACT_KIND,
        ),
        (
            "the held contact spelled in another case",
            instance_id.clone(),
            contact_id.to_ascii_uppercase(),
            CONTACT_KIND,
        ),
        (
            "an instance addressed by the ARN of the one this account holds, naming a contact it\
             does not hold",
            format!("arn:aws:connect:{REGION}:{ACCOUNT}:instance/{instance_id}"),
            ABSENT_ID.to_string(),
            CONTACT_KIND,
        ),
        (
            "an instance addressed by the ARN of one this account does not hold",
            format!("arn:aws:connect:{REGION}:{ACCOUNT}:instance/{ABSENT_ID}"),
            contact_id.clone(),
            INSTANCE_ID_MEMBER,
        ),
        (
            "an instance addressed by an ARN that reaches past it to a resource inside it",
            format!("arn:aws:connect:{REGION}:{ACCOUNT}:instance/{instance_id}/queue/q"),
            contact_id.clone(),
            INSTANCE_ID_MEMBER,
        ),
        (
            "an instance addressed by an ARN of another service, which names no instance of this\
             one and is read as the identifier it arrived as",
            format!("arn:aws:connectcases:{REGION}:{ACCOUNT}:instance/{instance_id}"),
            contact_id.clone(),
            CONTACT_KIND,
        ),
        (
            "an instance addressed by a bare name, read as the identifier it arrived as",
            "not-an-instance".to_string(),
            contact_id.clone(),
            CONTACT_KIND,
        ),
        (
            "a bare instance name beside a contact that is no identifier: the contact's own\
             member is the one reported",
            "not-an-instance".to_string(),
            "pats-chat".to_string(),
            CONTACT_ID_MEMBER,
        ),
        (
            "a contact addressed by a bare name",
            instance_id.clone(),
            "pats-chat".to_string(),
            CONTACT_ID_MEMBER,
        ),
        (
            "a contact one character long, the bound its member publishes as a minimum",
            instance_id.clone(),
            "c".to_string(),
            CONTACT_ID_MEMBER,
        ),
        (
            "a contact one character past the maximum its member publishes",
            instance_id.clone(),
            "k".repeat(CONTACT_ID_MAX_LENGTH + 1),
            CONTACT_ID_MEMBER,
        ),
    ];

    for call in [Call::Start, Call::Stop] {
        for (case, instance, contact, token) in &rows {
            let answer = call.answer(&connect, instance, contact).await;
            let expected = format!("Resource not found of Type: {token}");
            let actual = sentence_of(&answer.body);
            assert_eq!(
                answer.status, 404,
                "case {call:?} {case:?}: expected HTTP 404, got {} {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code, "ResourceNotFoundException",
                "case {call:?} {case:?}: expected ResourceNotFoundException, got {:?} {}",
                answer.error_code, answer.body
            );
            assert_eq!(
                actual, expected,
                "case {call:?} {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // The pairs that RESOLVE are served, in BOTH forms the instance is addressed in, so the
        // table above refuses each row for its own broken rule rather than because this operation
        // refuses every request.
        for (case, instance) in [
            ("addressed by its identifier", instance_id.clone()),
            (
                "addressed by its own ARN",
                format!("arn:aws:connect:{REGION}:{ACCOUNT}:instance/{instance_id}"),
            ),
        ] {
            let served = call.answer(&connect, &instance, &contact_id).await;
            assert_eq!(
                served.status, 200,
                "case {call:?} {case:?}: the contact this instance holds is served, got {} {}",
                served.status, served.body
            );
        }
    }
}
