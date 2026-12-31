// SPDX-License-Identifier: CC0-1.0

//! What a send answers for an attribute whose TYPE it cannot read and for one that supplied
//! more than one value, driven over the wire (`POST /` with `X-Amz-Target:
//! AmazonSQS.<Operation>`, and the same calls on this endpoint's AWS Query surface) through
//! the shared harness in [`super::support`].
//!
//! The rules asserted here, each over a TABLE of inputs rather than one example:
//!
//! 1. **An attribute whose `DataType` the request states nowhere states the empty type, and a
//!    send carrying one is refused `InvalidParameterValue` naming THAT ATTRIBUTE** — "name,
//!    type, value and the message body must not be empty or null"
//!    (`MessageAttributeValue`), so leaving the member out says exactly what supplying it
//!    empty says, and the refusal is about the attribute at fault rather than about a request
//!    parameter the call could not read.
//! 2. **One `SendMessageBatch` entry carrying such an attribute fails ALONE**, in its own
//!    result entry with `SenderFault` true and the sentence the single-message call answers,
//!    while every well-formed sibling is enqueued and delivered.
//! 3. **An attribute supplying BOTH value fields has no single value**, which is what its
//!    refusal states — the fault is how many values it supplied, not which field the declared
//!    type reads.
//! 4. **A custom label is the sender's own text after the FIRST period**: a published prefix
//!    followed by a period and anything is taken and comes back as sent, and only a type whose
//!    prefix is not one of the published three is refused for its prefix.
//!
//! The rows span what each rule generalises over: both attribute maps, each published type
//! prefix, bare and labelled, every way a value can be supplied (string, binary, none, both),
//! several attribute names, each position a faulty entry can take in a batch, and both request
//! forms this endpoint serves.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    attribute_count, call, create_ok, emulator, error_code, message_of, messages, ok, query_call,
    query_document, QueryField,
};

/// The class a value this API will not take is refused under, with its status.
const REFUSAL: (u16, &str) = (400, "InvalidParameterValue");

/// What a refusal calls an attribute supplied in each of the two maps, where the sentence
/// OPENS with it. Spelled out here rather than imported, so a drifting constant in the service
/// cannot make a row pass.
const USER_WORDING: &str = "Message (user) attribute";
const SYSTEM_WORDING: &str = "Message system attribute";

/// The one name `MessageSystemAttributeNameForSends` publishes, which is the only name the
/// system map admits.
const SYSTEM_NAME: &str = "AWSTraceHeader";

/// The sentence an attribute that stated no type earns.
fn no_type_sentence(wording: &str, name: &str) -> String {
    format!("{wording} '{name}' must contain a non-empty attribute type.")
}

/// The sentence an attribute that supplied two values earns.
fn single_value_sentence(wording: &str, name: &str) -> String {
    format!("{wording} '{name}' must have a single value.")
}

/// The sentence a type whose prefix is none of the published three earns.
fn invalid_prefix_sentence(name: &str) -> String {
    format!(
        "The type of message (user) attribute '{name}' is invalid. You must use only the \
         following supported type prefixes: Binary, Number, String."
    )
}

/// A `SendMessage` carrying `attributes` on `member`, for a row that states one map or the
/// other.
fn send(url: &str, member: &str, attributes: Value) -> Value {
    json!({
        "QueueUrl": url,
        "MessageBody": "payload",
        member.to_string(): attributes,
    })
}

