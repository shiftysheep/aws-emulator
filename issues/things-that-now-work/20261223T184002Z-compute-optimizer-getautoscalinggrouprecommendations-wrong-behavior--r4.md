Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: bf427cd97e994c9b8780ef636bb71dd1b5625487

# The lock-discipline census claims to hold "every inventory sweep of this service" but omits the Auto Scaling group sweep

_Filed: 2026-12-23T18:40:02Z_
_Operation: GetAutoScalingGroupRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bf427cd97e994c9b8780ef636bb71dd1b5625487`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/analysis_lock_discipline.rs` is the one place this crate asserts the lock rule it states for every analysis that spans another service's store ("a read that needs another service's store copies what it needs out of THIS service's store under this service's lock alone and releases that lock before it locks the other store"). It drives that rule over a table, `SWEEPS`, whose own doc comment declares it holds EVERY inventory sweep of this service, with the stated purpose that "a sweep added beside them is asserted by the same rule rather than by nothing".

The table holds seven rows: the EC2 instance, EBS volume, license, Lambda function, idle, Aurora/RDS database and Amazon ECS service sweeps. The crate has an eighth sweep of exactly the same shape — `crate::state::analysed_auto_scaling_groups`, with the identical `(engine, &AnalysisInputs, region, account_id, now)` signature and the identical lock doc ("Three bounded passes, each under ONE store's lock ... so none of those locks is taken while this service's own is held") — and it is absent from the table. It is the sweep `GetAutoScalingGroupRecommendations` (src/ops/get_auto_scaling_group_recommendations.rs:384), `GetRecommendationSummaries` (src/ops/get_recommendation_summaries.rs:407) and `ExportAutoScalingGroupRecommendations` (src/state/export.rs:810) all read their groups through — the test harness itself calls it "the ONE sweep every Auto Scaling group surface of this service reads".

So the one sweep that locks THREE foreign stores in sequence (Auto Scaling, then Amazon EC2, then CloudWatch) is the one sweep the lock-discipline suite never drives: the census says it is covered, the table says it is not. The fixture already seeds the groups the row would need (`register_analysed_auto_scaling_groups` is called from the shared `emulator_with_engine` fixture at tests/all/harness.rs:86), so the omission is a gap in the census rather than a missing fixture.

## Evidence

The census and its stated purpose — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/tests/all/analysis_lock_discipline.rs:150-188:
```
/// Every inventory sweep of this service, so a sweep added beside them is asserted by the same
/// rule rather than by nothing.
const SWEEPS: &[Sweep] = &[
    Sweep { case: "the Amazon EC2 instances the account runs", rows: instance_rows, seeded: true },
    Sweep { case: "the Amazon EBS volumes the account owns", rows: volume_rows, seeded: true },
    Sweep { case: "the commercial software licenses the account runs", rows: license_rows, seeded: true },
    Sweep { case: "the Lambda function versions the account holds", rows: function_rows, seeded: true },
    Sweep { case: "the resources the analysis finds idle", rows: idle_rows, seeded: true },
    Sweep { case: "the Amazon Aurora and RDS databases the account owns", rows: database_rows, seeded: false },
    Sweep { case: "the Amazon ECS services the account runs", rows: ecs_service_rows, seeded: false },
];
```
(seven rows; no Auto Scaling group row)

The rule the suite exists to assert — tests/all/analysis_lock_discipline.rs:3-10:
```
//! The lock discipline every read of this service that spans another service's store follows.
//!
//! The RULE under test: a read that needs another service's store copies what it needs out of
//! THIS service's store under this service's lock alone and releases that lock before it locks
//! the other store, so no two stores are ever held at once.
```

The omitted sweep, with the very doc the suite asserts — src/state/auto_scaling_inventory.rs:96-108:
```
/// Three bounded passes, each under ONE store's lock: WHICH groups this endpoint analyses and
/// what each is configured to run is snapshotted from the Auto Scaling store, what Amazon EC2
/// holds about the instances they run is read from the Amazon EC2 store, and what was published
/// for those instances is read from the metric store. What this service itself holds for the
/// account was copied out of its store before the call ([`AnalysisInputs`]), so none of those
/// locks is taken while this service's own is held.
pub fn analysed_auto_scaling_groups<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &AnalysisInputs,
    region: &str,
    account_id: &str,
    now: f64,
) -> Vec<AnalyzedAutoScalingGroup> {
```

The crate's own statement that this IS a sweep every surface reads through — tests/all/harness.rs:3081-3098:
```
/// The Auto Scaling group analysis the running emulator holds for [`REGION`]: the ONE sweep
/// every Auto Scaling group surface of this service reads
/// (`state::analysed_auto_scaling_groups`), over the account's own Auto Scaling inventory, the
/// Amazon EC2 catalog and the utilization published for the instances its groups run.
...
    co_state::analysed_auto_scaling_groups(
```

The operation that reaches it — src/ops/get_auto_scaling_group_recommendations.rs:384-390:
```
        let analyses = crate::state::analysed_auto_scaling_groups(
            &*self.engine,
            &analysis_inputs,
            &region,
            &account_id,
            crate::state::now_secs(),
        );
```

The fixture that already seeds the rows such a table row would need — tests/all/harness.rs:86:
```
    register_analysed_auto_scaling_groups(&engine);
```

Test coverage: `no_inventory_sweep_locks_this_services_store` (tests/all/analysis_lock_discipline.rs:190-227) iterates `SWEEPS` and therefore never drives `analysed_auto_scaling_groups`; no other suite asserts anything about that sweep's locking. Adding the missing row changes no response and no existing assertion.

## Steps to Reproduce

1. Open services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/tests/all/analysis_lock_discipline.rs and read the doc at :150-151 — "Every inventory sweep of this service, so a sweep added beside them is asserted by the same rule rather than by nothing".
2. Count the rows of `SWEEPS` at :152-188: seven — EC2 instances, EBS volumes, licenses, Lambda functions, idle resources, Aurora/RDS databases, Amazon ECS services.
3. Grep the crate for `pub fn analysed_` sweeps taking `(engine, &AnalysisInputs, region, account_id, now)`: src/state/auto_scaling_inventory.rs:102 `analysed_auto_scaling_groups` is an eighth, and is in no row of the table.
4. Confirm it is reached by shipped operations: src/ops/get_auto_scaling_group_recommendations.rs:384, src/ops/get_recommendation_summaries.rs:407 and src/state/export.rs:810 all call it.
5. Confirm the harness already treats it as a sweep and seeds its fixture: tests/all/harness.rs:3081-3098 and :86.
6. Run `no_inventory_sweep_locks_this_services_store` and observe that the Auto Scaling group sweep is never driven while this service's store lock is held, so the rule the census claims to cover it by is asserted for it by nothing.
