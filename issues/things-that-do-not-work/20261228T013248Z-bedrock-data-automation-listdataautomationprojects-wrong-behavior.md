Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: 34a4f6e01248a4e41efb39b7c598763ebddd15ca

# ListDataAutomationProjects' own comment says it materialises the due library removals first, but it only settles them when the request carries a libraryFilter

_Filed: 2026-12-28T01:32:48Z_
_Operation: ListDataAutomationProjects | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `34a4f6e01248a4e41efb39b7c598763ebddd15ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::library_deletion` makes library removal clock-owed and lazily materialised: `settle_library_deletions` is "owed at that same instant whether or not anybody called, which is why even a REPORTING operation of this service runs it before it resolves a `libraryArn`". Every sibling reporting path in this crate does exactly that as the first statement after taking the store guard.

`ListDataAutomationProjects` carries the same claim in a comment directly above its `state.lock()` — "having first materialised the library removals the clock has already made due — that write is owed at the same instant whether or not anybody called" — but the handler never calls `settle_library_deletions`. The settlement happens only as a side effect of `store.live_library(...)`, which is reached solely inside `if let Some(filter) = library_filter`. A call that carries no `libraryFilter` (the common case, and the only case for a plain listing) takes the store guard mutably and settles nothing, so the comment describes a step the code under it does not take.

## Evidence

The claim and the code under it — `src/ops/list_data_automation_projects.rs:209-215`:

  "// A read: it projects what is already stored, having first materialised the"
  "// library removals the clock has already made due — that write is owed at the"
  "// same instant whether or not anybody called (`crate::state::library_deletion`)."
  "let mut store = state.lock();"
  "// ONE clock read for the whole call, so every reference this listing resolves is"
  "// resolved as of one instant."
  "let now = ::std::time::SystemTime::now();"

The only settling call in the handler is reached behind the filter — `src/ops/list_data_automation_projects.rs:253-255`:

  "let library_filter = input.library_filter.as_ref();"
  "if let Some(filter) = library_filter {"
  "    if store.live_library(&filter.library_arn, now).is_none() {"

What the siblings do instead — `src/ops/list_data_automation_libraries.rs:159-164`:

  "// A read: it projects what is already stored, having first materialised the library"
  "// removals the clock has already made due …"
  "let mut store = state.lock();"
  "store.settle_library_deletions(::std::time::SystemTime::now());"

`src/ops/list_data_automation_library_ingestion_jobs.rs:177-181`:

  "let mut store = state.lock();"
  "let now = ::std::time::SystemTime::now();"
  "store.settle_library_deletions(now);"

`src/ops/list_data_automation_library_entities.rs:185-189` and `src/ops/get_data_automation_library_entity.rs:180-182` carry the same two lines, and `src/ops/invoke_data_automation_library_ingestion_job.rs:209-212` settles inside its scoped guard.

The rule the comment cites — `src/state/library_deletion.rs:125-130`:

  "/// Materialise every library removal the clock has already made due at `now`."
  "/// The write is owed at that same instant whether or not anybody called, which is why"
  "/// even a REPORTING operation of this service runs it before it resolves a `libraryArn`:"
  "/// it moves nothing the clock has not already moved."

Test coverage: `tests/all/data_automation_library_deletion.rs` and `tests/all/library_arn_region_admission.rs` drive the deletion lifecycle, but no case asserts that an unfiltered `ListDataAutomationProjects` settles a due removal.

## Steps to Reproduce

1. Open `src/ops/list_data_automation_projects.rs` and read the comment at lines 209-211 asserting that the due library removals are materialised first.
2. Search the same `handle` body for `settle_library_deletions`: there is no call; the only settling happens via `store.live_library(...)` at line 255, inside the `if let Some(filter) = library_filter` arm.
3. Compare with `src/ops/list_data_automation_libraries.rs:163-164`, `src/ops/list_data_automation_library_ingestion_jobs.rs:177-181`, `src/ops/list_data_automation_library_entities.rs:185-189` and `src/ops/get_data_automation_library_entity.rs:180-182`, each of which calls `store.settle_library_deletions(now)` unconditionally right after taking the guard.
4. Issue `POST /data-automation-projects/` with no `libraryFilter` after a library's deletion span has elapsed: the handler asserts it settled the removal and settles nothing.
