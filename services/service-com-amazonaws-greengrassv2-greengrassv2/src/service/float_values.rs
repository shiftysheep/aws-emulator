// SPDX-License-Identifier: CC0-1.0

//! How a constraint clause of this service quotes back the value a FLOATING-POINT member
//! held.
//!
//! [`super`] owns the envelope and which refusals this service words itself; this module
//! owns one input to it: the TEXT a submitted floating-point value is echoed with.
//!
//! WHY THERE IS ANYTHING TO DO: the framework's validating walk renders every numeric leaf
//! with Rust's `to_string`, which writes a whole `double` as its integer digits (`101`),
//! because a violation carries no record of the member's modelled type. A service writes a
//! floating-point value the way it formats one: always with a fractional part or an exponent
//! (`101.0`). The echoed value is the half of the clause a caller matches against what it
//! sent — and parses back into the request to correct it — so it has to be the submitted
//! value in the form the service prints it, and a value a client round-trips out of the
//! message has to reconstruct the type it sent.
//!
//! WHICH MEMBERS: those the MODEL types as `float` or `double`, read off the generated
//! schemas (`service_common::validation_message::floating_point_member_paths`) rather than
//! named by hand, and keyed by the member path the validating walk reports a violation at. A
//! member schema carries none of its target's own members, so a NESTED shape is listed under
//! the path that binds it, with every step the REQUEST chooses — a list position and a
//! caller-chosen map key alike — written [`ANY_SEGMENT`]: which members are floating point
//! is a property of the model, never of one request's element count or of the keys it chose.
//!
//! The rendering itself is the shared one, so no two services quote one double differently.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::Violation;
use smithy_server_runtime::Refusal;

use crate::ops::types::{IoTJobAbortCriteria, IoTJobExponentialRolloutRate, SystemResourceLimits};

/// The segment a listed path writes a step the REQUEST chooses with: the 1-based position of
/// a list element, or the key of a map entry. One entry stands for every position and every
/// key.
const ANY_SEGMENT: &str = "*";

/// `refusal` with the value half of every clause about a floating-point member of this model
/// written the way that type is written, and every other clause — and every refusal that is
/// not a constraint refusal — left exactly as the framework stated it.
#[must_use]
pub(super) fn restated(refusal: &Refusal) -> Refusal {
    let Refusal::Invalid(violations) = refusal else {
        return refusal.clone();
    };
    Refusal::Invalid(violations.iter().map(restated_violation).collect())
}

/// One violation with its value half restated, where the member the clause names is one the
/// model types as floating point.
fn restated_violation(violation: &Violation) -> Violation {
    ::service_common::validation_message::in_float_value_rendering(violation, |path| {
        FLOATING_POINT_MEMBERS
            .iter()
            .any(|listed| names_same_member(listed, path))
    })
}

/// Whether `listed` — a member path with [`ANY_SEGMENT`] wherever the request chooses the
/// step — names the member `reported` names.
///
/// The wildcard stands for the step the REQUEST chose, which is one path segment for a list
/// position and whatever a caller's map KEY spells for a map entry — and a key is echoed
/// exactly as sent, dots included (`components.com.example.App.member.…`), so what it stands
/// for is matched as the text BETWEEN the listed steps rather than as one segment. The steps
/// on either side of it are matched exactly, so another member under the same collection is
/// a different member.
fn names_same_member(listed: &str, reported: &str) -> bool {
    let wildcard = format!(".{ANY_SEGMENT}.");
    let Some((head, tail)) = listed.split_once(&wildcard) else {
        return listed == reported;
    };
    let Some(chosen) = reported
        .strip_prefix(head)
        .and_then(|rest| rest.strip_prefix('.'))
        .and_then(|rest| rest.strip_suffix(tail))
        .and_then(|rest| rest.strip_suffix('.'))
    else {
        return false;
    };
    !chosen.is_empty()
}

/// The member paths of this model's floating-point members, as a clause names them.
///
/// Read off the MODEL: the shared collector keeps exactly the members whose own compiled
/// schema types them as `float` or `double`, so a member retargeted upstream drops out of the
/// set and keeps the framework's own rendering, which is the fail-safe direction.
static FLOATING_POINT_MEMBERS: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    ::service_common::validation_message::floating_point_member_paths(&floating_point_shapes())
});

/// Every shape of this model that declares a floating-point member, under each path that
/// binds it in an operation's input
/// (`smithy_query(query="closure",operation="CreateDeployment")`):
///
/// * `IoTJobAbortCriteria$thresholdPercentage`, a `double` under `@range(max 100)`, reached
///   from `CreateDeployment` through `iotJobConfiguration -> abortConfig -> criteriaList`,
///   whose elements the walk reports by position;
/// * `IoTJobExponentialRolloutRate$incrementFactor`, a `double` under `@range(1, 5)`, reached
///   through `iotJobConfiguration -> jobExecutionsRolloutConfig -> exponentialRate`;
/// * `SystemResourceLimits$cpus`, a `double` under `@range(min 0)`, reached through the
///   `components` MAP — whose entries the walk reports by the caller's own key — and that
///   component's `runWith`.
fn floating_point_shapes() -> Vec<(&'static str, &'static Schema)> {
    vec![
        (
            "iotJobConfiguration.abortConfig.criteriaList.*.member",
            &IoTJobAbortCriteria::SCHEMA,
        ),
        (
            "iotJobConfiguration.jobExecutionsRolloutConfig.exponentialRate",
            &IoTJobExponentialRolloutRate::SCHEMA,
        ),
        (
            "components.*.member.runWith.systemResourceLimits",
            &SystemResourceLimits::SCHEMA,
        ),
    ]
}

