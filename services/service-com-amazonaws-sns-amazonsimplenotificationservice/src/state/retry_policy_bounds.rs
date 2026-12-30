// SPDX-License-Identifier: CC0-1.0

//! The documented bounds of the retry policy inside a delivery policy document.
//!
//! A delivery policy is schema-validated when it is WRITTEN, so a retry budget the
//! service would never run under is refused rather than stored: "the value must be a
//! delivery policy document" ([`super::delivery_policy_refusal`]) judges the document's
//! SHAPE, and the rules here judge its retry policy member by member — the numbers against
//! their published bounds, the backoff curve against the published vocabulary, and the
//! budget the numbers come to TOGETHER against the hour a retry policy spans at most. The
//! document's OTHER bounded members, the rate its throttle policy asks for
//! ([`super::throttle_policy_bounds`]) and the content type its request policy names
//! ([`super::request_policy_bounds`]), are judged beside them by the two entry points
//! below: one write of a delivery policy is held to every published bound of the document
//! it wrote, whichever section carries the member at fault.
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

/// The most seconds the retries ONE delivery policy asks for may come to TOGETHER: the
/// service caps a retry policy's whole budget at an hour, whatever the individual members
/// are inside their own bounds ("Total policy retry time cannot be greater than 3600
/// seconds" is the sentence it refuses a longer budget with).
const MAX_TOTAL_RETRY_SECONDS: i64 = 3600;

/// The seconds the retries `retry` asks for come to TOGETHER.
///
/// The schedule is the policy's own phases, read as the delivery that runs them reads
/// them: the `numNoDelayRetries` retries wait nothing, the `numMaxDelayRetries` retries
/// wait `maxDelayTarget`, and every retry in between waits `minDelayTarget` — the delay
/// the policy states as the one a retry waits at all. A member the document does not state
/// asks for nothing, so a document naming no retry count asks for no waiting at all and a
/// document naming no delay target asks for none either.
///
/// Saturating throughout: every number is the caller's, taken from the document before any
/// per-member bound has necessarily run, and a sum that saturates is still larger than the
/// cap it is compared against.
fn total_retry_seconds(retry: &ConfiguredRetryPolicy) -> i64 {
    let stated = |value: Option<i64>| value.unwrap_or(0).max(0);
    let retries = stated(retry.num_retries);
    let immediate = stated(retry.num_no_delay_retries).min(retries);
    let at_maximum = stated(retry.num_max_delay_retries).min(retries - immediate);
    let at_minimum = retries - immediate - at_maximum;
    at_minimum
        .saturating_mul(stated(retry.min_delay_target))
        .saturating_add(at_maximum.saturating_mul(stated(retry.max_delay_target)))
}

