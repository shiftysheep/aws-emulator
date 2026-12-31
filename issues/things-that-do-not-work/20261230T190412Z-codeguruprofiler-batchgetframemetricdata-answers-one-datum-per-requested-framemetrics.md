Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeguruprofiler.batch-get-frame-metric-data-duplicate-entries-answered-once
Issue-Shape-Id: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Key: codeguruprofiler.batch-get-frame-metric-data-duplicate-entries-answered-once|run#21|AssertionError|assert answered == [wall, runnable, cold], (
Issue-Finder-Service: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Trace-Services: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Commit: 854acf3db73abde400e0de4d0d04523887037854

# codeguruprofiler: BatchGetFrameMetricData answers one datum per REQUESTED frameMetrics element, repeating duplicate entries instead of one answer per distinct entry in first-seen order

> _Note: this issue was identified against the code base at commit `854acf3db73abde400e0de4d0d04523887037854`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetFrameMetricData

## Description
Cause 1 of 1: BatchGetFrameMetricData does not collapse repeated frame-metric entries — it emits frameMetricData positionally, one datum per element of the request's frameMetrics list, so a batch that names the same (frameName, type, threadStates) triple more than once is answered that many times.

AWS: a frame-metric batch identifies the metrics it asks about; the answer carries one FrameMetricDatum per DISTINCT metric, in the order each distinct metric first appears in the request, and a repeated entry adds no extra datum. Smithy: BatchGetFrameMetricData input frameMetrics -> FrameMetrics (list of FrameMetric{frameName required, type required (MetricType), threadStates required}); output frameMetricData -> FrameMetricData (required, list of FrameMetricDatum{frameMetric required, values required}), endTimes/unprocessedEndTimes/resolution required; 200 on success, errors ValidationException(400)/ResourceNotFoundException(404)/ThrottlingException(429)/InternalServerException(500). The model places no @uniqueItems on FrameMetrics and no documented de-duplication rule, so the one-answer-per-distinct-metric rule is recorded behavior only: the recording shows a request of 5 elements naming 3 distinct metrics answered with exactly 3 data, in first-seen order, each with its own share. No error is involved — the recorded call succeeds with 200.

Emulator: the same request is answered with 5 data, echoing the request list verbatim including both duplicates: [apply/WALL_TIME, apply/RUNNABLE, apply/WALL_TIME, archive/RUNNABLE, apply/RUNNABLE] where [apply/WALL_TIME, apply/RUNNABLE, archive/RUNNABLE] is owed. The handler loops `for metric in metrics` and pushes one FrameMetricDatum per element (services/service-com-amazonaws-codeguruprofiler-codeguruprofiler/src/ops/batch_get_frame_metric_data.rs, frame_metric_data at lines 643-701, call site line 895), with no distinct-metric key anywhere between input validation (lines 787-816) and the response assembly (lines 921-936).

Why: a client that zips frameMetricData against the metrics it asked about reads the series by position and, with duplicates present, pairs each series with the wrong metric from the point of the first repeat onward; a client that indexes the answer by the distinct metric finds more entries than metrics and either overwrites or double-counts a frame's share. The repeated series also multiplies the response's size and the tally work for no added information, and it makes the response shape depend on how a caller happened to spell its batch rather than on what it asked about.

Fix: the frame-metric answer assembly of the BatchGetFrameMetricData handler (frame_metric_data and its caller in services/service-com-amazonaws-codeguruprofiler-codeguruprofiler/src/ops/batch_get_frame_metric_data.rs) must key requested metrics by their identity — frameName, type, and the threadStates set — keeping the first occurrence's position and dropping later repeats, so frameMetricData holds exactly one datum per distinct requested metric in first-seen order. Note the previously filed open issue 20261229T132203Z-codeguruprofiler-2-net-new-causes-batchgetframemetricdata-s-endtimes.md also names this check id, but it covers the endTimes step count and the open-window GetProfile gate; this check now gets past both of those and fails on the duplicate-entry answer, which neither cause covers.

Traces: codeguruprofiler.batch-get-frame-metric-data-duplicate-entries-answered-once.

## Evidence
Check codeguruprofiler.batch-get-frame-metric-data-duplicate-entries-answered-once, assertion at line 117:

Request: BatchGetFrameMetricData(profilingGroupName=<group>, startTime=<bucket-10min>, endTime=<bucket+10min>, targetResolution=PT5M, frameMetrics=[wall, runnable, wall, cold, runnable]) where wall={frameName: 'ledger.Posting.apply', type: 'AggregatedRelativeTotalTime', threadStates: ['WALL_TIME']}, runnable={frameName: 'ledger.Posting.apply', type: 'AggregatedRelativeTotalTime', threadStates: ['RUNNABLE']}, cold={frameName: 'ledger.Posting.archive', type: 'AggregatedRelativeTotalTime', threadStates: ['RUNNABLE']}.

Expected frameMetricData[*].frameMetric == [wall, runnable, cold] (3 data; one per distinct entry, first-seen order).

Actual frameMetricData[*].frameMetric == [{'frameName': 'ledger.Posting.apply', 'threadStates': ['WALL_TIME'], 'type': 'AggregatedRelativeTotalTime'}, {'frameName': 'ledger.Posting.apply', 'threadStates': ['RUNNABLE'], 'type': 'AggregatedRelativeTotalTime'}, {'frameName': 'ledger.Posting.apply', 'threadStates': ['WALL_TIME'], 'type': 'AggregatedRelativeTotalTime'}, {'frameName': 'ledger.Posting.archive', 'threadStates': ['RUNNABLE'], 'type': 'AggregatedRelativeTotalTime'}, {'frameName': 'ledger.Posting.apply', 'threadStates': ['RUNNABLE'], 'type': 'AggregatedRelativeTotalTime'}] (5 data — the request list echoed verbatim).

AssertionError: "expected one answer per distinct entry in first-seen order, got [...]". HTTP status was 200 in both cases; this is a response-shape divergence, not a refusal.

Source confirming the rule: frame_metric_data() iterates the request list (`for metric in metrics { ... data.push(FrameMetricDatum { frame_metric: metric.clone(), ... }) }`) in services/service-com-amazonaws-codeguruprofiler-codeguruprofiler/src/ops/batch_get_frame_metric_data.rs lines 663-700; the vector is pre-sized from metrics.len() at line 662.

## Steps to Reproduce
1. CreateProfilingGroup(profilingGroupName=<g>, tags={...}).
2. ConfigureAgent(profilingGroupName=<g>, fleetInstanceId=<id>).
3. PostAgentProfile(profilingGroupName=<g>, contentType=application/json, agentProfile={"start": <bucket start ms>, "end": <now ms>, "callgraph": {"counts": {"RUNNABLE": 40, "WALL_TIME": 25}, "children": {"ledger.Posting.apply": {"counts": {"RUNNABLE": 10, "WALL_TIME": 5}}}}}).
4. Poll GetProfile(profilingGroupName=<g>, period=PT5M, accept=application/json) until it returns.
5. BatchGetFrameMetricData(profilingGroupName=<g>, startTime=<bucket-10min>, endTime=<bucket+10min>, targetResolution=PT5M, frameMetrics=[A, B, A, C, B]) with three distinct FrameMetric triples A, B, C.
6. Count frameMetricData: 5 data are returned (the request list echoed, duplicates included); 3 are owed — one per distinct triple, in the order A, B, C first appear.
