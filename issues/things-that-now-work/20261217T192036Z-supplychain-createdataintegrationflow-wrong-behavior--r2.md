Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 3fc16546bb1dfd03785222d4b13124fe8172652b

# The S3 follower's "one run per object" dedupe reads the same run table the run cap evicts from, so ingestion never converges and re-creates runs for objects it already read, forever

_Filed: 2026-12-17T19:20:36Z_
_Operation: CreateDataIntegrationFlow | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3fc16546bb1dfd03785222d4b13124fe8172652b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The S3 ingestion this crate starts from a flow write claims an invariant: each object under a source's prefix is read ONCE, because "an object the flow has a run over is data the flow has already read, which is what makes a second listing of an unchanged source begin nothing". That dedupe is implemented by asking the stored run table (`flow_has_run_over`, which scans `flow_executions`).

The SAME table is the one `begin_flow_run` EVICTS from: once the instance holds `MAX_FLOW_EXECUTIONS_PER_INSTANCE` runs, every new run first drops the instance's oldest run. The dedupe predicate therefore loses its own evidence: an object whose run was evicted is, on the next listing round, an object "the flow has no run over", so the follower begins a run for it again — which evicts another run, which will be re-begun on a later round, and so on without end.

Two consequences, both observable:

1. The run population never converges. `ListDataIntegrationFlowExecutions` / `GetDataIntegrationFlowExecution` report a different set of `executionId`s every few hundred milliseconds for a flow whose objects were read long ago, and the same object accumulates an unbounded succession of distinct runs over time — the opposite of the invariant the module states and of what the small-scale test pins ("each object is read once, so two objects are two runs").
2. The following never goes quiet. `follow` resets its pause to `SOURCE_POLL_PAUSE` (200 ms) on every round that began a run, and a churning round always begins runs, so the task lists S3 and rewrites the run table every 200 ms for the life of the process instead of backing off to `IDLE_POLL_PAUSE`.

Reachability is inside the modelled bounds and needs no call past a refusal: `DataIntegrationFlowSourceList` is `@length(min: 1, max: 40)` and one source listing yields up to `MAX_OBJECTS_PER_ROUND` = 100 keys, so a single flow can be following up to 4000 distinct objects, against a stored-run population of 500. Six S3 sources with 100 objects each already exceed it. (The cap and its eviction are deliberate and documented; the defect is that the de-duplication question is asked of evictable state, so the two mechanisms fight each other.)

## Evidence

The invariant the ingestion module states, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state/flow_s3_ingestion.rs:122-129:
```
    /// Begin one run of flow `flow_name` of `instance_id` over each of the objects `keys` of
    /// `bucket` the flow has not already read, at `now`, and report how many began.
    ///
    /// Each object is one change at the source, so each gets its own run — and an object the
    /// flow has a run over is data the flow has already read, which is what makes a second
    /// listing of an unchanged source begin nothing
    /// ([`ServiceState::begin_flow_run`] puts that question of
    /// [`super::FlowSourceChange::DataAlreadyHeld`]).
```
and the same invariant in state.rs:1510-1513 (`FlowSourceChange::DataAlreadyHeld`):
```
    /// Every later look at the same definition offers it again — a re-stated definition, a
    /// further listing of an unchanged source — so it is owed ONE run per source: a flow that
    /// has a run over that very data has already read it.
```

The dedupe asks the run table, src/state.rs:2604-2608:
```
        if change == FlowSourceChange::DataAlreadyHeld
            && self.flow_has_run_over(instance_id, flow_name, &source_info)
        {
            return false;
        }
```
(`flow_has_run_over`, state.rs:2499-2513, answers by scanning `self.flow_executions_from(instance_id, flow_name, "")`.)

The very next statement DELETES entries out of that table, src/state.rs:2609-2618:
```
        // The store keeps every run for the life of its flow, so the one site that adds one
        // holds the instance to its cap: a run begun at the cap makes room by dropping the
        // instance's oldest, which is what keeps the stored population bounded however many
        // source changes a flow sees over its life.
        while self.instance_flow_execution_count(instance_id) >= MAX_FLOW_EXECUTIONS_PER_INSTANCE {
            let Some(oldest) = self.oldest_instance_flow_run(instance_id) else {
                break;
            };
            self.flow_executions.remove(&oldest);
        }
```
with `pub const MAX_FLOW_EXECUTIONS_PER_INSTANCE: usize = 500;` (state.rs:1370).

Every round re-offers every key the listing answered, src/state/flow_s3_ingestion.rs:292-325:
```
        for source in &sources {
            let listing = list_source_keys(...).await;
            let SourceListing::Keys(keys) = listing else { continue; };
            if keys.is_empty() { continue; }
            began += state.lock().begin_flow_s3_runs(
                instance_id, flow_name, &source.bucket_name, &keys, SystemTime::now(),
            );
        }
        pause = if began > 0 { SOURCE_POLL_PAUSE } else { (pause * 2).min(IDLE_POLL_PAUSE) };
```
and `begin_flow_s3_runs` offers each key as `FlowSourceChange::DataAlreadyHeld` (flow_s3_ingestion.rs:149-160), i.e. through exactly the evictable dedupe above.

How many objects one round can offer: services/common/src/ingestion_source.rs:38 `pub const MAX_OBJECTS_PER_ROUND: i32 = 100;` (used as `.max_keys(MAX_OBJECTS_PER_ROUND)`, ingestion_source.rs:125) per source, and the model allows 40 sources per flow (`smithy_query(query="shape", shape="DataIntegrationFlowSource...")`: `sources` is `DataIntegrationFlowSourceList`, `@length(min: 1, max: 40)`), so one flow can follow up to 4000 objects against a 500-run store.

Test coverage: the eviction is pinned alone, tests/all/flow_executions.rs:1860-1865 ("RULE: ... a run begun while the instance is at the cap makes room by dropping the instance's OLDEST run") and the read-once invariant is pinned alone at two objects, tests/all/flow_s3_source_ingestion.rs:498 ("case {case:?}: each object is read once, so two objects are two runs, got {runs:?}"). No test exercises the two together — an S3-sourced flow whose instance has reached the run cap — so nothing pins what happens when the dedupe's evidence has been evicted.

## Steps to Reproduce

1. POST /api/instance, poll GET /api/instance/{instanceId} until `state` is `Active`.
2. Create an S3 bucket in the emulator and put 100 objects under each of six prefixes (`raw/a/…` … `raw/f/…`), i.e. 600 distinct objects.
3. PUT /api/data-integration/instance/{instanceId}/data-integration-flows/churn with six S3 sources, one per prefix (`sourceType: S3`, `s3Source: {bucketName, prefix}`), a SQL transformation and any target — 200.
4. Wait a few seconds, then GET /api-data/data-integration/instance/{instanceId}/data-integration-flows/churn/executions?maxResults=20 repeatedly: the instance's stored run population is pinned at MAX_FLOW_EXECUTIONS_PER_INSTANCE (500) while 600 objects are being offered each round, so every poll answers a different set of `executionId`s and runs for objects already read keep reappearing under new ids.
5. Observe that the state never settles: the follower keeps listing every 200 ms (its pause never grows towards IDLE_POLL_PAUSE because every round begins runs), and GET of an `executionId` read in an earlier page answers 404 once that run has been evicted again — although the flow's definition and the bucket's contents have not changed since step 3.
