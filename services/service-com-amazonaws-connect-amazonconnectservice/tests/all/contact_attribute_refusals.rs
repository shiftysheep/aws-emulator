// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal `UpdateContactAttributes` answers a request it cannot act on with, and WHAT
//! DOCUMENT that refusal carries — driven over HTTP through the same `MultiServiceRouter` the
//! emulator serves with.
//!
//! RULE, in two halves:
//!
//! * THE PARAMETER. A parameter the operation cannot act without that the request carried NO VALUE
//!   for — a member the body holds as JSON `null`, or as a collection with no entry, neither of
//!   which supplies anything to act on — is refused HTTP 400 under the modelled
//!   `InvalidRequestException`, in this service's one sentence for that class: `Missing mandatory
//!   parameter <name>`, naming the FIRST such parameter in the order the operation judges them, by
//!   the name that operation publishes for it. The refusal comes BEFORE any resource is resolved,
//!   so a request that supplies no value is answered about the request and never about a contact
//!   that does not exist. The neighbouring classes stay where they are: a member the body OMITS
//!   altogether is a body the layer in front of the operation could not read, under that layer's
//!   own shape and its own fixed sentence, and a request that supplies a value for every parameter
//!   reaches the lookup.
//! * THE DOCUMENT. Every refusal of this operation names its error shape in `x-amzn-errortype` and
//!   NEVER in the body, which carries the error shape's own modelled members and nothing else — so
//!   a refusal the service states a sentence for carries that sentence under `Message`, and the
//!   not-found, which this plane states no sentence for at all, carries an EMPTY JSON object as
//!   the whole body.
//!
//! The tables span what each half generalises over: every parameter of the operation in turn, each
//! form a value-less member takes on the wire, the neighbouring classes on both sides, and every
//! refusal class this operation answers (both reasons nothing resolves, a parameter carrying no
//! value, a key the attribute map may not carry, and a body the layer in front could not read).

use serde_json::{json, Value};

use super::harness::{connect_managed, Answer, Connect};

/// An identifier of the form this service mints that names nothing, so a row that carries every
/// parameter reaches the lookup instead of a refusal about the request.
const ABSENT_ID: &str = "11111111-2222-3333-4444-555555555555";

/// The modelled error this service states a parameter an operation cannot act without under.
const MISSING_PARAMETER_SHAPE: &str = "InvalidRequestException";

/// The modelled error this operation states a value it cannot accept under.
const INVALID_PARAMETER_SHAPE: &str = "InvalidParameterException";

/// The modelled error a request that resolves nothing is refused under.
const NOT_FOUND_SHAPE: &str = "ResourceNotFoundException";

/// The error shape the layer in FRONT of this operation names for a body it could not read, which
/// this service's model declares nowhere — asked of the shared module every REST front door's
/// refusal is worded by, so no second copy of the name lives here.
fn body_rejection_shape() -> &'static str {
    service_common::front_door::BAD_REQUEST_EXCEPTION
}

