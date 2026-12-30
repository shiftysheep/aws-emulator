// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the LIMITS a policy document written on a topic or a subscription
//! is held to, driven over the wire through the router the emulator serves in production.
//!
//! Every rule here is about a document a caller WRITES, judged before anything is stored,
//! so a refusal leaves the resource exactly as it was — and, where the write was a create,
//! leaves no resource at all:
//!
//! * an `ArchivePolicy` states the retention period and nothing else, so a document
//!   carrying any other field is refused;
//! * a `DeliveryPolicy`'s retries may come to at most an hour of waiting together, however
//!   the policy spreads them over its phases;
//! * a topic's `DeliveryPolicy` may ask its HTTP/S notifications to be POSTed as one of the
//!   two media types the service fixes at the topic level and no other;
//! * the members of a retry policy constrain each other, and the service states each
//!   constraint from the side of the member that must be the larger one;
//! * a `FilterPolicy` may hold up to its published size in UTF-8 bytes, measured on the
//!   policy itself rather than on the attribute map that carried it.
//!
//! Each table spans its rule rather than one value: the rows differ in which member of the
//! document is at fault, how far past the limit it is, which of the two documents a delivery
//! policy is written as carries it, and which of the two calls that write the attribute
//! carried the write — a create or an attribute write, whose refusals differ only in the
//! member they are reported under.

use service_com_amazonaws_sns_amazonsimplenotificationservice::state::{
    filter_policy::MAX_FILTER_POLICY_BYTES, TOPIC_DOES_NOT_EXIST,
};

use super::topics_subscriptions_publish::{attribute_map, Sns};

/// The code SNS names a refusal of a parameter by, as the modelled
/// `InvalidParameterException`'s `awsQueryError` declares it.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// The attributes a topic reports.
async fn topic_attributes(sns: &Sns, topic: &str) -> std::collections::HashMap<String, String> {
    let answer = sns.call("GetTopicAttributes", &[("TopicArn", topic)]).await;
    assert_eq!(
        answer.status, 200,
        "GetTopicAttributes {topic}: expected 200, got {} / {}",
        answer.status, answer.body
    );
    attribute_map(&answer)
}

/// The attributes a subscription reports.
async fn subscription_attributes(
    sns: &Sns,
    arn: &str,
) -> std::collections::HashMap<String, String> {
    let answer = sns
        .call("GetSubscriptionAttributes", &[("SubscriptionArn", arn)])
        .await;
    assert_eq!(
        answer.status, 200,
        "GetSubscriptionAttributes {arn}: expected 200, got {} / {}",
        answer.status, answer.body
    );
    attribute_map(&answer)
}

/// Write one topic attribute, answering the status, the code and the message.
async fn set_topic(sns: &Sns, topic: &str, name: &str, value: &str) -> (u16, String, String) {
    let answer = sns
        .call(
            "SetTopicAttributes",
            &[
                ("TopicArn", topic),
                ("AttributeName", name),
                ("AttributeValue", value),
            ],
        )
        .await;
    (
        answer.status,
        answer.code(),
        answer.element("Message").unwrap_or_default(),
    )
}

/// Assert that a refusal is the one `want` states, under HTTP 400 and the modelled code.
fn assert_refused(case: &str, answered: &(u16, String, String), want: &str) {
    let (status, code, message) = answered;
    assert_eq!(
        *status, 400,
        "case {case:?}: expected 400, got {status} / {code} {message}"
    );
    assert_eq!(
        code, INVALID_PARAMETER,
        "case {case:?}: expected the {INVALID_PARAMETER} code, got {code} / {message}"
    );
    assert_eq!(
        message, want,
        "case {case:?}: expected {want:?}, got {message:?}"
    );
}

/// The archive policy a topic holds before each row below writes another one.
const HELD_ARCHIVE_POLICY: &str = r#"{"MessageRetentionPeriod":"3"}"#;

