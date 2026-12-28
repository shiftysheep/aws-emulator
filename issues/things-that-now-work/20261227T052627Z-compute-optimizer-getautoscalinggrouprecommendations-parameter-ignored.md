Issue-Severity: LOW
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 391ba1ddbbfabc50272664b4e0b0810790f7dbcc

# The group reader resolves the preferences in force under the CALLER's account, dropping the account the request named — the one reader of the eight that does

_Filed: 2026-12-27T05:26:27Z_
_Operation: GetAutoScalingGroupRecommendations | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `391ba1ddbbfabc50272664b4e0b0810790f7dbcc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every `Get*Recommendations` reader of this crate that takes `accountIds` resolves the account the request is about through `crate::state::requested_account_id` and then resolves the preferences a recommendation is generated under FOR THAT ACCOUNT, by passing the analysed resource's own `account_id` into `effective_preferences_for`. `GetAutoScalingGroupRecommendations` is the exception: it calls `guard.effective_preferences(&arn, parsed)`, the convenience wrapper whose own doc states that the account-level records it considers are those of `engine::emulator_account_id()` "not of the ARN's own account field". So the account the request named — resolved a hundred lines earlier and used to select the groups — takes no part in deciding which stored preference records apply to them: an `AccountId`-scoped record naming the caller's own account is applied to a member account's groups, and one naming the member account the request asked about is not.

The second path over the SAME groups does it the other way: `GetRecommendationSummaries` projects the identical sweep through `ComAmazonawsComputeoptimizerComputeoptimizerserviceState::analysed_auto_scaling_group_resources`, which passes the REQUESTED `account_id` into `effective_preferences_for` — while the summary handler's own comment states that the two cannot disagree "about any one's finding, risk or cost". Today the Auto Scaling inventory holds only the emulator account's groups, so no response differs; the defect is that one of this crate's two readings of one question is written against a different account from the other, so the first member-account group the inventory ever holds is priced differently by the reader and by the summary of the same reader's rows.

## Evidence

The outlier, services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_auto_scaling_group_recommendations.rs:413-424:
```
        // Each surviving group with the preferences its recommendation is generated
        // under: the account's stored preferences resolved for that group's ARN.
        ...
                let preferences = guard.effective_preferences(&arn, parsed);
```
what that wrapper is, src/state.rs:4620-4633 — "The account-level records considered are those of the account this service answers for ([`engine::emulator_account_id`]), not of the ARN's own account field" over
```
        self.effective_preferences_for(
            resource_arn,
            arn.resource_type,
            ::engine::emulator_account_id(),
        )
```
while the same handler resolved the account the request is about at get_auto_scaling_group_recommendations.rs:222-228 — "the one account the request names, or the caller's own where it names none ([`crate::state::requested_account_id`], which every reader of this service resolves `accountIds` through)" — and selects by it at :402-404 (`.filter(|group| group.account_id == account_id)`).

The siblings, all passing the resource's own account: src/ops/get_ec2_instance_recommendations.rs:344-348 `analysis_inputs.effective_preferences_for(&arn, crate::state::RESOURCE_TYPE_EC2_INSTANCE, &instance.account_id)`; src/ops/get_ebs_volume_recommendations.rs:330-334 (`&volume.account_id`); src/ops/get_lambda_function_recommendations.rs:336-340 (`&function.account_id`); src/ops/get_license_recommendations.rs:379-383 (`&license.account_id`); src/ops/get_rds_database_recommendations.rs:421-426 (`&resource.account_id`); src/ops/get_idle_recommendations.rs:556-560 (`&analysis.account_id`).

The other path over the same groups, src/state/auto_scaling_groups.rs:251-264:
```
    pub fn analysed_auto_scaling_group_resources(
        &self,
        groups: &[AnalyzedAutoScalingGroup],
        region: &str,
        account_id: &str,
    ) -> Vec<AnalysedResource> {
        groups
            .iter()
            .filter(|group| group.account_id == account_id)
            .map(|group| {
                let preferences = self.effective_preferences_for(
                    &group.arn_in(region),
                    RESOURCE_TYPE_AUTO_SCALING_GROUP,
                    account_id,
```
called with the requested account at src/ops/get_recommendation_summaries.rs:450-456, under the claim at :444-449: "a summary of the account's groups counts exactly the groups that reader reports at this endpoint, each priced under the preferences in force for it, so the two cannot disagree about how many there are or about any one's finding, risk or cost."

Test coverage of the surface: tests/all/auto_scaling_group_recommendations.rs, tests/all/auto_scaling_group_preferred_resource_options.rs, tests/all/include_member_accounts.rs and tests/all/cross_account_requests.rs (which drive `accountIds` on this reader); none of them stores an `AccountId`-scoped record for a member account, so none pins the divergence either way.

## Steps to Reproduce

1. Read services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_auto_scaling_group_recommendations.rs:224-228 (the request's account is resolved into `account_id`) and then :423 (`guard.effective_preferences(&arn, parsed)`): `account_id` is not passed to the preference resolution.
2. Read src/state.rs:4623-4633: `effective_preferences` forwards `::engine::emulator_account_id()` as the account the records are resolved for, and its doc says so explicitly.
3. grep -n "effective_preferences_for(" services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/*.rs — the EC2, EBS, Lambda, License, RDS and Idle readers all pass the analysed resource's own `account_id`; only the Auto Scaling group reader uses the emulator-account wrapper.
4. Read src/state/auto_scaling_groups.rs:251-264 beside src/ops/get_recommendation_summaries.rs:444-456: the summary projection of the SAME sweep resolves the same preference question under the account the request named.