#[cfg(test)]
mod tests {
    //! What the set has to be true of, read off the model rather than off a request. The
    //! end-to-end half — which request earns which clause — is
    //! `core/router/tests/all/greengrass_deployment_iot_job.rs`, where the deployment's job
    //! is read back through the IoT jobs plane that owns it.

    use super::*;
    use aws_smithy_schema::ShapeType;
    use aws_smithy_schema_server::constraints::ViolationKind;

    /// Every member a listed shape types as floating point is covered by the set, at the path
    /// each binding reports it under: the rule is about the member's modelled TYPE, so a
    /// shape listed here may not contribute some of its float members and none of the others.
    #[test]
    fn every_floating_point_member_of_a_listed_shape_is_covered() {
        for (prefix, shape) in floating_point_shapes() {
            let floating: Vec<String> = shape
                .members()
                .iter()
                .filter(|member| {
                    matches!(member.shape_type(), ShapeType::Float | ShapeType::Double)
                })
                .filter_map(|member| member.member_name())
                .map(::aws_smithy_schema_server::constraints::path::member)
                .collect();
            assert!(
                !floating.is_empty(),
                "case {prefix:?}: a listed shape declares at least one floating-point member, \
                 and this one declares none"
            );
            for member in floating {
                let path = format!("{prefix}.{member}");
                assert!(
                    FLOATING_POINT_MEMBERS.contains(&path),
                    "case {path:?}: every floating-point member of a listed shape is in the \
                     set, and this one is missing from {FLOATING_POINT_MEMBERS:?}"
                );
            }
        }
    }

    /// RULE: a clause about a floating-point member quotes the submitted value the way the
    /// service prints that type, at every list position and under every map key, while a
    /// member the model types as integral keeps the framework's own rendering.
    #[test]
    fn a_floating_point_value_is_restated_wherever_the_member_sits() {
        // (case, the path the walk reports, the submitted text, what the clause quotes)
        let rows: [(&str, &str, &str, &str); 7] = [
            (
                "the first abort criterion's threshold",
                "iotJobConfiguration.abortConfig.criteriaList.1.member.thresholdPercentage",
                "101",
                "101.0",
            ),
            (
                "the same member several criteria along",
                "iotJobConfiguration.abortConfig.criteriaList.4.member.thresholdPercentage",
                "101",
                "101.0",
            ),
            (
                "a threshold that already carries a fractional part",
                "iotJobConfiguration.abortConfig.criteriaList.1.member.thresholdPercentage",
                "100.5",
                "100.5",
            ),
            (
                "the growing rate's increment factor",
                "iotJobConfiguration.jobExecutionsRolloutConfig.exponentialRate.incrementFactor",
                "6",
                "6.0",
            ),
            (
                "a component's CPU share, under the caller's own map key",
                "components.com.example.App.member.runWith.systemResourceLimits.cpus",
                "-1",
                "-1.0",
            ),
            (
                "an integral member of the same criterion",
                "iotJobConfiguration.abortConfig.criteriaList.1.member.minNumberOfExecutedThings",
                "0",
                "0",
            ),
            (
                "an integral member of the rollout configuration",
                "iotJobConfiguration.jobExecutionsRolloutConfig.maximumPerMinute",
                "1001",
                "1001",
            ),
        ];
        for (case, path, submitted, expected) in rows {
            let violation = Violation {
                path: path.to_string(),
                kind: ViolationKind::MaxValue("100".to_string()),
                value: Some(submitted.to_string()),
                sensitive: false,
            };
            let restated = restated_violation(&violation);
            assert_eq!(
                restated.value.as_deref(),
                Some(expected),
                "case {case:?}: expected the clause to quote {expected:?}, got {:?}",
                restated.value
            );
        }
    }

    /// RULE: a wildcard stands for the step the REQUEST chose, so a path that stops short of
    /// the listed member, names another of its siblings, or chose no step at all, is a
    /// different member and is left alone.
    #[test]
    fn a_wildcard_stands_for_the_step_the_request_chose() {
        let listed = "iotJobConfiguration.abortConfig.criteriaList.*.member.thresholdPercentage";
        let rows: [(&str, &str, bool); 4] = [
            (
                "the member itself",
                "iotJobConfiguration.abortConfig.criteriaList.2.member.thresholdPercentage",
                true,
            ),
            (
                "a path that stops one step short",
                "iotJobConfiguration.abortConfig.criteriaList.2.member",
                false,
            ),
            (
                "a path the request chose no step in",
                "iotJobConfiguration.abortConfig.criteriaList.member.thresholdPercentage",
                false,
            ),
            (
                "another member of the same criterion",
                "iotJobConfiguration.abortConfig.criteriaList.2.member.action",
                false,
            ),
        ];
        for (case, reported, expected) in rows {
            let actual = names_same_member(listed, reported);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected names_same_member({listed:?}, {reported:?}) to be \
                 {expected}, got {actual}"
            );
        }
    }

    /// RULE: a refusal that is not a constraint refusal carries no violation to restate, so
    /// nothing about it moves.
    #[test]
    fn another_refusal_class_is_untouched() {
        let refusal = Refusal::Unauthenticated;
        assert_eq!(
            restated(&refusal),
            refusal,
            "case \"an unauthenticated caller\": expected the refusal to stand unchanged"
        );
    }
}
