Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 6c49ba7e7e0e18ddf2d4da3f52cd027cdba2f78a

# state.rs's census of the query store says it holds "all three query families" / "three independent query lifecycles", while StartQueryPerformanceMonitor writes a fourth into the same map

_Filed: 2026-12-28T18:22:34Z_
_Operation: StartQueryPerformanceMonitor | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6c49ba7e7e0e18ddf2d4da3f52cd027cdba2f78a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` records in three separate places what this store holds, and all three predate the performance-monitor family that the same file now serves:

1. The module header enumerates the records the store is "the ONLY place" for as "a Network Flow Monitor scope, monitor or top-contributors query" — omitting the performance monitor, which the same file holds in a store of its own (`performance_monitors`), and omitting the performance-monitor query plane.
2. `QueryKind`'s own doc comment, three lines above the enum, says "the model binds three independent query lifecycles over three different URI families" — while the enum directly beneath it declares FOUR variants, the fourth being `PerformanceMonitor`, documented with its own URI family `POST /performance-monitors/{monitorName}/queries`.
3. The `queries` field doc says "Every top-contributors query, keyed by `queryId` … One map holds all three query families" — while `start_query`, in the same `impl`, inserts a `QueryKind::PerformanceMonitor` record into that very map.

So the one place a reader of the struct looks to learn what the store holds names three of the four query lifecycles and three of the four record kinds. A maintainer who trusts the `queries` field doc would read a `queryId` lookup as a top-contributors-only concern, even though `state.query`/`query_mut`/`stop_query` are the resolution path for the performance-monitor plane's sealed handles too — the very reason `kind` is part of every lookup key. There is no behavioural impact; the defect is that the store's record of its own contents is wrong, and it is wrong in three places in one file.

## Evidence

The module header's census (services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:5-9):

```
   5: //! The records here are the ONLY place a Network Flow Monitor scope, monitor or
   6: //! top-contributors query exists: every implemented handler in `src/ops/` mints
   7: //! into this store or reads out of it, so a create is observable by the next
   8: //! get/list, a delete by the next reader, and a started query by the next status
   9: //! poll.
```

`QueryKind`'s doc, immediately above an enum with four variants (state.rs:532-547):

```
 532: /// Which family of top-contributors query a record is, and so which operations
 533: /// reach it: the model binds three independent query lifecycles over three
 534: /// different URI families, each with its own `StartQuery*`, `StopQuery*`,
 535: /// `GetQueryStatus*` and `GetQueryResults*`. A `queryId` minted by one is not a
 536: /// query of another, so the kind is part of a lookup.
 ...
 545:     /// `POST /performance-monitors/{monitorName}/queries`.
 546:     PerformanceMonitor,
```

The `queries` field's census (state.rs:1242-1246):

```
1242:     /// Every top-contributors query, keyed by `queryId` — a `BTreeMap`, so a walk
1243:     /// over the store is in a stable order. One map holds all three query families
1244:     /// because a `queryId` is unique across the store and each record names its own
1245:     /// [`QueryKind`], splitting them would mean three lookups for one id.
1246:     pub queries: BTreeMap<String, Query>,
```

The code that contradicts all three — `start_query` mints and inserts a fourth-family record into that same map (state.rs:1568-1577):

```
1568:         let id = match kind {
1569:             QueryKind::PerformanceMonitor => {
1570:                 performance_query_handle(&self.query_handle_key, &query, sequence)
1571:             }
1572:             QueryKind::MonitorTopContributors
1573:             | QueryKind::WorkloadInsightsTopContributors
1574:             | QueryKind::WorkloadInsightsTopContributorsData => query_id(sequence),
1575:         };
1576:         query.query_id = id.clone();
1577:         self.queries.insert(id.clone(), query);
```

The handler that reaches it (src/ops/start_query_performance_monitor.rs:238-249):

```
 238:         let query_id = state.start_query(
 239:             crate::state::QueryKind::PerformanceMonitor,
 240:             &input.monitor_name,
```

And the record kind the module header omits is one the same struct declares (state.rs:1219-1222):

```
1219:     /// Every performance monitor, keyed by `monitorName` — its own store, because a
1220:     /// performance monitor is its own resource with its own collection (`GET
1221:     /// /performance-monitors/{monitorName}`) and its own name space.
1222:     pub performance_monitors: BTreeMap<String, PerformanceMonitor>,
```

Test coverage: `tests/all/performance_query_handle_form.rs`, `tests/all/query_lifecycle.rs` and `tests/all/query_id_form_census.rs` all drive performance-monitor queries through this map end to end (the census's `StopQueryPerformanceMonitor`/`GetQueryStatusPerformanceMonitor`/`GetQueryResultsPerformanceMonitor` rows), so the fourth family is exercised; no test holds any of the three doc sentences to the code.

## Steps to Reproduce

1. Open services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs and read the module header at lines 5-9: it names the records the store is the only place for as a scope, a monitor or a top-contributors query.
2. Read lines 1219-1222 of the same file: the struct declares a fourth record kind, `performance_monitors`, that the header does not name.
3. Read lines 532-547: `QueryKind`'s doc says the model binds 'three independent query lifecycles over three different URI families', and the enum under it declares four variants, the fourth being `PerformanceMonitor` with its own URI family.
4. Read lines 1242-1246: the `queries` field is documented as holding 'Every top-contributors query' and 'all three query families'.
5. Read lines 1568-1577: `start_query` matches `QueryKind::PerformanceMonitor` and inserts that record into `self.queries`, so the map holds four families, not three.
6. Confirm it is reachable from the wire: POST /performance-monitors/{monitorName}/queries (src/ops/start_query_performance_monitor.rs:238) mints a performance-monitor query into that map, and GET /performance-monitors/{monitorName}/queries/{queryId}/status resolves it back out of it through `state.query(QueryKind::PerformanceMonitor, ...)`.
