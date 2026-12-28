Issue-Source: trace-sweep-divergence
Issue-Trace: xray-get-insight-summaries-window
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: xray-get-insight-summaries-window xray-insights-investigation get-sampling-targets-statistics-document-count-edge
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray|GetInsightSummaries|2xx->4xx|$.InsightSummaries
Issue-Key: xray|GetInsightSummaries|2xx->4xx|status
Issue-Key: xray|GetSamplingTargets|2xx->2xx|$.SamplingTargetDocuments[*].Interval
Issue-Key: xray|GetSamplingTargets|2xx->2xx|$.SamplingTargetDocuments[*].ReservoirQuota
Issue-Key: xray|GetSamplingTargets|2xx->2xx|$.SamplingTargetDocuments[*].ReservoirQuotaTTL
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 077982bf9c848fcf6fec2bee51b304c4ab631621

# xray: 2 net-new causes — GetInsightSummaries refuses a request AWS answers 200, and GetSamplingTargets reports a reservoir quota AWS omits

> _Note: this issue was identified against the code base at commit `077982bf9c848fcf6fec2bee51b304c4ab631621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInsightSummaries

## Description
Two distinct net-new root causes in the X-Ray read path of services/service-com-amazonaws-xray-awsxray, both from wire fixture replay (simparity-wire-aws-v1, emulator_up true, bootstrap_signal false, 5 mismatched steps of 430). Neither carries a stub_path nor an owned_by in the replay report. The two other xray divergences in the same replay (GetGroups Default-group ARN, CreateGroup InsightsConfiguration.NotificationsEnabled) ARE owned by the open issue 20261022T142349Z-xray-x-ray-group-and-trace-segment-destination-responses.md and are deliberately NOT re-filed here; that issue covers neither cause below.

Cause 1 of 2: GetInsightSummaries refuses with InvalidRequestException (HTTP 400) a request AWS answers with HTTP 200 and an empty insight listing.
AWS: GetInsightSummaries is a read — "Retrieves the summaries of all insights in the specified group matching the provided filter values" — and an account with no insight matching the request is answered HTTP 200 with InsightSummaries present and EMPTY (`[]`) and no NextToken, not refused. Recorded behavior: the two recordings both show status 200 with `InsightSummaries: []` for the request they issue. Smithy: GetInsightSummaries -> GetInsightSummariesResult{InsightSummaries: InsightSummaryList, NextToken}, http POST /InsightSummaries code 200; the only client error it models is InvalidRequestException ("The request is missing required parameters or has invalid parameters", HTTP 400), i.e. a refusal is reserved for a request that is actually malformed. The input members GroupARN (len 1..400) and GroupName (len 1..32) are each documented "Required if the <other> isn't provided", and StartTime/EndTime are documented "can't be more than 30 days old" — nothing in the model makes the request these fixtures send invalid.
Emulator: answers HTTP 400 and serves no body members at all — `status: expected 200, got 400` and `$.InsightSummaries: missing (expected [], got None)`. The handler refuses the request through its own `refuse(...)` helper, which emits InvalidRequestException with a message of the emulator's choosing; it performs three pre-lookup refusals before it ever scans the insight map: (a) a group-selector gate that demands EXACTLY ONE of GroupName/GroupARN and refuses a request naming neither AND one naming both, (b) the crate's window order/future-skew check, and (c) a 30-day lookback bound applied to BOTH StartTime and EndTime via validate_window_lookback(member, at, now, MAX_INSIGHT_LOOKBACK_DAYS), refusing with "<member> parameter cannot be earlier than 30 days ago". Hypothesis: the selector gate is the one firing, since AWS answers an unscoped (or doubly-scoped) GetInsightSummaries with an empty 200 rather than a refusal; the replay detail reports only the status and the missing InsightSummaries, so the refusal's error code is the modeled InvalidRequestException and its message is whichever of the above sentences the gate produced.
Why: a client polling for insights over a group (or account-wide) gets a hard client error instead of "no insights yet". The AWS SDKs surface InvalidRequestException as a non-retryable request bug, so a dashboard or an incident-automation loop that AWS would simply show as empty aborts, and the paginator never runs; the 400 also carries no InsightSummaries member at all, so even an error-tolerant caller reading the body gets null where AWS gives an empty list.
Fix: the pre-lookup validation in the GetInsightSummaries handler (services/service-com-amazonaws-xray-awsxray/src/ops/get_insight_summaries.rs — the find_group selector gate and the validate_window_lookback loop before the insight scan) must stop refusing requests AWS accepts, and the operation must answer 200 with InsightSummaries = [] when nothing matches.
Traces: xray-get-insight-summaries-window#task#2 (representative) and xray-insights-investigation#task#2 — the same refusal, 2 affected steps.

Cause 2 of 2: GetSamplingTargets invents a ReservoirQuota of zero, a ReservoirQuotaTTL and an Interval on a target document where AWS omits all three.
AWS: when X-Ray allocates the reporting service no share of a rule's reservoir, the SamplingTargetDocument it answers carries only the rule's identity and rate — RuleName and FixedRate — and OMITS ReservoirQuota, ReservoirQuotaTTL and Interval entirely; the service then samples at the rule's fixed rate and keeps its existing reporting cadence. Recorded behavior only: Smithy models SamplingTargetDocument{RuleName: String, FixedRate: Double (default 0), ReservoirQuota: NullableInteger, ReservoirQuotaTTL: Timestamp, Interval: NullableInteger, SamplingBoost} with every quota member optional and no default, so the model does not state when they appear; the recording for this call fixes it — all three absent, HTTP 200.
Emulator: answers HTTP 200 but fills all three in — `$.SamplingTargetDocuments[0].ReservoirQuota: type_mismatch (expected None, got 0)`, `$.SamplingTargetDocuments[0].ReservoirQuotaTTL: type_mismatch (expected None, got <epoch seconds>)`, `$.SamplingTargetDocuments[0].Interval: type_mismatch (expected None, got 10)`. The handler deliberately distinguishes "the pool has been divided and your share is nothing" from "no division yet" by serializing a quota of 0 (with the TTL and the fixed 10-second interval hung off it), where the recording shows AWS serializes neither state's members.
Why: the X-Ray SDK/daemon sampler reads ReservoirQuota as the number of requests per second it may take from the reservoir and ReservoirQuotaTTL as how long that grant lasts, and takes Interval as its new reporting cadence. Receiving a present-but-zero quota with a live TTL makes a sampler treat itself as holding an (empty) grant until the TTL expires instead of falling back to the rule's fixed-rate behavior AWS's omission selects, and the injected Interval overwrites the cadence AWS leaves the service to keep — so sampling decisions and the GetSamplingTargets poll rate both drift from AWS for every reporting client.
Fix: the SamplingTargetDocument construction in the GetSamplingTargets handler (services/service-com-amazonaws-xray-awsxray/src/ops/get_sampling_targets.rs, the `targets.push(AnsweredTarget { ... })` arm around lines 336-358, where `reservoir_quota`, `reservoir_quota_ttl` and `interval` are set from `entry.share`) — a share that comes to nothing must leave all three members absent rather than emitting 0 / a TTL / the 10-second interval.
Traces: get-sampling-targets-statistics-document-count-edge#task#4 (1 affected step).

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, bootstrap_signal false, steps_total 430, steps_passed 425, steps_mismatched 5, divergence_count 4, score_pct 98.8.

Cause 1 — divergence_key `service=xray|GetInsightSummaries|status=200->400|keys=$.InsightSummaries,status`, verdict mismatch, fixture xray-get-insight-summaries-window step task#2 (affected also xray-insights-investigation#task#2, affected_count 2), stub_path empty, owned_by empty:
  status: expected 200, got 400
  $.InsightSummaries: missing (expected [], got None)
Expected: HTTP 200 with InsightSummaries = [] (fixed: the 200 status and an InsightSummaries member present; variable: the list's contents, empty here because the account holds no matching insight). Actual: HTTP 400 InvalidRequestException with no InsightSummaries member.

Cause 2 — divergence_key `service=xray|GetSamplingTargets|status=200->200|keys=$.SamplingTargetDocuments[0].Interval,$.SamplingTargetDocuments[0].ReservoirQuota,$.SamplingTargetDocuments[0].ReservoirQuotaTTL`, verdict mismatch, fixture get-sampling-targets-statistics-document-count-edge step task#4, affected_count 1, stub_path empty, owned_by empty:
  $.SamplingTargetDocuments[0].Interval: type_mismatch (expected None, got 10)
  $.SamplingTargetDocuments[0].ReservoirQuota: type_mismatch (expected None, got 0)
  $.SamplingTargetDocuments[0].ReservoirQuotaTTL: type_mismatch (expected None, got 1798392587)
Expected: the target document for the reported rule carries RuleName and FixedRate only — ReservoirQuota, ReservoirQuotaTTL and Interval all absent. Actual: ReservoirQuota 0, a ReservoirQuotaTTL of now + the emulator's allocation TTL (the 1798392587 in the diff is this run's clock, not a requirement), and Interval 10 (the emulator's SAMPLING_TARGET_INTERVAL_SECONDS). The status matched at 200 in this step; only the invented members diverge.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus (trace set simparity-wire-aws-v1); emulator_up true, bootstrap_signal false.
2. Cause 1: issue the GetInsightSummaries call the fixture records (POST /InsightSummaries with its StartTime/EndTime window and its group selector) against a fresh account that holds no insight — expect HTTP 200 with InsightSummaries = [] and no NextToken; observe HTTP 400 InvalidRequestException with no InsightSummaries member. Fixtures: xray-get-insight-summaries-window step task#2, xray-insights-investigation step task#2 (after its setup#1 CreateGroup).
3. Cause 2: replay the GetSamplingTargets call of get-sampling-targets-statistics-document-count-edge step task#4 (POST /SamplingTargets carrying the fixture's SamplingStatisticsDocuments) and read SamplingTargetDocuments[0] — expect RuleName and FixedRate only, with ReservoirQuota, ReservoirQuotaTTL and Interval all absent; observe ReservoirQuota 0, a ReservoirQuotaTTL one allocation-TTL ahead of the clock, and Interval 10.
4. Re-replay the fixture steps named in Issue-Trace/Issue-Step and in Issue-Trace-Ids (both causes) to confirm the fix; closing one cause does not close the other.
