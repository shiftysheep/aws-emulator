// SPDX-License-Identifier: CC0-1.0

//! What a value supplied in `MessageSystemAttributes` has to look like, driven over the wire
//! (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! The rule under test: a message system attribute's value is judged against the rules of
//! the data type the request DECLARED for it — the same rules a sender's own message
//! attribute is judged by, since `MessageSystemAttributeValue` declares the same three
//! logical data types ("for the Number data type, you must use StringValue"), says "for
//! string data types, the Value attribute has the same restrictions on the content as the
//! message body" and says "Name, type, value and the message body must not be empty or
//! null" — so the refusal names the rule that value broke, with the map it was supplied for
//! and the attribute's own name taken from the request. A `Number`-declared value that is not
//! a number is therefore a failed numeric CAST, not a missing value, and the missing-value
//! sentence is left to a value that is absent or holds no byte for the type it declares.
//!
//! The rows span what the rule generalises over: the declared TYPE (each of the three
//! logical types, bare and with a custom label, and one that is no type of this API), WHICH
//! rule the value breaks (absent, empty, in the field another type names, not a number, past
//! the published precision, past the published magnitude, holding a character the API does
//! not admit), and the OPERATION the attribute arrives on —
//! `SendMessage`, where the sentence lands in the answer's `message`, and one entry of
//! `SendMessageBatch`, where it lands in that entry's `Message`. The last test drives the
//! same cast rule through both attribute maps and several attribute names, so neither the
//! map's wording nor the name can be fixed text.
//!
//! Two faults of a system attribute's value are NOT rows here, because they are not refusals
//! of a value this class words: a value carried in one of the two list members the shape
//! reserves for future use is the operation not supporting list values at all
//! ([`super::attribute_list_values`]), and a `DataType` the request states nowhere or states
//! empty is refused for the type it does not carry
//! ([`super::attribute_type_and_value_count`]).

use serde_json::{json, Value};

use super::support::{attribute_count, call, create_ok, emulator, error_code, message_of, ok};

/// The one name `MessageSystemAttributeNameForSends` publishes, which is the only name a
/// send may supply the map under.
const NAME: &str = "AWSTraceHeader";

/// A valid X-Ray trace header string — the content the attribute carries, used here as text
/// that is perfectly good and still not a number.
const TRACE_HEADER: &str =
    "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1";

/// The refusal class a value this service will not take is reported under: HTTP 400
/// `InvalidParameterValue` on the single-message path, and the same code in the failed
/// entry on the batch path.
const REFUSAL: (u16, &str) = (400, "InvalidParameterValue");

/// The sentence a value declared with a numeric type that is not a number earns.
fn cannot_cast(map: &str, name: &str) -> String {
    format!("Can't cast the value of message {map} attribute '{name}' to a number.")
}

/// The sentence a value that is absent or holds no byte earns, naming the type as SUBMITTED.
fn missing_value(declared: &str) -> String {
    format!("Message system attribute '{NAME}' must contain a non-empty value of type '{declared}'.")
}

/// The sentence a value supplied in the field another type names earns, naming the BASE type
/// the attribute declared and the field that type's values travel in.
fn wrong_field(base: &str, field: &str) -> String {
    format!("Message system attribute '{NAME}' with type '{base}' must use field '{field}'.")
}

/// Every row: the case, the value supplied for [`NAME`], and the sentence the refusal has to
/// carry on both paths.
///
/// The published bounds the `Number` rows walk are the Amazon SQS Developer Guide's message
/// attribute data types: "a number can have up to 38 digits of precision, and it must be
/// within the range -10^128 to 10^126". The character set the text row breaks is the one
/// `SendMessage` publishes for a message body.
fn rows() -> Vec<(&'static str, Value, String)> {
    vec![
        (
            "a Number declared with text that is not a number",
            json!({ "DataType": "Number", "StringValue": "not-a-number" }),
            cannot_cast("system", NAME),
        ),
        (
            "a Number declared with the trace header itself",
            json!({ "DataType": "Number", "StringValue": TRACE_HEADER }),
            cannot_cast("system", NAME),
        ),
        (
            "a Number declared with a half-written exponent",
            json!({ "DataType": "Number", "StringValue": "1e" }),
            cannot_cast("system", NAME),
        ),
        (
            "a Number declared with a hexadecimal value",
            json!({ "DataType": "Number", "StringValue": "0x10" }),
            cannot_cast("system", NAME),
        ),
        (
            "a labelled Number declared with a comma for a point",
            json!({ "DataType": "Number.float", "StringValue": "12,5" }),
            cannot_cast("system", NAME),
        ),
        (
            "a Number one digit past the published precision",
            json!({ "DataType": "Number", "StringValue": "1".repeat(39) }),
            format!(
                "Message system attribute '{NAME}' number value [{}] must contain fewer than \
                 38 precision digits.",
                "1".repeat(39)
            ),
        ),
        (
            "a Number past the published magnitude",
            json!({ "DataType": "Number", "StringValue": "1e127" }),
            format!(
                "Message system attribute '{NAME}' number value [1e127] must be between \
                 10^-128 and 10^126."
            ),
        ),
        (
            "a Number declared with no value at all",
            json!({ "DataType": "Number" }),
            missing_value("Number"),
        ),
        (
            "a Number declared with an empty value",
            json!({ "DataType": "Number", "StringValue": "" }),
            missing_value("Number"),
        ),
        (
            "a String declared with no value at all",
            json!({ "DataType": "String" }),
            missing_value("String"),
        ),
        (
            "a String declared with an empty value",
            json!({ "DataType": "String", "StringValue": "" }),
            missing_value("String"),
        ),
        (
            "a labelled String declared with an empty value",
            json!({ "DataType": "String.xray", "StringValue": "" }),
            missing_value("String.xray"),
        ),
        (
            "a Binary declared with an empty value",
            json!({ "DataType": "Binary", "BinaryValue": "" }),
            missing_value("Binary"),
        ),
        (
            "a Binary declared with its value in the String field",
            json!({ "DataType": "Binary", "StringValue": "abc" }),
            wrong_field("Binary", "Binary"),
        ),
        (
            "a Number declared with its value in the Binary field",
            json!({ "DataType": "Number", "BinaryValue": "3q2+7w==" }),
            wrong_field("Number", "String"),
        ),
        (
            "a String declared with its value in the Binary field",
            json!({ "DataType": "String", "BinaryValue": "3q2+7w==" }),
            wrong_field("String", "String"),
        ),
        (
            "a type that is none of the three logical ones",
            json!({ "DataType": "Numeric", "StringValue": "1" }),
            format!(
                "The type of message system attribute '{NAME}' is invalid. You must use only \
                 the following supported type prefixes: Binary, Number, String."
            ),
        ),
        (
            "a String whose text holds a character the API does not admit",
            json!({ "DataType": "String", "StringValue": "Root=\u{0}" }),
            format!(
                "Message system attribute '{NAME}' value contains invalid binary character \
                 '#x0'. You must use only the following supported characters: #x9 | #xA | \
                 #xD | [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF]."
            ),
        ),
    ]
}

