// SPDX-License-Identifier: CC0-1.0

//! Which `DataType` a message system attribute may be DECLARED with, driven over the wire
//! (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! The rule under test: **the declared type decides what the attribute MEANS, not whether the
//! send is served.** `MessageSystemAttributeValue$DataType` is a required member documenting
//! the three logical types String, Number and Binary
//! (`smithy_query(query="shape",shape="MessageSystemAttributeValue")`), and the operation
//! models no error for a value that is not the thing the attribute carries. So a send whose
//! `AWSTraceHeader` declares any of the three and supplies a non-empty value of THAT type is
//! served: the attribute is folded into `MD5OfMessageSystemAttributes`, and only a value
//! declared `String` — that type exactly, since a custom label appended to it declares
//! something else — whose text the service reads as a trace header is surfaced on receipt. What
//! is refused is a value that is absent or holds no byte for the type it declares — and that
//! refusal names the DECLARED type, since the type the caller has to fill a value for is the
//! one it submitted.
//!
//! The rows span what the rule generalises over: each of the three logical types, a type
//! carrying a custom label, which FIELD the value travels in (`StringValue` for String and
//! Number, `BinaryValue` for Binary), the content of the value (a trace header, text that is
//! no trace header, a number, raw bytes) and, on the refusal side, which value member is
//! empty or missing.

use hex::encode as hex_encode;
use md5::{Digest, Md5};
use serde_json::{json, Value};

use super::support::{
    attribute_count, attribute_digest_encoding, call, create_ok, emulator, error_code, message_of,
    messages, ok, BINARY_TRANSPORT, STRING_TRANSPORT,
};

/// The one name `MessageSystemAttributeNameForSends` publishes.
const NAME: &str = "AWSTraceHeader";

/// A valid X-Ray trace header string — the content the attribute carries.
const TRACE_HEADER: &str =
    "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1";

/// The refusal class a value this service will not take is reported under.
const REFUSAL: (u16, &str) = (400, "InvalidParameterValue");

/// The digest Amazon SQS reports for ONE attribute: the published encoding
/// ([`super::support::attribute_digest_encoding`]) under MD5.
fn digest_of(name: &str, data_type: &str, transport: u8, value: &[u8]) -> String {
    hex_encode(Md5::digest(attribute_digest_encoding(
        name, data_type, transport, value,
    )))
}

/// The sentence a value that is absent or holds no byte earns, naming the type as SUBMITTED.
fn missing_value(declared: &str) -> String {
    format!("Message system attribute '{NAME}' must contain a non-empty value of type '{declared}'.")
}

/// One accepted row: the case, the declared type, the value as the request writes it, the
/// bytes the digest covers, the transport byte, and the trace header a receive must report
/// (`None` where the attribute carries none).
struct Accepted {
    case: &'static str,
    data_type: &'static str,
    supplied: Value,
    digested: Vec<u8>,
    transport: u8,
    delivered: Option<&'static str>,
}

/// Every accepted row. The base64 the `Binary` rows write is spelled beside the bytes it
/// stands for, so the digest is taken over the bytes the service stores rather than over the
/// text the request wrote them as.
fn accepted_rows() -> Vec<Accepted> {
    vec![
        Accepted {
            case: "a String-typed trace header",
            data_type: "String",
            supplied: json!({ "DataType": "String", "StringValue": TRACE_HEADER }),
            digested: TRACE_HEADER.as_bytes().to_vec(),
            transport: STRING_TRANSPORT,
            delivered: Some(TRACE_HEADER),
        },
        Accepted {
            case: "a String type carrying a custom label",
            data_type: "String.xray",
            supplied: json!({ "DataType": "String.xray", "StringValue": TRACE_HEADER }),
            digested: TRACE_HEADER.as_bytes().to_vec(),
            transport: STRING_TRANSPORT,
            delivered: None,
        },
        Accepted {
            case: "a String-typed value that is no trace header",
            data_type: "String",
            supplied: json!({ "DataType": "String", "StringValue": "not-a-trace" }),
            digested: b"not-a-trace".to_vec(),
            transport: STRING_TRANSPORT,
            delivered: None,
        },
        Accepted {
            case: "a Number-typed value",
            data_type: "Number",
            supplied: json!({ "DataType": "Number", "StringValue": "1024" }),
            digested: b"1024".to_vec(),
            transport: STRING_TRANSPORT,
            delivered: None,
        },
        Accepted {
            case: "a negative Number-typed value",
            data_type: "Number",
            supplied: json!({ "DataType": "Number", "StringValue": "-3.5" }),
            digested: b"-3.5".to_vec(),
            transport: STRING_TRANSPORT,
            delivered: None,
        },
        Accepted {
            case: "a Number type carrying a custom label",
            data_type: "Number.bytes",
            supplied: json!({ "DataType": "Number.bytes", "StringValue": "1024" }),
            digested: b"1024".to_vec(),
            transport: STRING_TRANSPORT,
            delivered: None,
        },
        Accepted {
            // "YWJj" is the base64 of the three bytes `abc`.
            case: "a Binary-typed value of several bytes",
            data_type: "Binary",
            supplied: json!({ "DataType": "Binary", "BinaryValue": "YWJj" }),
            digested: b"abc".to_vec(),
            transport: BINARY_TRANSPORT,
            delivered: None,
        },
        Accepted {
            // "AA==" is the base64 of one zero byte: the smallest non-empty value there is.
            case: "a Binary-typed value of one byte",
            data_type: "Binary",
            supplied: json!({ "DataType": "Binary", "BinaryValue": "AA==" }),
            digested: vec![0],
            transport: BINARY_TRANSPORT,
            delivered: None,
        },
        Accepted {
            // "Um9vdA==" is the base64 of the four bytes `Root`.
            case: "a Binary type carrying a custom label",
            data_type: "Binary.gz",
            supplied: json!({ "DataType": "Binary.gz", "BinaryValue": "Um9vdA==" }),
            digested: b"Root".to_vec(),
            transport: BINARY_TRANSPORT,
            delivered: None,
        },
    ]
}

