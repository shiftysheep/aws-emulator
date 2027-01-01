// SPDX-License-Identifier: CC0-1.0

//! What a V1 resilience policy contributes to the V2 policy an import writes.
//!
//! `ImportPolicy` "imports a V1 policy into V2, mapping RTO/RPO values from V1 scenarios"
//! (`smithy_query(query="operation", operation="ImportPolicy")`), so the policy it writes is
//! derived from TWO places: the V1 policy the `v1PolicyArn` names, and the members the
//! request carries beside it (`availabilitySlo`, the two disaster recovery approaches,
//! `kmsKeyId`, `tags`). This module holds the first half — everything the V1 side of the
//! import contributes — so the handler states none of it twice.
//!
//! The V1 policy is read from the V1 Resilience Hub service's OWN store in the SAME shared
//! engine this service's store lives in: those are the records `CreateResiliencyPolicy`
//! wrote, and only the component that owns them can say what objectives a V1 policy states.
//! Nothing about a V1 policy is invented here.
//!
//! An ARN those records hold no policy under is IMPORTED rather than refused, and so is one
//! presented to an engine carrying no V1 store at all. This is the RECORDED behaviour of the
//! operation, not a convenience: the recorded response for an import whose `v1PolicyArn` no V1
//! record of this emulator's answers for is a policy — created under the name the ARN's own
//! identifier carries and described as migrated from that ARN — and not the
//! `ResourceNotFoundException` the operation also models. A V1 policy is routinely created out
//! of band, before anything this store holds, and the name an import needs comes from the
//! request either way, so such an import is written from the request's own members alone.
//!
//! Nothing of a V1 policy is reported for it: a target a V1 scenario would have supplied stays
//! ABSENT unless the request itself states something for that block, so an imported policy
//! never carries an objective no V1 record states. The one thing taken from the ARN is the
//! name, which the REQUEST supplied — it is read out of the value the caller sent, never
//! invented, and never derived from a V1 policy this emulator does not hold.
//!
//! What IS refused, with the shape refusal [`super::arn_shape`] words for every ARN member,
//! is a `v1PolicyArn` that does not name a V1 resiliency policy at all: `Arn`'s modelled
//! pattern lets the resource segment be anything, and a value naming another kind of
//! resource is a fault in the request rather than a policy that is not there.

use crate::ops::types::{MultiAzTargets, MultiRegionTargets, ValidationException};

use super::{arn_resource_id, arn_validation_error, names_resource_kind};

/// The resource kind a V1 resilience policy's ARN carries.
///
/// From the V1 model's own `ResiliencyPolicy$policyArn` documentation: "the format for this
/// ARN is `arn:<partition>:resiliencehub:<region>:<account>:resiliency-policy/<policy-id>`".
/// The service field is this service's namespace as well — the two endpoints of Resilience
/// Hub share it — so the resource kind is what tells a V1 policy ARN from a V2 one.
pub const V1_POLICY_RESOURCE: &str = "resiliency-policy";

/// The V1 disruption type whose objectives become the imported policy's multi-AZ targets.
///
/// `DisruptionType` publishes `Software | Hardware | AZ | Region`
/// (`smithy_query(query="shape", shape="DisruptionType")` on the V1 model); `AZ` is the
/// scenario spanning Availability Zones, which is what `MultiAzTargets` holds in V2.
const V1_DISRUPTION_AVAILABILITY_ZONE: &str = "AZ";

/// The V1 disruption type whose objectives become the imported policy's multi-Region
/// targets — see [`V1_DISRUPTION_AVAILABILITY_ZONE`].
const V1_DISRUPTION_REGION: &str = "Region";

/// Seconds in a minute: V1 states an objective in seconds (`FailurePolicy$rtoInSecs`,
/// `$rpoInSecs`) and V2 states it in minutes (`MultiAzTargets$rtoInMinutes`, …), so the
/// import divides by this.
const SECONDS_PER_MINUTE: u32 = 60;