/// An `ArchivePolicy` states the retention period and nothing else: a document carrying any
/// other field is refused, the topic keeps the policy it holds, and a create carrying one
/// mints no topic.
#[tokio::test]
async fn an_archive_policy_field_the_document_does_not_define_is_refused() {
    let sns = Sns::new();
    // (case, the document, whether the topic takes it)
    let rows: &[(&str, &str, bool)] = &[
        ("the retention period alone", HELD_ARCHIVE_POLICY, true),
        (
            "the retention period as a JSON number",
            r#"{"MessageRetentionPeriod":30}"#,
            true,
        ),
        // A document stating nothing is the policy a caller writes to stop archiving.
        ("a document stating no field at all", "{}", true),
        (
            "a field beside the retention period",
            r#"{"MessageRetentionPeriod":"3","ReplayLimit":"1"}"#,
            false,
        ),
        (
            "a field in place of the retention period",
            r#"{"ReplayLimit":"1"}"#,
            false,
        ),
        (
            "the retention period spelled in another case",
            r#"{"messageRetentionPeriod":"3"}"#,
            false,
        ),
        (
            "two fields beside the retention period",
            r#"{"MessageRetentionPeriod":"3","ReplayLimit":"1","Archive":"on"}"#,
            false,
        ),
    ];
    // The whole sentence, as a write GIVEN the attribute by name states it, and as a create
    // carrying it in its `Attributes` map does: the same condition under the member the
    // caller has to change.
    let by_name = "Invalid parameter: ArchivePolicy: JSON contains invalid field";
    let through_the_map =
        "Invalid parameter: Attributes Reason: ArchivePolicy: JSON contains invalid field";

    for (index, (case, document, accepted)) in rows.iter().enumerate() {
        let topic = sns.topic(&format!("archive-field-{index:02}.fifo")).await;
        let (status, code, message) =
            set_topic(&sns, &topic, "ArchivePolicy", HELD_ARCHIVE_POLICY).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the control policy expected 200, got {status} / {code} {message}"
        );

        let answered = set_topic(&sns, &topic, "ArchivePolicy", document).await;
        let held = topic_attributes(&sns, &topic).await;
        if *accepted {
            assert_eq!(
                answered.0, 200,
                "case {case:?}: expected 200, got {} / {} {}",
                answered.0, answered.1, answered.2
            );
            continue;
        }
        assert_refused(case, &answered, by_name);
        assert_eq!(
            held.get("ArchivePolicy").map(String::as_str),
            Some(HELD_ARCHIVE_POLICY),
            "case {case:?}: a refused write must leave the stored policy alone, got {held:?}"
        );

        // The same document through the create: the sentence is reported under the member
        // that carried it, and no topic is minted.
        let name = format!("archive-field-create-{index:02}.fifo");
        let answer = sns
            .call(
                "CreateTopic",
                &[
                    ("Name", &name),
                    ("Attributes.entry.1.key", "FifoTopic"),
                    ("Attributes.entry.1.value", "true"),
                    ("Attributes.entry.2.key", "ArchivePolicy"),
                    ("Attributes.entry.2.value", document),
                ],
            )
            .await;
        assert_refused(
            case,
            &(
                answer.status,
                answer.code(),
                answer.element("Message").unwrap_or_default(),
            ),
            through_the_map,
        );
        assert!(
            answer.element("TopicArn").is_none(),
            "case {case:?}: a refused create must mint no topic, got {}",
            answer.body
        );
    }
}

/// A delivery policy the TOPIC holds before each row below writes another one.
const HELD_DELIVERY_POLICY: &str = r#"{"http":{"defaultHealthyRetryPolicy":{"numRetries":3}}}"#;

