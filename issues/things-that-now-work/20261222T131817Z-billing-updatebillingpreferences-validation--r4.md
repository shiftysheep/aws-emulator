Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: 8f1ae46ad69754419a57d693bb9f5069bd7d679e

# RI_SHARING / CREDIT_SHARING accept several mutually exclusive group keys in one request, so GetBillingPreferences reports more than one "group key that is in effect"

_Filed: 2026-12-22T13:18:16Z_
_Operation: UpdateBillingPreferences | Class: validation_

> _Note: this issue was identified against the code base at commit `8f1ae46ad69754419a57d693bb9f5069bd7d679e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model documents, for `RI_SHARING` and `CREDIT_SHARING`, a closed set of *group keys* and requires that a request name exactly one of them, with `GetBillingPreferences` then returning *the* (singular) group key that is in effect. The handler applies no key rule at all to those two features: `one_resource_key_rule(feature)` answers `Some(..)` only for `CREDIT_PREFERENCE_OPTIONS` and for the benefit-scoped feature (`is_benefit_scoped_feature` is true only for `BENEFIT_LEVEL_SHARING`), so for `RI_SHARING`/`CREDIT_SHARING` the whole per-feature key block is skipped and the write loop stores every key the request named.

Consequence, observable over the wire: one `UpdateBillingPreferences` call carrying `open-sharing = ENABLED` AND `costcategory-restricted/{costCategoryArn} = ENABLED` (two of the three mutually exclusive group keys the model enumerates) is answered 200 and both keys are persisted; `GetBillingPreferences` for that feature then reports BOTH as `ENABLED`, so a client cannot read "the group key that is in effect" from the answer at all — it reads two contradictory sharing modes (share across the whole family, and share only inside a group).

This is the same class of rule the handler already enforces for the sibling features — "all keys must reference the same `creditId`" and "all keys must reference the same Reserved Instance or Savings Plan" — and the comment that explains why these two features are skipped asserts something the model text contradicts.

## Evidence

Model, `smithy_query(query="doc", shape="UpdateBillingPreferencesRequest", member="billingPreferencesPerKey")` — verbatim:

> "For `RI_SHARING` and `CREDIT_SHARING`, you can share benefits by account group. Each rule in a Cost Category is one group. **Send exactly one of these group keys with the value `ENABLED`**: `open-sharing` - Share across the whole consolidated billing family, with no groups. `costcategory-prioritized/{costCategoryArn}` - Share within each group first, then with the rest of the family. `costcategory-restricted/{costCategoryArn}` - An account in a group shares only with accounts in the same group."

> "... `GetBillingPreferences` returns **the group key that is in effect**."

Handler side — the rule function that decides whether a feature has a documented key form, services/service-com-amazonaws-billing-awsbilling/src/ops/update_billing_preferences.rs:192-212:
```
/// The key rule of `feature`, for a feature whose documented key form scopes
/// every key to one resource; `None` for a feature whose key space the model
/// leaves to the caller ("Format depends on the feature", `PreferenceKey`),
/// where there is no form to require and no resource for the keys to agree on.
fn one_resource_key_rule(feature: &str) -> Option<OneResourceKeyRule> {
    if feature == crate::state::CREDIT_PREFERENCE_OPTIONS_FEATURE {
        return Some(OneResourceKeyRule { ... });
    }
    if crate::state::is_benefit_scoped_feature(feature) {
        return Some(OneResourceKeyRule { ... });
    }
    None
}
```
…and the only feature that second branch covers, src/state/benefit_sharing.rs:120-124:
```
/// Whether `feature`'s preference keys belong to one Reserved Instance or
/// Savings Plan.
pub fn is_benefit_scoped_feature(feature: &str) -> bool {
    feature == BENEFIT_LEVEL_SHARING_FEATURE
}
```
…so the per-feature key block is skipped entirely for `RI_SHARING`/`CREDIT_SHARING`, src/ops/update_billing_preferences.rs:324-335:
```
        // "All keys in a single request must be valid for the specified
        // feature", and, for each feature whose keys belong to ONE resource,
        // every key of one request has to name that same resource ("For
        // CREDIT_PREFERENCE_OPTIONS, all keys must reference the same creditId";
        // "For BENEFIT_LEVEL_SHARING, all keys must reference the same Reserved
        // Instance or Savings Plan"). ... a
        // feature whose key space the model leaves to the caller has no form to
        // require and is not touched here.
        if let Some(rule) = one_resource_key_rule(feature) {
```
(the comment's "the model leaves [it] to the caller" is what the quoted `billingPreferencesPerKey` sentences contradict: the model enumerates the group keys for exactly these two features, plus the `benefitgroup-prioritized/` / `benefitgroup-restricted/` prefixes for `RI_SHARING`)

…and the write that therefore stores every key as sent, src/ops/update_billing_preferences.rs:479-481:
```
        for preference in &input.billing_preferences_per_key {
            state.set_preference(feature, &preference.key, &preference.value, now);
        }
```
…each of which `GetBillingPreferences` then reports as its own entry, src/state.rs:1796-1807:
```
        self.billing_preferences
            .iter()
            .filter(|((stored, _), _)| stored == feature)
            .map(|((_, key), value)| PreferenceEntry { ... value: value.clone(), ... })
```

Test coverage: the only generic rule pinned over these two features is the duplicate-key rule and arbitrary caller-chosen keys — tests/all/billing_preferences.rs:438-445 uses `("RI_SHARING", "account/000000000000", Some(ACCOUNT_ID))` and `("CREDIT_SHARING", "credit-sharing", None)`. No test in tests/all/ sends a documented group key: a grep for `open-sharing|costcategory-|benefitgroup-` across the crate matches only tests/all/benefit_level_sharing_filter.rs:215 (where `"open-sharing"` is used as an opaque string under a different feature) and the raw model, so nothing pins the behaviour this issue is about. A fix scoped to "at most one group key per request" leaves every one of those rows untouched.

## Steps to Reproduce

1. Start the emulator with this service mounted (the caller is the family payer by default, so the sharing-key gate at src/ops/update_billing_preferences.rs:418-426 passes).
2. POST / with `X-Amz-Target: AWSBilling.UpdateBillingPreferences` and body `{"feature":"CREDIT_SHARING","billingPreferencesPerKey":[{"key":"open-sharing","value":"ENABLED"},{"key":"costcategory-restricted/arn:aws:ce::123456789012:costcategory/abc","value":"ENABLED"}]}`.
3. Observe HTTP 200: two of the three mutually exclusive group keys the model enumerates for CREDIT_SHARING are accepted in one request, although the member doc says "Send exactly one of these group keys with the value ENABLED".
4. POST / with `X-Amz-Target: AWSBilling.GetBillingPreferences` and body `{"features":["CREDIT_SHARING"]}`.
5. Observe both `open-sharing` and `costcategory-restricted/...` reported with value `ENABLED`, so the response names two group keys where the same doc says `GetBillingPreferences` returns "the group key that is in effect".
6. Repeat steps 2-3 with `"feature":"CREDIT_PREFERENCE_OPTIONS"` and two keys naming different credits: that request IS refused 400 ("every key in one request must reference the same creditId", src/ops/update_billing_preferences.rs:352-360), showing the per-feature key rule the two sharing features never reach.
