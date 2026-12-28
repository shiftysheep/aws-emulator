Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Commit: b9ff771aea950db31d33d4c997ab84681314ecca

# The Compute-Optimizer-gate suite's census says it spans every OTHER operation of the service, but its table omits GetRecommendation

_Filed: 2026-12-28T03:52:51Z_
_Operation: ListEfficiencyMetrics | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b9ff771aea950db31d33d4c997ab84681314ecca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`efficiency_metrics_compute_optimizer_gate.rs` is the suite that owns the rule "the AWS Compute Optimizer opt-in belongs to the Compute-Optimizer-derived read alone" — every other suite that needs the opt-in defers to it by name (`max_results_bounds.rs:98`, `validation_exception_fields.rs:467`, `efficiency_metrics.rs:565`). Its negative half claims to span the whole rest of the service's surface, but the table under that claim carries 6 rows while this service binds 8 operations, so exactly one non-gated operation — `GetRecommendation` — is never driven against an account that has not opted into Compute Optimizer.

The claim and the table therefore disagree: a change that extended the opt-in precondition to `GetRecommendation` (the third recommendation reader, which reads the same rows through `crate::state::...::id_lookup_recommendation_view`) would leave this suite green even though the suite is the one that states no other operation is gated.

## Evidence

The census claim, `services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice/tests/all/efficiency_metrics_compute_optimizer_gate.rs:253-256`:

    /// The precondition belongs to the Compute-Optimizer-derived read alone: every
    /// other read and write of this service answers an account that has not opted
    /// into Compute Optimizer exactly as before, because none of them reports that
    /// service's analysis.

The table under it, same file, `:261-271` — six rows:

    let others: &[(&str, Value)] = &[
        ("ListEnrollmentStatuses", json!({})),
        ("UpdateEnrollmentStatus", json!({"status": "Active"})),
        ("GetPreferences", json!({})),
        ("UpdatePreferences", json!({"savingsEstimationMode": "BeforeDiscounts"})),
        ("ListRecommendations", json!({"includeAllRecommendations": true})),
        (
            "ListRecommendationSummaries",
            json!({"groupBy": "ResourceType"}),
        ),
    ];

The surface the claim spans is eight operations, so "every other" is seven: `smithy_query(query="digest")` reports `"operation_count": 8` with `GetPreferences, GetRecommendation, ListEfficiencyMetrics, ListEnrollmentStatuses, ListRecommendationSummaries, ListRecommendations, UpdateEnrollmentStatus, UpdatePreferences`. The same eight are enumerated inside the crate at `src/service/management_events.rs:331-341` (`audited!` table) and `src/service/authorization.rs:474-483`. `GetRecommendation` is in neither of the six rows.

That `GetRecommendation` really is ungated is visible in its handler — `src/ops/get_recommendation.rs:190-240` contains no call to `crate::state::opted_into_compute_optimizer`, unlike `src/ops/list_efficiency_metrics.rs:313-321`:

    if !crate::state::opted_into_compute_optimizer(
        &*self.engine,
        crate::state::caller_account_id(),
    ) {

Test coverage: `the_other_operations_of_the_service_are_not_gated_on_the_opt_in` (`:257-285`) is the only test asserting the negative half of the rule; `GetRecommendation` appears in no case of this file (grep for `GetRecommendation` in `tests/all/efficiency_metrics_compute_optimizer_gate.rs` returns nothing).

## Steps to Reproduce

1. Read `tests/all/efficiency_metrics_compute_optimizer_gate.rs:253-256` — the docstring claims the case table spans "every other read and write of this service".
2. Count the rows of the `others` table at `:261-271` — six.
3. Run `smithy_query(query="digest")` (or read `src/service/management_events.rs:331-341`) — the service binds eight operations, so "every other" is seven.
4. Diff the two lists: `GetRecommendation` is the operation the table omits.
5. Confirm it is a genuinely ungated read: `src/ops/get_recommendation.rs:190-240` never calls `crate::state::opted_into_compute_optimizer`, so the row the table is missing would pass today and is exactly the row that would catch a regression.
