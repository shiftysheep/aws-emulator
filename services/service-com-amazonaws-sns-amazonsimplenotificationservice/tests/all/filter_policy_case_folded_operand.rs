// SPDX-License-Identifier: CC0-1.0

//! A filter policy's `equals-ignore-case` pattern is TEXT, and the reader states the rule for
//! that match type alone — driven end to end over the awsQuery wire.
//!
//! The RULE asserted here: a case-folded equality compares a value's TEXT without regard to
//! case ("the simple JSON object that lets your subscriber receive only a subset of messages",
//! `SubscribeInput$Attributes` doc), so its pattern is a string, and a pattern that is not one
//! is refused `400 InvalidParameter` (the modelled `InvalidParameterException`,
//! `smithy_query(query="operation",operation="Subscribe,SetSubscriptionAttributes")`) with the
//! rule the service states for that match type — `equals-ignore-case match pattern must be a
//! string` — followed by the reader's position in the document. The sentence names neither the
//! property the condition sits under nor the operand it rejected, exactly as the rule for the
//! affix patterns and for a presence test's flag does not. A refused write leaves the policy the
//! subscription already holds, and the pattern the match type DOES take round-trips.
//!
//! The rows differ along what the rule generalises over: the TYPE of the operand the reader
//! stopped on (a number, a flag, null, a list, an object), whether the condition stands on its
//! own or inside the one operator the grammar nests another in (`anything-but`), the property it
//! sits under, whether it sits inside a branch of the `$or` relationship, and the write path the
//! document arrived through.

use super::filter_policy_grammar_refusals::{set_policy, stored_policy};
use super::topics_subscriptions_publish::Sns;
use super::validation_rules::subscribe_queue;

/// The status and awsQuery code SNS refuses a filter policy it would not apply with.
const REFUSAL_STATUS: u16 = 400;
const REFUSAL_CODE: &str = "InvalidParameter";

/// The reason the reader states for a case-folded pattern that is not a string.
const REASON: &str = "equals-ignore-case match pattern must be a string";

/// The policy a subscription of this suite holds before each refused write, so a refusal is
/// seen to leave a working policy standing.
const HELD: &str = r#"{"kind":[{"equals-ignore-case":"ALERT"}]}"#;

/// The queue the subscription of this suite delivers to.
const QUEUE: &str = "arn:aws:sqs:us-east-1:000000000000:case-folded-queue";

/// The sentence the reader states for a case-folded fault decided on the node written `node`
/// in `document`.
///
/// The position it reports is just past as much of the node as the reader had READ: a string,
/// a list or an object is read as far as its opening character, and every other value is a
/// single token, so reading it at all reads the whole of it.
fn case_folded_sentence(document: &str, node: &str) -> String {
    let at = document
        .find(node)
        .unwrap_or_else(|| panic!("{node:?} is not part of {document:?}"));
    let column = if node.starts_with(['"', '{', '[']) {
        at + 2
    } else {
        at + node.len() + 1
    };
    format!("{REASON}\n at [Source: (String)\"{document}\"; line: 1, column: {column}]")
}

