// SPDX-License-Identifier: CC0-1.0

//! WHERE a filter policy nests is a fact about the WHOLE document, and the scope it is applied
//! under decides whether such a document can be stored at all — driven end to end over the
//! awsQuery wire.
//!
//! The RULE asserted here: a message attribute is a flat name and value — "MessageAttributes
//! (default) – The filter is applied on the message attributes. MessageBody – The filter is
//! applied on the message body"
//! (`smithy_query(query="doc",shape="SubscribeInput",member="Attributes")`) — so a policy
//! scoped to the message attributes may name no property INSIDE a property, wherever that
//! nesting sits. `$or` is the one relationship the grammar names and the branches it lists are
//! policies of their own, so a property holding an object inside a branch nests exactly as one
//! at the document's root does: such a write is refused `400 InvalidParameter` (the modelled
//! `InvalidParameterException`,
//! `smithy_query(query="operation",operation="Subscribe,SetSubscriptionAttributes")`) with the
//! sentence `Filter policy scope MessageAttributes does not support nested filter policy`,
//! framed by the member the write arrived in — the `Attributes` MAP of a `Subscribe` is named,
//! while a write given the attribute BY NAME needs no such frame — no subscription is created
//! for it and a stored policy is left standing. The same document under `FilterPolicyScope`
//! `MessageBody` is accepted and reads back byte for byte.
//!
//! The rows differ along what the rule generalises over: WHERE the nesting sits (the root, one
//! branch of a `$or`, a branch of a `$or` inside a branch, the second branch rather than the
//! first), how deep the nested object goes, whether the scope was named explicitly or left to
//! its default, and the write path the document arrived through.

use super::filter_policy_grammar_refusals::{set_policy, stored_policy};
use super::topics_subscriptions_publish::Sns;
use super::validation_rules::subscribe_queue;

/// The status and awsQuery code SNS refuses a policy the stored scope cannot apply with.
const REFUSAL_STATUS: u16 = 400;
const REFUSAL_CODE: &str = "InvalidParameter";

/// The sentence such a write is refused with, as each write path frames it: a document carried
/// in the `Attributes` MAP of a `Subscribe` is told which member of the request holds the policy
/// at fault, and one given the attribute BY NAME needs no such frame. Neither carries any part
/// of the document or a position in it.
const REFUSAL_BY_NAME: &str =
    "Invalid parameter: Filter policy scope MessageAttributes does not support nested filter policy";
const REFUSAL_IN_THE_MAP: &str = "Invalid parameter: Attributes Reason: Filter policy scope \
     MessageAttributes does not support nested filter policy";

/// The scope that applies a policy on the message BODY, where nesting is meaningful.
const BODY_SCOPE: &str = "MessageBody";

/// The policy a subscription of this suite holds before each refused write, so a refusal is seen
/// to leave a working policy standing.
const HELD: &str = r#"{"kind":["order"]}"#;

/// The queue the subscriptions of this suite deliver to.
const QUEUE: &str = "arn:aws:sqs:us-east-1:000000000000:or-nesting-queue";

/// How many subscriptions the topic `topic` holds right now.
async fn subscriptions_of(sns: &Sns, topic: &str) -> usize {
    sns.call("ListSubscriptionsByTopic", &[("TopicArn", topic)])
        .await
        .elements("SubscriptionArn")
        .len()
}

