// SPDX-License-Identifier: CC0-1.0

//! The documented bounds of the retry policy inside a delivery policy document.
//!
//! A delivery policy is schema-validated when it is WRITTEN, so a retry budget the
//! service would never run under is refused rather than stored: "the value must be a
//! delivery policy document" ([`super::delivery_policy_refusal`]) judges the document's
//! SHAPE, and the rules here judge its retry policy member by member — the numbers against
//! their published bounds, and the backoff curve against the published vocabulary. The
//! document's OTHER bounded member, the rate its throttle policy asks for, is judged beside
//! them ([`super::throttle_policy_bounds`]) by the two entry points below: one write of a
//! delivery policy is held to every published bound of the document it wrote, whichever
//! section carries the member at fault.
//!
//! The same retry policy appears in both documents a delivery policy is written as — a
//! topic's `http.defaultHealthyRetryPolicy` and a subscription's own
//! `healthyRetryPolicy` — so one catalog of bounds serves both, and the member path the
//! refusal names is the only difference between them.
//!
//! The bounds are the published ones (SNS Developer Guide, "Amazon SNS message delivery
//! retries": `minDelayTarget` and `maxDelayTarget` are delays in seconds of at least 1
//! and at most 3600, `numRetries` is a count of 0 to 100, and each phase's retry count is
//! a count of at least 0), not this emulator's choice, so a policy this refuses is one a
//! real account refuses too.

use super::{
    AttributeMember, ConfiguredDeliveryPolicy, ConfiguredRetryPolicy,
    ConfiguredSubscriptionDeliveryPolicy, DELIVERY_POLICY_ATTRIBUTE,
};

/// The member a SUBSCRIPTION's delivery policy carries its retry policy under: the
/// document governs one subscription, so the retry policy is at its top level.
pub const SUBSCRIPTION_RETRY_POLICY_PATH: &str = "healthyRetryPolicy";

/// The member a TOPIC's delivery policy carries the retry policy its HTTP/S deliveries
/// default to under.
pub const TOPIC_RETRY_POLICY_PATH: &str = "http.defaultHealthyRetryPolicy";

/// The shortest delay a retry may be asked to wait, in seconds.
const MIN_DELAY_SECONDS: i64 = 1;

/// The longest delay a retry may be asked to wait, in seconds — the ceiling of the
/// backoff window a delivery policy can describe.
const MAX_DELAY_SECONDS: i64 = 3600;

/// The largest total retry count a delivery policy may ask for.
const MAX_RETRIES: i64 = 100;

/// One retry-policy member's documented bounds, and how to read that member out of the
/// policy a caller wrote.
struct RetryPolicyBound {
    /// The member's name in the document, which the refusal names.
    member: &'static str,
    /// The smallest value the member takes.
    minimum: i64,
    /// The largest value the member takes, or `None` for a member whose published
    /// constraint is a floor alone.
    maximum: Option<i64>,
    /// The value the caller wrote for it, or `None` when the caller named no value.
    value: fn(&ConfiguredRetryPolicy) -> Option<i64>,
}

/// Every retry-policy member whose value SNS bounds, in the order a document lists them,
/// so a document that crosses more than one bound is refused for the same member every
/// time.
const RETRY_POLICY_BOUNDS: &[RetryPolicyBound] = &[
    RetryPolicyBound {
        member: "minDelayTarget",
        minimum: MIN_DELAY_SECONDS,
        maximum: Some(MAX_DELAY_SECONDS),
        value: |retry| retry.min_delay_target,
    },
    RetryPolicyBound {
        member: "maxDelayTarget",
        minimum: MIN_DELAY_SECONDS,
        maximum: Some(MAX_DELAY_SECONDS),
        value: |retry| retry.max_delay_target,
    },
    RetryPolicyBound {
        member: "numRetries",
        minimum: 0,
        maximum: Some(MAX_RETRIES),
        value: |retry| retry.num_retries,
    },
    RetryPolicyBound {
        member: "numNoDelayRetries",
        minimum: 0,
        maximum: None,
        value: |retry| retry.num_no_delay_retries,
    },
    RetryPolicyBound {
        member: "numMinDelayRetries",
        minimum: 0,
        maximum: None,
        value: |retry| retry.num_min_delay_retries,
    },
    RetryPolicyBound {
        member: "numMaxDelayRetries",
        minimum: 0,
        maximum: None,
        value: |retry| retry.num_max_delay_retries,
    },
];

/// The reason clause a delivery policy whose retry member is outside
/// its documented bounds is refused for: the member that failed by the
/// path it is written at, and the bound it crossed.
///
/// The limit is the DOCUMENTED bound rather than anything the request carried, and the
/// member path is the one the document writes it at, so the sentence tells the caller
/// exactly which number to change and what to change it to.
fn bound_reason(path: &str, member: &str, relation: &str, limit: i64) -> String {
    format!("{path}.{member} must be {relation} {limit}")
}

/// The member of a retry policy that names the curve its retry delays follow.
const BACKOFF_FUNCTION_MEMBER: &str = "backoffFunction";

