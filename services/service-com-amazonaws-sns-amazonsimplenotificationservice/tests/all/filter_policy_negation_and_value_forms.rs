// SPDX-License-Identifier: CC0-1.0

//! WHICH published messages a subscription filter policy admits, in the three places the
//! answer is decided by a FORM rather than by a plain value — end to end over the wire, read
//! where a consumer reads it: on the subscribed Amazon SQS queue.
//!
//! The RULES asserted here, each a reading of "FilterPolicy – The simple JSON object that
//! lets your subscriber receive only a subset of messages, rather than receiving every
//! message published to the topic" (`SubscribeInput$Attributes` doc) applied to the message
//! attributes:
//!
//! 1. A NEGATION excludes everything the operator it nests picks out, and that operator is
//!    handed one pattern or a LIST of them: `{"anything-but": {"<operator>": [<pattern>, …]}}`
//!    withholds every value any listed pattern matches and admits every other, so a negation
//!    whose operator lists several patterns is never a condition that admits everything.
//! 2. A string a policy lists is compared in the form the POLICY DOCUMENT writes it: its
//!    escape sequences are part of the text it names, so a policy value spelling a double
//!    quote as a JSON document spells one matches the attribute value carrying that spelling,
//!    and a policy escaping it once more names a third text again and matches neither.
//! 3. A `String.Array` attribute's value is the JSON of the list its type names — "String.Array
//!    – Strings, numbers, true, false and null"
//!    (`smithy_query(query="doc",shape="MessageAttributeValue",member="DataType")`): an array
//!    of those scalars, or one such scalar. A value outside that grammar is no list at all, so
//!    it takes part in NO match — a member condition and the presence test alike — while the
//!    publish itself is served and the value is delivered to a subscriber that filters nothing.
//!
//! The rows differ along what the rules generalise over: the nested operator and how many
//! patterns it lists, where the matched value stands in relation to those patterns, which
//! characters a policy value escapes and how often, the condition the policy states (a member,
//! an affix, either presence flag), and the FORM the array-typed value takes (an array of
//! scalars, a lone scalar, text that is no JSON, an object, an unclosed array, an array of
//! composites).

use serde_json::json;

use crate::sqs_subscription_delivery::{drain, element, emulator, given_queue, sns, Emulator};

/// Subscribe the queue `queue_arn` to `topic` asking for RAW delivery, so the body on the
/// queue is the published body itself and names the probe that was published.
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

/// Write `policy` as the subscription's `FilterPolicy`, which the service has to accept: a
/// document it refuses is no reading of the grammar under test.
async fn set_filter_policy(emulator: &Emulator, subscription: &str, policy: &str) {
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
}

/// Publish `body` to `topic` carrying one message attribute: `name`, declared `data_type`,
/// holding the text `value`.
async fn publish_with(
    emulator: &Emulator,
    topic: &str,
    body: &str,
    name: &str,
    data_type: &str,
    value: &str,
) {
    sns(
        emulator,
        "Publish",
        &[
            ("TopicArn", topic),
            ("Message", body),
            ("MessageAttributes.entry.1.Name", name),
            ("MessageAttributes.entry.1.Value.DataType", data_type),
            ("MessageAttributes.entry.1.Value.StringValue", value),
        ],
    )
    .await;
}

/// The bodies waiting on the queue at `url`, which under raw delivery name the probes that
/// reached it.
async fn bodies(emulator: &Emulator, url: &str) -> Vec<String> {
    drain(emulator, url)
        .await
        .into_iter()
        .map(|(body, _)| body)
        .collect()
}

/// One probe of a negation or of a quoted value: the case, the attribute's text, and whether
/// the policy under test must admit it.
type Probe<'a> = (&'a str, &'a str, bool);

/// The property every negation of the first suite judges.
const TIER: &str = "tier";

