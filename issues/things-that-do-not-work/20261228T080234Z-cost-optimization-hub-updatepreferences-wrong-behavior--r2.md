Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Commit: a4043d756a13e30e9b35fe1d01a67444c597a20b

# UpdatePreferences judges the discount rule only against the caller's own stored mode, breaking the invariant its comment asserts

_Filed: 2026-12-28T08:02:34Z_
_Operation: UpdatePreferences | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a4043d756a13e30e9b35fe1d01a67444c597a20b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler refuses the pair "savingsEstimationMode = AfterDiscounts" + "member-account discounts not visible". Its comment states that because the rule is judged on the pair the request would LEAVE, that pair "cannot be reached in two" requests. The code under the comment does not establish that invariant: `resulting_mode` is read from the CALLING account's own `preferences` entry (or the service default), while `discounts_visible` is read from the ORGANIZATION-wide record held on the visibility owner's account (`state.rs:1244-1261` looks the value up under `discount_visibility_owner()`, not under the caller).

So when the visibility owner (the recorded management account) sets `memberAccountDiscountVisibility = None`, the rule is checked against that owner's OWN `savingsEstimationMode`. Any OTHER account that had legally stored `AfterDiscounts` while visibility was `All` is left in exactly the pair the handler claims is unreachable: `GetPreferences` for it reports `AfterDiscounts` (`get_preferences.rs:164-172`) and every recommendation reader prices under `AfterDiscounts` (`state.rs:1546-1549`), while `member_account_discounts_visible()` is false.

The follow-on effect is a mis-attributed refusal: a later `UpdatePreferences` from that account that carries only `preferredCommitment` falls into the same branch and is refused with `field_name = "memberAccountDiscountVisibility"` and the message "hiding the organization's discounts would leave the savings estimation mode in effect ..." — blaming a member the request never carried and which the same handler forbids that account from setting at all (`discount_visibility_is_the_management_accounts`, lines 278-292).

NOTE on reach: no operation of this crate writes `organization_management_account_id` (it is `None` in `Default`, `state.rs:1296`, and is only assigned by this crate's own tests), so today the branch is reachable only through the organization state those tests install. The defect is the invariant the comment asserts and the code does not hold, which is what makes the branch wrong the moment an organization is recorded.

## Evidence

The comment asserting the invariant — `src/ops/update_preferences.rs:210-216`:
```
// The discount rule is a property of the STATE, so it is judged on
// the pair this request would LEAVE, not on the members it happens
// to carry: each half is the value the request sets where it sets
// one, and the value already in effect where it does not. A request
// that leaves the discount-adjusted mode without visible discounts
// is refused whichever of the two members it carries, so the pair
// the handler refuses in one request cannot be reached in two.
```
The code under it, which reads the mode PER CALLER — `src/ops/update_preferences.rs:217-231`:
```
let discounts_visible = match input.member_account_discount_visibility.as_deref() {
    Some(requested) => requested == crate::state::DISCOUNT_VISIBILITY_ALL,
    None => store.member_account_discounts_visible(),
};
let resulting_mode = match input.savings_estimation_mode.as_deref() {
    Some(requested) => requested.to_string(),
    None => store
        .preferences
        .get(&account_id)
        .map(|stored| stored.effective_savings_estimation_mode().to_string())
        .unwrap_or_else(|| {
            crate::state::DEFAULT_SAVINGS_ESTIMATION_MODE.to_string()
        }),
};
if resulting_mode == crate::state::AFTER_DISCOUNTS && !discounts_visible {
```
The other half of the pair is NOT per caller — `src/state.rs:1244-1249` and `1259-1261`:
```
pub fn member_account_discount_visibility(&self) -> Option<&str> {
    self.preferences
        .get(self.discount_visibility_owner()?)?
        .member_account_discount_visibility
        .as_deref()
}
...
pub fn member_account_discounts_visible(&self) -> bool {
    self.member_account_discount_visibility() == Some(DISCOUNT_VISIBILITY_ALL)
}
```
The mis-attributed refusal the stale pair then produces — `src/ops/update_preferences.rs:242-249`:
```
after_discounts_needs_visible_discounts(
    DISCOUNT_VISIBILITY_MEMBER,
    "hiding the organization's discounts would leave the savings \
     estimation mode in effect reporting figures net of discounts the \
     member accounts are no longer shown",
)
```
and the sibling rule that forbids that same account from setting the member it is now blamed for — `src/ops/update_preferences.rs:204-207`:
```
if input.member_account_discount_visibility.is_some()
    && !store.owns_member_account_discount_visibility(&account_id)
{
    return Err(discount_visibility_is_the_management_accounts());
}
```
Test coverage of the surrounding rule: `tests/all/preference_gates.rs`, `tests/all/preference_state_consistency.rs`, `tests/all/organization_wide_preference_owner.rs`, `tests/all/preference_refusal_atomicity.rs` — none covers an account whose stored `AfterDiscounts` outlives the owner's withdrawal of visibility.

## Steps to Reproduce

1. Record an organization whose management account is NOT the calling account, as `tests/all/cost_optimization_hub.rs:141` does (`store.lock().organization_management_account_id = Some(OTHER_MANAGEMENT_ACCOUNT.to_string())`).
2. As the management account, call UpdatePreferences{memberAccountDiscountVisibility:"All"} — accepted, since that account owns the preference.
3. As another account of the organization, call UpdatePreferences{savingsEstimationMode:"AfterDiscounts"} — accepted, because `member_account_discounts_visible()` reads the owner's `All`.
4. As the management account, call UpdatePreferences{memberAccountDiscountVisibility:"None"} — accepted, because `resulting_mode` is read from the MANAGEMENT account's own record (BeforeDiscounts), not from the other account's.
5. Call GetPreferences as the other account: it reports `savingsEstimationMode = AfterDiscounts` while discounts are no longer visible — the pair the comment at update_preferences.rs:215-216 says cannot be reached in two requests.
6. Call UpdatePreferences{preferredCommitment:{term:"OneYear"}} as that account: it is refused with `fields[0].fieldName = "memberAccountDiscountVisibility"`, a member the request did not carry and which step 3's gate forbids that account from setting.