/// The reason clause a retry policy naming a backoff curve outside the published vocabulary
/// is refused for, or `None` when it names one of them (and for a policy that names none at
/// all, which keeps the account system default).
///
/// The curve is a closed set rather than a range ([`super::BACKOFF_FUNCTIONS`]), and the set
/// is matched without regard to CASE: the recorded service accepts a published curve written
/// in another case and refuses only a name that is none of the four however it is spelled.
///
/// The clause is the one SNS words for a member whose VALUE its document reader does not
/// accept: the member by the path the document writes it at, and the value the request
/// carried, each in brackets. The bracketed value comes from the request so the caller can
/// see which of its members the service read. Like every bound above, it is FRAMED by the
/// caller, so one clause serves both documents and both input members.
fn backoff_function_reason(retry: &ConfiguredRetryPolicy, path: &str) -> Option<String> {
    let function = retry.backoff_function.as_deref()?;
    super::published_backoff_function(function)
        .is_none()
        .then(|| {
            format!(
                "Invalid JSON member value [{path}.{BACKOFF_FUNCTION_MEMBER}]: the value \
                 [{function}] is not a valid backoff function"
            )
        })
}

/// Why the retry policy a caller wrote is outside its documented bounds, or `None` when
/// every member it names is within them.
///
/// `path` is where the document carries this retry policy
/// ([`SUBSCRIPTION_RETRY_POLICY_PATH`] / [`TOPIC_RETRY_POLICY_PATH`]), which is how the
/// refusal names the member.
///
/// The numeric members are judged in the order the document lists them, and the backoff
/// curve — the one member whose domain is a vocabulary rather than a range
/// ([`backoff_function_reason`]) — last, which is where the document writes it.
fn retry_policy_refusal(retry: &ConfiguredRetryPolicy, path: &str) -> Option<String> {
    RETRY_POLICY_BOUNDS
        .iter()
        .find_map(|bound| {
            let value = (bound.value)(retry)?;
            if value < bound.minimum {
                return Some(bound_reason(
                    path,
                    bound.member,
                    "greater than or equal to",
                    bound.minimum,
                ));
            }
            let maximum = bound.maximum?;
            (value > maximum)
                .then(|| bound_reason(path, bound.member, "less than or equal to", maximum))
        })
        .or_else(|| backoff_function_reason(retry, path))
}

/// The WHOLE message a write of a SUBSCRIPTION's `DeliveryPolicy` is refused with when a
/// bounded member of the document it wrote is outside its published bound, or `None` when
/// every one of them is within it.
///
/// The sentence is reported under the member the write arrived in
/// ([`super::AttributeMember`]), like every other refusal of an attribute's value and like
/// the same fault in a TOPIC's document below: a document carried in the `Attributes` MAP of
/// a `Subscribe` is told which member of the request holds the value at fault, while one
/// given the attribute BY NAME needs no such frame. Recorded evidence: a `Subscribe` whose
/// `Attributes` map carries a delivery policy asking for a throttle rate below the published
/// floor answers `400 InvalidParameter` with `Invalid parameter: Attributes Reason:
/// DeliveryPolicy: throttlePolicy.maxReceivesPerSecond must be >= 1`, where the retry bound
/// written through `SetSubscriptionAttributes` carries no member frame.
///
/// A value whose SHAPE is not a delivery policy document at all carries no bounded
/// member either, so it is `None` here and refused by
/// [`super::subscription_delivery_policy_refusal`] instead.
pub fn subscription_delivery_policy_bounds_refusal(
    value: &str,
    member: AttributeMember,
) -> Option<String> {
    let configured = serde_json::from_str::<ConfiguredSubscriptionDeliveryPolicy>(value).ok()?;
    let retry = configured
        .healthy_retry_policy
        .as_ref()
        .and_then(|retry| retry_policy_refusal(retry, SUBSCRIPTION_RETRY_POLICY_PATH))
        .map(|reason| member.refusal(DELIVERY_POLICY_ATTRIBUTE, &reason));
    retry.or_else(|| {
        super::throttle_policy_bounds::subscription_throttle_policy_refusal(value, member)
    })
}

/// The WHOLE message a write of a TOPIC's `DeliveryPolicy` is refused with when a bounded
/// member of the document it wrote is outside its published bound, or `None` when every one
/// of them is within it.
///
/// The same bounds as a subscription's, because they are the same retry policy and the same
/// throttle policy: a topic writes both one level down, under the protocol it states the
/// defaults for.
///
/// The sentence is reported under the member the write arrived in
/// ([`super::AttributeMember`]), like every other refusal of a topic attribute's value: a
/// document carried in the `Attributes` MAP of a create is told which member of the request
/// holds the value at fault, while one given the attribute BY NAME needs no such frame.
pub fn topic_delivery_policy_bounds_refusal(
    value: &str,
    member: AttributeMember,
) -> Option<String> {
    let configured = serde_json::from_str::<ConfiguredDeliveryPolicy>(value).ok()?;
    let retry = configured
        .http
        .as_ref()
        .and_then(|http| http.default_healthy_retry_policy.as_ref())
        .and_then(|retry| retry_policy_refusal(retry, TOPIC_RETRY_POLICY_PATH))
        .map(|reason| member.refusal(DELIVERY_POLICY_ATTRIBUTE, &reason));
    retry.or_else(|| super::throttle_policy_bounds::topic_throttle_policy_refusal(value, member))
}
