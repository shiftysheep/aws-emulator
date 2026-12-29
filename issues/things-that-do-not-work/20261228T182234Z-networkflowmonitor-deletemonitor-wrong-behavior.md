Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 6c49ba7e7e0e18ddf2d4da3f52cd027cdba2f78a

# drop_queries documents what the readers answer after a delete, but every GetQueryResults* and the two scope-owned GetQueryStatus* refuse on the owner gate instead

_Filed: 2026-12-28T18:22:34Z_
_Operation: DeleteMonitor | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6c49ba7e7e0e18ddf2d4da3f52cd027cdba2f78a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::drop_queries` states what a caller observes after a resource's queries have been dropped with it: "The readers of those queries then answer as they do for any id the store holds nothing under: the terminal `SUCCEEDED` from a top-contributors status read, the modelled absence from a `GetQueryResults*`."

That is wrong for four of the five reader/delete combinations, because `drop_queries` is only ever called by a delete that is removing the query's OWNER in the same breath, and every `GetQueryResults*` plus the two scope-owned `GetQueryStatus*` resolve that owner FIRST and refuse with `query_owner_missing` (ValidationException, HTTP 400) before any `queryId` is looked at:

- after `DeleteMonitor`, `GetQueryResultsMonitorTopContributors` answers 400 "Specified monitor does not exist.", not the modelled 404 absence the doc promises;
- after `DeleteScope`, both `GetQueryResultsWorkloadInsightsTopContributors*` answer that same 400, and `GetQueryStatusWorkloadInsightsTopContributors` and `...Data` answer 400 rather than the terminal `SUCCEEDED` the doc promises.

Only `GetQueryStatusMonitorTopContributors` — the one status reader with no owner gate — behaves as the doc says. The owner gate is the behaviour the crate deliberately settled on (state.rs:2114-2137 names its eight call sites as a census "so that nobody reinstates one"), so the code is right and this doc comment is the stale half: two statements in one file disagree about what a reader answers once a resource and its queries are gone.

## Evidence

The claim, in `drop_queries`' own doc (services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:1581-1593):

```
1581:     /// Forget every query started under `owner` in the `kind` lifecycle.
1582:     ///
1583:     /// A query is only reachable under the resource it was started for, so the
1584:     /// queries of a resource that is being deleted are reachable by nobody
1585:     /// afterwards: dropping them with the resource is what keeps the store bounded
1586:     /// by what is still live, the way a deleted resource's ARN and idempotency
1587:     /// records go with it. The readers of those queries then answer as they do for
1588:     /// any id the store holds nothing under: the terminal `SUCCEEDED` from a
1589:     /// top-contributors status read ([`Self::reported_query_status`]), the modelled
1590:     /// absence from a `GetQueryResults*`.
```

The delete that calls it removes the owner in the same lock (src/ops/delete_monitor.rs:155, 173-176):

```
 155:         let Some(monitor) = state.monitors.remove(&input.monitor_name) else {
 ...
 173:         state.drop_queries(
 174:             crate::state::QueryKind::MonitorTopContributors,
 175:             &monitor.monitor_name,
 176:         );
```

The reader the doc says reports "the modelled absence" never reaches its 404 — the owner gate fires first (src/ops/get_query_results_monitor_top_contributors.rs:210-230):

```
 210:         if !state.monitors.contains_key(&input.monitor_name) {
 211:             return Err(
 212:                 GetQueryResultsMonitorTopContributorsErrorModeled::ValidationException(
 213:                     crate::state::query_owner_missing(crate::state::MONITOR_RESOURCE),
 214:                 )
 215:                 .into(),
 216:             );
 217:         }
 ...
 224:             return Err(
 225:                 GetQueryResultsMonitorTopContributorsErrorModeled::ResourceNotFoundException(
 226:                     crate::state::query_not_found(&input.query_id),
```

The same for the scope half, where even the STATUS read the doc promises `SUCCEEDED` from is gated (src/ops/delete_scope.rs:212-215 removes the scope and then calls `state.drop_scope_queries(&input.scope_id)`; src/ops/get_query_status_workload_insights_top_contributors.rs:205-212):

```
 205:         if !state.scopes.contains_key(&input.scope_id) {
 206:             return Err(
 207:                 GetQueryStatusWorkloadInsightsTopContributorsErrorModeled::ValidationException(
 208:                     crate::state::query_owner_missing(crate::state::SCOPE_RESOURCE),
 209:                 )
 210:                 .into(),
 211:             );
 212:         }
```

And the crate's own census of that gate, which states the settled behaviour the doc above contradicts (state.rs:2117-2121):

```
2117: /// Eight of the twelve operations of the top-contributors families resolve that
2118: /// owner, and each of them does it first, before any `queryId` is looked at: the
2119: /// three `StartQuery*`, the three `GetQueryResults*` and the two SCOPE-owned
2120: /// `GetQueryStatus*` (`...WorkloadInsightsTopContributors` and
2121: /// `...WorkloadInsightsTopContributorsData`).
```

Test coverage: `tests/all/scope_delete_dependents.rs` exercises the cleanup half of `drop_queries` only through the query QUOTA being given back (`deleting_a_scope_gives_back_the_query_slots_its_queries_held`, lines 612-639) and asserts nothing about what a reader answers for a dropped query, so no test holds this doc sentence to the handlers.

## Steps to Reproduce

1. Open services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs and read `drop_queries`' doc at lines 1581-1593: after a resource's queries are dropped with it, a `GetQueryResults*` is said to answer 'the modelled absence' and a top-contributors status read 'the terminal SUCCEEDED'.
2. Grep for `drop_queries(` / `drop_scope_queries(`: the only callers are src/ops/delete_monitor.rs:173, src/ops/delete_performance_monitor.rs:178 and src/ops/delete_scope.rs:215 — each of which has just removed the query's OWNER from its store (delete_monitor.rs:155, delete_scope.rs:212).
3. Read src/ops/get_query_results_monitor_top_contributors.rs:210-217: the handler refuses a `monitorName` the store no longer holds with `query_owner_missing` (ValidationException, 400) BEFORE it reaches the `query_not_found` 404 at lines 224-229 — so after DeleteMonitor a results read answers 400, not the modelled absence.
4. Read src/ops/get_query_status_workload_insights_top_contributors.rs:205-212 (and the `...Data` sibling at :206-213): after DeleteScope these answer the same 400 instead of the terminal `SUCCEEDED` the doc promises.
5. Compare with state.rs:2117-2121, the crate's own census of the owner gate, which names exactly those operations as resolving the owner first — so the settled behaviour and `drop_queries`' doc disagree.
