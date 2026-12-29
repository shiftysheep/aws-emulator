// SPDX-License-Identifier: CC0-1.0

//! The documented bound of the throttle policy inside a delivery policy document.
//!
//! A delivery policy is schema-validated when it is WRITTEN, so a delivery RATE the service
//! would never deliver at is refused rather than stored — the same stage the document's
//! retry members are held to their published bounds at
//! ([`super::retry_policy_bounds`]). The throttle policy states one member, the most
//! notifications SNS delivers to the subscriber in a second, and the floor of that rate is
//! one per second: a rate below it asks for a subscription nothing would ever be delivered
//! to, which is not a throttle at all.
//!
//! The same throttle policy appears in both documents a delivery policy is written as — a
//! topic's `http.defaultThrottlePolicy` and a subscription's own `throttlePolicy` — so one
//! bound serves both, and the member path the refusal names is the only difference between
//! them.

use super::{
    AttributeMember, ConfiguredDeliveryPolicy, ConfiguredSubscriptionDeliveryPolicy,
    DELIVERY_POLICY_ATTRIBUTE,
};

/// The member a SUBSCRIPTION's delivery policy carries its throttle policy under: the
/// document governs one subscription, so the policy is at its top level.
const SUBSCRIPTION_THROTTLE_POLICY_PATH: &str = "throttlePolicy";

/// The member a TOPIC's delivery policy carries the throttle policy its HTTP/S deliveries
/// default to under, inside the protocol group such a document states its defaults in.
const TOPIC_THROTTLE_POLICY_MEMBER: &str = "defaultThrottlePolicy";

/// The member a throttle policy states its rate under (SNS Developer Guide, "Amazon SNS
/// delivery policy": `maxReceivesPerSecond`, the maximum number of deliveries per second
/// per subscription).
const MAX_RECEIVES_PER_SECOND_MEMBER: &str = "maxReceivesPerSecond";

/// The slowest delivery rate a throttle policy may ask for: one receive per second. The
/// floor is the published one rather than this emulator's choice, so a policy this refuses
/// is one a real account refuses too.
const MIN_RECEIVES_PER_SECOND: i64 = 1;

/// The reason clause a throttle policy whose rate is below that floor is refused for: the
/// member that failed by the path it is written at, and the bound it crossed.
///
/// The limit is the published floor rather than anything the request carried, so the
/// sentence tells the caller exactly which number to change and what to change it to.
fn below_the_floor_reason(path: &str) -> String {
    format!(
        "{path}.{MAX_RECEIVES_PER_SECOND_MEMBER} must be >= {MIN_RECEIVES_PER_SECOND}"
    )
}

/// Why the throttle policy a caller wrote asks for a rate below the published floor, or
/// `None` when it asks for one at or above it — and for a policy that states no rate at
/// all, or states it as something that is no number, neither of which this bound is about.
///
/// The rate is read as a real number rather than as a whole one, because a fraction of a
/// receive per second is below the floor exactly as zero is.
fn throttle_policy_reason(policy: &serde_json::Value, path: &str) -> Option<String> {
    let rate = policy.get(MAX_RECEIVES_PER_SECOND_MEMBER)?.as_f64()?;
    (rate < MIN_RECEIVES_PER_SECOND as f64).then(|| below_the_floor_reason(path))
}

/// The WHOLE message a write of a SUBSCRIPTION's `DeliveryPolicy` is refused with when the
/// throttle policy it states asks for a rate below the published floor, or `None` when it
/// does not.
///
/// Reported under the member the write arrived in ([`AttributeMember::refusal`]) like every
/// other refusal of an attribute's value: a document carried in the `Attributes` MAP of a
/// `Subscribe` is told which member of the request holds the value at fault, while one
/// given the attribute BY NAME needs no such frame.
///
/// A value whose SHAPE is not a delivery policy document at all carries no throttle policy
/// either, so it is `None` here and refused by
/// [`super::subscription_delivery_policy_refusal`] instead.
pub fn subscription_throttle_policy_refusal(
    value: &str,
    member: AttributeMember,
) -> Option<String> {
    let configured = serde_json::from_str::<ConfiguredSubscriptionDeliveryPolicy>(value).ok()?;
    let reason = throttle_policy_reason(
        configured.throttle_policy.as_ref()?,
        SUBSCRIPTION_THROTTLE_POLICY_PATH,
    )?;
    Some(member.refusal(DELIVERY_POLICY_ATTRIBUTE, &reason))
}

