Issue-Source: trace-sweep-divergence
Issue-Trace: networkflowmonitor-performance-monitor-target-swap-lifecycle
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkflowmonitor-performance-monitor-target-swap-lifecycle
Issue-Shape-Id: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Key: networkflowmonitor|GetPerformanceMonitor|2xx->2xx|$.createdAt
Issue-Key: networkflowmonitor|GetPerformanceMonitor|2xx->2xx|$.modifiedAt
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Trace-Services: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 4731454d787dc429463aca1f847e6a7dd27bd74a

# GetPerformanceMonitor serializes createdAt/modifiedAt in the wrong timestamp form

> _Note: this issue was identified against the code base at commit `4731454d787dc429463aca1f847e6a7dd27bd74a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPerformanceMonitor

## Description
Cause 1 of 1: GetPerformanceMonitor answers HTTP 200 with a body whose required timestamp members `createdAt` and `modifiedAt` do not carry the value form the recorded wire has for them. Fixture networkflowmonitor-performance-monitor-target-swap-lifecycle, steps task#6 and task#8 (both reads of the same performance monitor in the target-swap lifecycle) are the only diverging steps of the fixture; every other step of the fixture, including the create and the update that return the same two members, replays clean.

AWS: Smithy model services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/smithy-model/com-amazonaws-networkflowmonitor-networkflowmonitor.json — service NetworkFlowMonitor (version 2023-04-19), protocol restJson1. GetPerformanceMonitorOutput.createdAt and .modifiedAt are both @required and target com.amazonaws.networkflowmonitor#Iso8601Timestamp, which is a bare `timestamp` shape: smithy_query(query="shape", shape="Iso8601Timestamp") reports type `timestamp` and NO @timestampFormat trait, and neither output member carries one either. Under restJson1 a document-bound timestamp with no @timestampFormat is serialized in the protocol's default form (epoch-seconds), not as an RFC3339 string, so the two members appear in the 200 body as JSON numbers of seconds since the epoch, with fractional seconds when the instant has sub-second precision. The HTTP status itself is correct (200, http {GET /performance-monitors/{monitorName}}, code defaulted to 200). The recorded response asserts the SHAPE of these two values rather than their literals — they are per-run instants — so the requirement here is the form of the value, not any particular instant.

Emulator: replay reports, for step task#6, `$.createdAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-27T05:58:55.618345Z')` and `$.modifiedAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-27T05:58:55.618345Z')`, and the identical divergence again at step task#8 (divergence_key service=networkflowmonitor|GetPerformanceMonitor|status=200->200|keys=$.createdAt,$.modifiedAt). The emulator emits both members as an RFC3339 date-time STRING with six fractional digits (the `2026-12-27T05:58:55.618345Z` above is this run's clock reading and is not itself a requirement — the diverging thing is that the value is a quoted date-time string rather than the recorded numeric epoch-seconds form, and that it carries microsecond precision). Both reads report the two members as the same instant, which is consistent with the stored record (crate::state::PerformanceMonitor.created_at / .modified_at, which the Get handler clones) rather than with a per-read clock, so the stored instants are not themselves the divergence.

Hypothesis: the handler is not the component at fault — services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/get_performance_monitor.rs hands the stored SystemTime to ::aws_smithy_types::DateTime::from exactly as the create and update handlers do; it is the response serializer / the output schema's timestamp format for this operation that renders the DateTime as a date-time string instead of the restJson1 default epoch-seconds. Why only this operation's two steps diverge while the create and update steps carrying the same two members pass is not determined from the replay output alone, so the fix should start by diffing the timestamp form on the wire for GetPerformanceMonitor against that of CreatePerformanceMonitor/UpdatePerformanceMonitor on the same fixture.

Why: createdAt and modifiedAt are @required members. A generated AWS SDK client deserializing GetPerformanceMonitorOutput per the model expects a number for an untagged restJson1 timestamp; given a quoted date-time string it fails to deserialize the response and the whole Get fails, even though the monitor data is otherwise correct. Any client that reads a monitor's creation or last-modified instant — a poll loop, a drift check, a `modifiedAt`-based cache — breaks on every read, not just in this lifecycle.

Fix: the restJson1 response serialization of timestamp members for GetPerformanceMonitor (the operation's output serializer / its GET_PERFORMANCE_MONITOR_OUTPUT_SCHEMA timestamp format), not the handler body and not the state record.

Traces: networkflowmonitor-performance-monitor-target-swap-lifecycle#task#6 (representative) and networkflowmonitor-performance-monitor-target-swap-lifecycle#task#8, both GetPerformanceMonitor, expected 200 / actual 200, verdict mismatch on $.createdAt and $.modifiedAt. Source citation for the handler that produces the values: services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/get_performance_monitor.rs lines 185-194.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200, data listener :38115 accepting; 57 steps, 55 passed, 2 mismatched).

Divergence cluster (verdict: mismatch, affected_count 2):
  service=networkflowmonitor|GetPerformanceMonitor|status=200->200|keys=$.createdAt,$.modifiedAt
  fixture_id: networkflowmonitor-performance-monitor-target-swap-lifecycle
  step_key:   task#6  (also affected: task#8)
  expected_status: 200, actual_status: 200
  detail:
    $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-27T05:58:55.618345Z')
    $.modifiedAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-27T05:58:55.618345Z')

Expected (AWS, from the model): GetPerformanceMonitor 200 body carries createdAt and modifiedAt as restJson1-default epoch-seconds JSON numbers — Iso8601Timestamp is a bare `timestamp` with no @timestampFormat, and neither output member overrides it; both are @required.
Actual (emulator): both members are quoted RFC3339 date-time strings with microsecond precision, e.g. "2026-12-27T05:58:55.618345Z" (the instant is per-run; the quoted-string form and the 6-digit fraction are the divergence).

No open issue covers this operation: list_existing_issues(query="networkflowmonitor") returns no matching issues, and the cluster carries neither a stub_path nor an owned_by.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `networkflowmonitor-performance-monitor-target-swap-lifecycle` from trace set simparity-wire-aws-v1.
2. Let the fixture run through its CreatePerformanceMonitor and target-swap UpdatePerformanceMonitor steps, then observe steps task#6 and task#8, both `GET /performance-monitors/{monitorName}` (GetPerformanceMonitor).
3. Inspect the 200 response body of either step: `$.createdAt` and `$.modifiedAt` are quoted RFC3339 strings with 6 fractional digits (e.g. "2026-12-27T05:58:55.618345Z").
4. Compare with the recorded response shape for those keys, which is the restJson1 default epoch-seconds number for an untagged timestamp (Iso8601Timestamp carries no @timestampFormat). The step is reported as a mismatch on exactly those two keys while the status matches (200 -> 200).
5. Equivalently, point an AWS SDK NetworkFlowMonitor client at the emulator and call GetPerformanceMonitor on a monitor created through CreatePerformanceMonitor: the response fails to deserialize on the required createdAt/modifiedAt members.
