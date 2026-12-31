Issue-Source: trace-sweep-divergence
Issue-Trace: pi-metrics-filter-value-whitespace
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pi-metrics-filter-value-whitespace
Issue-Shape-Id: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Key: pi|GetResourceMetrics|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Trace-Services: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Commit: c5a51e436b08847e8c507a08801b18ad5e305c29

# pi GetResourceMetrics: a Filter VALUE constraint violation is reported at the map-entry path instead of AWS's filter member path

> _Note: this issue was identified against the code base at commit `c5a51e436b08847e8c507a08801b18ad5e305c29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceMetrics

## Description
One cause, in the Performance Insights GetResourceMetrics request-validation path.

Cause 1 of 1: when a MetricQuery's `Filter` map carries a VALUE that violates the value shape's constraints, the emulator quotes a path that appends the offending map KEY, where AWS quotes the `filter` member itself.

AWS: Smithy — GetResourceMetrics.MetricQueries targets MetricQueryList (@length 1..15) of MetricQuery; MetricQuery.Filter targets MetricQueryFilterMap, whose key is SanitizedString (@length 0..256, @pattern ^[a-zA-Z0-9-_\.:/*)( ]+$) and whose value is RequestString (@length 0..256, @pattern \S). A whitespace-only filter value therefore violates the value shape's @pattern. Recorded behavior: the request is refused with HTTP 400, error code `ValidationException`, message "Validation error(s) detected: Value at 'metricQueries.1.member.filter' failed to satisfy constraints.". The fixed text of that message is "Validation error(s) detected: Value at '" ... "' failed to satisfy constraints."; the quoted path is built from the request — the 1-based index of the offending MetricQueries element followed by `.member.` and the input member that failed, here `filter`. AWS stops the path at the structure member that holds the map: it does not name the map entry, the key, or the element inside it. This is the same path AWS reports for a Filter KEY violation of the same member (see the related open issue 20261229T162231Z-pi-2-net-new-causes-in-getresourcemetrics-metricquery.md, which records the key-length refusal at exactly 'metricQueries.1.member.filter').

Emulator: it answers HTTP 400 `ValidationException` (status and code match) but with the message "Validation error(s) detected: Value at 'metricQueries.1.member.filter.db.wait_event.type' failed to satisfy constraints." — the quoted path is extended with the offending map key (`.<filterKey>`), i.e. the constraint reporter walks into the map entry and names it instead of stopping at the `filter` member. Generally: for any Filter value that violates RequestString's length or pattern, the reported path is '<...>.filter.<key>' instead of '<...>.filter'.

Why: the quoted member path is the only machine-readable part of this refusal — a client or test that matches AWS's path to decide which request member to correct sees an unrecognised, deeper path and cannot attribute the failure to `Filter`. It is also inconsistent within the same member: a key violation reports at `...filter` while a value violation reports at `...filter.<key>`, a split AWS does not make. Worse, the key is echoed back into the error message, so a caller-supplied dimension name leaks into text AWS keeps free of it.

Fix: the GetResourceMetrics input constraint-reporting/validation layer — when a MetricQueryFilterMap key or value violates its shape's length/pattern, report the violation at the enclosing structure member's path ('metricQueries.<n>.member.filter') and do not append the map key (or an entry/element segment) to it.

Traces: pi-metrics-filter-value-whitespace#task#2 and pi-metrics-filter-value-whitespace#task#3 (same cause, two steps of the cluster).

## Evidence
Fixture pi-metrics-filter-value-whitespace, step task#2 (cluster also covers step task#3), operation GetResourceMetrics, verdict mismatch.

Expected status 400 / actual status 400 — the divergence is confined to $.message:
  Expected (AWS): "Validation error(s) detected: Value at 'metricQueries.1.member.filter' failed to satisfy constraints."
  Actual (emulator): "Validation error(s) detected: Value at 'metricQueries.1.member.filter.db.wait_event.type' failed to satisfy constraints."

Replay detail: $.message: value_mismatch. Divergence key: service=pi|GetResourceMetrics|status=400->400|keys=$.message.

Message anatomy: fixed text = "Validation error(s) detected: Value at '" + <path> + "' failed to satisfy constraints."; variable part = <path>, which AWS derives from the request as 'metricQueries.<1-based index of the offending MetricQueries element>.member.filter'. The trailing '.db.wait_event.type' in the actual message is the request's filter KEY and is not part of AWS's template (the key name itself is a per-request value, not a requirement).

Model citation: MetricQuery.Filter -> MetricQueryFilterMap; value RequestString @length 0..256, @pattern \S; key SanitizedString @length 0..256, @pattern ^[a-zA-Z0-9-_\.:/*)( ]+$.

## Steps to Reproduce
1. Replay fixture pi-metrics-filter-value-whitespace, step task#2 (and task#3) against the emulator.
2. Equivalently, call pi GetResourceMetrics with ServiceType="RDS", Identifier=<DbiResourceId of a Performance-Insights-enabled instance>, StartTime=now-10min, EndTime=now, PeriodInSeconds=60 and MetricQueries=[{"Metric": "db.load.avg", "GroupBy": {"Group": "db.wait_event"}, "Filter": {"db.wait_event.type": "   "}}] — a filter value that is whitespace only, violating RequestString's @pattern \S.
3. Read Error.Code, Error.Message and ResponseMetadata.HTTPStatusCode from the refusal.
4. Observe code ValidationException and status 400 as expected, but the message quotes 'metricQueries.1.member.filter.db.wait_event.type' instead of AWS's 'metricQueries.1.member.filter'.
5. Compare with a Filter KEY violation of the same member (a 257-character key), which reports at the shorter 'metricQueries.1.member.filter' path.
