Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 802a735f9ea5356795610566be8cc80e3c5cc5c4

# The two-foreign-store lock-order census claims to hold every such sweep but drives only two of them

_Filed: 2026-12-29T14:46:01Z_
_Operation: GetEC2InstanceRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `802a735f9ea5356795610566be8cc80e3c5cc5c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/inventory_lock_order.rs` is the one place this crate asserts the pass-per-lock discipline for a sweep that spans TWO other services' stores: it holds the inventory store's lock for pass one, releases it, and only then locks the metric store. Its module doc says it covers "every inventory sweep that spans TWO other services' stores", the `mod` declaration in `state.rs` says it covers "every sweep above", and the `SWEEPS` table's own doc states the purpose explicitly — "so a sweep added beside them is asserted by the same rule rather than by nothing".

The table holds exactly TWO rows: the Amazon EBS volume sweep and the Amazon Aurora/RDS database sweep. The crate has several more sweeps of exactly the asserted shape, each carrying the very lock doc the suite exists to assert:

* `analysed_instances` (src/state/ec2_inventory.rs:199) — "Two bounded passes, each under ONE store's lock": the Amazon EC2 store, then the metric store. This is the identical shape to the EBS row already in the table (same two stores, same two passes), and it is the sweep `GetEC2InstanceRecommendations`, `GetEC2RecommendationProjectedMetrics`, `GetRecommendationSummaries` and `ExportEC2InstanceRecommendations` all read their instances through.
* `analysed_functions` (src/state/lambda_inventory.rs:115) — "Three bounded passes, each under ONE store's lock": the Lambda store, the log store, the metric store.
* `analysed_auto_scaling_groups` (src/state/auto_scaling_inventory.rs:102) — three passes over the Auto Scaling store, the Amazon EC2 store and the metric store.
* `analysed_licenses` (src/state/license_inventory.rs:173) — "Two bounded passes, each under ONE store's lock" over the Amazon EC2 store and the Application Insights registry.

So the one rule the module exists to assert is asserted for two sweeps while the census above it says it is asserted for all of them: a regression that made `analysed_instances` hold the Amazon EC2 lock across its metric pass — the exact failure the EBS row catches — would be caught by nothing. This is the same census-vs-table gap that was already filed and fixed for the sibling suite `tests/all/analysis_lock_discipline.rs` (issue 20261223T184002Z, which added the missing Auto Scaling group row there); the fix left this second census untouched. Adding the missing rows changes no response and no existing assertion.

## Evidence

The census and its stated purpose — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/inventory_lock_order.rs:3-10:
```
//! The pass-per-lock discipline of every inventory sweep that spans TWO other services' stores.
//!
//! The RULE under test: a sweep that reads another service's inventory and the metric store holds
//! exactly ONE of them at a time — it snapshots the per-resource inputs under the inventory's lock,
//! releases that lock, and only then locks the metric store — so no two stores are ever held at
//! once and nothing can hold one while it waits for the other.
```

The table that is supposed to hold them all — src/state/inventory_lock_order.rs:111-128:
```
/// Every sweep of this service that reads another service's inventory and then the metric store,
/// so a sweep added beside them is asserted by the same rule rather than by nothing.
const SWEEPS: &[Sweep] = &[
    Sweep {
        case: "the Amazon EBS volumes the account owns",
        inventory: take_ec2_inventory,
        rows: volume_rows,
        answers: &[ANALYSED_VOLUMES[0].0, ANALYSED_VOLUMES[1].0],
    },
    Sweep {
        case: "the Amazon Aurora and RDS databases the account owns",
        inventory: take_rds_inventory,
        rows: database_rows,
        answers: &["db:lock-order-ledger", RECORDED_DATABASE],
    },
];
```
(two rows)

The same claim restated where the module is mounted — src/state.rs:98-101:
```
// The lock discipline every sweep above follows where it spans two other services' stores: one
// store's lock at a time, never both at once.
#[cfg(test)]
mod inventory_lock_order;
```

The omitted twin of the EBS row, carrying the very doc the suite asserts — src/state/ec2_inventory.rs:194-205:
```
/// Two bounded passes, each under ONE store's lock: WHICH instances this endpoint analyses and
/// what each runs is snapshotted from the Amazon EC2 store, then what was published for each is
/// read from the metric store. What this service itself holds for the account was copied out of
/// its store before the call ([`AnalysisInputs`]), so none of those locks is taken while this
/// service's own is held.
pub fn analysed_instances<Eng: Send + Sync + 'static>(
```
and its two passes — src/state/ec2_inventory.rs:228-232:
```
    // Pass one, under the Amazon EC2 store's lock alone: the instances of this Region and what
    // each of them runs. The lock is released before the metric store is read.
    let candidates = analysed_candidates(&inventory.lock(), region);
    // Pass two, under the metric store's lock alone: what was published for each of them.
    let observations = observations.lock();
```

The other omitted sweeps — src/state/lambda_inventory.rs:110-115:
```
/// Three bounded passes, each under ONE store's lock: the inventory is snapshotted from the
/// Lambda store, the run reports are read from the log store a group at a time, and the
/// published series from the metric store.
...
pub fn analysed_functions<Eng: Send + Sync + 'static>(
```
and src/state/license_inventory.rs:169 ("Two bounded passes, each under ONE store's lock: WHICH instances a licensed-workload").

The shipped operation that reaches the omitted sweep — src/ops/get_ec2_instance_recommendations.rs:314:
```
        let analysed = crate::state::analysed_instances(
```

Test coverage: `every_sweep_releases_the_inventory_before_it_locks_the_metric_store` (src/state/inventory_lock_order.rs:132-138) iterates `SWEEPS` and therefore drives only the volume and database sweeps; no other suite asserts the two-foreign-store pass order for `analysed_instances`, `analysed_functions`, `analysed_auto_scaling_groups` or `analysed_licenses`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/inventory_lock_order.rs and read the module doc at :3 — "every inventory sweep that spans TWO other services' stores" — and the table doc at :111-112 — "Every sweep of this service that reads another service's inventory and then the metric store, so a sweep added beside them is asserted by the same rule rather than by nothing".
2. Count the rows of `SWEEPS` at :113-128: two — the Amazon EBS volume sweep and the Amazon Aurora/RDS database sweep.
3. Grep the crate for the sweeps of the same shape: `rg 'pub fn analysed_' src/state` lists `analysed_instances` (src/state/ec2_inventory.rs:199), `analysed_functions` (src/state/lambda_inventory.rs:115), `analysed_auto_scaling_groups` (src/state/auto_scaling_inventory.rs:102), `analysed_licenses` (src/state/license_inventory.rs:173), `analysed_idle_resources` and `analysed_ecs_services` — none of them in a row of the table.
4. Read src/state/ec2_inventory.rs:194-232 and confirm it spans the same two stores in the same two passes as the EBS row that IS asserted.
5. Confirm it is reached by shipped operations: src/ops/get_ec2_instance_recommendations.rs:314, src/ops/get_ec2_recommendation_projected_metrics.rs:305, src/state/export.rs:762.
6. Run `every_sweep_releases_the_inventory_before_it_locks_the_metric_store` and observe that `analysed_instances` is never driven with the metric store held, so the rule the census claims to cover it by is asserted for it by nothing.