/// RULE 1: an attribute whose type the request states nowhere, and one stating it empty, are
/// one and the same attribute — refused for the type it does not carry, naming the attribute.
#[tokio::test]
async fn an_attribute_stating_no_type_is_refused_for_the_type_it_does_not_carry() {
    let router = emulator();
    let url = create_ok(&router, "untyped-attributes", &json!({})).await;

    // (case, the map member, the attribute's name, the attribute as sent, the wording the
    // sentence opens with)
    let rows: Vec<(&str, &str, &str, Value, &str)> = vec![
        (
            "no type beside a string value",
            "MessageAttributes",
            "colour",
            json!({ "StringValue": "red" }),
            USER_WORDING,
        ),
        (
            "no type beside a binary value",
            "MessageAttributes",
            "colour",
            json!({ "BinaryValue": "3q2+7w==" }),
            USER_WORDING,
        ),
        (
            "no type and no value at all",
            "MessageAttributes",
            "colour",
            json!({}),
            USER_WORDING,
        ),
        (
            "a type stated empty beside a string value",
            "MessageAttributes",
            "colour",
            json!({ "DataType": "", "StringValue": "red" }),
            USER_WORDING,
        ),
        (
            "a type stated empty beside a binary value",
            "MessageAttributes",
            "colour",
            json!({ "DataType": "", "BinaryValue": "3q2+7w==" }),
            USER_WORDING,
        ),
        (
            "no type under another name",
            "MessageAttributes",
            "order.id",
            json!({ "StringValue": "A-1" }),
            USER_WORDING,
        ),
        (
            "no type under a long name",
            "MessageAttributes",
            "measurement-of_the.size",
            json!({ "StringValue": "7" }),
            USER_WORDING,
        ),
        (
            "no type on a system attribute",
            "MessageSystemAttributes",
            SYSTEM_NAME,
            json!({ "StringValue": "Root=1-5759e988-bd862e3fe1be46a994272793" }),
            SYSTEM_WORDING,
        ),
        (
            "a type stated empty on a system attribute",
            "MessageSystemAttributes",
            SYSTEM_NAME,
            json!({ "DataType": "", "StringValue": "Root=1-5759e988-bd862e3fe1be46a994272793" }),
            SYSTEM_WORDING,
        ),
    ];

    for (case, member, name, value, wording) in rows {
        let body = send(&url, member, json!({ name.to_string(): value }));
        let (status, answer) = call(&router, "SendMessage", &body).await;
        let expected = no_type_sentence(wording, name);
        assert_eq!(
            (status, error_code(&answer), message_of(&answer)),
            (REFUSAL.0, REFUSAL.1.to_string(), expected.clone()),
            "case {case}: expected a {} {} reading {expected:?}, got {status} with {answer}",
            REFUSAL.0,
            REFUSAL.1
        );
    }

    let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
    assert_eq!(
        held, 0,
        "case after every refusal: no refused message may be enqueued, got {held}"
    );
}

/// The same rule on the AWS Query request form, where an attribute states its type as a
/// dotted key: a prefix carrying a value and no type key draws the refusal the JSON form
/// draws, and so does one whose type key is bound with nothing.
#[tokio::test]
async fn a_query_form_attribute_stating_no_type_is_refused_the_same_way() {
    let router = emulator();
    let url = create_ok(&router, "untyped-attributes-query", &json!({})).await;

    // (case, the attribute's form fields)
    let rows: Vec<(&str, Vec<QueryField>)> = vec![
        (
            "no type key at all",
            vec![
                ("MessageAttribute.1.Name", "colour".to_string()),
                ("MessageAttribute.1.Value.StringValue", "red".to_string()),
            ],
        ),
        (
            "a type key bound with nothing",
            vec![
                ("MessageAttribute.1.Name", "colour".to_string()),
                ("MessageAttribute.1.Value.StringValue", "red".to_string()),
                ("MessageAttribute.1.Value.DataType", String::new()),
            ],
        ),
        (
            "no type key beside a binary value",
            vec![
                ("MessageAttribute.1.Name", "colour".to_string()),
                (
                    "MessageAttribute.1.Value.BinaryValue",
                    "3q2+7w==".to_string(),
                ),
            ],
        ),
    ];

    for (case, attribute) in rows {
        let mut fields: Vec<QueryField> = vec![
            ("QueueUrl", url.clone()),
            ("MessageBody", "payload".to_string()),
        ];
        fields.extend(attribute);
        let answer = query_call(&router, "SendMessage", &fields).await;
        let document = query_document(&answer, case);
        let expected = no_type_sentence(USER_WORDING, "colour");
        assert_eq!(
            (
                answer.status,
                document["Error"]["Code"].as_str().unwrap_or_default(),
                document["Error"]["Message"].as_str().unwrap_or_default(),
            ),
            (REFUSAL.0, REFUSAL.1, expected.as_str()),
            "case {case}: expected a {} {} reading {expected:?}, got {} with {}",
            REFUSAL.0,
            REFUSAL.1,
            answer.status,
            answer.body
        );
    }

    let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
    assert_eq!(
        held, 0,
        "case after every refusal: no refused message may be enqueued, got {held}"
    );
}