/// The text of an answered failure, whichever of the two keys this service's stacks carry it in.
fn sentence_of(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// What a row expects of the answer to a body that is short of a value.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// The service naming the mandatory parameter the request supplied no value for.
    MandatoryParameter(&'static str),
    /// The layer in front of the operation refusing a body it could not read.
    BodyTheGatewayCouldNotRead,
    /// Neither: the request named every parameter, so it reaches the lookup.
    TheLookup,
}

impl Connect {
    /// `UpdateContactAttributes`: `POST /contact/attributes`, with `body` exactly as written.
    async fn attribute_update(&self, body: Value) -> Answer {
        self.send_answer("POST", "/contact/attributes", Some(body))
            .await
    }
}

/// RULE (the parameter half): a parameter the operation cannot act without that the request
/// carried no value for is the service's own 400, naming that parameter — while a member the body
/// omits stays the front layer's refusal and a request that supplies every parameter reaches the
/// lookup.
///
/// The rows walk every parameter of the operation in turn, each form a value-less member takes on
/// the wire (`null` and a map with no entry), the orderings two short parameters can arrive in,
/// and both neighbouring classes.
#[tokio::test]
async fn a_parameter_the_request_supplied_no_value_for_is_named_in_the_refusal() {
    let connect = Connect::new();

    // (case, the body as written, what the answer must be)
    let rows: Vec<(&str, Value, Expected)> = vec![
        (
            "an attribute map with no entry",
            json!({ "InstanceId": ABSENT_ID, "InitialContactId": ABSENT_ID, "Attributes": {} }),
            Expected::MandatoryParameter("ContactAttributes"),
        ),
        (
            "an attribute map carried as null",
            json!({ "InstanceId": ABSENT_ID, "InitialContactId": ABSENT_ID, "Attributes": null }),
            Expected::MandatoryParameter("ContactAttributes"),
        ),
        (
            "an instance carried as null",
            json!({ "InstanceId": null, "InitialContactId": ABSENT_ID, "Attributes": { "tier": "gold" } }),
            Expected::MandatoryParameter("InstanceId"),
        ),
        (
            "a contact carried as null",
            json!({ "InstanceId": ABSENT_ID, "InitialContactId": null, "Attributes": { "tier": "gold" } }),
            Expected::MandatoryParameter("InitialContactId"),
        ),
        (
            "an instance carried as null beside an attribute map with no entry",
            json!({ "InstanceId": null, "InitialContactId": ABSENT_ID, "Attributes": {} }),
            Expected::MandatoryParameter("InstanceId"),
        ),
        (
            "both identifiers carried as null, which is the contact the operation judges first",
            json!({ "InstanceId": null, "InitialContactId": null, "Attributes": {} }),
            Expected::MandatoryParameter("InitialContactId"),
        ),
        (
            "the attribute map omitted altogether",
            json!({ "InstanceId": ABSENT_ID, "InitialContactId": ABSENT_ID }),
            Expected::BodyTheGatewayCouldNotRead,
        ),
        (
            "the instance omitted altogether",
            json!({ "InitialContactId": ABSENT_ID, "Attributes": { "tier": "gold" } }),
            Expected::BodyTheGatewayCouldNotRead,
        ),
        (
            "every parameter supplied, naming a contact nothing recorded",
            json!({ "InstanceId": ABSENT_ID, "InitialContactId": ABSENT_ID, "Attributes": { "tier": "gold" } }),
            Expected::TheLookup,
        ),
        (
            "an attribute map naming one key with an empty value, which IS a value",
            json!({ "InstanceId": ABSENT_ID, "InitialContactId": ABSENT_ID, "Attributes": { "tier": "" } }),
            Expected::TheLookup,
        ),
    ];

    for (case, body, expected) in rows {
        let answer = connect.attribute_update(body).await;
        let sentence = sentence_of(&answer.body);
        match expected {
            Expected::MandatoryParameter(parameter) => {
                let wanted = format!("Missing mandatory parameter {parameter}");
                assert_eq!(
                    (answer.status, answer.error_code.as_str()),
                    (400, MISSING_PARAMETER_SHAPE),
                    "case {case:?}: expected HTTP 400 {MISSING_PARAMETER_SHAPE}, got {} {:?} {}",
                    answer.status,
                    answer.error_code,
                    answer.body
                );
                assert_eq!(
                    sentence, wanted,
                    "case {case:?}: expected {wanted:?}, got {sentence:?}"
                );
            }
            Expected::BodyTheGatewayCouldNotRead => {
                assert_eq!(
                    (answer.status, answer.error_code.as_str()),
                    (400, body_rejection_shape()),
                    "case {case:?}: expected HTTP 400 {}, got {} {:?} {}",
                    body_rejection_shape(),
                    answer.status,
                    answer.error_code,
                    answer.body
                );
                assert!(
                    !sentence.starts_with("Missing mandatory parameter"),
                    "case {case:?}: a body that layer could not read names no parameter, got \
                     {sentence:?}"
                );
            }
            Expected::TheLookup => {
                assert_eq!(
                    (answer.status, answer.error_code.as_str()),
                    (404, NOT_FOUND_SHAPE),
                    "case {case:?}: expected the lookup's HTTP 404 {NOT_FOUND_SHAPE}, got {} {:?} \
                     {}",
                    answer.status,
                    answer.error_code,
                    answer.body
                );
            }
        }
        // Whatever the class, the refusal quotes nothing the caller sent.
        assert!(
            !answer.body.to_string().contains(ABSENT_ID),
            "case {case:?}: the refusal quotes no identifier, got {}",
            answer.body
        );
    }
}

/// RULE (the parameter half, continued): the refusal comes BEFORE the operation resolves anything,
/// so a request short of a value is refused the same way whether or not the contact it addresses
/// exists — and it writes nothing.
///
/// The rows span the instance a request can address: one this account does not hold and a live one.
#[tokio::test]
async fn a_parameter_short_of_a_value_is_refused_ahead_of_every_lookup() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("mandatory-parameter"))
        .await;

    for (case, addressed) in [
        ("an instance this account does not hold", ABSENT_ID),
        ("a live instance", instance_id.as_str()),
    ] {
        for (form, attributes) in [("no entry", json!({})), ("null", Value::Null)] {
            let case = format!("{case}, with an attribute map of {form}");
            let answer = connect
                .attribute_update(json!({
                    "InstanceId": addressed,
                    "InitialContactId": ABSENT_ID,
                    "Attributes": attributes,
                }))
                .await;
            let sentence = sentence_of(&answer.body);
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (400, MISSING_PARAMETER_SHAPE),
                "case {case:?}: expected HTTP 400 {MISSING_PARAMETER_SHAPE}, got {} {:?} {}",
                answer.status,
                answer.error_code,
                answer.body
            );
            assert_eq!(
                sentence, "Missing mandatory parameter ContactAttributes",
                "case {case:?}: expected the parameter named, got {sentence:?}"
            );
        }
    }

    // The live instance is untouched: it still reads back.
    let read = connect
        .send_answer("GET", &format!("/instance/{instance_id}"), None)
        .await;
    assert_eq!(
        read.status, 200,
        "the live instance is still readable, got {} {}",
        read.status, read.body
    );
}