/// The largest target in minutes a V2 policy can carry.
///
/// SOURCE: `smithy_query(query="shape", shape="MultiAzTargets,MultiRegionTargets")` — every
/// target member is `@range(min: 0, max: 129600)`, documented as "valid values are 0–129,600
/// (90 days)". A V1 objective longer than that has no V2 target to sit in, so the mapped
/// value stops here.
pub const MAX_TARGET_IN_MINUTES: i32 = 129_600;

/// `EntityName`'s modelled bounds, which the imported policy's `name` has to satisfy.
///
/// SOURCE: `smithy_query(query="shape", shape="EntityName")` — `length {min: 2, max: 60}`,
/// pattern `^[A-Za-z0-9][A-Za-z0-9_\-]{1,59}$`.
const ENTITY_NAME_MIN_LENGTH: usize = 2;
const ENTITY_NAME_MAX_LENGTH: usize = 60;

/// The V1 store a `v1PolicyArn` is resolved against.
///
/// It is the V1 Resilience Hub service's OWN state struct, reached through the SAME shared
/// engine this service's store lives in, so the policy read here is the one that service's
/// handlers wrote rather than a second copy of it.
pub type V1State =
    ::service_com_amazonaws_resiliencehub_awsresiliencehub::ComAmazonawsResiliencehubAwsresiliencehubState;

/// The V1 store in the SAME shared engine, which is where V1 resiliency policies live.
///
/// This is the V1 service's OWN accessor, called rather than copied. `None` means the engine
/// carries no such store — one of the two cases this module leaves unjudged (see the module
/// documentation).
pub fn v1_state<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<::engine::ServiceState<V1State>> {
    ::service_com_amazonaws_resiliencehub_awsresiliencehub::state::service_state(engine)
}

/// Everything the V1 side of an import contributes to the V2 policy that is written.
///
/// Every member is what the V1 records SAY, or absent where they say nothing: an import of
/// an ARN no V1 record is held under carries the default value of this type, which states no
/// name of its own and no targets.
///
/// Compared nowhere: the model-rendered target blocks it carries are re-rendered from the
/// model on every update and carry only the derives the generator writes, so this type
/// derives no `PartialEq` either — what decides whether two imports are the same request is
/// [`super::PolicyCreateRequest`], which states that comparison over the scalars those blocks
/// consist of.
#[derive(Debug, Clone, Default)]
pub struct V1PolicyImport {
    /// The V1 policy's own name, where the records hold one. Both endpoints bound a name
    /// with the same `EntityName` pattern, so a name carried over is a name this service can
    /// hold.
    pub name: Option<String>,
    /// The multi-AZ targets mapped from the V1 `AZ` scenario, with no disaster recovery
    /// approach set: the approach is the REQUEST's to state, not the V1 policy's.
    pub multi_az: Option<MultiAzTargets>,
    /// The multi-Region targets mapped from the V1 `Region` scenario — see [`Self::multi_az`].
    pub multi_region: Option<MultiRegionTargets>,
}