/// RULE 1: a negation excludes every value the operator it nests picks out, whether that
/// operator was handed one pattern or a list of them, and admits every other value.
#[tokio::test]
async fn a_negation_excludes_every_pattern_its_nested_operator_lists() {
    let emulator = emulator();
    let topic = element(
        &sns(&emulator, "CreateTopic", &[("Name", "negated-operators")]).await,
        "TopicArn",
    );
    let (url, queue_arn) = given_queue(&emulator, "negated-operators-queue").await;
    let subscription = subscribe_raw(&emulator, &topic, &queue_arn).await;

    // (case, the policy, the probes it judges)
    let rows: &[(&str, String, &[Probe<'_>])] = &[
        (
            "a case-folded equality over a list of values",
            json!({ TIER: [{ "anything-but": { "equals-ignore-case": ["gold", "silver"] } }] })
                .to_string(),
            &[
                ("listed-as-written", "gold", false),
                ("listed-in-upper-case", "GOLD", false),
                ("listed-in-mixed-case", "SiLvEr", false),
                ("a word no listed value folds to", "bronze", true),
                ("a longer word opening on a listed one", "golden", true),
                ("a listed word with a space before it", " gold", true),
            ],
        ),
        (
            "a case-folded equality over ONE value",
            json!({ TIER: [{ "anything-but": { "equals-ignore-case": "gold" } }] }).to_string(),
            &[
                ("the value in another case", "GOLD", false),
                ("a value the single pattern does not name", "silver", true),
            ],
        ),
        (
            "a prefix over a list of patterns",
            json!({ TIER: [{ "anything-but": { "prefix": ["go", "si"] } }] }).to_string(),
            &[
                ("a value the first pattern opens", "golden", false),
                ("a value the second pattern opens", "silver", false),
                ("a value neither pattern opens", "bronze", true),
            ],
        ),
        (
            "a suffix over a list of patterns",
            json!({ TIER: [{ "anything-but": { "suffix": ["ld", "er"] } }] }).to_string(),
            &[
                ("a value the first pattern closes", "gold", false),
                ("a value the second pattern closes", "silver", false),
                ("a value neither pattern closes", "bronze", true),
            ],
        ),
        (
            "a wildcard over a list of patterns",
            json!({ TIER: [{ "anything-but": { "wildcard": ["go*d", "si*r"] } }] }).to_string(),
            &[
                ("a value the first pattern describes", "gold", false),
                ("a value the second pattern describes", "silver", false),
                ("a value neither pattern describes", "bronze", true),
            ],
        ),
    ];

    for (case, policy, probes) in rows {
        set_filter_policy(&emulator, &subscription, policy).await;
        for (probe, value, _) in *probes {
            publish_with(&emulator, &topic, probe, TIER, "String", value).await;
        }
        let arrived = bodies(&emulator, &url).await;
        for (probe, value, admitted) in *probes {
            let delivered = arrived.iter().any(|body| body == probe);
            assert_eq!(
                delivered, *admitted,
                "case {case:?} / probe {probe:?} ({value:?}) under {policy}: expected \
                 delivered={admitted}, got delivered={delivered} (the queue handed over \
                 {arrived:?})"
            );
        }
    }
}

/// The property every policy of the quoted-value suite judges.
const LABEL: &str = "label";

/// RULE 2: a string a policy lists is matched in the form the policy document writes it, so
/// the escapes a policy spells are part of the text it names.
#[tokio::test]
async fn a_policy_value_is_matched_in_the_form_its_document_writes_it() {
    let emulator = emulator();
    let topic = element(
        &sns(&emulator, "CreateTopic", &[("Name", "written-values")]).await,
        "TopicArn",
    );
    let (url, queue_arn) = given_queue(&emulator, "written-values-queue").await;
    let subscription = subscribe_raw(&emulator, &topic, &queue_arn).await;

    // The two texts an attribute carries where quotes are at stake: the quotes as they are,
    // and the quotes spelled the way a JSON document spells them.
    let raw = "say \"hi\"";
    let escaped = "say \\\"hi\\\"";

    // (case, the policy, the probes it judges)
    let rows: &[(&str, String, &[Probe<'_>])] = &[
        (
            "a value whose quotes the document escapes once",
            json!({ LABEL: [raw] }).to_string(),
            &[
                ("escaped-quotes", escaped, true),
                ("bare-quotes", raw, false),
            ],
        ),
        (
            "a value whose quotes the document escapes a second time",
            json!({ LABEL: [escaped] }).to_string(),
            &[
                ("escaped-quotes-again", escaped, false),
                ("bare-quotes-again", raw, false),
            ],
        ),
        (
            "an affix pattern carrying a quote",
            json!({ LABEL: [{ "prefix": "say \"" }] }).to_string(),
            &[
                ("escaped-quotes-affix", escaped, true),
                ("bare-quotes-affix", raw, false),
            ],
        ),
        (
            "a value carrying a backslash",
            json!({ LABEL: ["C:\\temp"] }).to_string(),
            &[
                ("doubled-backslash", "C:\\\\temp", true),
                ("single-backslash", "C:\\temp", false),
            ],
        ),
        (
            "a value with nothing a document spells differently",
            json!({ LABEL: ["plain"] }).to_string(),
            &[
                ("the value itself", "plain", true),
                ("a longer value", "plainer", false),
            ],
        ),
    ];

    for (case, policy, probes) in rows {
        set_filter_policy(&emulator, &subscription, policy).await;
        for (probe, value, _) in *probes {
            publish_with(&emulator, &topic, probe, LABEL, "String", value).await;
        }
        let arrived = bodies(&emulator, &url).await;
        for (probe, value, admitted) in *probes {
            let delivered = arrived.iter().any(|body| body == probe);
            assert_eq!(
                delivered, *admitted,
                "case {case:?} / probe {probe:?} ({value:?}) under {policy}: expected \
                 delivered={admitted}, got delivered={delivered} (the queue handed over \
                 {arrived:?})"
            );
        }
    }
}

/// The property every policy of the array-grammar suite judges.
const PALETTE: &str = "palette";

/// One array-typed probe: the case, the text the attribute carries, whether a condition
/// naming a member admits it, and whether the presence test finds it.
struct ArrayProbe {
    case: &'static str,
    value: &'static str,
    member: bool,
    present: bool,
}

/// RULE 3: a `String.Array` value inside the grammar its type names is matched member by
/// member, one outside it takes part in no match at all — and either is published and
/// delivered to a subscriber that filters nothing.
#[tokio::test]
async fn an_array_typed_value_outside_its_grammar_takes_part_in_no_match() {
    let emulator = emulator();
    let topic = element(
        &sns(&emulator, "CreateTopic", &[("Name", "array-grammar")]).await,
        "TopicArn",
    );
    let (unfiltered_url, unfiltered_arn) = given_queue(&emulator, "array-grammar-all").await;
    let (member_url, member_arn) = given_queue(&emulator, "array-grammar-member").await;
    let (present_url, present_arn) = given_queue(&emulator, "array-grammar-present").await;
    let (absent_url, absent_arn) = given_queue(&emulator, "array-grammar-absent").await;
    subscribe_raw(&emulator, &topic, &unfiltered_arn).await;
    let member = subscribe_raw(&emulator, &topic, &member_arn).await;
    let present = subscribe_raw(&emulator, &topic, &present_arn).await;
    let absent = subscribe_raw(&emulator, &topic, &absent_arn).await;
    set_filter_policy(&emulator, &member, &json!({ PALETTE: ["amber"] }).to_string()).await;
    set_filter_policy(
        &emulator,
        &present,
        &json!({ PALETTE: [{ "exists": true }] }).to_string(),
    )
    .await;
    set_filter_policy(
        &emulator,
        &absent,
        &json!({ PALETTE: [{ "exists": false }] }).to_string(),
    )
    .await;

    let probes: &[ArrayProbe] = &[
        ArrayProbe {
            case: "an array of the scalars the type names",
            value: r#"["amber", 42, -0.5, true, false, null]"#,
            member: true,
            present: true,
        },
        ArrayProbe {
            case: "an array of strings the condition does not name",
            value: r#"["ruby", "jade"]"#,
            member: false,
            present: true,
        },
        ArrayProbe {
            case: "one scalar: the string the condition names",
            value: r#""amber""#,
            member: true,
            present: true,
        },
        ArrayProbe {
            case: "one scalar: a number",
            value: "42",
            member: false,
            present: true,
        },
        ArrayProbe {
            case: "the word itself, which is no JSON",
            value: "amber",
            member: false,
            present: false,
        },
        ArrayProbe {
            case: "an array the text never closes",
            value: r#"["amber", "ruby""#,
            member: false,
            present: false,
        },
        ArrayProbe {
            case: "an object holding the word",
            value: r#"{"shade": "amber"}"#,
            member: false,
            present: false,
        },
        ArrayProbe {
            case: "an array inside the array",
            value: r#"[["amber"]]"#,
            member: false,
            present: false,
        },
        ArrayProbe {
            case: "an array of objects holding the word",
            value: r#"[{"shade": "amber"}]"#,
            member: false,
            present: false,
        },
    ];

    for probe in probes {
        publish_with(
            &emulator,
            &topic,
            probe.case,
            PALETTE,
            "String.Array",
            probe.value,
        )
        .await;
    }

    // Every publish is served and reaches the subscriber that filters nothing, whatever form
    // its value takes.
    let unfiltered = bodies(&emulator, &unfiltered_url).await;
    for probe in probes {
        assert!(
            unfiltered.iter().any(|body| body == probe.case),
            "case {:?} ({:?}): the unfiltered subscriber must receive every publish, it received \
             {unfiltered:?}",
            probe.case,
            probe.value
        );
    }

    let admitted = bodies(&emulator, &member_url).await;
    let found = bodies(&emulator, &present_url).await;
    let missing = bodies(&emulator, &absent_url).await;
    for probe in probes {
        let by_member = admitted.iter().any(|body| body == probe.case);
        assert_eq!(
            by_member, probe.member,
            "case {:?} ({:?}): under a condition naming a member, expected delivered={}, got \
             delivered={by_member} (the queue handed over {admitted:?})",
            probe.case, probe.value, probe.member
        );
        let by_presence = found.iter().any(|body| body == probe.case);
        assert_eq!(
            by_presence, probe.present,
            "case {:?} ({:?}): under a presence test, expected delivered={}, got \
             delivered={by_presence} (the queue handed over {found:?})",
            probe.case, probe.value, probe.present
        );
        // A value outside the grammar is not an ABSENT property either: the attribute is
        // there, so neither presence flag holds of it.
        assert!(
            !missing.iter().any(|body| body == probe.case),
            "case {:?} ({:?}): an attribute the message carries must satisfy no absence test, \
             the queue handed over {missing:?}",
            probe.case,
            probe.value
        );
    }
}