/// The reason clause a retry policy whose retries come to more than
/// [`MAX_TOTAL_RETRY_SECONDS`] is refused for, or `None` when their budget fits.
///
/// No single member decides this one — each of them can be inside its own bound while the
/// schedule they describe together runs for longer than the service retries at all — so it
/// is stated for the retry policy as a whole, by the path the document writes that policy
/// at, with the cap in the sentence and nothing of the request in it.
fn total_retry_time_reason(retry: &ConfiguredRetryPolicy, path: &str) -> Option<String> {
    (total_retry_seconds(retry) > MAX_TOTAL_RETRY_SECONDS).then(|| {
        format!(
            "{path}: Total policy retry time cannot be greater than \
             {MAX_TOTAL_RETRY_SECONDS} seconds"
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
/// The numeric members are judged in the order the document lists them, the backoff
/// curve — the one member whose domain is a vocabulary rather than a range
/// ([`backoff_function_reason`]) — where the document writes it, and the budget those
/// numbers come to together ([`total_retry_time_reason`]) once each of them is known to be
/// inside its own bound.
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
        .or_else(|| total_retry_time_reason(retry, path))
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
        .or_else(|| super::request_policy_bounds::topic_request_policy_refusal(value, member))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence a retry policy whose budget crosses the cap is refused for, by the path
    /// the document carries that policy at.
    fn budget_refusal(path: &str) -> String {
        format!(
            "Invalid parameter: DeliveryPolicy: {path}: Total policy retry time cannot be \
             greater than 3600 seconds"
        )
    }

    /// RULE: the retries one delivery policy asks for may come to at most an hour of waiting
    /// together, however the policy spreads them over its phases, and a policy past that
    /// budget is refused with the service's own sentence for the retry policy as a whole.
    ///
    /// The rows differ along what the rule generalises over: which phase holds the retries
    /// (the minimum-delay phase, the maximum-delay phase, the immediate phase and the
    /// retries in between), how many retries there are, how long each waits, and whether the
    /// budget lands under, exactly at, or past the cap.
    #[test]
    fn a_retry_budget_past_an_hour_is_refused() {
        // (case, the retry policy members, whether the budget fits)
        let policies: &[(&str, &str, bool)] = &[
            (
                "thirty retries of two minutes, exactly at the cap",
                r#""minDelayTarget":120,"maxDelayTarget":120,"numRetries":30,"numMinDelayRetries":30"#,
                true,
            ),
            (
                "thirty-one retries of two minutes, past the cap",
                r#""minDelayTarget":120,"maxDelayTarget":120,"numRetries":31,"numMinDelayRetries":31"#,
                false,
            ),
            (
                "thirty-six retries of a hundred seconds, exactly at the cap",
                r#""minDelayTarget":100,"maxDelayTarget":100,"numRetries":36,"numMinDelayRetries":36"#,
                true,
            ),
            (
                "thirty-seven retries of a hundred seconds, past the cap",
                r#""minDelayTarget":100,"maxDelayTarget":100,"numRetries":37,"numMinDelayRetries":37"#,
                false,
            ),
            (
                "the whole budget spent in the maximum-delay phase",
                r#""minDelayTarget":1,"maxDelayTarget":1200,"numRetries":4,"numMaxDelayRetries":4"#,
                false,
            ),
            (
                "the same retries waiting the minimum instead",
                r#""minDelayTarget":1,"maxDelayTarget":1200,"numRetries":4"#,
                true,
            ),
            (
                "immediate retries, which wait nothing at all",
                r#""minDelayTarget":3600,"maxDelayTarget":3600,"numRetries":100,"numNoDelayRetries":100"#,
                true,
            ),
            (
                "two phases at the maximum beside retries at the minimum",
                r#""minDelayTarget":600,"maxDelayTarget":1200,"numRetries":5,"numMaxDelayRetries":2"#,
                false,
            ),
            (
                "one phase at the maximum, which the budget still holds",
                r#""minDelayTarget":600,"maxDelayTarget":1200,"numRetries":5,"numMaxDelayRetries":1"#,
                true,
            ),
            (
                "delay targets with no retry count to spend them",
                r#""minDelayTarget":3600,"maxDelayTarget":3600"#,
                true,
            ),
            (
                "a retry count with no delay target to wait",
                r#""numRetries":100"#,
                true,
            ),
            ("the account defaults restated", r#""numRetries":3"#, true),
        ];
        for (case, members, fits) in policies {
            let subscription = format!(r#"{{"healthyRetryPolicy":{{{members}}}}}"#);
            let expected = (!fits).then(|| budget_refusal(SUBSCRIPTION_RETRY_POLICY_PATH));
            let refusal =
                subscription_delivery_policy_bounds_refusal(&subscription, AttributeMember::Named);
            assert_eq!(
                refusal, expected,
                "case {case:?} on a subscription: expected {expected:?}, got {refusal:?}"
            );

            let topic = format!(r#"{{"http":{{"defaultHealthyRetryPolicy":{{{members}}}}}}}"#);
            let expected = (!fits).then(|| budget_refusal(TOPIC_RETRY_POLICY_PATH));
            let refusal = topic_delivery_policy_bounds_refusal(&topic, AttributeMember::Named);
            assert_eq!(
                refusal, expected,
                "case {case:?} on a topic: expected {expected:?}, got {refusal:?}"
            );
            // The same fault carried in an `Attributes` map names that member as well.
            let framed = expected.map(|sentence| {
                sentence.replace("Invalid parameter: ", "Invalid parameter: Attributes Reason: ")
            });
            let refusal = topic_delivery_policy_bounds_refusal(&topic, AttributeMember::Map);
            assert_eq!(
                refusal, framed,
                "case {case:?} on a topic through the map: expected {framed:?}, got {refusal:?}"
            );
        }
    }

    /// A member outside its OWN published bound is still reported as that member's bound,
    /// not as the budget: the budget is what is left once every member is inside its bound.
    #[test]
    fn a_member_past_its_own_bound_keeps_its_own_sentence() {
        let document = r#"{"http":{"defaultHealthyRetryPolicy":{"minDelayTarget":3600,
            "maxDelayTarget":3600,"numRetries":200,"numMinDelayRetries":200}}}"#;
        let refusal = topic_delivery_policy_bounds_refusal(document, AttributeMember::Named);
        assert_eq!(
            refusal.as_deref(),
            Some(
                "Invalid parameter: DeliveryPolicy: http.defaultHealthyRetryPolicy.numRetries \
                 must be less than or equal to 100"
            ),
            "a retry count past its ceiling must keep its own sentence, got {refusal:?}"
        );
    }
}
