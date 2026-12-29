Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 0a4180db8fd7aaa1d281ead621222d64d0da8d2e

# A performance-monitor query record stores the request's filterParameters verbatim, though MAX_QUERIES' census justifies the store bound on a query record being "fixed size"

_Filed: 2026-12-29T05:10:33Z_
_Operation: StartQueryPerformanceMonitor | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0a4180db8fd7aaa1d281ead621222d64d0da8d2e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MAX_QUERIES` is the only thing bounding this crate's query half, and its doc states WHY that one number is enough: a query record is fixed size. That is true of the three top-contributors planes (their `QueryTerms::TopContributors` holds two enum-validated members) but false of the performance-monitor plane: `StartQueryPerformanceMonitor` stores the request's `filterParameters` list VERBATIM into `QueryTerms::Paths.filters`, and the crate's own `query_handles.rs` states that `FilterParameter` bounds neither its `field` nor its `values`. So a performance-monitor query record grows with the request that started it, and up to `MAX_QUERIES` (200) such records are retained until their owning performance monitor is deleted.

This is the exact condition the crate already guards against for the other caller-chosen free text it stores: `MAX_MONITOR_RESOURCES` exists because "an entry's `identifier` is caller-chosen free text: without a ceiling here a caller repeating `UpdateMonitor` with fresh identifiers grows one record — and the work every later call does over it — without limit". The filters a start stores get no such ceiling, and nothing anywhere in the crate bounds them, so the reason `MAX_QUERIES` gives for being a sufficient bound ("the store's query half is bounded by this number alone") does not hold for the plane that `start_query` serves alongside the other three.

The handle this plane mints is already protected from the same growth — `handle_state` deliberately digests the filters so the handle is "a value of one length class whatever it was started with" — which is the crate acknowledging, in the one place it mattered for a response, that the filter text is unbounded; the STORED copy of that same text is left as it came in.

## Evidence

The census that claims the bound is sufficient, in `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:135-146`:

```
 135: /// The most queries this emulator holds at once — every query family of this service
 ...
 140: /// four `StartQuery*` operations declare, rather than letting an unauthenticated
 141: /// caller grow this process's memory one query record at a time. A query record is
 142: /// fixed size (the window, the terms it was started with and its status), so the
 143: /// store's query half is bounded by this number alone.
 ...
 146: pub const MAX_QUERIES: usize = 200;
```

The same crate, stating that the very member "the terms it was started with" holds is unbounded — `src/state/query_handles.rs:60-65`:

```
  60: /// The filters are carried as a fixed-width digest of them ([`filters_digest`]) for
  61: /// the reason this store's other digests are fixed width: `FilterParameter` bounds
  62: /// neither its `field` nor its `values`
  63: /// (`smithy_query(query="shape",shape="FilterParameter")`), so a handle built over
  64: /// the filter text itself would grow with the request, while a handle is a value of
  65: /// one length class whatever it was started with.
```

The record member that holds that text uncompressed — `src/state.rs:615-623`:

```
 615:     /// A performance-monitor query: the `queryType` whose schema its results are
 616:     /// reported under, and the `filterParameters` the request carried.
 617:     Paths {
 ...
 620:         /// `filterParameters`, in request order and empty when the request carried
 621:         /// none.
 622:         filters: Vec<FilterParameter>,
 623:     },
```

The handler that writes it — `src/ops/start_query_performance_monitor.rs:238-249`:

```
 238:         let query_id = state.start_query(
 239:             crate::state::QueryKind::PerformanceMonitor,
 240:             &input.monitor_name,
 241:             crate::state::performance_query_terms(
 242:                 &input.query_type,
 243:                 input.filter_parameters.unwrap_or_default(),
 244:             ),
```

and `src/state/performance_monitors.rs:327-332`, which stores the list as handed in:

```
 327: pub fn performance_query_terms(query_type: &str, filters: Vec<FilterParameter>) -> QueryTerms {
 328:     QueryTerms::Paths {
 329:         query_type: query_type.to_string(),
 330:         filters,
 331:     }
 332: }
```

The model confirms the members are unbounded strings — `smithy_query(query="shape",shape="FilterParameter")`: `"field": {"target": "String", "required": true}` (no `length`), `"values": {"target": "FilterValues", "length": {"min": 1, "max": 10}}` (ten elements, each an unbounded string), and `StartQueryPerformanceMonitor`'s `filterParameters` is `len 0..10`.

The crate's own rule for the other caller-chosen free text it stores — `src/state.rs:185-199`:

```
 189: /// Neither `MonitorLocalResources` nor `MonitorRemoteResources` carries a
 190: /// `@length`, so nothing before a handler caps how long these lists grow, and an
 191: /// entry's `identifier` is caller-chosen free text: without a ceiling here a
 192: /// caller repeating `UpdateMonitor` with fresh identifiers grows one record — and
 193: /// the work every later call does over it — without limit.
 ...
 199: pub const MAX_MONITOR_RESOURCES: usize = 100;
```

Test coverage: `tests/all/performance_query_schema.rs` and `tests/all/query_lifecycle.rs` drive `StartQueryPerformanceMonitor` with filters end to end, and `src/state/query_handles.rs`'s unit tests exercise "the ten filters the model allows at most, one of them with ten values" — but no test holds the stored filter text to any bound, and none holds `MAX_QUERIES`' "a query record is fixed size" sentence to the code.

## Steps to Reproduce

1. Read services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:135-146: `MAX_QUERIES` is justified by "A query record is fixed size (the window, the terms it was started with and its status), so the store's query half is bounded by this number alone."
2. Read src/state.rs:615-623: the `QueryTerms::Paths` variant — the "terms it was started with" for the performance-monitor plane — holds `filters: Vec<FilterParameter>`, "in request order".
3. Read src/state/query_handles.rs:60-65: the same crate states "`FilterParameter` bounds neither its `field` nor its `values` … so a handle built over the filter text itself would grow with the request".
4. Read src/ops/start_query_performance_monitor.rs:238-249 and src/state/performance_monitors.rs:327-332: the request's `filterParameters` are handed to `start_query` and stored on the record unchanged, with no length check anywhere on the path.
5. POST /performance-monitors/{monitorName}/queries with ten `filterParameters`, each carrying ten very long `values` strings, and repeat for 200 distinct starts: the store retains 200 records whose size is the caller's, not the service's, while the only bound the crate names for that half of the store is the record COUNT.
