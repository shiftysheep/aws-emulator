Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: c2e7744d32c8f267fcb0a1c24b52523a74b78ef9

# The look-back period in force is resolved by a second walk of the stored preferences, beside the crate's "ONE resolution"

_Filed: 2026-12-19T20:32:53Z_
_Operation: GetEBSVolumeRecommendations | Class: maintainability_

> _Note: this issue was identified against the code base at commit `c2e7744d32c8f267fcb0a1c24b52523a74b78ef9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states, in one place, which stored preference record supplies each effective value for a resource (`effective_preferences_in`). Every other effective value is read through it — `reports_savings_after_discounts` explicitly derives itself from it rather than re-deriving anything. The look-back period is the exception: `effective_look_back_period_in` re-implements that resolution for the one field, over a DIFFERENT record set.

`effective_preferences_in` resolves `look_back_period` over `records_applying_to_resource_in` — the resource-level (`ResourceArn`-scoped), account-level and organization-level records, most specific first. `effective_look_back_period_in` resolves the same field over `records_for_account_in`, which the crate's own doc describes as the walk for "a preference whose own documentation names NO resource level" — i.e. the resource level is left out of the walk entirely. Yet `lookBackPeriod` is precisely the preference the crate names its resource-level list after (`PREFERENCE_AT_RESOURCE_LEVEL_RESOURCE_TYPES`, "the `ResourceType` values whose recommendations this service analyses per resource, and so the ones that carry a `lookBackPeriod` or a `preferredResources` preference").

So one question — "which stored record supplies the look-back period in force?" — is answered by two copies of the rule that already disagree about whether a resource-level record counts. The copies are not observably different today only because `PutRecommendationPreferences` refuses a `ResourceArn` scope whose ARN names a resource of another type (`RESOURCE_ARN_SCOPE_RESOURCE_TYPE_MESSAGE`), so no resource-level record can exist for the three resource types whose readers take the short path (EbsVolume, LambdaFunction, License). That is an accident of another rule in another file: the moment a resource-level record becomes reachable for one of those types, the EBS/Lambda/License readers and the export of the same recommendations will report a different look-back period from the one `GetEffectiveRecommendationPreferences` reports for the same resource — the exact drift `effective_preferences_in`'s own doc says it exists to prevent.

Stating it once (deriving the short-path value from the single resolution) leaves every response and every existing test unchanged: with no resource-level record to find, the two walks return the same value.

## Evidence

The single resolution, which claims to be the only one — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/analysis_inputs.rs:235-239:
```
/// The ONE resolution in this service, performed HERE: the store resolves it over the records it
/// holds ([`ComAmazonawsComputeoptimizerComputeoptimizerserviceState::effective_preferences_for`])
/// and an analysis over the records copied out of it
/// ([`AnalysisInputs::effective_preferences_for`]), so `GetEffectiveRecommendationPreferences`
/// and every recommendation reader state the same preferences for one resource.
```
and how IT resolves the field — analysis_inputs.rs:246-247 and :281-283:
```
    let applicable =
        records_applying_to_resource_in(preferences, resource_arn, resource_type, account_id);
...
        look_back_period: effective(|record| record.look_back_period.is_some())
            .and_then(|record| record.look_back_period.clone())
            .unwrap_or_else(|| DEFAULT_LOOK_BACK_PERIOD.to_string()),
