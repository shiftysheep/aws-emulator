// SPDX-License-Identifier: CC0-1.0

//! The ceilings the message broker puts on a message request, end to end over HTTP through
//! the router this service mounts in production.
//!
//! The rules these cases assert:
//!
//! * A message the broker will not take because its PAYLOAD is larger than the published
//!   quota is refused as an entity too large — `RequestEntityTooLargeException` (HTTP
//!   413), which tells a publisher to split or shrink the message — and not as a
//!   malformed request. The quota is measured inclusively: a payload of exactly the
//!   quota is taken, one byte more is refused, and a refused publish stores nothing. The
//!   refusal names the CEILING and nothing of the request that crossed it.
//! * A topic name is weighed against two INDEPENDENT ceilings on the PUBLISH path, each
//!   refused with `InvalidRequestException` (HTTP 400) carrying its own message naming
//!   its own limit: how many `/`-separated parts the name carries, and how many BYTES the
//!   whole name is (measured on the UTF-8 name, so a multi-byte character costs its bytes
//!   and not one). A name of legal depth is still weighed against the byte ceiling. The
//!   READ path draws a different conclusion from the same name: it resolves the topic as
//!   a store key, so a name no publish could store under is reported absent —
//!   `ResourceNotFoundException` (HTTP 404) — and not malformed. A string carrying an MQTT
//!   wildcard is the one exception, because it names no single topic to resolve at all:
//!   both paths refuse it (`super::refusal_wording` holds that rule).
//! * Every MQTT 5 message PROPERTY this API carries as a string — the content type and the
//!   response topic — reaches its receiver as an MQTT 5 property, which the broker bounds by
//!   BYTES: one past that ceiling is refused `InvalidRequestException` (HTTP 400) naming the
//!   property and the ceiling, before the message is taken, so a refused publish retains
//!   nothing and the read of that topic answers the absent retained message. The rule holds
//!   for every operation that delivers a message, so both are driven.
//!
//! Every limit is named by the crate (`state::MAX_PUBLISH_PAYLOAD_BYTES`,
//! `state::MAX_TOPIC_PARTS`, `state::MAX_TOPIC_BYTES`) and every message by the crate's
//! own renderer, so a case cannot drift from the rule the handler enforces. The tables
//! span what each rule generalises over — payload size, name length, character width,
//! part count — with a row at each published bound and one past it; the recorded case
//! that filed the issue is one row among them.

use crate::shadow_and_retained_message::{Answer, Harness};
use serde_json::Value;
use service_com_amazonaws_iotdataplane_iotmoonrakerservice::state::{
    payload_too_large, property_too_large, too_many_topic_bytes, too_many_topic_parts,
    CLIENT_NOT_FOUND, CONTENT_TYPE_PROPERTY, INVALID_TOPIC_FILTER, MAX_MESSAGE_PROPERTY_BYTES,
    MAX_PUBLISH_PAYLOAD_BYTES, MAX_TOPIC_BYTES, MAX_TOPIC_PARTS, RESPONSE_TOPIC_PROPERTY,
};