/// What the V1 policy `v1_policy_arn` names contributes to an import, or the refusal for a
/// value that names no V1 resiliency policy at all.
///
/// `Err(..)` — the modelled `ValidationException` (HTTP 400) worded
/// [`super::ARN_VALIDATION_MESSAGE`] — for an ARN whose service field is not Resilience Hub's
/// or whose resource segment is not `resiliency-policy/<identifier>`. `Ok(..)` otherwise,
/// carrying what the V1 records hold for it, and an EMPTY import where they hold nothing —
/// which the recorded response for this operation SERVES rather than refuses, see the module
/// documentation. An empty import contributes nothing: every target block it leaves absent
/// stays absent on the policy that is written.
///
/// The V1 guard is taken and released inside this call, before any caller locks this
/// service's own store, so no caller holds two stores at once.
pub fn v1_policy_import<Eng: Send + Sync + 'static>(
    engine: &Eng,
    v1_policy_arn: &str,
) -> Result<V1PolicyImport, ValidationException> {
    if !names_resource_kind(v1_policy_arn, V1_POLICY_RESOURCE) {
        return Err(arn_validation_error());
    }
    // An engine holding no V1 store has nothing to ask about the V1 policy, and these records
    // holding no policy under the ARN is not this operation's refusal: both contribute an
    // empty import, so the V2 policy is written from the request's own members alone.
    let Some(v1) = v1_state(engine) else {
        return Ok(V1PolicyImport::default());
    };
    let held = v1.lock();
    let Some(policy) = held.policies.get(v1_policy_arn) else {
        return Ok(V1PolicyImport::default());
    };
    let scenario = |disruption_type: &str| {
        policy
            .policy
            .as_ref()
            .and_then(|scenarios| scenarios.get(disruption_type))
    };
    let availability_zone = scenario(V1_DISRUPTION_AVAILABILITY_ZONE);
    let region = scenario(V1_DISRUPTION_REGION);
    Ok(V1PolicyImport {
        name: policy.policy_name.clone(),
        multi_az: availability_zone.map(|failure| MultiAzTargets {
            rto_in_minutes: Some(minutes_from_seconds(failure.rto_in_secs)),
            rpo_in_minutes: Some(minutes_from_seconds(failure.rpo_in_secs)),
            disaster_recovery_approach: None,
        }),
        multi_region: region.map(|failure| MultiRegionTargets {
            rto_in_minutes: Some(minutes_from_seconds(failure.rto_in_secs)),
            rpo_in_minutes: Some(minutes_from_seconds(failure.rpo_in_secs)),
            disaster_recovery_approach: None,
        }),
    })
}

/// The V2 target, in minutes, a V1 objective of `seconds` maps to.
///
/// Rounded UP: an objective is the longest recovery time, or the most data loss, a workload
/// tolerates, so the minute-grained target has to cover the whole of the V1 objective — a
/// sub-minute objective maps to one minute rather than to no objective at all. A V1 value
/// longer than the V2 member can carry maps to [`MAX_TARGET_IN_MINUTES`], the longest target
/// the model admits.
pub fn minutes_from_seconds(seconds: i32) -> i32 {
    // `FailurePolicy`'s two members are `@range(min: 0)`, so a negative value is no
    // objective the V1 service would have stored.
    let seconds = u32::try_from(seconds).unwrap_or(0);
    let minutes = seconds.div_ceil(SECONDS_PER_MINUTE);
    i32::try_from(minutes)
        .unwrap_or(MAX_TARGET_IN_MINUTES)
        .min(MAX_TARGET_IN_MINUTES)
}

/// How a policy written by an import DESCRIBES itself: migrated, and from where.
///
/// An imported policy is not a policy a caller wrote — `ImportPolicy` carries no
/// `description` member for one to write — so the description is the service's own record of
/// where the policy came from: fixed text around the one variable part, the V1 policy ARN the
/// request asked to import.
///
/// The sentence stays within `LongDescription`'s 615-character ceiling: the ARN it names is
/// one whose identifier is an `EntityName` (see [`imported_policy_name`]), or one the V1
/// records hold, and neither is longer than that.
pub fn migrated_description(v1_policy_arn: &str) -> String {
    format!("Migrated from {v1_policy_arn}")
}

/// The name the policy an import writes carries: the V1 policy's own name where the records
/// hold one, and otherwise the IDENTIFIER of the V1 policy ARN.
///
/// An imported policy's identity comes from the V1 policy it was imported from, never from
/// the request — `ImportPolicy` carries no `name` member — so the same V1 policy imported
/// twice names the same V2 policy.
///
/// `None` when neither source yields a name this service can hold: a name is an
/// `EntityName`, and an ARN whose identifier is not one (too short, too long, or carrying
/// characters the pattern excludes) names no policy this store could keep.
pub fn imported_policy_name<'a>(import: &'a V1PolicyImport, v1_policy_arn: &'a str) -> Option<&'a str> {
    import
        .name
        .as_deref()
        .or_else(|| {
            arn_resource_id(v1_policy_arn)
                .strip_prefix(V1_POLICY_RESOURCE)
                .and_then(|rest| rest.strip_prefix('/'))
        })
        .filter(|name| is_entity_name(name))
}