/// RULE (the document half): every refusal of this operation names its shape in
/// `x-amzn-errortype` and never in the body, which carries the error shape's own modelled members
/// and nothing else — so the not-found, which this plane states no sentence for, is an EMPTY JSON
/// object, while a refusal the service words carries that sentence.
///
/// The rows span every refusal class this operation answers: both reasons nothing resolves, a
/// parameter carrying no value, a key the attribute map may not carry, and a body the layer in
/// front of the operation could not read.
#[tokio::test]
async fn the_document_a_refusal_carries_names_no_shape_and_states_only_what_the_service_said() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("refusal-documents"))
        .await;

    // (case, the body, the status, the shape the header names, the sentence the document carries)
    let rows: Vec<(&str, Value, u16, &str, Option<String>)> = vec![
        (
            "an instance this account does not hold",
            json!({ "InstanceId": ABSENT_ID, "InitialContactId": ABSENT_ID, "Attributes": { "tier": "gold" } }),
            404,
            NOT_FOUND_SHAPE,
            None,
        ),
        (
            "a live instance holding no such contact",
            json!({ "InstanceId": instance_id, "InitialContactId": ABSENT_ID, "Attributes": { "tier": "gold" } }),
            404,
            NOT_FOUND_SHAPE,
            None,
        ),
        (
            "an attribute map that supplies nothing",
            json!({ "InstanceId": instance_id, "InitialContactId": ABSENT_ID, "Attributes": {} }),
            400,
            MISSING_PARAMETER_SHAPE,
            Some("Missing mandatory parameter ContactAttributes".to_string()),
        ),
        (
            "an attribute key the map may not carry",
            json!({ "InstanceId": instance_id, "InitialContactId": ABSENT_ID, "Attributes": { "order key": "A-1" } }),
            400,
            INVALID_PARAMETER_SHAPE,
            None,
        ),
        (
            "a body the layer in front of the operation could not read",
            json!({ "InstanceId": instance_id, "InitialContactId": ABSENT_ID }),
            400,
            body_rejection_shape(),
            Some(service_common::front_door::INVALID_REQUEST_BODY.to_string()),
        ),
    ];

    for (case, body, status, shape, sentence) in rows {
        let answer = connect.attribute_update(body).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (status, shape),
            "case {case:?}: expected HTTP {status} {shape}, got {} {:?} {}",
            answer.status,
            answer.error_code,
            answer.body
        );
        assert!(
            answer.body.get("__type").is_none(),
            "case {case:?}: the shape is named in the header alone, got {}",
            answer.body
        );
        match sentence {
            Some(wanted) => {
                let stated = sentence_of(&answer.body);
                assert_eq!(
                    stated, wanted,
                    "case {case:?}: expected {wanted:?}, got {stated:?}"
                );
            }
            None if status == 404 => assert_eq!(
                answer.body,
                json!({}),
                "case {case:?}: expected an empty document, got {}",
                answer.body
            ),
            None => assert!(
                !sentence_of(&answer.body).is_empty(),
                "case {case:?}: expected the service's own sentence, got {}",
                answer.body
            ),
        }
    }
}
