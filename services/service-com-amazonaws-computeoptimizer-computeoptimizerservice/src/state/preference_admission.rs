// SPDX-License-Identifier: CC0-1.0

//! Which (resourceType, scope, recommendation preference) combinations this service CREATES a
//! preference for — the admission rules the operation that stores a preference judges its
//! request by.
//!
//! A recommendation preference is created for the resource type it is for, at the scope level
//! it sits at, and only where both agree with what the preference's own documentation says it
//! may be SET for: a preference applies to the resource types that documentation enumerates
//! ([`preference_resource_type_rejection`]), and an Auto Scaling group preference can be
//! created only at the resource level ([`auto_scaling_group_scope_rejection`]). Stated here
//! ONCE, so every rule the service words for creating a preference is worded in one place.
//! They bound what a request may STORE, so only the operation that stores one judges a request
//! by them; an operation that stores nothing addresses whatever key it names and is served.
//!
//! Part of [`super`]'s one state module, in its own file so one concern lives in one place.

use super::*;

/// Why `preference_name` (a `RecommendationPreferenceName`) cannot be CREATED as a preference
/// of `resource_type`, or `None` when it can.
///
/// Each preference applies only to the `ResourceType` values that preference's own
/// documentation enumerates ("This preference can only be set for …", "You can only set this
/// preference for …"), or, where the member enumerates none, the ones whose
/// effective-recommendation-preferences shape in the model carries it
/// ([`preference_resource_types`]). A request naming any other resource type is refused with
/// the service's own sentence for that preference ([`unsupported_resource_type_message`]).
pub fn preference_resource_type_rejection(
    resource_type: &str,
    preference_name: &str,
) -> Option<String> {
    let (supported, advised) = preference_resource_types(preference_name)?;
    (!supported.contains(&resource_type))
        .then(|| unsupported_resource_type_message(preference_name, advised))
}

/// The `ResourceType` values `preference_name` may be a preference of, and the ones the
/// service's refusal for it points the caller at — the same set, except where the service words
/// its advice more narrowly than what it accepts. `None` for a preference RESTRICTED to no
/// resource type, which is every resource type's preference and so has nothing to refuse.
///
/// One table so no preference's restriction can drift from another's, each row naming the
/// preference as a `RecommendationPreferenceName`, the model's own name for a recommendation
/// preference, which is how the service's sentence names it.
///
/// A preference that applies to every resource type is absent from the table:
/// `savingsEstimationMode`, carried by every effective-preferences shape in the model, and the
/// status switch `InferredWorkloadTypes`, whose documentation describes only the
/// Active/Inactive semantics of the feature. (What `savingsEstimationMode` IS restricted by is
/// the caller's role rather than the resource, which only the writer that sets it judges —
/// [`OrganizationMembership::savings_estimation_mode_rejection`] — and it is not a
/// `RecommendationPreferenceName` at all, so no request to this service names it as one.)
fn preference_resource_types(
    preference_name: &str,
) -> Option<(&'static [&'static str], &'static [&'static str])> {
    match preference_name {
        PREFERENCE_ENHANCED_INFRASTRUCTURE_METRICS => Some((
            ENHANCED_INFRASTRUCTURE_METRICS_RESOURCE_TYPES,
            ENHANCED_INFRASTRUCTURE_METRICS_ADVISED_RESOURCE_TYPES,
        )),
        PREFERENCE_EXTERNAL_METRICS => Some((
            EXTERNAL_METRICS_RESOURCE_TYPES,
            EXTERNAL_METRICS_RESOURCE_TYPES,
        )),
        PREFERENCE_LOOK_BACK_PERIOD | PREFERENCE_PREFERRED_RESOURCES => Some((
            PREFERENCE_AT_RESOURCE_LEVEL_RESOURCE_TYPES,
            PREFERENCE_AT_RESOURCE_LEVEL_RESOURCE_TYPES,
        )),
        PREFERENCE_UTILIZATION_PREFERENCES => Some((
            UTILIZATION_PREFERENCES_RESOURCE_TYPES,
            UTILIZATION_PREFERENCES_RESOURCE_TYPES,
        )),
        _ => None,
    }
}