/// Percent-encode `value` for one URI component: a `{topic}` path label carries no `/`
/// and no byte outside the unreserved ASCII set, so everything else travels
/// percent-encoded — which is how an SDK sends a topic name holding slashes or UTF-8.
pub(crate) fn encode_component(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_' | '~') {
            encoded.push(ch);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Every topic the retained-message listing reports — the store's own view of what is
/// retained.
///
/// A second, independent witness that a refused publish retained nothing: the read of one
/// name answers absence, and the listing shows the same store from the other side.
pub(crate) async fn retained_topics(harness: &Harness) -> Vec<String> {
    let listed = harness.send("GET", "/retainedMessage", &[], Vec::new()).await;
    assert_eq!(
        listed.status,
        200,
        "expected the retained-message listing to answer 200, got {} with body {}",
        listed.status,
        String::from_utf8_lossy(&listed.body)
    );
    listed
        .json()
        .get("retainedTopics")
        .and_then(Value::as_array)
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| {
                    summary.get("topic").and_then(Value::as_str).map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `message` of a response body.
fn message(answer: &Answer) -> String {
    answer
        .json()
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One topic name, and what the broker does with it.
struct TopicCase {
    name: String,
    /// The topic as the handler sees it, before URI encoding.
    topic: String,
    /// `None` when the broker takes the name; otherwise the message it refuses it with.
    refusal: Option<String>,
}

/// A topic name of exactly `bytes` bytes carrying exactly [`MAX_TOPIC_PARTS`] parts, so
/// the byte rule can be exercised at legal depth.
fn parts_of_total_length(bytes: usize) -> String {
    let separators = MAX_TOPIC_PARTS - 1;
    let payload = bytes - separators;
    let per_part = payload / MAX_TOPIC_PARTS;
    let mut parts: Vec<String> = (1..MAX_TOPIC_PARTS).map(|_| "q".repeat(per_part)).collect();
    parts.push("r".repeat(payload - per_part * separators));
    let name = parts.join("/");
    assert_eq!(
        name.len(),
        bytes,
        "the case builder must produce a {bytes}-byte name, got {}",
        name.len()
    );
    name
}

/// A topic name of `parts` short `/`-separated parts.
fn name_of_parts(parts: usize) -> String {
    (0..parts)
        .map(|index| format!("p{index}"))
        .collect::<Vec<String>>()
        .join("/")
}

fn topic_cases() -> Vec<TopicCase> {
    let too_long = too_many_topic_bytes(MAX_TOPIC_BYTES);
    let too_deep = too_many_topic_parts(MAX_TOPIC_PARTS);
    let mut cases = vec![
        // The byte ceiling, at each published bound and past it.
        TopicCase {
            name: "a one-byte name".to_string(),
            topic: "a".to_string(),
            refusal: None,
        },
        TopicCase {
            name: "a name well inside the byte ceiling".to_string(),
            topic: "b".repeat(64),
            refusal: None,
        },
        TopicCase {
            name: "one byte below the ceiling".to_string(),
            topic: "c".repeat(MAX_TOPIC_BYTES - 1),
            refusal: None,
        },
        TopicCase {
            name: "exactly at the ceiling".to_string(),
            topic: "d".repeat(MAX_TOPIC_BYTES),
            refusal: None,
        },
        TopicCase {
            name: "one byte past the ceiling".to_string(),
            topic: "e".repeat(MAX_TOPIC_BYTES + 1),
            refusal: Some(too_long.clone()),
        },
        TopicCase {
            name: "far past the ceiling".to_string(),
            topic: "f".repeat(4 * MAX_TOPIC_BYTES),
            refusal: Some(too_long.clone()),
        },
        // The ceiling counts BYTES, not characters: a two-byte character costs two.
        TopicCase {
            name: "multi-byte characters exactly at the ceiling".to_string(),
            topic: "é".repeat(MAX_TOPIC_BYTES / 2),
            refusal: None,
        },
        TopicCase {
            name: "multi-byte characters past the ceiling in bytes, not in characters"
                .to_string(),
            topic: "é".repeat(MAX_TOPIC_BYTES / 2 + 1),
            refusal: Some(too_long.clone()),
        },
        // Depth and length are independent: a name at legal depth is still weighed
        // against the byte ceiling, and a short name against the part ceiling.
        TopicCase {
            name: "the maximum depth exactly at the byte ceiling".to_string(),
            topic: parts_of_total_length(MAX_TOPIC_BYTES),
            refusal: None,
        },
        TopicCase {
            name: "the maximum depth one byte past the byte ceiling".to_string(),
            topic: parts_of_total_length(MAX_TOPIC_BYTES + 1),
            refusal: Some(too_long),
        },
        TopicCase {
            name: "one part past the depth ceiling, well inside the byte ceiling"
                .to_string(),
            topic: name_of_parts(MAX_TOPIC_PARTS + 1),
            refusal: Some(too_deep.clone()),
        },
        TopicCase {
            name: "far past the depth ceiling".to_string(),
            topic: name_of_parts(3 * MAX_TOPIC_PARTS),
            refusal: Some(too_deep.clone()),
        },
        TopicCase {
            name: "past both ceilings, refused on the depth it crossed first".to_string(),
            topic: name_of_parts(MAX_TOPIC_PARTS + 1) + &"z".repeat(MAX_TOPIC_BYTES),
            refusal: Some(too_deep.clone()),
        },
        // A name carrying a wildcard is a FILTER and not a name at all.
        TopicCase {
            name: "a single-level wildcard".to_string(),
            topic: "sensors/+/temperature".to_string(),
            refusal: Some(INVALID_TOPIC_FILTER.to_string()),
        },
    ];
    // Every depth up to the ceiling is taken; the ceiling itself is inclusive.
    for parts in 1..=MAX_TOPIC_PARTS {
        cases.push(TopicCase {
            name: format!("{parts} part(s), inside the depth ceiling"),
            topic: name_of_parts(parts),
            refusal: None,
        });
    }
    cases
}

#[tokio::test]
async fn a_publish_topic_is_weighed_against_the_part_and_the_byte_ceiling() {
    let harness = Harness::new();

    for case in topic_cases() {
        let encoded = encode_component(&case.topic);
        let payload = format!("payload for {}", case.name).into_bytes();
        let answer = harness
            .publish(&encoded, 0, true, None, payload.clone())
            .await;
        match &case.refusal {
            None => {
                assert_eq!(
                    answer.status,
                    200,
                    "case {:?}: expected the broker to take a {}-byte, {}-part name, got {} \
                     with body {}",
                    case.name,
                    case.topic.len(),
                    case.topic.split('/').count(),
                    answer.status,
                    String::from_utf8_lossy(&answer.body)
                );
                // Taken means STORED: the retained-message reader answers from the store.
                let read = harness.get_retained_message(&encoded).await;
                assert_eq!(
                    read.status,
                    200,
                    "case {:?}: expected the retained message to be readable, got {} with \
                     body {}",
                    case.name,
                    read.status,
                    String::from_utf8_lossy(&read.body)
                );
                assert_eq!(
                    read.json().get("topic").and_then(Value::as_str),
                    Some(case.topic.as_str()),
                    "case {:?}: expected the stored topic back, got {}",
                    case.name,
                    String::from_utf8_lossy(&read.body)
                );
            }
            Some(expected) => {
                assert_eq!(
                    answer.status,
                    400,
                    "case {:?}: expected 400 for a {}-byte, {}-part name, got {} with body {}",
                    case.name,
                    case.topic.len(),
                    case.topic.split('/').count(),
                    answer.status,
                    String::from_utf8_lossy(&answer.body)
                );
                assert_eq!(
                    answer.error_code(),
                    "InvalidRequestException",
                    "case {:?}: expected InvalidRequestException, got {}",
                    case.name,
                    String::from_utf8_lossy(&answer.body)
                );
                assert_eq!(
                    message(&answer),
                    *expected,
                    "case {:?}: expected the refusal naming its own limit, got {:?}",
                    case.name,
                    message(&answer)
                );
                // A name the broker refused for a CEILING is a name nothing can be stored
                // under, so the READ of it reports absence rather than borrowing the
                // refusal; a string carrying a wildcard names no topic to read at all, so
                // the read refuses it with the same sentence.
                let names_one_topic = !case.topic.contains('+') && !case.topic.contains('#');
                let read = harness.get_retained_message(&encoded).await;
                let (expected_status, expected_code) = if names_one_topic {
                    (404, "ResourceNotFoundException")
                } else {
                    (400, "InvalidRequestException")
                };
                assert_eq!(
                    read.status,
                    expected_status,
                    "case {:?}: expected the read of this string to be {expected_status}, \
                     got {} with body {}",
                    case.name,
                    read.status,
                    String::from_utf8_lossy(&read.body)
                );
                assert_eq!(
                    read.error_code(),
                    expected_code,
                    "case {:?}: expected {expected_code} on the read, got {}",
                    case.name,
                    String::from_utf8_lossy(&read.body)
                );
                if names_one_topic {
                    assert_ne!(
                        message(&read),
                        *expected,
                        "case {:?}: expected the read NOT to answer the publish refusal, \
                         got {:?}",
                        case.name,
                        message(&read)
                    );
                } else {
                    assert_eq!(
                        message(&read),
                        *expected,
                        "case {:?}: expected the read to refuse the filter with \
                         {expected:?}, got {:?}",
                        case.name,
                        message(&read)
                    );
                }
                // …and the refused publish retained nothing under that name, which the
                // listing observes independently of the read.
                let listed = retained_topics(&harness).await;
                assert!(
                    !listed.contains(&case.topic),
                    "case {:?}: a refused publish must retain nothing, got the topic among \
                     {listed:?}",
                    case.name
                );
            }
        }
    }
}

#[tokio::test]
async fn an_oversize_publish_payload_is_refused_as_an_entity_too_large() {
    let harness = Harness::new();

    // One row per published bound of the payload quota and one past it, plus the small
    // sizes the rule has to leave alone.
    for (case, size) in [
        ("an empty payload", 0usize),
        ("a one-byte payload", 1),
        ("a kilobyte", 1024),
        ("one byte below the quota", MAX_PUBLISH_PAYLOAD_BYTES - 1),
        ("exactly at the quota", MAX_PUBLISH_PAYLOAD_BYTES),
        ("one byte past the quota", MAX_PUBLISH_PAYLOAD_BYTES + 1),
        ("far past the quota", 2 * MAX_PUBLISH_PAYLOAD_BYTES),
    ] {
        let topic = format!("sized-{size}");
        let payload = vec![0x5a_u8; size];
        let answer = harness.publish(&topic, 1, true, None, payload).await;
        let over_quota = size > MAX_PUBLISH_PAYLOAD_BYTES;
        if over_quota {
            assert_eq!(
                answer.status,
                413,
                "case {case:?}: expected 413 for {size} bytes, got {} with body {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            assert_eq!(
                answer.error_code(),
                "RequestEntityTooLargeException",
                "case {case:?}: expected RequestEntityTooLargeException, got {}",
                String::from_utf8_lossy(&answer.body)
            );
            assert_eq!(
                message(&answer),
                payload_too_large(MAX_PUBLISH_PAYLOAD_BYTES),
                "case {case:?}: expected the refusal naming the ceiling, got {:?}",
                message(&answer)
            );
            // The ceiling is the only number in it: the size the request carried is not
            // part of the sentence the broker answers with.
            assert!(
                !message(&answer).contains(&size.to_string()),
                "case {case:?}: expected the refusal to carry nothing of the request's \
                 {size} bytes, got {:?}",
                message(&answer)
            );
            // Nothing was stored for the refused publish.
            let read = harness.get_retained_message(&topic).await;
            assert_eq!(
                read.status,
                404,
                "case {case:?}: a refused publish must retain nothing, got {} with body {}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            continue;
        }
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected the broker to take {size} bytes, got {} with body {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        let read = harness.get_retained_message(&topic).await;
        if size == 0 {
            // An empty retained payload CLEARS a topic's retained message, so there is
            // nothing to read back — that is MQTT's delete, not a refusal.
            assert_eq!(
                read.status,
                404,
                "case {case:?}: an empty retained payload clears the topic, got {} with body {}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            continue;
        }
        let stored = read
            .json()
            .get("payload")
            .and_then(Value::as_str)
            .map(|encoded| aws_smithy_types::base64::decode(encoded).expect("base64"))
            .unwrap_or_default();
        assert_eq!(
            stored.len(),
            size,
            "case {case:?}: expected the stored payload to be {size} bytes, got {}",
            stored.len()
        );
    }
}

#[tokio::test]
async fn a_refused_oversize_publish_leaves_the_retained_message_it_would_have_replaced() {
    let harness = Harness::new();

    let accepted = vec![1u8; MAX_PUBLISH_PAYLOAD_BYTES];
    let first = harness
        .publish("replace-topic", 0, true, None, accepted.clone())
        .await;
    assert_eq!(
        first.status,
        200,
        "expected a payload at the quota to be taken, got {} with body {}",
        first.status,
        String::from_utf8_lossy(&first.body)
    );

    let refused = harness
        .publish(
            "replace-topic",
            0,
            true,
            None,
            vec![2u8; MAX_PUBLISH_PAYLOAD_BYTES + 1],
        )
        .await;
    assert_eq!(
        refused.status,
        413,
        "expected the over-quota publish to be refused 413, got {} with body {}",
        refused.status,
        String::from_utf8_lossy(&refused.body)
    );

    let stored = harness
        .get_retained_message("replace-topic")
        .await
        .json()
        .get("payload")
        .and_then(Value::as_str)
        .map(|encoded| aws_smithy_types::base64::decode(encoded).expect("base64"))
        .unwrap_or_default();
    assert_eq!(
        stored, accepted,
        "expected the refused publish to have changed nothing, got {} bytes",
        stored.len()
    );
}

/// One MQTT 5 message property a request sets, at one size.
struct PropertyCase {
    name: String,
    /// The member the property is set as, as the API names it.
    property: &'static str,
    /// The value's size in bytes.
    bytes: usize,
    /// The value itself, which the request carries percent-encoded.
    value: String,
}

/// The property rows: both properties the API carries as a string, at each published bound of
/// the broker's ceiling and past it, with a multi-byte row that crosses the ceiling in BYTES
/// and not in characters.
fn property_cases() -> Vec<PropertyCase> {
    let mut cases = Vec::new();
    for property in [CONTENT_TYPE_PROPERTY, RESPONSE_TOPIC_PROPERTY] {
        for (label, value) in [
            ("one byte".to_string(), "a".to_string()),
            (
                "well inside the ceiling".to_string(),
                "b".repeat(MAX_MESSAGE_PROPERTY_BYTES / 2),
            ),
            (
                "one byte below the ceiling".to_string(),
                "c".repeat(MAX_MESSAGE_PROPERTY_BYTES - 1),
            ),
            (
                "exactly at the ceiling".to_string(),
                "d".repeat(MAX_MESSAGE_PROPERTY_BYTES),
            ),
            (
                "one byte past the ceiling".to_string(),
                "e".repeat(MAX_MESSAGE_PROPERTY_BYTES + 1),
            ),
            (
                "far past the ceiling".to_string(),
                "f".repeat(4 * MAX_MESSAGE_PROPERTY_BYTES),
            ),
            (
                // The ceiling counts BYTES: this is half as many characters as the ceiling
                // allows and one byte more than it allows.
                "multi-byte characters past the ceiling in bytes".to_string(),
                "é".repeat(MAX_MESSAGE_PROPERTY_BYTES / 2 + 1),
            ),
            (
                "multi-byte characters exactly at the ceiling".to_string(),
                "é".repeat(MAX_MESSAGE_PROPERTY_BYTES / 2),
            ),
        ] {
            cases.push(PropertyCase {
                name: format!("{property} {label}"),
                property,
                bytes: value.len(),
                value,
            });
        }
    }
    cases
}

/// RULE: every MQTT 5 message property this API carries as a string reaches its receiver as an
/// MQTT 5 property, which the broker bounds at [`MAX_MESSAGE_PROPERTY_BYTES`] measured in
/// BYTES, so a request setting one past that ceiling is refused `InvalidRequestException`
/// (HTTP 400) naming the property and the ceiling — before the message is taken, so a refused
/// publish retains nothing — while a property at the ceiling is carried. The rule holds for
/// every operation that delivers a message, so both are driven here, and the rows span both
/// properties, each published bound of the ceiling, values far past it, and characters wider
/// than one byte.
#[tokio::test]
async fn an_oversize_message_property_is_refused_naming_the_property_and_the_ceiling() {
    let harness = Harness::new();

    for case in property_cases() {
        let over_ceiling = case.bytes > MAX_MESSAGE_PROPERTY_BYTES;
        let expected = property_too_large(case.property, MAX_MESSAGE_PROPERTY_BYTES);
        let topic = format!("property-{}-{}", case.property, case.bytes);
        let query = format!(
            "?qos=0&retain=true&{}={}",
            case.property,
            encode_component(&case.value)
        );

        let published = harness
            .send(
                "POST",
                &format!("/topics/{}{query}", encode_component(&topic)),
                &[],
                b"x".to_vec(),
            )
            .await;
        if over_ceiling {
            assert_eq!(
                (published.status, published.error_code().as_str()),
                (400, "InvalidRequestException"),
                "case {:?}: expected the client-input refusal for {} bytes, got {} with body {}",
                case.name,
                case.bytes,
                published.status,
                String::from_utf8_lossy(&published.body)
            );
            assert_eq!(
                message(&published),
                expected,
                "case {:?}: expected {expected:?}, got {:?}",
                case.name,
                message(&published)
            );
            // The refusal comes before the message is taken, so the topic holds no retained
            // message to read: the miss is the absent resource it is.
            let read = harness.get_retained_message(&encode_component(&topic)).await;
            assert_eq!(
                (read.status, read.error_code().as_str()),
                (404, "ResourceNotFoundException"),
                "case {:?}: a refused publish must retain nothing, got {} with body {}",
                case.name,
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            assert_eq!(
                message(&read),
                "Retained message not found",
                "case {:?}: expected the retained-message miss, got {:?}",
                case.name,
                message(&read)
            );
        } else {
            assert_eq!(
                published.status,
                200,
                "case {:?}: expected a property of {} bytes to be carried, got {} with body {}",
                case.name,
                case.bytes,
                published.status,
                String::from_utf8_lossy(&published.body)
            );
            let read = harness.get_retained_message(&encode_component(&topic)).await;
            assert_eq!(
                read.status,
                200,
                "case {:?}: expected the publish to have been stored, got {} with body {}",
                case.name,
                read.status,
                String::from_utf8_lossy(&read.body)
            );
        }

        // The same property on the other operation that delivers a message: a request past
        // the ceiling is refused there too, and one inside it reaches the session lookup —
        // which answers for the client id, proof the property was carried rather than refused.
        let sent = harness
            .send(
                "POST",
                &format!(
                    "/connections/property-client/messages?topic={}&{}={}",
                    encode_component(&topic),
                    case.property,
                    encode_component(&case.value)
                ),
                &[],
                b"x".to_vec(),
            )
            .await;
        if over_ceiling {
            assert_eq!(
                (sent.status, message(&sent).as_str()),
                (400, expected.as_str()),
                "case {:?}: expected the same refusal on the direct message, got {} with body {}",
                case.name,
                sent.status,
                String::from_utf8_lossy(&sent.body)
            );
        } else {
            assert_eq!(
                (sent.status, message(&sent).as_str()),
                (404, CLIENT_NOT_FOUND),
                "case {:?}: expected the property to reach the session lookup, got {} with \
                 body {}",
                case.name,
                sent.status,
                String::from_utf8_lossy(&sent.body)
            );
        }
    }
}