/// A system attribute declaring any of the three logical types with a non-empty value of that
/// type is SENT: the send answers 200, the attribute is folded into
/// `MD5OfMessageSystemAttributes`, and only a `String`-typed value the service reads as a
/// trace header comes back on a receive that selects it.
#[tokio::test]
async fn a_non_string_declared_trace_header_is_sent_and_digested() {
    let router = emulator();
    let url = create_ok(&router, "declared-system-attribute-types", &json!({})).await;

    for row in accepted_rows() {
        let Accepted {
            case,
            data_type,
            supplied,
            digested,
            transport,
            delivered,
        } = row;
        let (status, answer) = call(
            &router,
            "SendMessage",
            &json!({
                "QueueUrl": &url,
                "MessageBody": "payload",
                "MessageSystemAttributes": { NAME: supplied },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: expected the send to be served, got {status} with {answer}"
        );
        let expected_digest = digest_of(NAME, data_type, transport, &digested);
        assert_eq!(
            answer["MD5OfMessageSystemAttributes"].as_str(),
            Some(expected_digest.as_str()),
            "case {case}: expected MD5OfMessageSystemAttributes {expected_digest}, got {answer}"
        );

        let received = messages(
            &ok(
                &router,
                "ReceiveMessage",
                json!({
                    "QueueUrl": &url,
                    "MessageSystemAttributeNames": ["All"],
                }),
            )
            .await,
        );
        assert_eq!(
            received.len(),
            1,
            "case {case}: expected the one sent message, got {received:?}"
        );
        let reported = received[0]["Attributes"][NAME].as_str();
        assert_eq!(
            reported, delivered,
            "case {case}: expected the receive to report {delivered:?} for {NAME}, got \
             {reported:?}"
        );
        let _ = ok(
            &router,
            "DeleteMessage",
            json!({
                "QueueUrl": &url,
                "ReceiptHandle": received[0]["ReceiptHandle"].as_str().unwrap_or_default(),
            }),
        )
        .await;
    }

    let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
    assert_eq!(
        held, 0,
        "case after every send was consumed: the queue holds nothing, got {held}"
    );
}

/// A value that is absent or holds no byte for the type it declares is refused, and the
/// refusal names the type the REQUEST declared rather than the one the attribute's content is
/// read from.
#[tokio::test]
async fn the_empty_value_refusal_names_the_declared_type() {
    let router = emulator();
    let url = create_ok(&router, "empty-system-attribute-values", &json!({})).await;

    // (case, the value supplied, the type the sentence must name)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "an empty Binary value",
            json!({ "DataType": "Binary", "BinaryValue": "" }),
            "Binary",
        ),
        (
            "an empty labelled Binary value",
            json!({ "DataType": "Binary.gz", "BinaryValue": "" }),
            "Binary.gz",
        ),
        (
            "a Binary declaring no value at all",
            json!({ "DataType": "Binary" }),
            "Binary",
        ),
        (
            "an empty String value",
            json!({ "DataType": "String", "StringValue": "" }),
            "String",
        ),
        (
            "a String declaring no value at all",
            json!({ "DataType": "String" }),
            "String",
        ),
        (
            "an empty labelled String value",
            json!({ "DataType": "String.xray", "StringValue": "" }),
            "String.xray",
        ),
        (
            "an empty Number value",
            json!({ "DataType": "Number", "StringValue": "" }),
            "Number",
        ),
        (
            "a Number declaring no value at all",
            json!({ "DataType": "Number" }),
            "Number",
        ),
    ];

    for (case, supplied, declared) in rows {
        let (status, answer) = call(
            &router,
            "SendMessage",
            &json!({
                "QueueUrl": &url,
                "MessageBody": "payload",
                "MessageSystemAttributes": { NAME: supplied },
            }),
        )
        .await;
        let expected = missing_value(declared);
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