/// The WHOLE message a write of a TOPIC's `DeliveryPolicy` is refused with when the
/// throttle policy its HTTP/S deliveries default to asks for a rate below the published
/// floor, or `None` when it does not.
///
/// The same floor as a subscription's, because it is the same throttle policy: a topic
/// writes it one level down, under the protocol it states the defaults for.
pub fn topic_throttle_policy_refusal(value: &str, member: AttributeMember) -> Option<String> {
    let configured = serde_json::from_str::<ConfiguredDeliveryPolicy>(value).ok()?;
    let http = configured.http?;
    let policy = http.other.get(TOPIC_THROTTLE_POLICY_MEMBER)?;
    let reason = throttle_policy_reason(policy, &format!("http.{TOPIC_THROTTLE_POLICY_MEMBER}"))?;
    Some(member.refusal(DELIVERY_POLICY_ATTRIBUTE, &reason))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a throttle policy's rate is held to the published floor of one receive per
    /// second in whichever document carries it, and the refusal names that member by the
    /// path its own document writes it at.
    ///
    /// The rows differ along what the rule generalises over: how far below the floor the
    /// rate is (zero, a negative rate, a fraction), whether it is at the floor or above it,
    /// whether the document states a throttle policy at all, and which document carries it.
    #[test]
    fn a_throttle_rate_below_one_per_second_is_refused() {
        // (case, the subscription document, the clause it is refused for)
        let subscriptions: &[(&str, &str, Option<&str>)] = &[
            (
                "no deliveries at all",
                r#"{"throttlePolicy":{"maxReceivesPerSecond":0}}"#,
                Some("throttlePolicy.maxReceivesPerSecond must be >= 1"),
            ),
            (
                "a negative rate",
                r#"{"throttlePolicy":{"maxReceivesPerSecond":-4}}"#,
                Some("throttlePolicy.maxReceivesPerSecond must be >= 1"),
            ),
            (
                "a fraction of a receive",
                r#"{"throttlePolicy":{"maxReceivesPerSecond":0.5}}"#,
                Some("throttlePolicy.maxReceivesPerSecond must be >= 1"),
            ),
            (
                "at the floor",
                r#"{"throttlePolicy":{"maxReceivesPerSecond":1}}"#,
                None,
            ),
            (
                "well above the floor",
                r#"{"throttlePolicy":{"maxReceivesPerSecond":2500}}"#,
                None,
            ),
            (
                "a throttle policy stating no rate",
                r#"{"throttlePolicy":{}}"#,
                None,
            ),
            (
                "no throttle policy at all",
                r#"{"healthyRetryPolicy":{"numRetries":3}}"#,
                None,
            ),
        ];
        for (case, document, clause) in subscriptions {
            let expected = clause.map(|clause| format!("Invalid parameter: DeliveryPolicy: {clause}"));
            let refusal = subscription_throttle_policy_refusal(document, AttributeMember::Named);
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
            // The same fault carried in an `Attributes` map names that member as well.
            let framed = clause
                .map(|clause| format!("Invalid parameter: Attributes Reason: DeliveryPolicy: {clause}"));
            let refusal = subscription_throttle_policy_refusal(document, AttributeMember::Map);
            assert_eq!(
                refusal, framed,
                "case {case:?} through the map: expected {framed:?}, got {refusal:?}"
            );
        }

        // (case, the topic document, the clause it is refused for)
        let topics: &[(&str, &str, Option<&str>)] = &[
            (
                "no deliveries at all",
                r#"{"http":{"defaultThrottlePolicy":{"maxReceivesPerSecond":0}}}"#,
                Some("http.defaultThrottlePolicy.maxReceivesPerSecond must be >= 1"),
            ),
            (
                "a negative rate",
                r#"{"http":{"defaultThrottlePolicy":{"maxReceivesPerSecond":-1}}}"#,
                Some("http.defaultThrottlePolicy.maxReceivesPerSecond must be >= 1"),
            ),
            (
                "at the floor",
                r#"{"http":{"defaultThrottlePolicy":{"maxReceivesPerSecond":1}}}"#,
                None,
            ),
            (
                "above the floor",
                r#"{"http":{"defaultThrottlePolicy":{"maxReceivesPerSecond":5}}}"#,
                None,
            ),
            (
                "no throttle policy at all",
                r#"{"http":{"defaultHealthyRetryPolicy":{"numRetries":3}}}"#,
                None,
            ),
            ("no protocol group at all", "{}", None),
        ];
        for (case, document, clause) in topics {
            let expected = clause
                .map(|clause| format!("Invalid parameter: Attributes Reason: DeliveryPolicy: {clause}"));
            let refusal = topic_throttle_policy_refusal(document, AttributeMember::Map);
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }
}