/// RULE 2: the entry carrying the faulty attribute fails on its own, and its siblings are
/// enqueued and delivered.
///
/// The rows differ along WHAT the attribute leaves out — its type, its value, its name — and
/// along where in the batch the faulty entry sits.
#[tokio::test]
async fn a_batch_entry_with_an_incomplete_attribute_fails_alone() {
    // (case, the faulty attribute map, the sentence the entry carries, the entry's
    // zero-based place in a three-entry batch)
    let rows: Vec<(&str, Value, String, usize)> = vec![
        (
            "an attribute with no type, first",
            json!({ "colour": { "StringValue": "red" } }),
            no_type_sentence(USER_WORDING, "colour"),
            0,
        ),
        (
            "an attribute with no type, in the middle",
            json!({ "colour": { "StringValue": "red" } }),
            no_type_sentence(USER_WORDING, "colour"),
            1,
        ),
        (
            "an attribute with no type, last",
            json!({ "colour": { "StringValue": "red" } }),
            no_type_sentence(USER_WORDING, "colour"),
            2,
        ),
        (
            "an attribute with an empty type",
            json!({ "colour": { "DataType": "", "StringValue": "red" } }),
            no_type_sentence(USER_WORDING, "colour"),
            1,
        ),
        (
            "an attribute with no value",
            json!({ "colour": { "DataType": "String" } }),
            format!("{USER_WORDING} 'colour' must contain a non-empty value of type 'String'."),
            1,
        ),
        (
            "an attribute with no name",
            json!({ "": { "DataType": "String", "StringValue": "red" } }),
            "The request must contain non-empty message (user) attribute names.".to_string(),
            1,
        ),
    ];

    for (row, (case, attributes, sentence, faulty_at)) in rows.into_iter().enumerate() {
        let router = emulator();
        let url = create_ok(&router, &format!("batch-untyped-{row}"), &json!({})).await;
        let entries: Vec<Value> = (0..3)
            .map(|position| {
                let id = format!("e{position}");
                if position == faulty_at {
                    json!({
                        "Id": id,
                        "MessageBody": format!("body-{position}"),
                        "MessageAttributes": attributes,
                    })
                } else {
                    json!({
                        "Id": id,
                        "MessageBody": format!("body-{position}"),
                        "MessageAttributes": {
                            "colour": { "DataType": "String", "StringValue": "green" },
                        },
                    })
                }
            })
            .collect();

        let answer = ok(
            &router,
            "SendMessageBatch",
            json!({ "QueueUrl": &url, "Entries": entries }),
        )
        .await;

        let taken: Vec<String> = answer["Successful"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|entry| entry["Id"].as_str().unwrap_or_default().to_string())
            .collect();
        let expected_taken: Vec<String> = (0..3)
            .filter(|position| *position != faulty_at)
            .map(|position| format!("e{position}"))
            .collect();
        assert_eq!(
            taken, expected_taken,
            "case {case}: expected every well-formed sibling sent, got {answer}"
        );

        let failed: Vec<(String, String, bool, String)> = answer["Failed"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|entry| {
                (
                    entry["Id"].as_str().unwrap_or_default().to_string(),
                    entry["Code"].as_str().unwrap_or_default().to_string(),
                    entry["SenderFault"].as_bool().unwrap_or_default(),
                    entry["Message"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        assert_eq!(
            failed,
            vec![(
                format!("e{faulty_at}"),
                REFUSAL.1.to_string(),
                true,
                sentence.clone()
            )],
            "case {case}: expected the faulty entry alone to fail, got {answer}"
        );

        // The siblings are not merely reported sent: they are in the queue and come back.
        let delivered = delivered_bodies(&router, &url, 2).await;
        let expected_bodies: Vec<String> = (0..3)
            .filter(|position| *position != faulty_at)
            .map(|position| format!("body-{position}"))
            .collect();
        assert_eq!(
            delivered, expected_bodies,
            "case {case}: expected the siblings delivered, got {delivered:?}"
        );
    }
}

/// The bodies of the messages the queue hands over, sorted, once `count` of them have been
/// received.
async fn delivered_bodies(router: &MultiServiceRouter, url: &str, count: usize) -> Vec<String> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({"QueueUrl": url, "MaxNumberOfMessages": count}),
    )
    .await;
    let mut bodies: Vec<String> = messages(&reply)
        .iter()
        .map(|message| message["Body"].as_str().unwrap_or_default().to_string())
        .collect();
    bodies.sort();
    bodies
}

/// RULE 3: an attribute that supplied both value fields has no single value, whichever type
/// it declared and whichever map it arrived in.
#[tokio::test]
async fn an_attribute_supplying_both_value_fields_has_no_single_value() {
    let router = emulator();
    let url = create_ok(&router, "two-valued-attributes", &json!({})).await;

    // (case, the declared type, the map member, the attribute's name, the wording)
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "a String carrying both",
            "String",
            "MessageAttributes",
            "payload",
            USER_WORDING,
        ),
        (
            "a Number carrying both",
            "Number",
            "MessageAttributes",
            "payload",
            USER_WORDING,
        ),
        (
            "a Binary carrying both",
            "Binary",
            "MessageAttributes",
            "payload",
            USER_WORDING,
        ),
        (
            "a labelled String carrying both",
            "String.custom",
            "MessageAttributes",
            "order.id",
            USER_WORDING,
        ),
        (
            "a system attribute carrying both",
            "String",
            "MessageSystemAttributes",
            SYSTEM_NAME,
            SYSTEM_WORDING,
        ),
    ];

    for (case, data_type, member, name, wording) in rows {
        let value = json!({
            "DataType": data_type,
            "StringValue": "a",
            "BinaryValue": "3q2+7w==",
        });
        let body = send(&url, member, json!({ name.to_string(): value }));
        let (status, answer) = call(&router, "SendMessage", &body).await;
        let expected = single_value_sentence(wording, name);
        assert_eq!(
            (status, error_code(&answer), message_of(&answer)),
            (REFUSAL.0, REFUSAL.1.to_string(), expected.clone()),
            "case {case}: expected a {} {} reading {expected:?}, got {status} with {answer}",
            REFUSAL.0,
            REFUSAL.1
        );
    }

    let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
    assert_eq!(
        held, 0,
        "case after every refusal: no refused message may be enqueued, got {held}"
    );
}

