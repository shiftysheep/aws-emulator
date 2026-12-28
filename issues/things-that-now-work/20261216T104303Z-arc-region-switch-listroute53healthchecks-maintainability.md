Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 347315bcb0670cb35087360863d15af1c3e372b5

# The "descend into the steps a Parallel block nests" walk is written twice in state.rs, with its rationale copied verbatim

_Filed: 2026-12-16T10:43:03Z_
_Operation: ListRoute53HealthChecks | Class: maintainability_

> _Note: this issue was identified against the code base at commit `347315bcb0670cb35087360863d15af1c3e372b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` implements the same walk twice: `flattened_steps` (state.rs:1032-1044) produces every step of a workflow, descending into `parallelConfig`, and `collect_route53_health_checks` (state.rs:1058-1092) open-codes the identical descent with its own `pending` stack before matching on the block type. The duplicated rationale sentence is copied word for word into both doc comments.

The two copies can drift: a change to how a nested block is reached (a new nesting block type, a depth bound, a different ordering) has to be made in both places or the plan evaluation (`GetPlanEvaluationStatus`) and the health-check projection (`ListRoute53HealthChecks` / `ListRoute53HealthChecksInRegion`) will disagree about which steps belong to a workflow — the exact disagreement the crate already has an open issue about on the execution path.

`collect_route53_health_checks` can be written as a filter over `flattened_steps(steps)`: it collects into a `BTreeSet<(String, String, String)>` (state.rs:719, :727), so neither the order nor the content of what it produces depends on the walk order, and `StoredPlan::route53_health_checks` already re-sorts through that set. Every response and every existing test stays unchanged.

## Evidence

Copy 1 — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:1026-1044:
```
/// Every step `steps` holds, in document order, descending into the steps a `Parallel`
/// block nests — each nested step is a step of the workflow and is evaluated as one.
///
/// The walk keeps its own stack rather than recursing: how deeply `parallelConfig` nests
/// is chosen by whoever created the plan, so recursion would let one request grow the
/// call stack.
fn flattened_steps(steps: &[Step]) -> Vec<&Step> {
    let mut flattened = Vec::new();
    let mut pending: Vec<&Step> = steps.iter().rev().collect();
    while let Some(step) = pending.pop() {
        flattened.push(step);
        if let ExecutionBlockConfiguration::parallelConfig(nested) =
            &step.execution_block_configuration
        {
            pending.extend(nested.steps.iter().rev());
        }
    }
    flattened
}
```

Copy 2 — src/state.rs:1055-1068, the same rule and the same rationale sentence:
```
/// The walk keeps its own stack rather than recursing: how deeply `parallelConfig`
/// nests is chosen by whoever created the plan, so recursion would let one request
/// grow the call stack.
fn collect_route53_health_checks(
    steps: &[Step],
    plan_regions: &[String],
    found: &mut BTreeSet<(String, String, String)>,
) {
    let mut pending: Vec<&Step> = steps.iter().collect();
    while let Some(step) = pending.pop() {
        match &step.execution_block_configuration {
            ExecutionBlockConfiguration::parallelConfig(nested) => {
                pending.extend(nested.steps.iter());
            }
```

Why the order of the walk is immaterial to copy 2's output — src/state.rs:718-728 (`StoredPlan::route53_health_checks`):
```
    pub fn route53_health_checks(&self) -> Vec<Route53HealthCheck> {
        let mut found: BTreeSet<(String, String, String)> = BTreeSet::new();
        for workflow in &self.plan.workflows {
            collect_route53_health_checks(
                workflow.steps.as_deref().unwrap_or_default(),
                &self.plan.regions,
                &mut found,
            );
        }
        found
            .into_iter()
```

The single caller of copy 1 — src/state.rs:798 (`evaluation_warnings`):
```
            for step in flattened_steps(workflow.steps.as_deref().unwrap_or_default()) {
```

Tests that cover both copies and must stay green and unchanged:
- `tests/all/route53_health_checks.rs:263` `health_checks_are_the_triples_the_plan_configures`, whose table includes the case "a block nested inside a Parallel block" (route53_health_checks.rs:334-347) and the `parallel_step` helper (route53_health_checks.rs:143-150);
- `tests/all/route53_health_checks.rs:442`, `:539`, `:689`, `:855` (filters, pagination, the InRegion read, and deletion);
- `tests/all/plan_evaluation_status.rs:528` `evaluation_reports_the_warnings_the_stored_configuration_raises`, whose table includes "a parallel block whose nested steps are evaluated as steps" (plan_evaluation_status.rs:465-487).

## Steps to Reproduce

1. Open services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs and read `flattened_steps` at lines 1026-1044.
2. Read `collect_route53_health_checks` at lines 1046-1092 — the `pending` stack and the `parallelConfig` descent are the same rule, and the doc paragraph "The walk keeps its own stack rather than recursing…" is a verbatim copy.
3. Note that copy 2's results go into a `BTreeSet` (state.rs:719) that is re-ordered at state.rs:727, so expressing it as a filter over `flattened_steps(steps)` changes no response.
4. Run the suites that cover both copies — `tests/all/route53_health_checks.rs` and `tests/all/plan_evaluation_status.rs` — and confirm they pass before and after the fold, unchanged.