/// A topic's delivery policy whose retry phases, multiplied out, run for longer than the
/// service retries at all is refused: the stored policy is kept, and a create carrying such
/// a document mints no topic.
#[tokio::test]
async fn a_delivery_policy_past_the_retry_budget_is_refused() {
    let sns = Sns::new();
    // (case, the retry policy members, whether the budget fits)
    let rows: &[(&str, &str, bool)] = &[
        (
            "thirty-one retries of two minutes",
            r#""minDelayTarget":120,"maxDelayTarget":120,"numRetries":31,"numMinDelayRetries":31"#,
            false,
        ),
        (
            "thirty retries of two minutes, exactly an hour",
            r#""minDelayTarget":120,"maxDelayTarget":120,"numRetries":30,"numMinDelayRetries":30"#,
            true,
        ),
        (
            "thirty-seven retries of a hundred seconds",
            r#""minDelayTarget":100,"maxDelayTarget":100,"numRetries":37,"numMinDelayRetries":37"#,
            false,
        ),
        (
            "thirty-six retries of a hundred seconds, exactly an hour",
            r#""minDelayTarget":100,"maxDelayTarget":100,"numRetries":36,"numMinDelayRetries":36"#,
            true,
        ),
        (
            "four retries at a twenty-minute maximum",
            r#""minDelayTarget":1,"maxDelayTarget":1200,"numRetries":4,"numMaxDelayRetries":4"#,
            false,
        ),
        (
            "a hundred immediate retries, which wait nothing",
            r#""minDelayTarget":3600,"maxDelayTarget":3600,"numRetries":100,"numNoDelayRetries":100"#,
            true,
        ),
    ];
    // The sentence names the retry policy as a whole by the path the document writes it at,
    // and the hour the budget holds; only the member it is reported under differs between
    // the two calls that write the attribute.
    let reason = "DeliveryPolicy: http.defaultHealthyRetryPolicy: Total policy retry time \
                  cannot be greater than 3600 seconds";
    let by_name = format!("Invalid parameter: {reason}");
    let through_the_map = format!("Invalid parameter: Attributes Reason: {reason}");

    for (index, (case, members, fits)) in rows.iter().enumerate() {
        let document = format!(r#"{{"http":{{"defaultHealthyRetryPolicy":{{{members}}}}}}}"#);
        let topic = sns.topic(&format!("retry-budget-{index:02}")).await;
        let (status, code, message) =
            set_topic(&sns, &topic, "DeliveryPolicy", HELD_DELIVERY_POLICY).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the control policy expected 200, got {status} / {code} {message}"
        );

        let answered = set_topic(&sns, &topic, "DeliveryPolicy", &document).await;
        let held = topic_attributes(&sns, &topic).await;
        if *fits {
            assert_eq!(
                answered.0, 200,
                "case {case:?}: expected 200, got {} / {} {}",
                answered.0, answered.1, answered.2
            );
            assert_eq!(
                held.get("DeliveryPolicy").map(String::as_str),
                Some(document.as_str()),
                "case {case:?}: the accepted policy must read back, got {held:?}"
            );
            continue;
        }
        assert_refused(case, &answered, &by_name);
        assert_eq!(
            held.get("DeliveryPolicy").map(String::as_str),
            Some(HELD_DELIVERY_POLICY),
            "case {case:?}: a refused write must leave the stored policy alone, got {held:?}"
        );

        // The same document through the create, which mints nothing: the topic the refused
        // create named does not exist afterwards.
        let name = format!("retry-budget-create-{index:02}");
        let answer = sns
            .call(
                "CreateTopic",
                &[
                    ("Name", &name),
                    ("Attributes.entry.1.key", "DeliveryPolicy"),
                    ("Attributes.entry.1.value", &document),
                ],
            )
            .await;
        assert_refused(
            case,
            &(
                answer.status,
                answer.code(),
                answer.element("Message").unwrap_or_default(),
            ),
            &through_the_map,
        );
        let arn = format!("arn:aws:sns:us-east-1:000000000000:{name}");
        let read = sns.call("GetTopicAttributes", &[("TopicArn", &arn)]).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused create must mint no topic, got {} / {}",
            read.status, read.body
        );
        assert_eq!(
            read.element("Message").as_deref(),
            Some(TOPIC_DOES_NOT_EXIST),
            "case {case:?}: expected the missing-topic sentence, got {}",
            read.body
        );
    }
}

/// A topic's delivery policy may ask its HTTP/S notifications to be POSTed as one of the
/// two media types the service fixes at the topic level and no other; a refused write keeps
/// the stored policy.
#[tokio::test]
async fn a_topic_request_policy_content_type_outside_the_pair_is_refused() {
    let sns = Sns::new();
    // (case, the content type the document names, whether the topic takes it)
    let rows: &[(&str, &str, bool)] = &[
        ("the JSON type of the pair", "application/json", true),
        ("the text type of the pair", "text/plain", true),
        ("a markup type", "text/html", false),
        ("a binary type", "application/octet-stream", false),
        ("a form type", "application/x-www-form-urlencoded", false),
    ];
    let want = "Invalid parameter: DeliveryPolicy: http.defaultRequestPolicy: Content-Type set \
                at the Topic DeliveryPolicy level can only be application/json or text/plain.";

    for (index, (case, content_type, accepted)) in rows.iter().enumerate() {
        let document = format!(
            r#"{{"http":{{"defaultRequestPolicy":{{"headerContentType":"{content_type}"}}}}}}"#
        );
        let topic = sns.topic(&format!("request-policy-{index:02}")).await;
        let (status, code, message) =
            set_topic(&sns, &topic, "DeliveryPolicy", HELD_DELIVERY_POLICY).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the control policy expected 200, got {status} / {code} {message}"
        );

        let answered = set_topic(&sns, &topic, "DeliveryPolicy", &document).await;
        let held = topic_attributes(&sns, &topic).await;
        if *accepted {
            assert_eq!(
                answered.0, 200,
                "case {case:?}: expected 200, got {} / {} {}",
                answered.0, answered.1, answered.2
            );
            assert_eq!(
                held.get("DeliveryPolicy").map(String::as_str),
                Some(document.as_str()),
                "case {case:?}: the accepted policy must read back, got {held:?}"
            );
            continue;
        }
        assert_refused(case, &answered, want);
        assert_eq!(
            held.get("DeliveryPolicy").map(String::as_str),
            Some(HELD_DELIVERY_POLICY),
            "case {case:?}: a refused write must leave the stored policy alone, got {held:?}"
        );
    }
}

