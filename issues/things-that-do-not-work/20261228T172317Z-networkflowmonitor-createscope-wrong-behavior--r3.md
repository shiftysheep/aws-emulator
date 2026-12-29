Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 1bf3a972f547005ca443a9c6edd6c142a4b37dc3

# The store's sequence counter is documented as sourcing only scopeIds, while the same file mints every queryId and performance-monitor handle from it

_Filed: 2026-12-28T17:23:17Z_
_Operation: CreateScope | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1bf3a972f547005ca443a9c6edd6c142a4b37dc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::next_sequence` is the single monotonic counter this store mints identifiers from. Its field documentation states that it is the source of the sequence number behind every minted `scopeId`, and justifies its monotonicity only in terms of scopes ("no two scopes in one store ever share an id"). That census is incomplete: the same file's `start_query` draws from the very same counter for BOTH kinds of `queryId` this service hands out — the UUID-shaped ids of the three top-contributors planes (`query_id(sequence)`) and the sealed opaque handle of the performance-monitor plane (`performance_query_handle(&self.query_handle_key, &query, sequence)`) — and `query_id`'s own doc comment, 400 lines further down the same file, says so explicitly ("both draw on the one store sequence"). So two doc comments in one file disagree about what the counter sources, and the field's own statement is the one the code contradicts.

The crate relies on the counter being shared: `query_id` picks RFC 4122 variant nibble `9` where `scope_id` picks `8` precisely so that a scope id and a query id minted from the SAME sequence value are never equal. A maintainer who trusts the field doc would read the counter as scope-only and would have no reason to preserve that disambiguation — the exact invariant the field doc should be recording. There is no behavioural impact today; the defect is that the store's own record of its identifier source is wrong, in the one place a reader of the struct looks.

## Evidence

The field's own census (services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:1247-1249):

```
1247:     /// Source of the sequence number behind every minted `scopeId`. Monotonic, so
1248:     /// no two scopes in one store ever share an id.
1249:     pub next_sequence: u64,
```

The code that contradicts it — `start_query` in the same file draws from the same counter for every query of all four planes (state.rs:1555, 1568-1575):

```
1555:         let sequence = self.next_sequence();
...
1568:         let id = match kind {
1569:             QueryKind::PerformanceMonitor => {
1570:                 performance_query_handle(&self.query_handle_key, &query, sequence)
1571:             }
1572:             QueryKind::MonitorTopContributors
1573:             | QueryKind::WorkloadInsightsTopContributors
1574:             | QueryKind::WorkloadInsightsTopContributorsData => query_id(sequence),
1575:         };
```

And the sibling doc in the same file that states the sharing outright, including the invariant that depends on it (state.rs:1653-1655):

```
1653: /// those three planes address a query by an "internally-generated identifier": ...
1654: /// same reason [`scope_id`] is — with RFC 4122's version (4) nibble and a DIFFERENT
1655: /// variant nibble (9 rather than 8), so a minted query id is never equal to a minted
1655: /// scope id even though both draw on the one store sequence.
```

The only other direct caller is the scope create the field doc does name (src/ops/create_scope.rs:288 `let sequence = state.next_sequence();`, followed by `crate::state::scope_id(sequence)` at :289).

Test coverage: the identifier forms minted off this counter are pinned by `tests/all/query_id_form_census.rs` (the UUID form the three top-contributors stops refuse anything else on) and by `src/state/query_handles.rs`'s own unit tests (`every_performance_monitor_handle_is_an_opaque_encoded_token`, which varies `sequence` and asserts `"another start of the very same query"` mints a distinct handle — i.e. it depends on the shared counter advancing). Neither names the field, so nothing holds the field's doc to the code.

## Steps to Reproduce

1. Open services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs and read the doc comment on the `next_sequence` field (lines 1247-1249): it declares the counter the source of the sequence behind every minted `scopeId`, and nothing else.
2. Grep the same file for `next_sequence()`: there are two call sites reachable from handlers — `start_query` at line 1555 and (via src/ops/create_scope.rs:288) the scope create.
3. Read lines 1568-1575: the value taken at line 1555 is passed to `query_id(sequence)` for the three top-contributors planes and to `performance_query_handle(..., sequence)` for the performance-monitor plane, so every `queryId` this service mints also comes off that counter.
4. Read lines 1653-1655: `query_id`'s own doc states that a minted query id and a minted scope id differ only in the variant nibble 'even though both draw on the one store sequence' — the opposite of what the field doc records.
5. Confirm the drift is observable through the API: call CreateScope (its handler takes sequence 1 -> scopeId `00000000-0000-4000-8000-000000000001`) and then StartQueryMonitorTopContributors on a monitor (its handler takes the next value off the SAME counter -> queryId `00000000-0000-4000-9000-...`), so the two id spaces advance one counter the field doc attributes to scopes alone.
