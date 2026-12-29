// SPDX-License-Identifier: CC0-1.0

//! Whether the SUBSCRIPTION a subscription attribute is written on gives that attribute
//! anything to govern: the records and the resources its value names have to be ones this
//! subscription could really act on, which neither the value's own shape nor the protocol
//! it is scoped to decides.

use super::*;

/// The reason SNS refuses a `RedrivePolicy` whose dead-letter target is a queue of ANOTHER
/// region with.
///
/// SNS moves an undeliverable notification to that queue itself, and it sends from the
/// region the subscription lives in, so a queue of another region is one this subscription
/// could never write a dead letter to — the policy is refused rather than stored against a
/// target nothing would ever reach. The clause names the member of the document at fault and
/// the rule it broke, and neither region is echoed back. Recorded evidence: a `Subscribe`
/// whose `Attributes` map names a dead-letter queue in another Region answers `400
/// InvalidParameter` with `Invalid parameter: Attributes Reason: RedrivePolicy:
/// deadLetterTargetArn must be in the same region as the subscription`.
const DEAD_LETTER_TARGET_OTHER_REGION_REASON: &str =
    "deadLetterTargetArn must be in the same region as the subscription";

/// The reason SNS refuses a `RedrivePolicy` whose dead-letter target is not a FIFO queue on
/// a subscription that IS one with.
///
/// A FIFO queue takes a message only from a sender that states the ordering members a FIFO
/// queue requires, so the undeliverable messages of a FIFO subscriber are held in a FIFO
/// queue: a target of any other kind is one those dead letters could not be written to.
/// Entirely fixed text, naming the queue kind required and the subscription that requires
/// it, with no value of the request in it. Recorded evidence: a standard queue as the
/// `deadLetterTargetArn` of a FIFO subscription answers `400 InvalidParameter` with exactly
/// this sentence.
const DEAD_LETTER_TARGET_NOT_FIFO_REASON: &str =
    "must use a FIFO queue as DLQ for a FIFO Subscription to a FIFO Topic.";

/// The WHOLE `InvalidParameter` message SNS refuses a subscription attribute with when
/// the SUBSCRIPTION it is written on gives it nothing to govern, or `None` when the
/// subscription accepts it.
///
/// A `ReplayPolicy` names a window of the topic's message archive to redeliver from
/// (`SubscribeInput$Attributes` doc), so it can only be set where that archive exists: a
/// topic with no archive policy archives nothing. A `RedrivePolicy` names the queue the
/// subscription's undeliverable messages are held in, so that queue has to be one this
/// subscription could really write a dead letter to: in the subscription's own region
/// ([`DEAD_LETTER_TARGET_OTHER_REGION_REASON`], judged first, because a queue of another
/// region is out of reach whatever kind it is), and a FIFO queue where the SUBSCRIPTION is a
/// FIFO one ([`DEAD_LETTER_TARGET_NOT_FIFO_REASON`]) — which is what its own ENDPOINT says
/// ([`is_fifo_queue_arn`]) and not what the topic's kind says. Only that direction is
/// constrained: a subscriber that is not a FIFO queue holds its dead letters in whichever
/// queue the policy names, FIFO or standard. Recorded evidence: `Subscribe` of a STANDARD
/// queue to a FIFO topic naming a STANDARD dead-letter queue answers with a subscription ARN,
/// and so does one naming a FIFO dead-letter queue.
/// Shared by every operation that writes a subscription attribute, so the rule does not
/// depend on which call carried the write.
///
/// `endpoint` is the subscription's own endpoint — the one the write lands on, which for a
/// re-subscribe is the endpoint the request named.
pub fn subscription_attribute_topic_refusal(
    name: &str,
    value: &str,
    topic: Option<&TopicRecord>,
    endpoint: Option<&str>,
    member: AttributeMember,
) -> Option<String> {
    if name == REPLAY_POLICY_ATTRIBUTE && topic.is_none_or(|topic| !topic.is_archiving()) {
        return Some(REPLAY_WITHOUT_ARCHIVE_REFUSAL.to_string());
    }
    if name != REDRIVE_POLICY_ATTRIBUTE {
        return None;
    }
    let target = json_object(value)
        .and_then(|members| {
            members
                .get(DEAD_LETTER_TARGET_ARN)
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    // The subscription lives in the region of the topic it is a subscription OF, which is
    // the region its own ARN carries. A target naming another region is refused here,
    // ahead of the queue-kind rule below: the kind of a queue the subscription could not
    // reach at all is beside the point.
    let subscription_region = topic.and_then(|topic| arn_region(&topic.arn));
    if let Some(region) = subscription_region {
        if arn_region(&target).is_some_and(|named| named != region) {
            return Some(member.refusal(
                REDRIVE_POLICY_ATTRIBUTE,
                DEAD_LETTER_TARGET_OTHER_REGION_REASON,
            ));
        }
    }
    // A FIFO subscriber is one whose ENDPOINT is a FIFO queue, whatever kind of topic it is
    // subscribed to: a FIFO topic delivers to a standard queue as well, and such a
    // subscriber is a standard one. Its dead letters go to a FIFO queue; every other
    // subscriber's go to whichever queue the policy names, so only this direction is
    // refused.
    let fifo_subscription = endpoint.is_some_and(is_fifo_queue_arn);
    (fifo_subscription && !is_fifo_queue_arn(&target))
        .then(|| member.refusal(REDRIVE_POLICY_ATTRIBUTE, DEAD_LETTER_TARGET_NOT_FIFO_REASON))
}
