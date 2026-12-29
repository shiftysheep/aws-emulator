Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: e1dbcba2db4fad62eb2765a28325eb6e7b555698

# Ingestion submission re-locks the store to insert without re-resolving the library it checked before the await, so a job can outlive its library

_Filed: 2026-12-29T00:16:06Z_
_Operation: InvokeDataAutomationLibraryIngestionJob | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e1dbcba2db4fad62eb2765a28325eb6e7b555698`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler resolves the submission's `libraryArn` under one store guard, then DELIBERATELY releases that guard across the two `.await` points that read Amazon S3 (location admission and payload resolution), then takes a SECOND guard and inserts the job. The second critical section never re-settles the library deletions nor re-checks that the library is still held, so a library whose removal falls due while the submission is resolving its S3 locations is removed by any other call (every library-resolving path calls `settle_library_deletions`/`live_library`) and this handler then inserts an ingestion job keyed to a library the store no longer holds.

The resulting record is unreachable and permanent: `GetDataAutomationLibraryIngestionJob` and `ListDataAutomationLibraryIngestionJobs` both refuse with the library 404 before they look at the job, nothing ever removes it (the only remover, `remove_library`, already ran for that ARN), it keeps occupying one slot of `INGESTION_JOB_QUOTA` for the life of the process, and the tagging surface still resolves it — `resource_tags_mut` falls through to `ingestion_jobs`, so `TagResource`/`ListTagsForResource` answer 200 for a job every other operation reports as not existing.

The crate's sibling submission handler does exactly the re-check this one omits: `InvokeBlueprintOptimizationAsync` re-asserts its pre-condition in the critical section that inserts, for the stated reason that the resolution above released the first one.

## Evidence

Pre-condition checked under the FIRST guard only — services/service-com-amazonaws-bedrockdataautomation-amazonbedrockkeystonebuildtimeservice/src/ops/invoke_data_automation_library_ingestion_job.rs:205-224:
```
        // Scoped, so the store lock is released before the object store is asked about the
        // submission's Amazon S3 locations below: no lock of this service's state is held
        // across that in-process call.
        {
            let mut store = state.lock();
            // A library whose delete has settled resolves to nothing, which is the refusal
            // below (`crate::state::library_deletion`).
            store.settle_library_deletions(::std::time::SystemTime::now());
            if !store.libraries.contains_key(&input.library_arn) {
```
…and the INSERT taken under a second guard with no library re-check — same file:341 `let mut store = state.lock();` … :407 `store.ingestion_jobs.insert(job_arn.clone(), record);`

The sibling that DOES re-assert under the inserting lock — src/ops/invoke_blueprint_optimization_async.rs:313-316:
```
        // The quota is asserted again in the critical section that INSERTS, because the
        // resolution above released the first one: the store is bounded by this check, so
        // the check that matters is the one holding the lock the insert holds.
```

The invariant broken — src/state/library_deletion.rs:142-146 (`remove_library` doc):
```
    /// Forget one library entirely: the record, its `libraryName` reservation, the create
    /// tokens that resolve to it, and the ingestion jobs that were submitted against it
    /// (with their own submission tokens) — a job is a resource OF the library, so a
    /// released library releases them with it, and nothing in the store outlives what it
    /// points at.
```
…and src/state/tagging.rs:168-171:
```
    /// Every removal the clock has made due by
    /// `now` is materialised first, so a resource that resolves to nothing for the
    /// operations addressed at it resolves to nothing here too — including a library's
    /// ingestion jobs, which its removal releases with it.
```

The reads that then refuse the orphan: src/ops/get_data_automation_library_ingestion_job.rs:181-190 and src/ops/list_data_automation_library_ingestion_jobs.rs:189-198 (`if !store.libraries.contains_key(&input.library_arn) { … ResourceNotFoundException }`).

Test coverage: tests/all/data_automation_library_deletion.rs::a_released_library_releases_the_jobs_submitted_against_it covers the sequential case (submit, then delete, then poll); no test exercises a submission in flight across the instant the removal falls due, which is the window this leaves open.

## Steps to Reproduce

1. Create a library (`CreateDataAutomationLibrary`) and note its `libraryArn`.
2. Call `DeleteDataAutomationLibrary` on it; the delete is accepted and the removal falls due `LIBRARY_DELETION_SPAN` (3 s) later (src/state/library_deletion.rs:55).
3. Concurrently start `InvokeDataAutomationLibraryIngestionJob` against that same `libraryArn`; its first guard still finds the library (status DELETING) and it then releases the lock to resolve its S3 locations and payload over the in-process S3 hop (lines 282-339).
4. While that resolution is in flight, let the 3 s elapse and have any other call touch the store (e.g. `ListDataAutomationLibraries`, which calls `settle_library_deletions`), so the library record and its jobs are removed.
5. The submission re-locks at line 341 and inserts the job at line 407 without re-checking the library: it answers 201 with a `jobArn`.
6. `GetDataAutomationLibraryIngestionJob` and `ListDataAutomationLibraryIngestionJobs` for that pair answer 404 (library not found) forever, while `ListTagsForResource` on the orphan `jobArn` answers 200 and the record keeps consuming one slot of `INGESTION_JOB_QUOTA`.