/// The members of a retry policy constrain each other, and the service states each
/// constraint from the side of the member that must be the LARGER one.
#[tokio::test]
async fn a_retry_policy_whose_members_disagree_states_the_larger_member() {
    let sns = Sns::new();
    // (case, the retry policy members, the reason clause the write is refused for)
    let rows: &[(&str, &str, Option<&str>)] = &[
        (
            "a minimum delay one second above the maximum",
            r#""minDelayTarget":16,"maxDelayTarget":15"#,
            Some(
                "http.defaultHealthyRetryPolicy.maxDelayTarget must be greater than or equal \
                 to minDelayTarget",
            ),
        ),
        (
            "a minimum delay far above the maximum",
            r#""minDelayTarget":600,"maxDelayTarget":5"#,
            Some(
                "http.defaultHealthyRetryPolicy.maxDelayTarget must be greater than or equal \
                 to minDelayTarget",
            ),
        ),
        (
            "the two delays equal, which is inside the constraint",
            r#""minDelayTarget":15,"maxDelayTarget":15"#,
            None,
        ),
        (
            "phases adding up to one more than the retry count",
            r#""numRetries":6,"numNoDelayRetries":3,"numMinDelayRetries":3,"numMaxDelayRetries":1"#,
            Some(
                "http.defaultHealthyRetryPolicy.numRetries must be greater than or equal to \
                 total of numMinDelayRetries, numNoDelayRetries and numMaxDelayRetries",
            ),
        ),
        (
            "one phase alone past the retry count",
            r#""numRetries":2,"numMaxDelayRetries":5"#,
            Some(
                "http.defaultHealthyRetryPolicy.numRetries must be greater than or equal to \
                 total of numMinDelayRetries, numNoDelayRetries and numMaxDelayRetries",
            ),
        ),
        (
            "phases adding up to exactly the retry count",
            r#""numRetries":7,"numNoDelayRetries":3,"numMinDelayRetries":3,"numMaxDelayRetries":1"#,
            None,
        ),
    ];

    for (index, (case, members, reason)) in rows.iter().enumerate() {
        let document = format!(r#"{{"http":{{"defaultHealthyRetryPolicy":{{{members}}}}}}}"#);
        let topic = sns.topic(&format!("retry-agreement-{index:02}")).await;
        let answered = set_topic(&sns, &topic, "DeliveryPolicy", &document).await;
        match reason {
            Some(reason) => assert_refused(
                case,
                &answered,
                &format!("Invalid parameter: DeliveryPolicy: {reason}"),
            ),
            None => assert_eq!(
                answered.0, 200,
                "case {case:?}: expected 200, got {} / {} {}",
                answered.0, answered.1, answered.2
            ),
        }
    }
}

/// A filter policy document of `bytes` bytes: one property matched against one value, padded
/// to the size the row is about — what is tested is the SIZE of the document, not what it
/// says.
fn filter_policy_of(bytes: usize) -> String {
    let framing = r#"{"kind":[""]}"#.len();
    format!(
        r#"{{"kind":["{}"]}}"#,
        "x".repeat(bytes.saturating_sub(framing))
    )
}

/// A `FilterPolicy` is held to its own published size in UTF-8 bytes rather than to the
/// bytes of the attribute map that carried it: a policy at the published size is stored and
/// reads back, one byte past it is refused by both calls that write the attribute, and the
/// refusal leaves the stored policy as it was and creates no subscription.
#[tokio::test]
async fn a_filter_policy_is_held_to_its_published_size() {
    let sns = Sns::new();
    let topic = sns.topic("filter-policy-size").await;
    let held = r#"{"kind":["alert"]}"#;
    // The sentence names the attribute whose value was measured, the published size and the
    // encoding the bytes are counted in; only the member it is reported under differs
    // between the two calls that write the attribute.
    let reason =
        format!("FilterPolicy: must be at most {MAX_FILTER_POLICY_BYTES} bytes long in UTF-8 encoding");
    let by_name = format!("Invalid parameter: {reason}");
    let through_the_map = format!("Invalid parameter: Attributes Reason: {reason}");

    // Policies on each side of the published size, and one in the range between the bytes
    // an attribute MAP may hold and that size — which is a policy the service stores.
    let at_bound = filter_policy_of(MAX_FILTER_POLICY_BYTES);
    let past_bound = filter_policy_of(MAX_FILTER_POLICY_BYTES + 1);
    let between = filter_policy_of(128 * 1024);
    assert_eq!(
        at_bound.len(),
        MAX_FILTER_POLICY_BYTES,
        "the document at the bound must be exactly the published size, got {} bytes",
        at_bound.len()
    );

    // (case, the document, whether the subscription takes it)
    let rows: &[(&str, &str, bool)] = &[
        ("a policy at the published size", at_bound.as_str(), true),
        (
            "a policy larger than an attribute map's own ceiling",
            between.as_str(),
            true,
        ),
        (
            "a policy one byte past the published size",
            past_bound.as_str(),
            false,
        ),
    ];

    for (index, (case, document, accepted)) in rows.iter().enumerate() {
        let endpoint = format!("arn:aws:sqs:us-east-1:000000000000:policy-size-{index:02}");
        // The write path that carries the attribute BY NAME: the subscription holds a
        // policy first, so a refusal is measured against a document it must not replace.
        let subscribed = sns
            .call(
                "Subscribe",
                &[
                    ("TopicArn", &topic),
                    ("Protocol", "sqs"),
                    ("Endpoint", &endpoint),
                    ("ReturnSubscriptionArn", "true"),
                    ("Attributes.entry.1.key", "FilterPolicy"),
                    ("Attributes.entry.1.value", held),
                ],
            )
            .await;
        assert_eq!(
            subscribed.status, 200,
            "case {case:?}: the control Subscribe expected 200, got {} / {}",
            subscribed.status, subscribed.body
        );
        let arn = subscribed
            .element("SubscriptionArn")
            .unwrap_or_else(|| panic!("case {case:?}: no SubscriptionArn in {}", subscribed.body));

        let answered = set_subscription(&sns, &arn, "FilterPolicy", document).await;
        let reported = subscription_attributes(&sns, &arn).await;
        if *accepted {
            assert_eq!(
                answered.0, 200,
                "case {case:?}: expected 200, got {} / {} {}",
                answered.0, answered.1, answered.2
            );
            assert_eq!(
                reported.get("FilterPolicy").map(String::len),
                Some(document.len()),
                "case {case:?}: the accepted policy must read back whole, got {:?} bytes",
                reported.get("FilterPolicy").map(String::len)
            );
        } else {
            assert_refused(case, &answered, &by_name);
            assert_eq!(
                reported.get("FilterPolicy").map(String::as_str),
                Some(held),
                "case {case:?}: a refused write must leave the stored policy alone, got {:?} \
                 bytes",
                reported.get("FilterPolicy").map(String::len)
            );
        }

        // And the write path that carries the attribute in the `Attributes` MAP of a
        // `Subscribe`, on an endpoint of its own: the same sentence, and a refusal creates
        // no subscription at all.
        let fresh = format!("arn:aws:sqs:us-east-1:000000000000:policy-size-map-{index:02}");
        let answer = sns
            .call(
                "Subscribe",
                &[
                    ("TopicArn", &topic),
                    ("Protocol", "sqs"),
                    ("Endpoint", &fresh),
                    ("ReturnSubscriptionArn", "true"),
                    ("Attributes.entry.1.key", "FilterPolicy"),
                    ("Attributes.entry.1.value", document),
                ],
            )
            .await;
        if *accepted {
            assert_eq!(
                answer.status, 200,
                "case {case:?} through the map: expected 200, got {} / {}",
                answer.status, answer.body
            );
            continue;
        }
        assert_refused(
            case,
            &(
                answer.status,
                answer.code(),
                answer.element("Message").unwrap_or_default(),
            ),
            &through_the_map,
        );
        let listed = sns
            .call("ListSubscriptionsByTopic", &[("TopicArn", &topic)])
            .await;
        assert!(
            !listed.elements("Endpoint").contains(&fresh),
            "case {case:?}: a refused Subscribe must create no subscription, got {}",
            listed.body
        );
    }
}

/// Write one subscription attribute, answering the status, the code and the message.
async fn set_subscription(
    sns: &Sns,
    arn: &str,
    name: &str,
    value: &str,
) -> (u16, String, String) {
    let answer = sns
        .call(
            "SetSubscriptionAttributes",
            &[
                ("SubscriptionArn", arn),
                ("AttributeName", name),
                ("AttributeValue", value),
            ],
        )
        .await;
    (
        answer.status,
        answer.code(),
        answer.element("Message").unwrap_or_default(),
    )
}
