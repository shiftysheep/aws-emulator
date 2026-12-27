Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.telemetry-only-host-absent-from-service-graph
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.telemetry-only-host-absent-from-service-graph|run#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: d6d11dbc251276d30c0f3551907c3c2c8feccae5

# xray: GetServiceGraph never reports a node for a service whose segment PutTraceSegments just accepted, so the service map stays empty

> _Note: this issue was identified against the code base at commit `d6d11dbc251276d30c0f3551907c3c2c8feccae5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetServiceGraph

## Description
ONE net-new root cause in the X-Ray service (the failing check carries SERVICES = ['xray']; the suite report lists it under '### xray'). The xray service is bootstrapped and answering (201/205 xray checks pass in this run, bootstrap_signal false), so this is a fidelity defect, not a bootstrap gap. The check is NOT marked ALREADY FILED and NOT marked OWNED in the replay report.

RELATED, NOT COVERING: 20261025T043615Z-xray-3-net-new-behavioral-root-causes-getservicegraph.md (open) describes the same shape as its Cause 1 and lists this check id in its Issue-Trace-Ids, but it was filed against a different corpus (Issue-Corpus: simparity-behavioral-ga-prod-v1) and its replay key for this check (`xray.telemetry-only-host-absent-from-service-graph|run#16|Timeout|time.sleep(20)`) does not match the check as replayed here (the poll now sleeps `interval_s` inside `_poll_until`), which is why the suite did not mark this failure OWNED by it. A fixer closing that issue should close this one with it. 20261022T142349Z-xray-x-ray-group-and-trace-segment-destination-responses.md covers the trace-segment-destination singleton, not graph content.

Cause 1 of 1: GetServiceGraph never produces a service-graph node for a service name that appears in a segment document PutTraceSegments has just accepted.
AWS: Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json) models GetServiceGraph as POST /ServiceGraph, success 200, required StartTime/EndTime, output Services -> ServiceList of Service{Name, Names, Type, State, Edges, SummaryStatistics, ...} with NextToken pagination (paginated: items=Services); its only modelled errors are InvalidRequestException (400) and ThrottledException (429). PutTraceSegments is POST /TraceSegments, 200, returning UnprocessedTraceSegments; PutTelemetryRecords is POST /TelemetryRecords, 200, with an empty output. The model does not state the derivation, so for the projection itself this is recorded behavior only: a segment submitted via PutTraceSegments makes its `name` observable in GetServiceGraph for any window containing the segment's start_time/end_time — either as a node's Name or as an entry of some node's Names alias list — while a host that only called PutTelemetryRecords (EC2InstanceId/Hostname/ResourceARN) never becomes a node, because the telemetry and trace pipelines are separate.
Emulator: PutTraceSegments accepted the segment (the check asserts UnprocessedTraceSegments == [] before polling, and that assertion passed) and PutTelemetryRecords answered HTTP 200, but a fully paginated GetServiceGraph walk over [now-600s, now+300s] (up to 30 pages, collecting every Services[*].Name and every Services[*].Names[*]) never contains the submitted segment's `name`. The check is cut off inside that poll — its own budget is 900 s — at the harness's 60 s replay ceiling, reported as `Check timed out after 60.0s`. Because the node never appears, the contrast half of the check (the telemetry-only hostname must stay absent) is never even reachable, so the emulator's telemetry/trace separation is unverifiable too.
Why: the service map is the primary aggregate read of X-Ray. A client that submits segments and then reads GetServiceGraph to discover topology, latency and fault statistics sees a graph that does not contain its own services, so every console service-map view, dependency discovery, and alarm or agent built on the map is blind; worse, an empty Services list is indistinguishable from 'no traffic in this window', so a client cannot tell a missing projection from an idle service and will silently conclude nothing was traced.
Fix: derive the service-graph projection from the stored segment documents in the GetServiceGraph handler and the segment/service index it reads — nodes keyed by the segment `name`, with Names/Type/State/Edges/SummaryStatistics populated from the segments in the requested window, and telemetry records deliberately excluded from node creation (services/service-com-amazonaws-xray-awsxray/src/ops/get_service_graph.rs plus the trace/segment state it reads).
Traces: xray.telemetry-only-host-absent-from-service-graph.