/// `SendMessage` refuses a system attribute value for the rule its DECLARED type breaks, and
/// enqueues nothing for it.
#[tokio::test]
async fn a_send_states_which_rule_a_system_attribute_value_broke() {
    let router = emulator();
    let url = create_ok(&router, "system-attribute-values", &json!({})).await;

    for (case, value, expected) in rows() {
        let (status, answer) = call(
            &router,
            "SendMessage",
            &json!({
                "QueueUrl": &url,
                "MessageBody": "payload",
                "MessageSystemAttributes": { NAME: value },
            }),
        )
        .await;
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

/// One `SendMessageBatch` entry is judged by the same rules and carries the same sentence in
/// its own `Message`, while the entry beside it is still sent.
#[tokio::test]
async fn a_batch_entry_carries_the_same_system_attribute_sentence() {
    let router = emulator();
    let url = create_ok(&router, "system-attribute-values-batched", &json!({})).await;

    for (index, (case, value, expected)) in rows().into_iter().enumerate() {
        let answer = ok(
            &router,
            "SendMessageBatch",
            json!({
                "QueueUrl": &url,
                "Entries": [
                    {
                        "Id": "refused",
                        "MessageBody": "payload",
                        "MessageSystemAttributes": { NAME: value },
                    },
                    {
                        "Id": "taken",
                        "MessageBody": "payload",
                        "MessageSystemAttributes": {
                            NAME: { "DataType": "String", "StringValue": TRACE_HEADER },
                        },
                    },
                ],
            }),
        )
        .await;

        let taken: Vec<String> = answer["Successful"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|entry| entry["Id"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            taken,
            vec!["taken".to_string()],
            "case {case}: only the entry whose value satisfies the rules is sent, got {answer}"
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
                "refused".to_string(),
                REFUSAL.1.to_string(),
                true,
                expected.clone()
            )],
            "case {case}: the refused entry must carry the sentence the single-message call \
             answers, got {answer}"
        );
        let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
        let wanted = i64::try_from(index + 1).unwrap_or_default();
        assert_eq!(
            held, wanted,
            "case {case}: only the taken entry of each batch may be enqueued, expected \
             {wanted}, got {held}"
        );
    }
}

/// The cast refusal's two variable parts come from the request: WHICH map the attribute was
/// supplied in and the attribute's own NAME. Driven through both maps, with the sender's map
/// carrying several names — the published system name is the only one its map admits, so the
/// name is varied where the API lets a request vary it.
#[tokio::test]
async fn the_cast_refusal_names_the_map_and_the_attribute_from_the_request() {
    let router = emulator();
    let url = create_ok(&router, "system-attribute-cast-wording", &json!({})).await;

    // `(case, the member the attribute is supplied on, the attribute's name, the map the
    // sentence names)`
    let rows: &[(&str, &str, &str, &str)] = &[
        ("the system map", "MessageSystemAttributes", NAME, "system"),
        ("the sender's map", "MessageAttributes", "N", "(user)"),
        (
            "the sender's map under another name",
            "MessageAttributes",
            "order.id",
            "(user)",
        ),
        (
            "the sender's map under a long name",
            "MessageAttributes",
            "measurement-of_the.size",
            "(user)",
        ),
    ];

    for (case, member, name, map) in rows {
        let (status, answer) = call(
            &router,
            "SendMessage",
            &json!({
                "QueueUrl": &url,
                "MessageBody": "payload",
                (*member): {
                    (*name): { "DataType": "Number", "StringValue": "not-a-number" },
                },
            }),
        )
        .await;
        let expected = cannot_cast(map, name);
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
