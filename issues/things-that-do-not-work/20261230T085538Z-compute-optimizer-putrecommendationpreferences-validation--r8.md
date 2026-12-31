Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 13354dd14a1505290c4427f17ea56195ed78ba50

# A ResourceArn scope naming ANOTHER account's instance or group is stored instead of refused with the crate's cross-account rule

_Filed: 2026-12-30T08:55:38Z_
_Operation: PutRecommendationPreferences | Class: validation_

> _Note: this issue was identified against the code base at commit `13354dd14a1505290c4427f17ea56195ed78ba50`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The preference surface takes a resource ARN in `scope.value` (`Scope$value`: "The `value` must be the Amazon Resource Name (ARN) of an EC2 instance or an Auto Scaling group"), and `PutRecommendationPreferences` carries no `accountIds` member — the crate's own stated mechanism for naming another account. The shared scope check `crate::state::scope_rejection` validates only that the ARN is one `parse_resource_arn` can read; it never applies `crate::state::arn_names_other_account`, the helper the crate documents as "the one condition every operation of this service refuses with CROSS_ACCOUNT_MESSAGE" and "ONE rule for the whole crate, so no two operations judge the same ARN differently".

The sibling operation of the very same surface, `GetEffectiveRecommendationPreferences`, DOES apply it to its own `resourceArn` for exactly this reason (its own comment: "this operation's modelled input carries no `accountIds`, the one mechanism this service has for naming another account ... A resource of any other account is therefore one this request never asked about"). `scope_rejection` even aligns itself with that reader on the ARN-FORM refusal ("The same ARN the preference reader resolves a resource from, so the same refusal it answers an ARN it cannot resolve with") — and then skips the cross-account refusal that reader applies on the next statement.

Result: `PutRecommendationPreferences` answers 200 and stores a resource-level preference record keyed on an ARN of an account this emulator refuses every reader about. The record can never apply to anything — `scope_precedence` matches a `ResourceArn` key only when `value == arn` of a resource of the answered account — yet `GetRecommendationPreferences` reports it as a stored preference and it consumes a slot of `MAX_PREFERENCE_RECORDS`. `DeleteRecommendationPreferences` and `GetRecommendationPreferences` go through the same helper and are inconsistent the same way.

The only test that pins a cross-account scope is about an `AccountId` scope and says so explicitly; no test pins the `ResourceArn` case, and `tests/all/cross_account_resource_arns.rs` covers only the ARN-valued members of the READERS.

## Evidence

Shared rule the crate claims is universal — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:1260-1273:
```
/// Whether the account field of an ARN a request carried NAMES an account other than
/// `account_id`, the account the request is about — the one condition every operation of this
/// service refuses with [`CROSS_ACCOUNT_MESSAGE`].
...
/// nothing ([`arn_names_no_account`]). ONE rule for the whole crate, so no two operations
/// judge the same ARN differently.
pub fn arn_names_other_account(arn_account_id: &str, account_id: &str) -> bool {
```

The scope check that skips it — src/state.rs:1409-1415 (the only `ResourceArn` arm):
```
        (Some(SCOPE_RESOURCE_ARN), Some(value)) if parse_resource_arn(value).is_none() => {
            // The same ARN the preference reader resolves a resource from, so the same
            // refusal it answers an ARN it cannot resolve with
            // ([`INVALID_RESOURCE_ARN_MESSAGE`]).
            Some(INVALID_RESOURCE_ARN_MESSAGE.to_string())
        }
        (Some(_), Some(_)) => None,
```

The sibling preference operation that DOES apply it — src/ops/get_effective_recommendation_preferences.rs:238-266:
```
        // The ARN's ACCOUNT field names the account whose resource this request asks about.
        // Whether the ARN names ANOTHER account is the crate's one rule for the condition
        // ([`crate::state::arn_names_other_account`]): this operation's modelled input
        // carries no `accountIds`, the one mechanism this service has for naming another
        // account ([`crate::state::requested_account_id`]) ...
        if crate::state::arn_names_other_account(
            resource.account_id,
            ::engine::emulator_account_id(),
        ) {
            ... InvalidParameterValueException { message: Some(crate::state::CROSS_ACCOUNT_MESSAGE.to_string()) }
```

The writer that calls only the form check — src/ops/put_recommendation_preferences.rs:234-236 / :406-409:
```
        if let Some(reason) = request_rejection(&input) {
            return Err(invalid_parameter(reason));
        }
...
fn request_rejection(input: &PutRecommendationPreferencesInput) -> Option<String> {
    if let Some(reason) = crate::state::scope_rejection(input.scope.as_ref()) {
        return Some(reason);
    }
```
(nothing anywhere in `request_rejection` or `handle` judges the scope ARN's account field; the only other ARN rule applied is `resource_scope_names_group_member`, src/ops/put_recommendation_preferences.rs:252-256).

Stored record then becomes readable — src/ops/get_recommendation_preferences.rs:285-313 selects by `key.resource_type` and the requested scope only, and `PreferenceRecord::to_detail` reports `key.scope()` (src/state.rs:955-957).

Test coverage: tests/all/cross_account_resource_arns.rs:142-149 scopes its 14 rows to "the readers ... whose modelled input carries an ARN-valued member" — the preference WRITERS' `scope.value` is not among them; the only cross-account Put case, tests/all/cross_account_resource_arns.rs:467-474, pins an `AccountId` scope with the stated reason "`state::scope_rejection` checks an `AccountId` scope value for the documented 12-digit form only", which says nothing about a `ResourceArn` scope.

## Steps to Reproduce

1. Boot the emulator and call UpdateEnrollmentStatus with status=Active so the opt-in gate passes.
2. Call PutRecommendationPreferences with {"resourceType":"Ec2Instance","scope":{"name":"ResourceArn","value":"arn:aws:ec2:us-east-1:210987654321:instance/i-0123456789abcdef0"},"lookBackPeriod":"DAYS_93"} — a well-formed instance ARN of an account this emulator does not answer for.
3. Observe HTTP 200 with an empty body: the record is stored.
4. Call GetEffectiveRecommendationPreferences with the same resourceArn — it answers 400 InvalidParameterValueException with CROSS_ACCOUNT_MESSAGE for the identical ARN, so the two halves of the preference surface disagree about the same value.
5. Call GetRecommendationPreferences with {"resourceType":"Ec2Instance"} — the answer lists a recommendationPreferencesDetails entry scoped to the other account's resource, a record no resource of this service can ever inherit.
6. Repeat step 2 with DeleteRecommendationPreferences and GetRecommendationPreferences carrying the same scope: both are served rather than refused, because all three go through crate::state::scope_rejection.