## Evidence
Cause 1 — xray.telemetry-only-host-absent-from-service-graph, suite verdict `mismatch`, Error: 'Check timed out after 60.0s'.

Sequence the check performs (all pre-poll assertions passed):
1. `_pin_trace_segment_destination(ctx, "XRay")` — settles the account-wide trace-segment destination on XRay/ACTIVE.
2. `xray.put_trace_segments(TraceSegmentDocuments=[json.dumps({id: <16 hex>, name: 'sim2real-behav-xray-traced-<6 hex>', trace_id: '1-<8 hex>-<24 hex>', start_time: now-1.5, end_time: now, http: {request: {method: 'GET', url: 'https://example.invalid/traced'}, response: {status: 200}}})])` — asserted `UnprocessedTraceSegments == []`; this held, so the segment was accepted.
3. `xray.put_telemetry_records(EC2InstanceId='i-<17 hex>', Hostname='sim2real-behav-xray-telonly-<6 hex>', ResourceARN='*', TelemetryRecords=[{Timestamp, SegmentsReceivedCount: 5, SegmentsSentCount: 5, SegmentsSpilloverCount: 0, SegmentsRejectedCount: 0}])` — asserted HTTPStatusCode == 200; this held.
4. `_poll_until(lambda: _graph_names(xr, now-600, time.time()+300), lambda names: traced_name in names, timeout_s=900, interval_s=15, description='the traced service present in the service graph')`, where `_graph_names` pages `get_service_graph(StartTime=..., EndTime=..., NextToken=...)` up to 30 pages and unions every `Services[*].Name` and every `Services[*].Names[*]`.

Expected (recorded AWS behavior): the traced service name is present among those graph names for a window containing the segment. Actual (emulator): the predicate is never satisfied; the check is cut off inside the poll at the 60 s harness ceiling, never reaching the absence assertion `telemetry_only_name not in graph_names` nor the 240 s grace re-check loop.

The destination pin is not what consumed the budget: the other xray checks in this run that use the identical `_pin_trace_segment_destination(ctx, "XRay")` helper pass (xray scored 201/205), so the destination settled ACTIVE and the unmet condition is graph content.

The only values in the above that are per-run (the generated service names, segment id, trace id, instance id, and the wall-clock window) are not part of the requirement; the requirement is that ANY segment accepted by PutTraceSegments yields a GetServiceGraph node for its `name`, and that a PutTelemetryRecords-only host yields none.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite (it builds and boots the emulator); confirm bootstrap_signal is false and xray answers (201/205 xray checks pass).
2. Settle the account trace-segment destination on XRay: xray.update_trace_segment_destination(Destination='XRay') and poll xray.get_trace_segment_destination() until Status == 'ACTIVE'.
3. Submit one segment: xray.put_trace_segments(TraceSegmentDocuments=[json of {"id": "<16 hex>", "name": "svc-probe", "trace_id": "1-<8 hex>-<24 hex>", "start_time": now-1.5, "end_time": now, "http": {"request": {"method": "GET", "url": "https://example.invalid/traced"}, "response": {"status": 200}}}]). Observe UnprocessedTraceSegments == [] (the segment is accepted).
4. Submit telemetry only for a second host: xray.put_telemetry_records(EC2InstanceId='i-<17 hex>', Hostname='svc-telonly', ResourceARN='*', TelemetryRecords=[{Timestamp: now, SegmentsReceivedCount: 5, SegmentsSentCount: 5, SegmentsSpilloverCount: 0, SegmentsRejectedCount: 0}]). Observe HTTP 200.
5. Page xray.get_service_graph(StartTime=now-600s, EndTime=now+300s), following NextToken, and collect every Services[*].Name and Services[*].Names[*]. Observe 'svc-probe' is never present (expected: a node named 'svc-probe', within about a minute on real AWS), and consequently the intended contrast — 'svc-telonly' absent while 'svc-probe' present — cannot be observed at all.
6. Re-replay xray.telemetry-only-host-absent-from-service-graph to confirm the fix: it must find the traced name in the graph and then keep finding the telemetry-only host absent through its grace loop.