/// RULE: a policy that nests — wherever the nesting sits — is refused under the attribute scope,
/// creates no subscription and leaves a stored policy standing.
#[tokio::test]
async fn a_nested_policy_is_refused_under_the_attribute_scope_wherever_it_nests() {
    let sns = Sns::new();
    let topic = sns.topic("or-branch-nesting").await;
    let subscribed = subscribe_queue(&sns, &topic, QUEUE, &[("FilterPolicy", HELD)]).await;
    assert_eq!(
        subscribed.status, 200,
        "setup: the control subscription must exist, got {} / {}",
        subscribed.status, subscribed.body
    );
    let control = subscribed
        .element("SubscriptionArn")
        .unwrap_or_else(|| panic!("setup: no SubscriptionArn in {}", subscribed.body));
    let before = subscriptions_of(&sns, &topic).await;

    // (case, the document, whether the scope is named explicitly rather than left to default)
    let rows: &[(&str, &str, bool)] = &[
        (
            "a property at the root holding an object",
            r#"{"ship":{"mode":["rush"]}}"#,
            false,
        ),
        (
            "a property holding an object beside a flat property",
            r#"{"kind":["order"],"ship":{"mode":["rush"]}}"#,
            false,
        ),
        (
            "a $or branch holding an object",
            r#"{"kind":["order"],"$or":[{"tier":["gold"]},{"ship":{"mode":["rush"]}}]}"#,
            false,
        ),
        (
            "the same document with the default scope named explicitly",
            r#"{"kind":["order"],"$or":[{"tier":["gold"]},{"ship":{"mode":["rush"]}}]}"#,
            true,
        ),
        (
            "the FIRST $or branch holding an object",
            r#"{"$or":[{"ship":{"mode":["rush"]}},{"tier":["gold"]}]}"#,
            false,
        ),
        (
            "a $or branch inside a $or branch holding an object",
            r#"{"$or":[{"tier":["gold"]},{"$or":[{"tier":["silver"]},{"ship":{"mode":["rush"]}}]}]}"#,
            false,
        ),
        (
            "a $or branch whose object nests two levels deep",
            r#"{"$or":[{"tier":["gold"]},{"ship":{"leg":{"mode":["rush"]}}}]}"#,
            false,
        ),
    ];

    for (case, policy, explicit_scope) in rows {
        // Given the attribute BY NAME, with the scope the subscription already holds.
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
            Some(REFUSAL_BY_NAME),
            "case {case:?}: expected {REFUSAL_BY_NAME:?}, got {}",
            by_name.body
        );
        let held = stored_policy(&sns, &control).await;
        assert_eq!(
            held.as_deref(),
            Some(HELD),
            "case {case:?}: the refused write must leave the stored policy standing, got {held:?}"
        );

        // And through the Attributes MAP of a Subscribe, which creates NO subscription for it.
        let mut attributes: Vec<(&str, &str)> = vec![("FilterPolicy", policy)];
        if *explicit_scope {
            attributes.push(("FilterPolicyScope", "MessageAttributes"));
        }
        let through_the_map = subscribe_queue(&sns, &topic, QUEUE, &attributes).await;
        assert_eq!(
            through_the_map.status, REFUSAL_STATUS,
            "case {case:?}: Subscribe expected HTTP {REFUSAL_STATUS}, got {} / {}",
            through_the_map.status, through_the_map.body
        );
        assert_eq!(
            through_the_map.element("Message").as_deref(),
            Some(REFUSAL_IN_THE_MAP),
            "case {case:?}: expected {REFUSAL_IN_THE_MAP:?}, got {}",
            through_the_map.body
        );
        let now = subscriptions_of(&sns, &topic).await;
        assert_eq!(
            now, before,
            "case {case:?}: a refused Subscribe must create no subscription, the topic held \
             {before} and now holds {now}"
        );
    }
}

/// RULE, the other side of it: the very documents refused above are accepted under the scope
/// that applies a policy on the message BODY, and a policy that does NOT nest is accepted under
/// the attribute scope — so the refusals are about the nesting under that scope and not about
/// the `$or` relationship.
#[tokio::test]
async fn the_same_documents_are_accepted_where_nesting_is_meaningful() {
    let sns = Sns::new();
    let topic = sns.topic("or-branch-nesting-taken").await;

    // (case, the document, the scope it is written under)
    let rows: &[(&str, &str, Option<&str>)] = &[
        (
            "a $or branch holding an object, under the body scope",
            r#"{"kind":["order"],"$or":[{"tier":["gold"]},{"ship":{"mode":["rush"]}}]}"#,
            Some(BODY_SCOPE),
        ),
        (
            "a $or branch inside a $or branch, under the body scope",
            r#"{"$or":[{"tier":["gold"]},{"$or":[{"tier":["silver"]},{"ship":{"mode":["rush"]}}]}]}"#,
            Some(BODY_SCOPE),
        ),
        (
            "a root property holding an object, under the body scope",
            r#"{"ship":{"mode":["rush"]}}"#,
            Some(BODY_SCOPE),
        ),
        (
            "a flat $or, under the default attribute scope",
            r#"{"kind":["order"],"$or":[{"tier":["gold"]},{"ship":["rush"]}]}"#,
            None,
        ),
        (
            "a flat $or whose branches carry operator conditions, under the attribute scope",
            r#"{"$or":[{"tier":[{"prefix":"go"}]},{"tier":[{"anything-but":["silver"]}]}]}"#,
            None,
        ),
    ];

    for (index, (case, policy, scope)) in rows.iter().enumerate() {
        let mut attributes: Vec<(&str, &str)> = Vec::new();
        if let Some(scope) = scope {
            attributes.push(("FilterPolicyScope", scope));
        }
        attributes.push(("FilterPolicy", policy));
        let endpoint = format!("{QUEUE}-taken-{index}");
        let answer = subscribe_queue(&sns, &topic, &endpoint, &attributes).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the subscription to be created, got {} / {}",
            answer.status, answer.body
        );
        let arn = answer
            .element("SubscriptionArn")
            .unwrap_or_else(|| panic!("case {case:?}: no SubscriptionArn in {}", answer.body));
        let held = stored_policy(&sns, &arn).await;
        assert_eq!(
            held.as_deref(),
            Some(*policy),
            "case {case:?}: the accepted policy must read back as it was written, got {held:?}"
        );
    }
}
