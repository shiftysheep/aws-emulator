// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service lists an enumerated type's admissible values in when it refuses a
//! value outside that type.
//!
//! RULE: a refusal of a value outside an enumerated type states that type's value set in the
//! order the front door's own TABLE of the admissible values is walked — ascending bucket,
//! the bucket being the low bits of each value's own string hash, a bucket holding two values
//! read from the head each was pushed onto
//! ([`::service_common::validation_message::in_hashed_enum_order`], the fleet's one
//! derivation of that order) — and not in the order the model declares the type's members in.
//!
//! The order is computed from the declared VALUES, so it belongs to the enumerated TYPE and
//! not to a member, an operation, a binding or a depth: every member targeting one enum is
//! listed alike, and a type the model gains needs nothing added here. Two of this model's
//! types are recorded being listed that way and neither agrees with the model's declaration
//! order, nor with lexicographic order, nor with the other table the fleet is recorded
//! walking ([`::service_common::validation_message::in_tabled_enum_order`]): the permission
//! mode an environment's role runs under, declared `SCOPED, FULL` and stated `FULL, SCOPED`,
//! and the plan a violation listing is asked about, declared `BASIC, PRO` and stated
//! `PRO, BASIC`.
//!
//! Nothing about the SENTENCE is this module's: the counted envelope, the clause, the member
//! path, the value the clause quotes and every other constraint class's requirement stay
//! [`super::stated_refusals`]'s and the framework's, so a refusal this service states cannot
//! word a constraint differently from another service's for the same constraint. Only the
//! order inside an enum clause moves, and a violation of any other class is returned exactly
//! as the validating walk recorded it.

use ::service_common::validation_message::in_hashed_enum_order;
use ::smithy_server_runtime::Violation;