/// RULE 4: the type's PREFIX is what this API reads; everything after the first period is the
/// sender's own label and is stored as sent.
///
/// Source: `smithy_query(query="doc", shape="com.amazonaws.sqs#MessageAttributeValue",
/// member="DataType",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`
/// — "Amazon SQS supports the following logical data types: String, Number, and Binary" and
/// "you can also append custom labels". The three prefixes and the labelled forms are written
/// out here rather than imported, so a drifting constant in the service cannot make a row
/// pass.
#[tokio::test]
async fn a_custom_label_is_the_senders_own_text_after_the_first_period() {
    let router = emulator();
    let url = create_ok(&router, "labelled-types", &json!({})).await;

    // (case, the declared type, whether the send is served)
    let rows: &[(&str, &str, bool)] = &[
        ("a label on String", "String.ify", true),
        ("a label on Number", "Number.s", true),
        ("a label on Binary", "Binary.Data", true),
        ("a label opening on a period", "String..x", true),
        ("two label segments", "String.custom.v2", true),
        ("a label of punctuation", "Number.price(eur)", true),
        ("a prefix run into a label", "Stringify", false),
        ("another prefix run into a label", "Numbers", false),
        ("a third prefix run into a label", "BinaryData", false),
        ("a period with no label after it", "String.", false),
    ];

    let mut served: Vec<(String, String)> = Vec::new();
    for (index, (case, data_type, taken)) in rows.iter().enumerate() {
        let name = format!("shape{index}");
        // A `Binary` prefix carries its value in `BinaryValue`, every other in `StringValue`.
        let value = if data_type.starts_with("Binary") {
            json!({ "DataType": data_type, "BinaryValue": "3q2+7w==" })
        } else if data_type.starts_with("Number") {
            json!({ "DataType": data_type, "StringValue": "12.5" })
        } else {
            json!({ "DataType": data_type, "StringValue": "text" })
        };
        let body = send(
            &url,
            "MessageAttributes",
            json!({ name.clone(): value.clone() }),
        );
        let (status, answer) = call(&router, "SendMessage", &body).await;
        if *taken {
            assert_eq!(
                status, 200,
                "case {case}: expected the send to be served, got {status} with {answer}"
            );
            served.push((name.clone(), (*data_type).to_string()));
            continue;
        }
        let expected = invalid_prefix_sentence(&name);
        assert_eq!(
            (status, error_code(&answer), message_of(&answer)),
            (REFUSAL.0, REFUSAL.1.to_string(), expected.clone()),
            "case {case}: expected a {} {} reading {expected:?}, got {status} with {answer}",
            REFUSAL.0,
            REFUSAL.1
        );
    }

    // Every served type comes back on the receive exactly as it was sent: the label is the
    // sender's text and the queue keeps it.
    let reply = ok(
        &router,
        "ReceiveMessage",
        json!({
            "QueueUrl": &url,
            "MaxNumberOfMessages": 10,
            "MessageAttributeNames": ["All"],
        }),
    )
    .await;
    let delivered = messages(&reply);
    assert_eq!(
        delivered.len(),
        served.len(),
        "case the served sends: expected {} messages, got {delivered:?}",
        served.len()
    );
    for (name, data_type) in &served {
        let found = delivered.iter().find_map(|message| {
            message["MessageAttributes"]
                .get(name)
                .and_then(|attribute| attribute["DataType"].as_str())
        });
        assert_eq!(
            found,
            Some(data_type.as_str()),
            "case the type {data_type}: expected it back as sent under {name}, got {found:?}"
        );
    }
}