/// RULE: a case-folded pattern that is not a string is refused with the rule for that match
/// type and the reader's own position, on either write path, and the stored policy stands.
#[tokio::test]
async fn a_case_folded_pattern_that_is_not_a_string_states_its_own_rule() {
    let sns = Sns::new();
    let topic = sns.topic("case-folded-pattern").await;
    let subscribed = subscribe_queue(&sns, &topic, QUEUE, &[("FilterPolicy", HELD)]).await;
    assert_eq!(
        subscribed.status, 200,
        "setup: the control subscription must exist, got {} / {}",
        subscribed.status, subscribed.body
    );
    let control = subscribed
        .element("SubscriptionArn")
        .unwrap_or_else(|| panic!("setup: no SubscriptionArn in {}", subscribed.body));

    // (case, the document, the node the reader stopped on)
    let rows: &[(&str, &str, &str)] = &[
        (
            "an operand that is a number",
            r#"{"tier":[{"equals-ignore-case":7}]}"#,
            "7",
        ),
        (
            "an operand that is a floating-point number",
            r#"{"tier":[{"equals-ignore-case":7.5}]}"#,
            "7.5",
        ),
        (
            "an operand that is a flag",
            r#"{"tier":[{"equals-ignore-case":true}]}"#,
            "true",
        ),
        (
            "an operand that is null",
            r#"{"tier":[{"equals-ignore-case":null}]}"#,
            "null",
        ),
        (
            "an operand that is a list of strings",
            r#"{"tier":[{"equals-ignore-case":["gold","silver"]}]}"#,
            r#"["gold","silver"]"#,
        ),
        (
            "an operand that is an object naming another match type",
            r#"{"tier":[{"equals-ignore-case":{"prefix":"go"}}]}"#,
            r#"{"prefix":"go"}"#,
        ),
        (
            "a negated case-folded pattern whose operand is a number",
            r#"{"tier":[{"anything-but":{"equals-ignore-case":7}}]}"#,
            "7",
        ),
        (
            "the same condition under another property name",
            r#"{"origin":[{"equals-ignore-case":0}]}"#,
            "0",
        ),
        (
            "a case-folded pattern inside one branch of the $or relationship",
            r#"{"$or":[{"kind":["alert"]},{"tier":[{"equals-ignore-case":2}]}]}"#,
            "2",
        ),
    ];

    for (case, policy, node) in rows {
        let expected = format!(
            "Invalid parameter: FilterPolicy: {}",
            case_folded_sentence(policy, node)
        );

        // Given the attribute BY NAME, the reason follows the attribute's own clause.
        let by_name = set_policy(&sns, &control, policy).await;
        assert_eq!(
            by_name.status, REFUSAL_STATUS,
            "case {case:?}: SetSubscriptionAttributes expected HTTP {REFUSAL_STATUS}, got {} / {}",
            by_name.status, by_name.body
        );
        assert_eq!(
            by_name.code(),
            REFUSAL_CODE,
            "case {case:?}: expected the {REFUSAL_CODE} code, got {}",
            by_name.body
        );
        assert_eq!(
            by_name.element("Message").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {}",
            by_name.body
        );

        // The write left the policy the subscription already held.
        let held = stored_policy(&sns, &control).await;
        assert_eq!(
            held.as_deref(),
            Some(HELD),
            "case {case:?}: the refused write must leave the stored policy standing, got {held:?}"
        );

        // And through the Attributes MAP of a Subscribe, where the frame names the member the
        // document arrived in.
        let through_the_map = subscribe_queue(&sns, &topic, QUEUE, &[("FilterPolicy", policy)]).await;
        assert_eq!(
            through_the_map.status, REFUSAL_STATUS,
            "case {case:?}: Subscribe expected HTTP {REFUSAL_STATUS}, got {} / {}",
            through_the_map.status, through_the_map.body
        );
        let framed = format!(
            "Invalid parameter: Attributes Reason: FilterPolicy: {}",
            case_folded_sentence(policy, node)
        );
        assert_eq!(
            through_the_map.element("Message").as_deref(),
            Some(framed.as_str()),
            "case {case:?}: expected {framed:?}, got {}",
            through_the_map.body
        );
    }
}

/// RULE, the other side of it: the pattern a case-folded equality DOES take — a string — is
/// stored and read back, so the refusals above are about the operand's type and not about the
/// match type.
#[tokio::test]
async fn the_pattern_a_case_folded_equality_takes_is_stored() {
    let sns = Sns::new();
    let topic = sns.topic("case-folded-taken").await;
    let subscribed = subscribe_queue(
        &sns,
        &topic,
        "arn:aws:sqs:us-east-1:000000000000:case-folded-taken",
        &[],
    )
    .await;
    assert_eq!(
        subscribed.status, 200,
        "setup: the subscription must exist, got {} / {}",
        subscribed.status, subscribed.body
    );
    let arn = subscribed
        .element("SubscriptionArn")
        .unwrap_or_else(|| panic!("setup: no SubscriptionArn in {}", subscribed.body));

    // (case, the document)
    let rows: &[(&str, &str)] = &[
        (
            "a case-folded pattern",
            r#"{"tier":[{"equals-ignore-case":"GOLD"}]}"#,
        ),
        (
            "a case-folded pattern holding no character",
            r#"{"tier":[{"equals-ignore-case":""}]}"#,
        ),
        (
            "a negated case-folded pattern",
            r#"{"tier":[{"anything-but":{"equals-ignore-case":"GOLD"}}]}"#,
        ),
        (
            "a case-folded affix pattern",
            r#"{"tier":[{"prefix":{"equals-ignore-case":"GO"}}]}"#,
        ),
    ];

    for (case, policy) in rows {
        let answer = set_policy(&sns, &arn, policy).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the write to be stored, got {} / {}",
            answer.status, answer.body
        );
        let held = stored_policy(&sns, &arn).await;
        assert_eq!(
            held.as_deref(),
            Some(*policy),
            "case {case:?}: the accepted policy must read back as it was written, got {held:?}"
        );
    }
}