/// One violation as THIS SERVICE states it: an enumerated type's value set listed in the
/// order the table of its admissible values is walked.
///
/// Every other violation kind comes back unchanged, so a refusal carrying no enum clause
/// reads exactly as it would without this module.
pub(super) fn as_this_service_states_it(violation: &Violation) -> Violation {
    in_hashed_enum_order(violation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::smithy_server_runtime::ViolationKind;

    /// Enumerated types a request of this model carries, as the model declares them and as a
    /// clause of this service states them — two-, three- and four-value sets, and both the
    /// types whose stated order differs from the declaration order and the types whose does
    /// not.
    ///
    /// Source of the declared halves: the model —
    /// `smithy_query(query="shape", shape="EnvironmentRolePermissionMode,PlanTier,
    /// AccessControlScope,PublishableKeyAction,ApiKeyStatus,DnsManagementType,
    /// AppEnvironmentType,EnvironmentVariableType,EnvironmentVariableScope,
    /// RedirectStatusCode,WafCloudWatchLogsDeliveryStatus,WafS3DeliveryStatus,
    /// WafLogScope")`, read in declaration order. The stated halves follow from the rule
    /// this module states, which leaves five of these thirteen types where the model puts
    /// them and moves eight.
    const STATED_VALUE_SETS: &[(&str, &[&str], &[&str])] = &[
        (
            "EnvironmentRolePermissionMode",
            &["SCOPED", "FULL"],
            &["FULL", "SCOPED"],
        ),
        ("PlanTier", &["BASIC", "PRO"], &["PRO", "BASIC"]),
        (
            "AccessControlScope",
            &["ALL_DEPLOYMENTS", "NON_ACTIVE_DEPLOYMENTS"],
            &["NON_ACTIVE_DEPLOYMENTS", "ALL_DEPLOYMENTS"],
        ),
        (
            "DnsManagementType",
            &["ROUTE_53", "MANUAL", "NS_DELEGATION"],
            &["NS_DELEGATION", "MANUAL", "ROUTE_53"],
        ),
        (
            "PublishableKeyAction",
            &["REUSE", "CREATE_NEW"],
            &["REUSE", "CREATE_NEW"],
        ),
        ("ApiKeyStatus", &["ACTIVE", "INACTIVE"], &["ACTIVE", "INACTIVE"]),
        (
            "WafCloudWatchLogsDeliveryStatus",
            &["ENABLED", "DISABLED"],
            &["ENABLED", "DISABLED"],
        ),
        (
            "WafS3DeliveryStatus",
            &["ENABLED", "DISABLED"],
            &["ENABLED", "DISABLED"],
        ),
        (
            "WafLogScope",
            &["ALL_REQUESTS", "BLOCKED_ONLY"],
            &["ALL_REQUESTS", "BLOCKED_ONLY"],
        ),
        (
            "AppEnvironmentType",
            &["PRODUCTION", "PREVIEW"],
            &["PREVIEW", "PRODUCTION"],
        ),
        (
            "EnvironmentVariableType",
            &["PLAINTEXT", "SENSITIVE"],
            &["SENSITIVE", "PLAINTEXT"],
        ),
        (
            "EnvironmentVariableScope",
            &["BUILD", "RUNTIME", "ALL", "BACKEND"],
            &["ALL", "BUILD", "BACKEND", "RUNTIME"],
        ),
        (
            "RedirectStatusCode",
            &["HTTP_301", "HTTP_302", "HTTP_307", "HTTP_308"],
            &["HTTP_307", "HTTP_308", "HTTP_301", "HTTP_302"],
        ),
    ];

    /// A violation of `path` carrying `value`, outside the enum whose admissible values are
    /// `declared` — the shape the framework's validating walk hands this module.
    fn enum_violation(path: &str, value: &str, declared: &[&str]) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(
                declared.iter().map(|value| (*value).to_string()).collect(),
            ),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE: every enumerated type of this model is stated in the order the table of its
    /// admissible values is walked, whatever order the set reached the clause in — the order
    /// is a property of the VALUES, so the declared order and its reverse state alike.
    #[test]
    fn every_enum_of_this_model_is_listed_in_the_order_the_table_is_walked() {
        for (enumerated, declared, stated) in STATED_VALUE_SETS {
            let listed: Vec<String> = stated.iter().map(|value| (*value).to_string()).collect();
            let reversed: Vec<&str> = declared.iter().rev().copied().collect();
            for (case, presented) in [
                (format!("{enumerated}, as declared"), declared.to_vec()),
                (format!("{enumerated}, reversed"), reversed),
            ] {
                let restated =
                    as_this_service_states_it(&enum_violation("member", "NOPE", &presented));
                assert_eq!(
                    restated.kind,
                    ViolationKind::EnumValue(listed.clone()),
                    "case {case:?}: expected the value set listed {listed:?}, got {:?}",
                    restated.kind
                );
            }
        }
    }

    /// RULE, as what re-ordering may NOT touch: the member path, the quoted value and the
    /// withheld-value marker are the walk's own.
    #[test]
    fn re_ordering_a_value_set_changes_nothing_else_about_the_violation() {
        let reported = enum_violation(
            "wafLogConfigs.1.member.cloudWatchLogs.status",
            "PAUSED",
            &["ENABLED", "DISABLED"],
        );
        let restated = as_this_service_states_it(&reported);
        assert_eq!(
            (restated.path.as_str(), restated.value.as_deref(), restated.sensitive),
            (
                "wafLogConfigs.1.member.cloudWatchLogs.status",
                Some("PAUSED"),
                false
            ),
            "expected only the value set to move, got {restated:?}"
        );
    }

    /// RULE: a violation of any other constraint class is returned exactly as the walk
    /// recorded it, so a refusal carrying no enum clause reads as the framework words it.
    #[test]
    fn a_violation_of_another_class_is_left_alone() {
        for (case, reported) in [
            (
                "a length ceiling",
                Violation {
                    path: "appName".to_string(),
                    kind: ViolationKind::MaxLength(40),
                    value: Some("a".repeat(41)),
                    sensitive: false,
                },
            ),
            (
                "an absent required member",
                Violation {
                    path: "targetPlan".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
            ),
            (
                "a numeric ceiling",
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MaxValue("50".to_string()),
                    value: Some("99".to_string()),
                    sensitive: false,
                },
            ),
        ] {
            let restated = as_this_service_states_it(&reported);
            assert_eq!(
                restated, reported,
                "case {case:?}: expected the violation unchanged, got {restated:?}"
            );
        }
    }
}
