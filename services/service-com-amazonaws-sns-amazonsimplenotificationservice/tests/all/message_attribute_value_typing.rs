// SPDX-License-Identifier: CC0-1.0

//! What a published message attribute HOLDS for filter matching is decided by the type its
//! publisher declared — end to end over the wire, read where a consumer reads it: on the
//! subscribed Amazon SQS queue.
//!
//! The RULE asserted here: **a message attribute's DECLARED type decides what it holds for a
//! filter policy, never what its text happens to look like.** "String.Array – Strings, numbers,
//! true, false and null"
//! (`smithy_query(query="doc",shape="MessageAttributeValue",member="DataType")`) is the one
//! type whose value is a list, so an array-typed attribute holds every element as a value of its
//! own and a condition matching any element matches the attribute; a `String` is ONE value, so
//! an array-typed TEXT under that type is a composite rather than a value or several — and no
//! condition of a filter policy compares a composite, so such an attribute satisfies none of
//! them, a negated condition (`anything-but`) included. A `Number` is the number it names and a
//! `Binary` attribute carries bytes no condition names.
//!
//! That is what tells a `String.Array` holding an unlisted member — which `anything-but` admits
//! — from a `String` holding the TEXT of the same array, which it withholds; without it the
//! admitted set would depend on whether a publisher's text happens to parse as JSON, which no
//! client can predict.
//!
//! The rows differ along what the rule generalises over: the declared type (`String`,
//! `String.Array`, `Number`, a type carrying a custom label), the text the attribute carries
//! (a plain value, the text of a listed array, of an unlisted array, of a mixed array, of an
//! empty array), the CONDITION the policy states (a negation, an exact value, an affix, a
//! presence test), and whether the condition admits the attribute at all.

use serde_json::json;

use crate::sqs_subscription_delivery::{drain, element, emulator, given_queue, sns, Emulator};

/// The property every policy in this suite judges.
const PROPERTY: &str = "sport";

/// Subscribe the queue `queue_arn` to `topic` asking for RAW delivery, so the body on the queue
/// is the published body itself and names the probe that was published.
async fn subscribe_raw(emulator: &Emulator, topic: &str, queue_arn: &str) -> String {
    element(
        &sns(
            emulator,
            "Subscribe",
            &[
                ("TopicArn", topic),
                ("Protocol", "sqs"),
                ("Endpoint", queue_arn),
                ("ReturnSubscriptionArn", "true"),
                ("Attributes.entry.1.key", "RawMessageDelivery"),
                ("Attributes.entry.1.value", "true"),
            ],
        )
        .await,
        "SubscriptionArn",
    )
}

/// One probe: the case, the attribute's declared type, the text it carries, and whether the
/// policy under test must admit it.
struct Probe {
    case: &'static str,
    data_type: &'static str,
    value: &'static str,
    /// Whether the value is carried in `BinaryValue` rather than in `StringValue`: a `Binary`
    /// attribute's bytes travel in the member its type publishes for them.
    binary: bool,
    admitted: bool,
}

/// Publish each probe of `probes` to `topic` under the filter policy `policy`, and answer the
/// probes the subscribed queue received, in the order the queue handed them over.
async fn admitted_probes(
    emulator: &Emulator,
    topic: &str,
    subscription: &str,
    queue_url: &str,
    policy: &str,
    probes: &[Probe],
) -> Vec<String> {
    sns(
        emulator,
        "SetSubscriptionAttributes",
        &[
            ("SubscriptionArn", subscription),
            ("AttributeName", "FilterPolicy"),
            ("AttributeValue", policy),
        ],
    )
    .await;
    for probe in probes {
        let member = if probe.binary {
            "MessageAttributes.entry.1.Value.BinaryValue"
        } else {
            "MessageAttributes.entry.1.Value.StringValue"
        };
        sns(
            emulator,
            "Publish",
            &[
                ("TopicArn", topic),
                ("Message", probe.case),
                ("MessageAttributes.entry.1.Name", PROPERTY),
                ("MessageAttributes.entry.1.Value.DataType", probe.data_type),
                (member, probe.value),
            ],
        )
        .await;
    }
    drain(emulator, queue_url)
        .await
        .into_iter()
        .map(|(body, _)| body)
        .collect()
}

