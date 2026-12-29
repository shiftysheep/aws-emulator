Issue-Source: trace-sweep-divergence
Issue-Trace: codeguruprofiler-read-only-analysis-paths
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeguruprofiler-read-only-analysis-paths
Issue-Shape-Id: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Key: codeguru-profiler|BatchGetFrameMetricData|2xx->2xx|$.endTimes[*]
Issue-Key: codeguru-profiler|BatchGetFrameMetricData|2xx->2xx|$.frameMetricData[*].values[*]
Issue-Finder-Service: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Trace-Services: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Commit: ba6e812c2a13d4a388f4eaa000b2e48a48b53f2b

# BatchGetFrameMetricData emits one time step too many: endTimes and values padded with a trailing boundary

> _Note: this issue was identified against the code base at commit `ba6e812c2a13d4a388f4eaa000b2e48a48b53f2b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetFrameMetricData

## Description
Cause 1 of 1: the time-step enumeration behind BatchGetFrameMetricData walks one resolution boundary past the end of the requested range, so the response's `endTimes` list — and every per-frame `values` list sized from it — carries exactly one element more than AWS returns for the same [startTime, endTime] range at the same resolution (fixture codeguruprofiler-read-only-analysis-paths, step task#3).

AWS: Smithy codeguruprofiler BatchGetFrameMetricData — POST /profilingGroups/{profilingGroupName}/frames/-/metrics, HTTP 200; input `startTime`/`endTime` (httpQuery, timestamp date-time), `period`, `targetResolution` (AggregationPeriod); output members `startTime`, `endTime`, `resolution`, `endTimes` (ListOfTimestamps, required), `unprocessedEndTimes` (required), `frameMetricData` (required). `endTimes` is the list of time steps of the returned series, each one `resolution` apart, and `frameMetricData[*].values` is positionally parallel to it — index i of every `values` array is the measurement for `endTimes[i]`, so the two lists always have the SAME length and that length is fixed by the requested range and resolution, not by how much data happens to be aggregated. Recorded behavior: for the replayed request AWS answers 200 with an `endTimes` series of N steps (the fixture's recorded series ends at index N-1) and each `frameMetricData` entry carrying exactly N `values`; it does not emit a step beyond the last boundary of the requested range.

Emulator: for the identical request the emulator also answers 200 and matches `resolution`, `unprocessedEndTimes`, `startTime`/`endTime` and the order of `frameMetricData`, but appends ONE extra trailing time step that AWS does not return — the replay reports `$.endTimes[12]: extra (expected None, got {'value': '2026-12-28T11:30:00.000Z'})` where the recording's series stops at index 11, and correspondingly `$.frameMetricData[0].values[12]: extra`, the padded tail value being null. The timestamp itself is this run's clock value and is not the requirement; the requirement is the COUNT — the emulator produces one step more than the range/resolution arithmetic AWS uses. Hypothesis: the boundary condition of the enumeration loop is inclusive on the step AFTER the final boundary (it advances past endTime before testing), yielding floor((endTime-startTime)/resolution)+2 steps instead of AWS's count.

Note: open issue 20261227T211806Z-codeguruprofiler-batchgetframemetricdata-omits-the-final-time-step-endtime-treated.md reports the OPPOSITE off-by-one for this same enumeration (one step too FEW, endTime treated as exclusive) from the behavioral corpus; it does not carry this fixture's replay key and does not cover this wire divergence. Whatever change closes that issue must land the inclusive end boundary WITHOUT over-running it, or the two findings will keep trading places; both must end up at AWS's exact step count.

Why: a client plotting or aligning a frame-metric series indexes `frameMetricData[i].values` positionally against `endTimes[i]` and often pre-sizes its series from the range it asked for. Against the emulator every series is one bucket longer than the window requested, so the caller is handed a trailing step outside its own range whose value is null — a dashboard renders a phantom final data point, a consumer that zips the series against its own evenly spaced buckets runs off the end, and any caller asserting that the last `endTimes` entry is the last boundary of the requested range reads a timestamp past `endTime`.

Fix: the BatchGetFrameMetricData handler's time-step enumeration — the loop that walks resolution boundaries across [startTime, endTime] and sizes each `frameMetricData[*].values` vector from that walk — must emit exactly the boundaries that fall within the requested range and stop there, and must size every per-frame `values` array to that same length so the two stay parallel.

Traces: codeguruprofiler-read-only-analysis-paths#task#3.

## Evidence
Fixture codeguruprofiler-read-only-analysis-paths, step task#3, operation BatchGetFrameMetricData (verdict: mismatch).

Status: expected 200, got 200 — the envelope matches; only the body's series length diverges.

Replay detail, verbatim:
  $.endTimes[12]: extra (expected None, got {'value': '2026-12-28T11:30:00.000Z'})
  $.frameMetricData[0].values[12]: extra (expected None, got None)

Expected (recorded AWS): `endTimes` has 12 entries (indices 0..11) and each `frameMetricData[*].values` has 12 entries; there is no index 12.
Actual (emulator): `endTimes` has 13 entries — one extra resolution boundary appended past the end of the recorded series — and `frameMetricData[0].values` is padded to 13 with a trailing null to match.

All other asserted members of the response (`resolution`, `unprocessedEndTimes`, `startTime`, `endTime`, the identity and ordering of the `frameMetricData` entries, and values at indices 0..11) agree with the recording. The divergence is exactly one surplus trailing step, i.e. an off-by-one in the step enumeration, not a difference in any sampled measurement.

## Steps to Reproduce
1. Replay fixture codeguruprofiler-read-only-analysis-paths against the emulator and stop at step task#3.
2. Equivalently, by hand: CreateProfilingGroup with a unique name, ConfigureAgent for it, PostAgentProfile a valid JSON agent profile for a boundary-aligned window, then poll GetProfile(period='PT5M', accept='application/json') until the aggregated profile exists.
3. Call BatchGetFrameMetricData(profilingGroupName, startTime=S, endTime=E, targetResolution=R, frameMetrics=[...]) for the read-only analysis window the fixture uses.
4. Compare len(response['endTimes']) against the number of R-spaced boundaries in [S, E]: the emulator returns one more than the recording (13 vs 12 for this fixture) and the surplus stamp lies past the end of the recorded series.
5. Compare len(response['frameMetricData'][0]['values']) against len(response['endTimes']): both are inflated by the same one element, the extra tail value being null.