/// The `RecommendationPreferenceName` values, from the model's enum of the same name
/// (`crate::ops::types::RECOMMENDATION_PREFERENCE_NAME_VALUES`) — the model's own name for each
/// preference, and the name the service's refusal for it carries.
pub const PREFERENCE_ENHANCED_INFRASTRUCTURE_METRICS: &str = "EnhancedInfrastructureMetrics";
/// See [`PREFERENCE_ENHANCED_INFRASTRUCTURE_METRICS`].
pub const PREFERENCE_EXTERNAL_METRICS: &str = "ExternalMetricsPreference";
/// See [`PREFERENCE_ENHANCED_INFRASTRUCTURE_METRICS`].
pub const PREFERENCE_LOOK_BACK_PERIOD: &str = "LookBackPeriodPreference";
/// See [`PREFERENCE_ENHANCED_INFRASTRUCTURE_METRICS`].
pub const PREFERENCE_PREFERRED_RESOURCES: &str = "PreferredResources";
/// See [`PREFERENCE_ENHANCED_INFRASTRUCTURE_METRICS`].
pub const PREFERENCE_UTILIZATION_PREFERENCES: &str = "UtilizationPreferences";

/// The `ResourceType` values an `EnhancedInfrastructureMetrics` preference may be a preference
/// of.
///
/// The member's own documentation enumerates none, so the model's effective-preferences
/// shapes are what say which resources the preference applies to: it is carried by
/// `EffectiveRecommendationPreferences` — the effective preferences of an instance or Auto
/// Scaling group recommendation — and by `RDSEffectiveRecommendationPreferences`, those of "an
/// Amazon Aurora and RDS database recommendation", which reports the DB instance and its
/// storage together; the Amazon EBS volume, Amazon ECS service and Lambda function shapes do
/// not carry it, and the remaining resource types have no effective-preferences shape at all.
/// That is also what the service does: it serves this preference for a database resource type
/// and refuses it for an Amazon ECS service.
pub const ENHANCED_INFRASTRUCTURE_METRICS_RESOURCE_TYPES: &[&str] = &[
    RESOURCE_TYPE_EC2_INSTANCE,
    RESOURCE_TYPE_AUTO_SCALING_GROUP,
    RESOURCE_TYPE_RDS_DB_INSTANCE,
    RESOURCE_TYPE_AURORA_DB_CLUSTER_STORAGE,
];

/// The `ResourceType` values the service's refusal for an `EnhancedInfrastructureMetrics`
/// preference points the caller at: the two compute types, which is the whole of that
/// sentence's advice — narrower than the set above, because the preference reaches the
/// database types through the recommendation shape they share rather than through advice the
/// service words for them.
pub const ENHANCED_INFRASTRUCTURE_METRICS_ADVISED_RESOURCE_TYPES: &[&str] =
    &[RESOURCE_TYPE_EC2_INSTANCE, RESOURCE_TYPE_AUTO_SCALING_GROUP];

/// The `ResourceType` values an `ExternalMetricsPreference` may be a preference of: "This
/// preference can only be set for the Ec2Instance resource type."
pub const EXTERNAL_METRICS_RESOURCE_TYPES: &[&str] = &[RESOURCE_TYPE_EC2_INSTANCE];

/// The `ResourceType` values a `UtilizationPreferences` preference may be a preference of: "You
/// can only set CPU and memory utilization preferences for the Amazon EC2 instance resource
/// type."
pub const UTILIZATION_PREFERENCES_RESOURCE_TYPES: &[&str] = &[RESOURCE_TYPE_EC2_INSTANCE];

/// What this service answers a preference named for a `ResourceType` that preference does not
/// apply to: the service's own constant refusal for the condition, which names the preference
/// by its `RecommendationPreferenceName` and the resource types its advice points the caller at
/// — and takes nothing else from the request, neither the member a created preference arrived
/// on nor the resource type that was rejected.
pub fn unsupported_resource_type_message(preference: &str, advised: &[&str]) -> String {
    debug_assert!(
        !advised.is_empty(),
        "a preference's refusal advises at least one resource type, or the sentence would \
         advise nothing"
    );
    format!(
        "The specified resource type is not valid for \"{preference}\" preference. Specify {} \
         in your request and try again.",
        quoted_alternatives(advised),
    )
}

