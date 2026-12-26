// SPDX-License-Identifier: CC0-1.0

//! What a sampling-rule write the service REFUSED leaves behind, read back
//! through the operations a client reads a rule with.
//!
//! The rule: a request refused for breaking a modelled bound mutates nothing, so
//! the store still holds exactly what the last ACCEPTED request left — a rule
//! whose matcher was refused past its `@length` maximum keeps the value that was
//! inside it, and a rule whose create was refused was never stored at all, so
//! every later selector naming it reports no such rule.
//!
//! `sampling_rule_matcher_lengths.rs` pins WHICH bounds the wire applies and the
//! envelope a violation is refused in; this suite pins what FOLLOWS from a
//! refusal — the state the next read sees. The rows reuse that suite's catalog of
//! matchers, so they span every member the rule generalises over, each with its
//! own declared maximum, and they differ further along how far past the maximum
//! the refused value reaches and which reader the state is read back through
//! (`GetSamplingRules`, and the record `DeleteSamplingRule` answers, which is a
//! client's last view of the rule).

use serde_json::{json, Value};
use service_com_amazonaws_xray_awsxray::state::SAMPLING_RULE_NOT_FOUND_MESSAGE;

use super::sampling_rule_matcher_lengths::{create_body, over_the_maximum, value_of, MATCHERS};
use super::xray_wire::{recorded_sampling_rule, Xray};

/// How far past a matcher's declared maximum the refused update's value reaches:
/// one character, and well past it, so what is refused is the CLASS of value
/// rather than one length.
const OVERSHOOTS: [usize; 2] = [1, 7];

#[tokio::test]
async fn an_update_past_a_matchers_maximum_leaves_the_last_accepted_value_readable() {
    let xray = Xray::new();

    for matcher in MATCHERS {
        if matcher.served_past_its_maximum {
            continue;
        }

        let name = format!("kept-{}", matcher.member.to_ascii_lowercase());
        // The value the service DOES accept: the matcher exactly at its declared
        // maximum.
        let accepted = value_of(matcher, matcher.max);
        let created = xray
            .call(
                "/CreateSamplingRule",
                &create_body(&name, matcher.member, &accepted),
            )
            .await;
        assert_eq!(
            (created.status, created.error_type.as_deref()),
            (200, None),
            "case {:?}: the rule at its declared maximum must be created, got {created:?}",
            matcher.member
        );
        let baseline = xray.listed_sampling_rule(&name).await;
        assert_eq!(
            baseline.get(matcher.member).and_then(Value::as_str),
            Some(accepted.as_str()),
            "case {:?}: expected the created rule to carry {accepted:?}, got {baseline:?}",
            matcher.member
        );

        for overshoot in OVERSHOOTS {
            let length = matcher.max + overshoot;
            let case = format!(
                "{} updated to {length} characters (declared maximum {})",
                matcher.member, matcher.max
            );
            let submitted = value_of(matcher, length);

            // The update carries a second member inside its own bounds as well,
            // so a refusal that wrote PART of the document would show up too.
            let refused = xray
                .call(
                    "/UpdateSamplingRule",
                    &json!({
                        "SamplingRuleUpdate": {
                            "RuleName": name,
                            "FixedRate": 0.5,
                            matcher.member: submitted,
                        }
                    }),
                )
                .await;
            let expected = over_the_maximum(
                &submitted,
                &format!("samplingRuleUpdate.{}", matcher.reported_as),
                matcher.max,
            );
            assert_eq!(
                (refused.status, refused.error_type.as_deref(), refused.message()),
                (400, Some("ValidationException"), Some(expected.as_str())),
                "case {case:?}: expected 400 ValidationException saying {expected:?}, got {refused:?}"
            );
            assert_eq!(
                refused.get("SamplingRuleRecord"),
                &Value::Null,
                "case {case:?}: a refused update answers no record, got {refused:?}"
            );

            // The reader every X-Ray SDK polls still reports the rule the last
            // accepted request left, member for member.
            let listed = xray.listed_sampling_rule(&name).await;
            assert_eq!(
                listed, baseline,
                "case {case:?}: expected the stored rule to stay {baseline:?}, got {listed:?}"
            );
        }

        // And the record the delete answers — the client's last view of the rule —
        // carries the accepted value too, not the one the updates were refused for.
        let deleted = xray
            .call("/DeleteSamplingRule", &json!({ "RuleName": name }))
            .await;
        assert_eq!(
            (deleted.status, deleted.error_type.as_deref()),
            (200, None),
            "case {:?}: expected the delete to be served, got {deleted:?}",
            matcher.member
        );
        let removed = recorded_sampling_rule(&deleted);
        assert_eq!(
            removed.get(matcher.member).and_then(Value::as_str),
            Some(accepted.as_str()),
            "case {:?}: expected the deleted record to carry {accepted:?}, got {removed:?}",
            matcher.member
        );
    }
}

#[tokio::test]
async fn the_rule_a_refused_create_never_stored_resolves_to_no_such_rule() {
    let xray = Xray::new();

    for matcher in MATCHERS {
        if matcher.served_past_its_maximum {
            continue;
        }

        for overshoot in OVERSHOOTS {
            let length = matcher.max + overshoot;
            let case = format!(
                "{} created at {length} characters (declared maximum {})",
                matcher.member, matcher.max
            );
            let name = format!("absent-{}-{overshoot}", matcher.member.to_ascii_lowercase());
            let submitted = value_of(matcher, length);

            let refused = xray
                .call(
                    "/CreateSamplingRule",
                    &create_body(&name, matcher.member, &submitted),
                )
                .await;
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (400, Some("ValidationException")),
                "case {case:?}: expected the create to be refused, got {refused:?}"
            );

            // Nothing was stored — `sampling_rule_matcher_lengths.rs` owns the
            // envelope and the empty listing — so the selectors that resolve a
            // rule report the service's own sentence for a rule it holds none of.
            for (reader, path, body) in [
                (
                    "the delete",
                    "/DeleteSamplingRule",
                    json!({ "RuleName": name }),
                ),
                (
                    "the update",
                    "/UpdateSamplingRule",
                    json!({ "SamplingRuleUpdate": { "RuleName": name, "FixedRate": 0.5 } }),
                ),
            ] {
                let answer = xray.call(path, &body).await;
                assert_eq!(
                    (
                        answer.status,
                        answer.error_type.as_deref(),
                        answer.message()
                    ),
                    (
                        400,
                        Some("InvalidRequestException"),
                        Some(SAMPLING_RULE_NOT_FOUND_MESSAGE)
                    ),
                    "case {case:?}: {reader} of a rule that was never stored must be refused \
                     saying {SAMPLING_RULE_NOT_FOUND_MESSAGE:?}, got {answer:?}"
                );
            }
        }
    }
}
