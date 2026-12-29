Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 7e7da31a0ee218f13aecb4e4886048a1a065ebff

# Both shared pagination helpers enumerate the operations that read them and both omit this one — `page_size` names four of nine callers, the token wording names eight of nine

_Filed: 2026-12-28T09:37:30Z_
_Operation: ListServiceQuotaWarnings | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7e7da31a0ee218f13aecb4e4886048a1a065ebff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The two helpers that hold this service's pagination rules each state, in their own doc, which operations read them, and each census is wrong about `ListServiceQuotaWarnings`.

`page_size` says the rule belongs to `ListPlans`, `GetPlanExecution`, `ListPlanExecutionEvents` and `ListPlanExecutions`, "One helper so the rule is written once" — nine handlers call it, the five unnamed ones being `ListPlansInRegion`, `GetPlanEvaluationStatus`, `ListServiceQuotaWarnings`, `ListRoute53HealthChecks` and `ListRoute53HealthChecksInRegion`.

`undecodable_next_token_message` says it is written once "for every operation that pages" and then enumerates eight of them; `ListServiceQuotaWarnings` pages, calls that helper, and is not in the list — while the crate's own suite for this rule asserts it over nine operations including this one.

These censuses are the crate's only statement of which operations the two pagination rules govern, so both understate what a change to either helper affects.

## Evidence

`page_size`'s census — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:738-743:
```
/// The page size a paginated operation of this service serves.
///
/// `ListPlans`, `GetPlanExecution`, `ListPlanExecutionEvents` and `ListPlanExecutions`
/// all constrain `maxResults` to `@range(1..100)`; an absent one asks for as many as
/// that range allows. One helper so the rule is written once.
pub fn page_size(requested: Option<i32>) -> usize {
```
Callers it does not name: src/ops/list_service_quota_warnings.rs:193 `let page_size = crate::state::page_size(input.max_results);`, src/ops/list_plans_in_region.rs:169, src/ops/get_plan_evaluation_status.rs:213, src/ops/list_route53_health_checks.rs:186, src/ops/list_route53_health_checks_in_region.rs:298.

The token wording's census — src/state.rs:760-765:
```
/// One function so the wording is written once, for every operation that pages:
/// `ListPlans`, `ListPlansInRegion`, `ListPlanExecutions`, `ListPlanExecutionEvents`,
/// `GetPlanExecution`, `GetPlanEvaluationStatus`, `ListRoute53HealthChecks` and
/// `ListRoute53HealthChecksInRegion`. Each keeps the error shape its own model binds —
/// the message is the service's, the code is the operation's.
pub fn undecodable_next_token_message(next_token: &str) -> String {
```
The omitted caller: src/ops/list_service_quota_warnings.rs:237-242 refuses an unissued token with exactly that wording:
```
if !crate::state::next_token_resumes_inside(offset, total) {
    return Err(crate::scaffolded::Scaffolded::validation(
        crate::state::undecodable_next_token_message(
```

The crate's own suite contradicts the census: tests/all/pagination_token_refusal.rs:3 "How every paginated operation of this service refuses a `nextToken` it did not issue", whose table at :275-321 has NINE rows and includes `("ListServiceQuotaWarnings", json!({}), "ValidationException")` at :307-309.

## Steps to Reproduce

1. Read src/state.rs:738-743 and note the four operations `page_size`'s doc names.
2. grep -rn 'state::page_size' services/service-com-amazonaws-arcregionswitch-arcregionswitch/src — nine handlers call it, including list_service_quota_warnings.rs:193.
3. Read src/state.rs:760-765 and note the eight operations the token wording's doc names.
4. grep -rn 'undecodable_next_token_message' src/ops — nine handlers render it, the ninth being list_service_quota_warnings.rs:239.
5. Compare with tests/all/pagination_token_refusal.rs:275-321, whose table of 'every paginated operation' lists nine, ListServiceQuotaWarnings among them.