/// `values` as the sentence above lists the resource types a preference may be set for: each
/// quoted, the last introduced by "or" — `"A"`, `"A" or "B"`, `"A", "B", or "C"`.
fn quoted_alternatives(values: &[&str]) -> String {
    let quoted: Vec<String> = values.iter().map(|value| format!("\"{value}\"")).collect();
    match quoted.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [first, last] => format!("{first} or {last}"),
        [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
    }
}

/// Why an Auto Scaling group preference cannot be CREATED at the scope `scope` names, or
/// `None` when it can — and `None` for every other resource type, whose preferences are created
/// at any scope level the shared scope rules admit ([`scope_rejection`]).
///
/// `scope`: "You cannot create recommendation preferences for Auto Scaling groups at the
/// organization and account levels. You can create recommendation preferences for Auto Scaling
/// groups only at the resource level by specifying a scope name of ResourceArn and a scope
/// value of the Auto Scaling group Amazon Resource Name (ARN)." So a request asking to create
/// such a preference at any other level is refused with the service's own sentence for the
/// condition ([`AUTO_SCALING_GROUP_SCOPE_MESSAGE`]), which takes nothing from the request.
pub fn auto_scaling_group_scope_rejection(
    resource_type: &str,
    scope: Option<&Scope>,
) -> Option<&'static str> {
    let scope_name = scope.and_then(|scope| scope.name.as_deref());
    (resource_type == RESOURCE_TYPE_AUTO_SCALING_GROUP && scope_name != Some(SCOPE_RESOURCE_ARN))
        .then_some(AUTO_SCALING_GROUP_SCOPE_MESSAGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A restriction list may only name values the model's `ResourceType` enum admits: a
    /// list naming anything else would refuse a resource type the enum does not have (dead)
    /// or, worse, misspell one it does and refuse every request for it. Checked once here
    /// rather than per request, because the lists are consts.
    #[test]
    fn every_restriction_list_names_only_modelled_resource_types() {
        for (name, resource_types) in [
            (
                "ENHANCED_INFRASTRUCTURE_METRICS_RESOURCE_TYPES",
                ENHANCED_INFRASTRUCTURE_METRICS_RESOURCE_TYPES,
            ),
            (
                "ENHANCED_INFRASTRUCTURE_METRICS_ADVISED_RESOURCE_TYPES",
                ENHANCED_INFRASTRUCTURE_METRICS_ADVISED_RESOURCE_TYPES,
            ),
            (
                "EXTERNAL_METRICS_RESOURCE_TYPES",
                EXTERNAL_METRICS_RESOURCE_TYPES,
            ),
            (
                "UTILIZATION_PREFERENCES_RESOURCE_TYPES",
                UTILIZATION_PREFERENCES_RESOURCE_TYPES,
            ),
            (
                "PREFERENCE_AT_RESOURCE_LEVEL_RESOURCE_TYPES",
                PREFERENCE_AT_RESOURCE_LEVEL_RESOURCE_TYPES,
            ),
        ] {
            for allowed in resource_types {
                assert!(
                    RESOURCE_TYPE_VALUES.contains(allowed),
                    "case {name:?}: {allowed:?} is not a modelled ResourceType value, which \
                     must be one of {RESOURCE_TYPE_VALUES:?}",
                );
            }
        }
    }

    /// Advice can only point at a resource type the service accepts: the types the refusal
    /// for a preference names must be among the ones that preference may be set for, or the
    /// sentence would send the caller to a request the service refuses in turn.
    #[test]
    fn the_advised_resource_types_are_ones_the_preference_may_be_set_for() {
        for name in crate::ops::types::RECOMMENDATION_PREFERENCE_NAME_VALUES {
            let Some((supported, advised)) = preference_resource_types(name) else {
                continue;
            };
            for advised in advised {
                assert!(
                    supported.contains(advised),
                    "case {name:?}: the refusal advises {advised:?}, which is not among the \
                     resource types it may be set for ({supported:?})",
                );
            }
        }
    }

    /// Every name the table keys on is a `RecommendationPreferenceName` the model declares, so
    /// no row restricts a preference this API has no name for — and so a request naming a
    /// modelled preference is judged by the row of that preference or by none at all.
    #[test]
    fn every_restricted_preference_is_a_modelled_preference_name() {
        for name in [
            PREFERENCE_ENHANCED_INFRASTRUCTURE_METRICS,
            PREFERENCE_EXTERNAL_METRICS,
            PREFERENCE_LOOK_BACK_PERIOD,
            PREFERENCE_PREFERRED_RESOURCES,
            PREFERENCE_UTILIZATION_PREFERENCES,
        ] {
            assert!(
                crate::ops::types::RECOMMENDATION_PREFERENCE_NAME_VALUES.contains(&name),
                "case {name:?}: not a modelled RecommendationPreferenceName, which must be one \
                 of {:?}",
                crate::ops::types::RECOMMENDATION_PREFERENCE_NAME_VALUES,
            );
            assert!(
                preference_resource_types(name).is_some(),
                "case {name:?}: the table must carry the restriction of every preference it \
                 names",
            );
        }
    }

    /// The resource types a preference may be set for are listed as alternatives: each
    /// quoted, the last introduced by "or", for a list of any length.
    #[test]
    fn a_resource_type_list_reads_as_quoted_alternatives() {
        for (case, values, expected) in [
            ("one", &["Ec2Instance"][..], "\"Ec2Instance\""),
            (
                "two",
                &["Ec2Instance", "AutoScalingGroup"][..],
                "\"Ec2Instance\" or \"AutoScalingGroup\"",
            ),
            (
                "three",
                &["Ec2Instance", "EbsVolume", "EcsService"][..],
                "\"Ec2Instance\", \"EbsVolume\", or \"EcsService\"",
            ),
        ] {
            let listed = quoted_alternatives(values);
            assert_eq!(
                listed, expected,
                "case {case:?}: expected {expected:?}, got {listed:?}"
            );
        }
    }

    /// An Auto Scaling group preference is created only at the resource level; every other
    /// resource type's preference is created at any scope level.
    #[test]
    fn an_auto_scaling_group_preference_is_created_only_at_the_resource_level() {
        let resource = Scope {
            name: Some(SCOPE_RESOURCE_ARN.to_string()),
            value: Some("arn:aws:autoscaling:us-east-1:123456789012:autoScalingGroup/web".into()),
        };
        let account = Scope {
            name: Some(SCOPE_ACCOUNT_ID.to_string()),
            value: Some("123456789012".to_string()),
        };
        let organization = Scope {
            name: Some(SCOPE_ORGANIZATION.to_string()),
            value: Some(ORGANIZATION_SCOPE_VALUE.to_string()),
        };
        for (case, resource_type, scope, refused) in [
            (
                "group at the resource level",
                RESOURCE_TYPE_AUTO_SCALING_GROUP,
                Some(&resource),
                false,
            ),
            (
                "group at the account level",
                RESOURCE_TYPE_AUTO_SCALING_GROUP,
                Some(&account),
                true,
            ),
            (
                "group at the organization level",
                RESOURCE_TYPE_AUTO_SCALING_GROUP,
                Some(&organization),
                true,
            ),
            (
                "group with no scope",
                RESOURCE_TYPE_AUTO_SCALING_GROUP,
                None,
                true,
            ),
            (
                "instance with no scope",
                RESOURCE_TYPE_EC2_INSTANCE,
                None,
                false,
            ),
            (
                "instance at the account level",
                RESOURCE_TYPE_EC2_INSTANCE,
                Some(&account),
                false,
            ),
            (
                "volume at the organization level",
                RESOURCE_TYPE_EBS_VOLUME,
                Some(&organization),
                false,
            ),
        ] {
            let rejection = auto_scaling_group_scope_rejection(resource_type, scope);
            assert_eq!(
                rejection.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {rejection:?}"
            );
            if refused {
                assert_eq!(
                    rejection,
                    Some(AUTO_SCALING_GROUP_SCOPE_MESSAGE),
                    "case {case:?}: expected the service's sentence for the condition, got \
                     {rejection:?}"
                );
            }
        }
    }
}