/// Every probe of this suite, published under each policy below.
fn probes() -> Vec<Probe> {
    let string = |case, value, admitted| Probe {
        case,
        data_type: "String",
        value,
        binary: false,
        admitted,
    };
    let array = |case, value, admitted| Probe {
        case,
        data_type: "String.Array",
        value,
        binary: false,
        admitted,
    };
    vec![
        string("string-unlisted", "hockey", true),
        string("string-listed", "rugby", false),
        array("array-with-unlisted", r#"["rugby","hockey"]"#, true),
        array("array-unlisted-only", r#"["hockey"]"#, true),
        array("array-listed-only", r#"["rugby"]"#, false),
        string("string-holding-array-text", r#"["rugby"]"#, false),
        string("string-holding-unlisted-array-text", r#"["hockey"]"#, false),
        string(
            "string-holding-mixed-array-text",
            r#"["rugby","hockey"]"#,
            false,
        ),
        string("string-holding-empty-array-text", "[]", false),
        Probe {
            case: "string-holding-array-text-under-a-custom-label",
            data_type: "String.scores",
            value: r#"["hockey"]"#,
            binary: false,
            admitted: false,
        },
        Probe {
            case: "string-under-a-custom-label",
            data_type: "String.scores",
            value: "hockey",
            binary: false,
            admitted: true,
        },
        Probe {
            case: "number",
            data_type: "Number",
            value: "7",
            binary: false,
            admitted: true,
        },
        Probe {
            // A `Binary` attribute carries bytes, which no condition names, so it holds no
            // value to match — the same reading as an array-typed text under `String`,
            // reached from the type rather than from the text.
            case: "binary",
            data_type: "Binary",
            value: "aG9ja2V5",
            binary: true,
            admitted: false,
        },
    ]
}

/// RULE: a NEGATED condition admits a `String.Array` holding an unlisted member and withholds
/// every `String` whose text reads as a JSON array, because the declared type decides what the
/// attribute holds.
#[tokio::test]
async fn a_negated_condition_reads_an_attribute_by_its_declared_type() {
    let emulator = emulator();
    let topic = element(
        &sns(&emulator, "CreateTopic", &[("Name", "attribute-typing")]).await,
        "TopicArn",
    );
    let (url, queue_arn) = given_queue(&emulator, "attribute-typing-queue").await;
    let subscription = subscribe_raw(&emulator, &topic, &queue_arn).await;

    let probes = probes();
    let policy = json!({ PROPERTY: [{ "anything-but": ["rugby"] }] }).to_string();
    let seen = admitted_probes(
        &emulator,
        &topic,
        &subscription,
        &url,
        &policy,
        &probes,
    )
    .await;

    for probe in &probes {
        let arrived = seen.iter().any(|body| body == probe.case);
        assert_eq!(
            arrived, probe.admitted,
            "case {:?} ({} {:?}): expected delivered={}, got delivered={} (the queue handed over \
             {seen:?})",
            probe.case, probe.data_type, probe.value, probe.admitted, arrived
        );
    }
}

/// RULE, over the other conditions: a `String` whose text reads as a JSON array satisfies NO
/// condition that compares a value — an exact value, an affix, a case-folded equality — while a
/// `String.Array` of the same content satisfies each of them on one of its elements. The
/// presence test is the one condition it still satisfies: the attribute IS there, it just holds
/// no value to compare.
#[tokio::test]
async fn an_array_typed_text_under_the_string_type_satisfies_no_value_condition() {
    let emulator = emulator();
    let topic = element(
        &sns(&emulator, "CreateTopic", &[("Name", "attribute-typing-conditions")]).await,
        "TopicArn",
    );
    let (url, queue_arn) = given_queue(&emulator, "attribute-typing-conditions-queue").await;
    let subscription = subscribe_raw(&emulator, &topic, &queue_arn).await;

    // (case, the policy, whether a `String` holding `["hockey"]` is admitted, whether a
    //  `String.Array` holding `["hockey"]` is)
    let rows: &[(&str, String, bool, bool)] = &[
        (
            "an exact value",
            json!({ PROPERTY: ["hockey"] }).to_string(),
            false,
            true,
        ),
        (
            "an exact value spelled as the array text itself",
            json!({ PROPERTY: ["[\"hockey\"]"] }).to_string(),
            false,
            false,
        ),
        (
            "a prefix pattern",
            json!({ PROPERTY: [{ "prefix": "hock" }] }).to_string(),
            false,
            true,
        ),
        (
            "a prefix pattern of the array text's own opening",
            json!({ PROPERTY: [{ "prefix": "[" }] }).to_string(),
            false,
            false,
        ),
        (
            "a case-folded equality",
            json!({ PROPERTY: [{ "equals-ignore-case": "HOCKEY" }] }).to_string(),
            false,
            true,
        ),
        (
            "a presence test",
            json!({ PROPERTY: [{ "exists": true }] }).to_string(),
            true,
            true,
        ),
        (
            "an absence test",
            json!({ PROPERTY: [{ "exists": false }] }).to_string(),
            false,
            false,
        ),
    ];

    for (case, policy, string_admitted, array_admitted) in rows {
        let probes = vec![
            Probe {
                case: "string-holding-array-text",
                data_type: "String",
                value: r#"["hockey"]"#,
                binary: false,
                admitted: *string_admitted,
            },
            Probe {
                case: "array-with-the-same-member",
                data_type: "String.Array",
                value: r#"["hockey"]"#,
                binary: false,
                admitted: *array_admitted,
            },
        ];
        let seen = admitted_probes(
            &emulator,
            &topic,
            &subscription,
            &url,
            policy,
            &probes,
        )
        .await;
        for probe in &probes {
            let arrived = seen.iter().any(|body| body == probe.case);
            assert_eq!(
                arrived, probe.admitted,
                "case {case:?} / {:?}: expected delivered={}, got delivered={} (the queue handed \
                 over {seen:?})",
                probe.case, probe.admitted, arrived
            );
        }
    }
}
