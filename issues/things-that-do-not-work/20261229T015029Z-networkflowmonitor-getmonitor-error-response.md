Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 7f50fbaee83519a1af3ccbc5d738c97d2209a9dc

# monitor_not_found's census claims every name-resolving operation reports a missing monitor through it, while the monitor query interface reports it as a 400 instead

_Filed: 2026-12-29T01:50:29Z_
_Operation: GetMonitor | Class: error-response_

> _Note: this issue was identified against the code base at commit `7f50fbaee83519a1af3ccbc5d738c97d2209a9dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state::monitor_not_found` is the one renderer of the "this store holds no monitor of that name" condition (404 `ResourceNotFoundException`, sentence `Monitor [<arn>] doesn't exist`, closed by the surfaced call envelope). Its doc comment closes with a CENSUS of where that condition is reported: "every operation that has to resolve a monitor by name before it can answer".

That census is false inside this crate. `StartQueryMonitorTopContributors` and `GetQueryResultsMonitorTopContributors` both resolve a monitor BY NAME (`state.monitors.contains_key(&input.monitor_name)`) before they can answer, and neither reports through `monitor_not_found`: they answer `state::query_owner_missing(MONITOR_RESOURCE)` — a 400 `ValidationException` whose sentence is `Specified monitor does not exist.` and which closes at that sentence with no envelope. The only call sites of `monitor_not_found` are `GetMonitor`, `UpdateMonitor` and `DeleteMonitor`.

So two censuses in the SAME file disagree with each other about the same two operations: `query_owner_missing`'s census explicitly names "the three `StartQuery*`" and "the three `GetQueryResults*`" as refusing an unresolvable owner with `ValidationException`, while `monitor_not_found`'s census claims every operation that resolves a monitor by name reports the 404 through it. The crate shows it knows how to state this precisely: the sibling renderer `performance_monitor_not_found` enumerates its own family's call sites and explicitly includes its query interface — which is accurate there, because all four performance-monitor query operations do report through it.

The handlers' behaviour is the one the crate elsewhere documents and pins; the defect is the false census, which tells a reader (and the next fixer) that `StartQueryMonitorTopContributors` answers 404 `Monitor [...] doesn't exist` for an absent monitor when it answers 400 `Specified monitor does not exist.`, and invites a "fix" that would reverse the behaviour the sibling census states.

## Evidence

Side A — the false census, services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:1845-1848 (doc of `monitor_not_found`):
```
/// The monitor a request addresses by name is resolved behind the front door, so the
/// answer closes with the envelope of the call that decided it
/// ([`surfaced_refusal_message`]) — wherever that condition is reported, which is every
/// operation that has to resolve a monitor by name before it can answer.
pub fn monitor_not_found(region: &str, monitor_name: &str) -> ResourceNotFoundException {
```

Side B — the same file's other census, src/state.rs:2121-2130 (doc of `query_owner_missing`):
```
/// Eight of the twelve operations of the top-contributors families resolve that
/// owner, and each of them does it first, before any `queryId` is looked at: the
/// three `StartQuery*`, the three `GetQueryResults*` and the two SCOPE-owned
/// `GetQueryStatus*` ... so it is refused with the `ValidationException` (HTTP 400) each of
/// them models
```

Side C — the handlers that resolve a monitor by name and do NOT report through `monitor_not_found`:
src/ops/get_query_results_monitor_top_contributors.rs:210-216:
```
if !state.monitors.contains_key(&input.monitor_name) {
    return Err(
        GetQueryResultsMonitorTopContributorsErrorModeled::ValidationException(
            crate::state::query_owner_missing(crate::state::MONITOR_RESOURCE),
        )
        .into(),
    );
```
src/ops/start_query_monitor_top_contributors.rs:209-216 is the same shape:
```
if !state.monitors.contains_key(&input.monitor_name) {
    return Err(
        StartQueryMonitorTopContributorsErrorModeled::ValidationException(
            crate::state::query_owner_missing(crate::state::MONITOR_RESOURCE),
        )
        .into(),
    );
```
Grep for `monitor_not_found` over `src/` shows exactly three call sites: src/ops/get_monitor.rs:180, src/ops/update_monitor.rs:233, src/ops/delete_monitor.rs:157.

Side D — the sibling renderer whose census IS accurate, src/state/performance_monitors.rs:286-288:
```
/// Every name-addressed operation of this family (the reader, the update, the delete and
/// its query interface) reports it through here, so one condition reads one way whichever
/// of them resolved the monitor.
```
(verified: src/ops/get_performance_monitor.rs:177, update_performance_monitor.rs:218, delete_performance_monitor.rs:159, start_query_performance_monitor.rs:210, stop_query_performance_monitor.rs:167, get_query_status_performance_monitor.rs:181, get_query_results_performance_monitor.rs:186.)

Test coverage: tests/all/monitor_arn_absence_wording.rs:5-13 states the rule as holding "whichever operation had to resolve the monitor" but only exercises `GetMonitorScopeSuggestions` against `GetMonitor`; the monitor query interface's 400 wording is pinned separately (tests/all/query_owner_resolution.rs, tests/all/query_owner_gate_census.rs), so no test holds the `monitor_not_found` census to the query plane.

## Steps to Reproduce

1. Read services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:1845-1848 and note the census: the monitor-absent condition is reported by "every operation that has to resolve a monitor by name before it can answer".
2. Grep the crate for `monitor_not_found`: the only call sites are src/ops/get_monitor.rs:180, src/ops/update_monitor.rs:233 and src/ops/delete_monitor.rs:157.
3. Read src/ops/start_query_monitor_top_contributors.rs:209-216 and src/ops/get_query_results_monitor_top_contributors.rs:210-216: both resolve the monitor by name with `state.monitors.contains_key(&input.monitor_name)` and refuse with `crate::state::query_owner_missing(crate::state::MONITOR_RESOURCE)` — a 400 ValidationException, not the 404 the census promises.
4. Compare with src/state/performance_monitors.rs:286-288, whose census for the same condition names its own query interface explicitly and is accurate for all seven of its call sites.
5. Confirm the two state.rs censuses contradict each other for those two operations: src/state.rs:2121-2130 names "the three `StartQuery*`" and "the three `GetQueryResults*`" as refusing an unresolvable owner with `ValidationException`.