```

The SECOND copy of the same rule — analysis_inputs.rs:210-222:
```
/// The look-back period in force for a resource of `resource_type` owned by `account_id`: the
/// value the most specific record of `preferences` that sets it carries, or
/// [`DEFAULT_LOOK_BACK_PERIOD`] when none does.
pub(super) fn effective_look_back_period_in(
    preferences: &BTreeMap<PreferenceKey, PreferenceRecord>,
    resource_type: &str,
    account_id: &str,
) -> String {
    records_for_account_in(preferences, resource_type, account_id)
        .into_iter()
        .find_map(|record| record.look_back_period.clone())
        .unwrap_or_else(|| DEFAULT_LOOK_BACK_PERIOD.to_string())
}
```
whose record set the crate itself documents as excluding the resource level — analysis_inputs.rs:190-193:
```
/// The records of `preferences` that apply to a resource of `resource_type` owned by
/// `account_id` over the ACCOUNT and ORGANIZATION levels alone, MOST SPECIFIC FIRST — the walk
/// [`records_applying_to_resource_in`] performs for a preference whose own documentation names
/// no resource level (see [`account_scope_precedence`]).
```
while `lookBackPeriod` is the preference the crate's resource-level list is named for — src/state.rs:2034 (`PREFERENCE_AT_RESOURCE_LEVEL_RESOURCE_TYPES`) and its use at src/ops/put_recommendation_preferences.rs:411-416 (`"LookBackPeriodPreference", input.look_back_period.is_some(), PREFERENCE_AT_RESOURCE_LEVEL_RESOURCE_TYPES, ...`), described at put_recommendation_preferences.rs:629-636 as "the `ResourceType` values whose recommendations this service analyses per resource, and so the ones that carry a `lookBackPeriod` or a `preferredResources` preference".

The sibling value that does NOT re-derive anything — src/state.rs:4386-4399:
```
    /// ... Resolved through the ONE test of this crate ([`EffectivePreferences::after_discounts`]) over the ONE
    /// resolution [`effective_preferences_for`], so what a recommendation reports cannot
    /// disagree with the preferences a read of that resource reports.
    pub fn reports_savings_after_discounts(
```

The callers of the second copy: src/ops/get_ebs_volume_recommendations.rs:278-279, src/ops/get_lambda_function_recommendations.rs:289-290, src/ops/get_license_recommendations.rs:334-335, src/ops/get_recommendation_summaries.rs:321-322 and :341-344, and the export rows at src/state/export.rs:1523 and :1579.

Why the two cannot be told apart today — src/ops/put_recommendation_preferences.rs:454-463 refuses a `ResourceArn` scope whose ARN names a resource of another `resourceType`:
```
        if named.is_some_and(|named| named.resource_type != input.resource_type) {
            return Some(crate::state::RESOURCE_ARN_SCOPE_RESOURCE_TYPE_MESSAGE.to_string());
        }
```
and `crate::state::parse_resource_arn` (src/state.rs:1247-1258) resolves only `Ec2Instance` and `AutoScalingGroup` ARNs, so no `EbsVolume`/`LambdaFunction`/`License` record can ever be stored at the resource level.

Test coverage of the behaviour that must stay unchanged: tests/all/ebs_volume_recommendations.rs:407-428 (`a_longer_look_back_preference_analyses_more_of_the_observed_period`, which stores `{"resourceType": "EbsVolume", "lookBackPeriod": "DAYS_93"}` at the account level and asserts `lookBackPeriodInDays == 93.0`), tests/all/lambda_function_recommendations.rs:1159, tests/all/ebs_volume_recommendations_export.rs:856-964 (the exported `LookbackPeriodInDays` column), tests/all/enrollment_and_preferences.rs:1982-1993 (an organization-level `lookBackPeriod` in force) and tests/all/idle_look_back_period.rs.

## Steps to Reproduce

1. Read src/state/analysis_inputs.rs:240-283: `effective_preferences_in` resolves `look_back_period` over `records_applying_to_resource_in`, which includes `ResourceArn`-scoped records (precedence 0 in `scope_precedence`, src/state.rs:1309-1313).
2. Read src/state/analysis_inputs.rs:213-222: `effective_look_back_period_in` resolves the same field over `records_for_account_in`, which only ranks `AccountId`, no-scope and `Organization` keys (src/state.rs:1320-1327) — the resource level is never walked.
3. Note that the two are reached by different readers: GetEBSVolumeRecommendations/GetLambdaFunctionRecommendations/GetLicenseRecommendations/GetRecommendationSummaries and the export rows call the second (get_ebs_volume_recommendations.rs:278, get_lambda_function_recommendations.rs:289, get_license_recommendations.rs:334, get_recommendation_summaries.rs:321 and 341, state/export.rs:1523 and 1579), while GetEffectiveRecommendationPreferences, GetEC2InstanceRecommendations, GetAutoScalingGroupRecommendations, GetRDSDatabaseRecommendations, GetECSServiceRecommendations and GetIdleRecommendations call the first.
4. Confirm the divergence is currently unobservable only because put_recommendation_preferences.rs:454-463 refuses a resource-level record for those resource types — so the second copy exists solely as a duplicate of the rule the first one states.
