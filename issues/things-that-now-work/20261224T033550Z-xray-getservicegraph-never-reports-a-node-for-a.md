Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.telemetry-only-host-absent-from-service-graph
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.telemetry-only-host-absent-from-service-graph|run#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 8de58093d083455f560b9e2e6290dc530866b818

# xray: GetServiceGraph never reports a node for a service whose segment PutTraceSegments just accepted, so the trace/telemetry pipeline separation is unobservable

> _Note: this issue was identified against the code base at commit `8de58093d083455f560b9e2e6290dc530866b818`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetServiceGraph

## Description
ONE net-new root cause in the X-Ray service (the failing check carries SERVICES = ['xray']). The xray service is bootstrapped and answering (201/205 xray checks pass in this run), so this is a fidelity defect, not a bootstrap gap. The check is reported by the suite as `Check timed out after 60.0s`: the check polls for its condition with a 900 s budget of its own, so the condition the emulator never satisfied is what the poll was waiting for and the 60 s harness ceiling is merely where it was cut off. This check is marked neither ALREADY FILED nor OWNED in the replay report.

RELATED, NOT COVERING: open issue 20261025T043615Z-xray-3-net-new-behavioral-root-causes-getservicegraph.md describes the same family of defect (its Cause 1) but was filed against a different corpus/check variant (its Issue-Key for this check is `run#16|Timeout|time.sleep(20)`, which does not match the check replayed here), and the replay report does not mark this check as OWNED by it, so it is filed here and that issue is named rather than relied on. Open issue 20261022T142349Z-xray-x-ray-group-and-trace-segment-destination-responses.md covers the trace-segment-destination singleton; that is NOT the cause here, because the destination pin this check performs is the same helper used by xray checks that pass in this run, so the pin settled and the unmet poll condition is graph content.

Cause 1 of 1: GetServiceGraph never reports a service-graph node for a service whose segment PutTraceSegments has just accepted, and therefore the contrast that a telemetry-only host must NOT become a node cannot be measured at all.
AWS: Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json) models GetServiceGraph as POST /ServiceGraph, success 200, required StartTime/EndTime, output Services -> ServiceList of Service{Name, Names, Type, State, Edges, SummaryStatistics, ...} with NextToken pagination (inputToken/outputToken NextToken, items Services); its only modeled errors are InvalidRequestException (400) and ThrottledException (429). PutTraceSegments is POST /TraceSegments -> UnprocessedTraceSegments, and PutTelemetryRecords is POST /TelemetryRecords with an empty output shape. Recorded behavior (the check documents a real-AWS replay): a segment accepted by PutTraceSegments makes its `name` appear in the service graph for any window containing the segment -- either as a node's Name or as an entry of some node's Names alias list -- within tens of seconds, while a host that only called PutTelemetryRecords (EC2InstanceId/Hostname/ResourceARN) never becomes a node, because the telemetry and trace pipelines are separate.
Emulator: PutTraceSegments accepted the segment (the check asserts UnprocessedTraceSegments == [] before polling, and that assertion passed) and PutTelemetryRecords answered HTTP 200, but a fully paginated GetServiceGraph walk (up to 30 pages) over the window [now-600s, now+300s] never contains the traced service's name. The check is cut off inside that poll at the replay ceiling, so the absence-side assertion (the telemetry-only hostname must never appear) is never even reached.
Why: the service map is X-Ray's primary aggregate read. A client that submits segments and then reads GetServiceGraph to discover topology, latency and fault statistics sees a graph with no node for the service it just traced, so every dependency-discovery, console-map and alarm flow built on the service map is blind; and because the node never appears, a client cannot distinguish 'no traffic in this window' from 'the graph is not derived from stored segments'. The telemetry/trace separation (that PutTelemetryRecords must not invent topology) also becomes untestable, so a conflation of the two pipelines would go unnoticed.
Fix: derive the service-graph projection -- nodes keyed by the stored segment `name`, with Names, Type, State, Edges and SummaryStatistics, filtered by the requested StartTime/EndTime window and paginated by NextToken -- from the stored segment documents in the GetServiceGraph handler and the segment/service index it reads, and keep PutTelemetryRecords records out of that projection.
Traces: xray.telemetry-only-host-absent-from-service-graph.

## Evidence
Check xray.telemetry-only-host-absent-from-service-graph — suite verdict `mismatch`, Error: 'Check timed out after 60.0s'.

Sequence in the check: (1) pin the account trace-segment destination to 'XRay' and wait for ACTIVE; (2) xray.put_trace_segments(TraceSegmentDocuments=[json of one segment {id: <16 hex>, name: 'sim2real-behav-xray-traced-<6 hex>', trace_id: '1-<8 hex>-<24 hex>', start_time: now-1.5, end_time: now, http: {request: {method: 'GET', url: 'https://example.invalid/traced'}, response: {status: 200}}}]) and assert UnprocessedTraceSegments == [] — this assertion PASSED, so the segment was accepted; (3) xray.put_telemetry_records(EC2InstanceId='i-<17 hex>', Hostname='sim2real-behav-xray-telonly-<6 hex>', ResourceARN='*', TelemetryRecords=[{Timestamp, SegmentsReceivedCount: 5, SegmentsSentCount: 5, SegmentsSpilloverCount: 0, SegmentsRejectedCount: 0}]) and assert HTTPStatusCode == 200 — this assertion PASSED; (4) `_poll_until(lambda: _graph_names(xr, now-600, time.time()+300), lambda names: traced_name in names, timeout_s=900, interval_s=15, description='the traced service present in the service graph')`, where _graph_names pages xray.get_service_graph(StartTime, EndTime[, NextToken]) up to 30 pages and collects every Services[*].Name plus every Services[*].Names[*].

