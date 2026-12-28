Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: e51973f6393744cc45ce40b82ee8d92ed8fa9d99

# DeleteRecommendationPreferences skips the resourceType/preference support rule and the Auto Scaling group scope rule its sibling writer enforces

_Filed: 2026-12-23T03:04:00Z_
_Operation: DeleteRecommendationPreferences | Class: validation_

> _Note: this issue was identified against the code base at commit `e51973f6393744cc45ce40b82ee8d92ed8fa9d99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The two preference writers of this crate address the same (resourceType, scope) record, but only one of them judges whether the request's `resourceType` can carry the preference it names.

`PutRecommendationPreferences` refuses a preference set for a `ResourceType` that preference does not apply to, with the crate's own sentence for the condition, and refuses `resourceType = AutoScalingGroup` at any scope other than `ResourceArn`.

`DeleteRecommendationPreferences` applies neither. Its only check on `recommendationPreferenceNames` is that each value is a recommendation-preference name at all (a check the modelled `RecommendationPreferenceName` enum already makes at the request boundary), and it never relates the names to `resourceType`, nor applies the Auto Scaling group scope rule. So:

* `DeleteRecommendationPreferences{resourceType: "EcsService", recommendationPreferenceNames: ["ExternalMetricsPreference"]}` is answered 200 with an empty body, although `PutRecommendationPreferences` refuses that very pair 400 InvalidParameterValueException ("This preference can only be set for the Ec2Instance resource type").
* `DeleteRecommendationPreferences{resourceType: "AutoScalingGroup", recommendationPreferenceNames: [...]}` with no scope, or with an `AccountId` scope, is answered 200, although the sibling writer refuses exactly that combination with `crate::state::AUTO_SCALING_GROUP_SCOPE_MESSAGE`.

The handler's own comment positions it inside the same refusal family as the other three preference operations ("as it does in the other three preference operations"), and it already applies the two rules both writers DO share (`scope_rejection`, `organization_scope_rejection`) — so the omission is this handler diverging from the crate's own preference-admission rules, not a rule the crate has never attempted. The caller is handed the one outcome it reads as authoritative (200, "the preference is gone") for a request naming a (resourceType, preference) pair the same crate says can never exist.

## Evidence

The sibling writer applies the rule:

services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/put_recommendation_preferences.rs:425-430 —
    // Each preference is settable only for the `ResourceType` values that preference
    // APPLIES TO — the ones the member's own documentation enumerates ("This preference can
    // only be set for …", "You can only set this preference for …"), or, where the member
    // enumerates none, the ones whose effective-recommendation-preferences shape in the model
    // carries it. A request that sets a preference for any other resource type is refused
    // with the service's own sentence for that preference ([`unsupported_resource_type`]),

put_recommendation_preferences.rs:474-478 —
    ] {
        if is_set && !supported.contains(&input.resource_type.as_str()) {
            return Some(unsupported_resource_type(preference, advised));
        }
    }

put_recommendation_preferences.rs:610-621 —
    fn unsupported_resource_type(preference: &str, advised: &[&str]) -> String {
        …
        format!(
            "The specified resource type is not valid for \"{preference}\" preference. Specify {} \
             in your request and try again.",

put_recommendation_preferences.rs:419-423 (the Auto Scaling group scope rule) —
    if input.resource_type == crate::state::RESOURCE_TYPE_AUTO_SCALING_GROUP
        && scope_name != Some(crate::state::SCOPE_RESOURCE_ARN)
    {
        return Some(crate::state::AUTO_SCALING_GROUP_SCOPE_MESSAGE.to_string());
    }

The delete handler applies neither — its whole admission is:

services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/delete_recommendation_preferences.rs:178-209 —
    // Every refusal is decided BEFORE the store is touched, so a refused request
    // never half-deletes: a bad scope or an unrecognised preference name leaves the
    // record exactly as it was. InvalidParameterValueException therefore also takes
    // precedence over the opt-in gate below, as it does in the other three preference
    // operations.
    if let Some(reason) = crate::state::scope_rejection(input.scope.as_ref()) { … }
    if let Some(unknown) = input
        .recommendation_preference_names
        .iter()
        .find(|name| !crate::state::is_recommendation_preference_name(name))
    { … }

…and then deletes unconditionally:

delete_recommendation_preferences.rs:250-263 —
    // Per-name deletion: only the named preferences leave the record addressed by
    // (resourceType, scope); every other preference on it survives, and so does any
    // record at another scope.
    let key = crate::state::PreferenceKey::new(&input.resource_type, input.scope.as_ref());
    if let Some(record) = guard.preferences.get_mut(&key) { … }

    Ok(DeleteRecommendationPreferencesOutput {})

The restriction lists the writer judges against already live in shared state, so the rule is available to this handler: src/state.rs:2051-2058 `pub const PREFERENCE_AT_RESOURCE_LEVEL_RESOURCE_TYPES: &[&str] = &[…]`.

Test coverage: `tests/all/reported_defaults_and_preference_validation.rs` pins the refusal for `PutRecommendationPreferences` only (its header: "4. The same refusal, for a `ResourceArn` scope whose value names a resource of a resource …"); `tests/all/enrollment_and_preferences.rs:1019,1068-1113` and `tests/all/preference_records_hold_a_preference.rs:263,336,392` exercise `DeleteRecommendationPreferences` per-name deletion but never cross a preference name with an unsupported `resourceType`, so nothing pins the current 200.

## Steps to Reproduce

1. Opt the account in: POST / with X-Amz-Target: ComputeOptimizerService.UpdateEnrollmentStatus, body {"status":"Active","includeMemberAccounts":false}.
2. Call PutRecommendationPreferences with {"resourceType":"EcsService","externalMetricsPreference":{"source":"Datadog"}} — observe 400 InvalidParameterValueException, message 'The specified resource type is not valid for "ExternalMetricsPreference" preference. Specify "Ec2Instance" in your request and try again.'
3. Call DeleteRecommendationPreferences with {"resourceType":"EcsService","recommendationPreferenceNames":["ExternalMetricsPreference"]} — observe 200 with an empty body, for the same (resourceType, preference) pair the writer just refused.
4. Call PutRecommendationPreferences with {"resourceType":"AutoScalingGroup","enhancedInfrastructureMetrics":"Active"} (no scope) — observe 400 carrying AUTO_SCALING_GROUP_SCOPE_MESSAGE.
5. Call DeleteRecommendationPreferences with {"resourceType":"AutoScalingGroup","recommendationPreferenceNames":["EnhancedInfrastructureMetrics"]} (no scope) — observe 200, although no record can exist at that (resourceType, scope) key.