/// Whether `candidate` is an `EntityName`: 2 to 60 characters, the first alphanumeric and
/// the rest alphanumeric, `_` or `-` (see [`ENTITY_NAME_MIN_LENGTH`] for the source).
fn is_entity_name(candidate: &str) -> bool {
    let length = candidate.chars().count();
    if !(ENTITY_NAME_MIN_LENGTH..=ENTITY_NAME_MAX_LENGTH).contains(&length) {
        return false;
    }
    let mut characters = candidate.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && characters.all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
}

/// The imported policy's multi-AZ block: the targets mapped from V1, carrying the disaster
/// recovery approach the REQUEST states.
///
/// `None` only when neither side states anything — a request that states an approach for a V1
/// policy with no `AZ` scenario still states a multi-AZ block, and one that states no approach
/// for a policy that HAS that scenario still gets the mapped targets.
pub fn imported_multi_az(
    mapped: Option<MultiAzTargets>,
    disaster_recovery_approach: Option<String>,
) -> Option<MultiAzTargets> {
    if mapped.is_none() && disaster_recovery_approach.is_none() {
        return None;
    }
    let mut targets = mapped.unwrap_or_default();
    targets.disaster_recovery_approach = disaster_recovery_approach;
    Some(targets)
}

/// The imported policy's multi-Region block, as [`imported_multi_az`] is its multi-AZ one.
pub fn imported_multi_region(
    mapped: Option<MultiRegionTargets>,
    disaster_recovery_approach: Option<String>,
) -> Option<MultiRegionTargets> {
    if mapped.is_none() && disaster_recovery_approach.is_none() {
        return None;
    }
    let mut targets = mapped.unwrap_or_default();
    targets.disaster_recovery_approach = disaster_recovery_approach;
    Some(targets)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a V1 objective in seconds maps to the minute-grained target that COVERS it,
    /// stopping at the longest target the V2 member admits.
    #[test]
    fn an_objective_in_seconds_maps_to_the_minutes_that_cover_it() {
        // (case, the V1 objective in seconds, the V2 target in minutes)
        let rows: [(&str, i32, i32); 9] = [
            ("no recovery time at all", 0, 0),
            ("a single second", 1, 1),
            ("just under a minute", 59, 1),
            ("exactly a minute", 60, 1),
            ("just over a minute", 61, 2),
            ("an hour", 3_600, 60),
            ("a day", 86_400, 1_440),
            (
                "the longest objective the V2 target holds",
                MAX_TARGET_IN_MINUTES * 60,
                MAX_TARGET_IN_MINUTES,
            ),
            (
                "one second past that objective",
                MAX_TARGET_IN_MINUTES * 60 + 1,
                MAX_TARGET_IN_MINUTES,
            ),
        ];
        for (case, seconds, expected) in rows {
            let minutes = minutes_from_seconds(seconds);
            assert_eq!(
                minutes, expected,
                "case {case:?}: expected {expected} minutes, got {minutes}"
            );
        }
    }

    /// RULE: the imported policy is named after the V1 policy — its stored name where the
    /// records hold one, otherwise the identifier of its ARN — and an identifier that is no
    /// `EntityName` names nothing this store can hold.
    #[test]
    fn the_imported_policy_is_named_after_the_v1_policy() {
        let arn = |resource: &str| format!("arn:aws:resiliencehub:us-east-1:000000000000:{resource}");
        let held = |name: &str| V1PolicyImport {
            name: Some(name.to_string()),
            ..V1PolicyImport::default()
        };
        // (case, what the V1 records hold, the ARN, the name the import carries)
        let rows: [(&str, V1PolicyImport, String, Option<&str>); 6] = [
            (
                "a policy the records hold, named",
                held("Tier0-Payments"),
                arn("resiliency-policy/3f2504e0-4f89-11d3-9a0c-0305e82c3301"),
                Some("Tier0-Payments"),
            ),
            (
                "a policy the records hold no entry for",
                V1PolicyImport::default(),
                arn("resiliency-policy/3f2504e0-4f89-11d3-9a0c-0305e82c3301"),
                Some("3f2504e0-4f89-11d3-9a0c-0305e82c3301"),
            ),
            (
                "an identifier at EntityName's minimum length",
                V1PolicyImport::default(),
                arn("resiliency-policy/Ab"),
                Some("Ab"),
            ),
            (
                "an identifier one character short of it",
                V1PolicyImport::default(),
                arn("resiliency-policy/A"),
                None,
            ),
            (
                "an identifier one character past EntityName's ceiling",
                V1PolicyImport::default(),
                arn(&format!("resiliency-policy/A{}", "b".repeat(ENTITY_NAME_MAX_LENGTH))),
                None,
            ),
            (
                "an identifier carrying a character EntityName excludes",
                V1PolicyImport::default(),
                arn("resiliency-policy/policy.one"),
                None,
            ),
        ];
        for (case, import, arn, expected) in rows {
            let name = imported_policy_name(&import, &arn);
            assert_eq!(
                name, expected,
                "case {case:?}: expected {expected:?}, got {name:?}"
            );
        }
    }

    /// One row of the target-block table: what V1 mapped to, what the request asked for, and
    /// the block that has to come out — as the scalars a target block consists of, because the
    /// model-rendered block itself carries no `PartialEq`.
    struct MergeRow {
        case: &'static str,
        mapped: Option<MultiAzTargets>,
        disaster_recovery_approach: Option<String>,
        expected: Option<(Option<i32>, Option<i32>, Option<String>)>,
    }

    /// RULE: a target block exists on the imported policy when EITHER side states something
    /// for it, and the approach it carries is the request's.
    #[test]
    fn a_target_block_merges_the_mapped_targets_with_the_requested_approach() {
        let mapped = || MultiAzTargets {
            rto_in_minutes: Some(15),
            rpo_in_minutes: Some(5),
            disaster_recovery_approach: None,
        };
        let rows = [
            MergeRow {
                case: "neither side states anything",
                mapped: None,
                disaster_recovery_approach: None,
                expected: None,
            },
            MergeRow {
                case: "mapped targets and no approach",
                mapped: Some(mapped()),
                disaster_recovery_approach: None,
                expected: Some((Some(15), Some(5), None)),
            },
            MergeRow {
                case: "an approach for a scenario V1 does not state",
                mapped: None,
                disaster_recovery_approach: Some("HOT_STANDBY".to_string()),
                expected: Some((None, None, Some("HOT_STANDBY".to_string()))),
            },
            MergeRow {
                case: "mapped targets and an approach",
                mapped: Some(mapped()),
                disaster_recovery_approach: Some("PILOT_LIGHT".to_string()),
                expected: Some((Some(15), Some(5), Some("PILOT_LIGHT".to_string()))),
            },
        ];
        for row in rows {
            let case = row.case;
            let block = imported_multi_az(row.mapped, row.disaster_recovery_approach);
            let flattened = block.as_ref().map(|targets| {
                (
                    targets.rto_in_minutes,
                    targets.rpo_in_minutes,
                    targets.disaster_recovery_approach.clone(),
                )
            });
            assert_eq!(
                flattened, row.expected,
                "case {case:?}: expected {:?}, got {flattened:?}",
                row.expected
            );
        }
    }
}