Expected (real AWS): the traced segment's name is among those collected names within the window; then, for a further grace period, the telemetry-only hostname is still absent while the traced name stays present.
Observed (emulator): the poll in step (4) never satisfied — no GetServiceGraph page over [now-600s, now+300s] ever contained the traced service name — and the check was cut off at the 60 s replay ceiling, well inside the check's own 900 s budget. The two accepted-write assertions before the poll both passed, which locates the failure in the GetServiceGraph projection and not in PutTraceSegments, PutTelemetryRecords or the destination pin. Status/error codes themselves do not diverge here: GetServiceGraph answers 200 with a Services list that omits the node.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite (it builds and boots the emulator); confirm bootstrap_signal is false and xray is answering (201/205 xray checks pass).
2. xray.get_trace_segment_destination / xray.update_trace_segment_destination(Destination='XRay') and wait for Status ACTIVE.
3. xray.put_trace_segments(TraceSegmentDocuments=[json.dumps({'id': '<16 hex>', 'name': 'svc-probe', 'trace_id': '1-<8 hex>-<24 hex>', 'start_time': now-1.5, 'end_time': now, 'http': {'request': {'method': 'GET', 'url': 'https://example.invalid/traced'}, 'response': {'status': 200}}})]) — observe UnprocessedTraceSegments == [] (the segment is accepted).
4. xray.put_telemetry_records(EC2InstanceId='i-<17 hex>', Hostname='telonly-probe', ResourceARN='*', TelemetryRecords=[{'Timestamp': now, 'SegmentsReceivedCount': 5, 'SegmentsSentCount': 5, 'SegmentsSpilloverCount': 0, 'SegmentsRejectedCount': 0}]) — observe HTTP 200.
5. Page xray.get_service_graph(StartTime=now-600s, EndTime=now+300s[, NextToken=...]) and collect every Services[*].Name and every Services[*].Names[*] — observe 'svc-probe' is never present (expected: a node whose Name is, or whose Names contains, 'svc-probe'), and therefore the follow-on assertion that 'telonly-probe' is absent cannot be evaluated against a populated graph.
6. Re-replay xray.telemetry-only-host-absent-from-service-graph to confirm the fix.

## Resolution (cause 1 declined: the probe is served; what is left is the check's own poll budget)

Step 5's probe does NOT reproduce on this build, and neither does the sentence this report derives
from it ("GetServiceGraph answers 200 with a Services list that omits the node"). A service whose
segment `PutTraceSegments` accepted is a node of the window `[instant-600, instant+300)` from the
FIRST read onwards — `Name` set, `Root` true, `State` `active` — the paged walk ends by itself, and
no value `PutTelemetryRecords` stored (`Hostname`, `EC2InstanceId`, `ResourceARN`) is ever a node
`Name` or one of a node's `Names`. The suites that pin it, all passing here:

* `tests/all/service_map_reachability.rs` — the presence, the window selection and the
  telemetry-only absence over a crowded account and every shape of window;
* `tests/all/service_map_read_is_repeatable.rs` — the first read after the ingest, the identity of
  the map across repeated reads of one window, and (added for this report) a watch whose window's
  `EndTime` ADVANCES between reads while its `StartTime` stays put, which is the shape this check
  polls with (`time.time()+300` recomputed per probe) and the one shape no suite covered;
* `tests/all/service_map_sdk_client_walk.rs` — the same rule over an AWS SDK client's own paginator;
* `tests/all/service_map_across_the_destination_pin.rs` — the same rule across the account
  trace-segment destination state this check's pinning helper leaves behind; and
* `tests/all/telemetry_source_is_no_part_of_a_derived_read.rs` — no read derived from the stored
  segment documents reports a value that only ever identified a telemetry reporting source.

What the recorded unit still reports is `Check timed out after 60.0s`, and that is arithmetic in the
harness rather than a response difference, as the four earlier cycles of this same check id and key
measured against the BOOTED emulator (`issues/things-that-now-work/20261120T135946Z-…`,
`20261125T193309Z-…`, `20261204T114033Z-…`, `20261207T173140Z-…`): the presence poll is satisfied by
its first read, +0.015 s after the ingest answered, and the absence watch the check then enters owes
2 s of sleeping per re-check — the key's own fingerprint is `time.sleep(2)`, the frame the harness
cut the check off in — for 60.0 s of wall clock against a 60.0 s replay ceiling. No status, error
code, error message or body this service can answer buys the check its verdict; against AWS the same
check spent 25-65 s on the presence poll alone, before that watch began.

No status, error code or error message diverges, so there is no refusal to refine: the cause is
declined as the per-run value it is, and what landed is the test row set for the one part of the
check's sequence no suite pinned.
