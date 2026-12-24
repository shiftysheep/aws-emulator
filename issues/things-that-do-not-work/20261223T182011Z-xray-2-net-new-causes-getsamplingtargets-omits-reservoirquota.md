Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.sampling-reservoir-quota-allocated-from-reported-statistics xray.e2e-sampling-rule-drives-target-allocation xray.get-insight-summaries-start-older-than-30-days-rejected
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.sampling-reservoir-quota-allocated-from-reported-statistics|run#32|AssertionError|assert "ReservoirQuota" in second_client, (
Issue-Key: xray.e2e-sampling-rule-drives-target-allocation|run#39|KeyError|assert fresh_target["ReservoirQuota"] == 0, (
Issue-Key: xray.get-insight-summaries-start-older-than-30-days-rejected|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {got!r}")
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: f24573a032667fa7bf2b96953210c4cf739eba4c

# xray: 2 net-new causes — GetSamplingTargets omits ReservoirQuota instead of granting 0 to a client with no share, and GetInsightSummaries accepts a StartTime older than 30 days

> _Note: this issue was identified against the code base at commit `f24573a032667fa7bf2b96953210c4cf739eba4c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSamplingTargets

## Description
Two distinct root causes in the X-Ray emulator, both grounded in failing behavioral checks of the xray service. Neither is marked ALREADY FILED or OWNED in the replay report, and no open xray issue carries them (the closest open issues — 20261218T085055Z-xray-getservicegraph-never-derives-a-node-for-a.md, 20261218T211345Z-xray-gettracesummaries-pages-by-result-count-instead-of.md and 20261221T064357Z-xray-x-ray-sampling-rule-string-length-constraints-unenforced.md — concern the service graph, trace-summary paging and sampling-rule string length, not sampling-target allocation or insight windows).

Cause 1 of 2: GetSamplingTargets omits ReservoirQuota entirely for a reporting client whose share of the reservoir is zero.
AWS: Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json) models SamplingTargetDocument with members RuleName, FixedRate, ReservoirQuota (NullableInteger — 'The number of requests per second that X-Ray allocated for this service'), ReservoirQuotaTTL and Interval. The documented allocation contract is that X-Ray computes a per-rule reservoir allocation cycle over the statistics clients report: before the first cycle has run for a rule, a target document legitimately carries no ReservoirQuota; once a rule HAS an active allocation cycle, every client that reports against that rule is told its share, and a client holding no claim on an already fully allocated reservoir is told its share is zero — ReservoirQuota present with value 0, not an absent member. The reservoir is zero-sum per rule: the sum of ReservoirQuota handed to all reporting clients never exceeds the rule's ReservoirSize. Recorded behavior confirms this: after the sole client of a ReservoirSize=5 rule has been granted the whole reservoir under an unexpired TTL, a second client reporting RequestCount=0 receives a target document that contains ReservoirQuota=0, and in the deleted-rule case a brand-new client that never reported to the rule also receives ReservoirQuota=0.
Emulator: once a quota HAS been granted for a rule, a second/brand-new client reporting against the same rule is handed a target document with ONLY RuleName and FixedRate — ReservoirQuota (and ReservoirQuotaTTL) are absent. Replay shows the target document as {'RuleName': <rule>, 'FixedRate': 0.1} where 'ReservoirQuota': 0 is required, and the second check raises KeyError: 'ReservoirQuota' reading the same member off the brand-new client's target. The emulator thus serves 'quota not yet computed' and 'your share is zero' as the same wire shape.
Why: the X-Ray SDK distinguishes these two states. An absent ReservoirQuota means 'no allocation yet', so the client keeps BORROWING one request per second from the rule's reservoir instead of honouring a zero allocation; a second client therefore oversamples and the per-rule reservoir is exceeded, the exact invariant the allocation algorithm exists to hold. A client can also never observe that its allocation went to zero, so it never falls back to FixedRate-only sampling.
Fix: the GetSamplingTargets handler's reservoir-allocation/target-document construction (and the sampling state that tracks, per rule, whether an allocation cycle has run and how much of ReservoirSize is already claimed): when a rule has an active allocation cycle, always emit ReservoirQuota — 0 when the requesting client's share is nothing — together with a future ReservoirQuotaTTL and a positive Interval; keep it omitted only on the first report that precedes the rule's first cycle.
Traces: xray.sampling-reservoir-quota-allocated-from-reported-statistics (AssertionError: once a rule has an active allocation cycle every reporting client must be told its share, even when that share is zero: {'RuleName': 'sim2real-bh-xr5-...', 'FixedRate': 0.1}); xray.e2e-sampling-rule-drives-target-allocation (KeyError: 'ReservoirQuota' on the fresh client's target document, where 0 was expected).

Cause 2 of 2: GetInsightSummaries does not enforce the 30-day lookback bound and answers 200 for an out-of-range StartTime.
AWS: Smithy models GetInsightSummaries with required StartTime/EndTime timestamps and the client error InvalidRequestException (errorKind client, HTTP 400). GetInsightSummaries looks back at most 30 days from now: a window starting 29 days ago is answered normally (an empty InsightSummaries list when no insight falls in it), and a window starting earlier than 30 days ago is REFUSED. Recorded behavior: HTTP 400, Error.Code 'InvalidRequestException', Error.Message 'StartTime parameter cannot be earlier than 30 days ago' — the whole message is fixed text for this error class, with no variable parts taken from the request.
Emulator: the same call with StartTime 31 days in the past succeeds — HTTP 200 with body {'InsightSummaries': []} and no error — so the out-of-range window is silently treated as an empty result.
Why: a client cannot tell 'no insights in this window' from 'this window is not queryable'. Code that walks back over time (or that relies on the refusal to clamp its own window) reads the empty list as a factual answer about a period X-Ray never searched, and insight-gap detection built on it reports no insights where real AWS forces the caller to narrow the range.
Fix: input validation of the GetInsightSummaries handler — reject StartTime earlier than 30 days before now with InvalidRequestException / HTTP 400 and exactly that message, before any result lookup; leave a 29-day-old window answered as today.
Traces: xray.get-insight-summaries-start-older-than-30-days-rejected (AssertionError: the call was expected to be refused but succeeded: HTTPStatusCode 200, {'InsightSummaries': []}).

## Evidence
Cause 1 — xray.sampling-reservoir-quota-allocated-from-reported-statistics:
  Expected (AWS): after the sole client of the ReservoirSize=5 rule holds ReservoirQuota=5 under an unexpired TTL, a second client reporting RequestCount=0/SampledCount=0 gets a target document containing ReservoirQuota=0 (and the sum across clients stays <= ReservoirSize).
  Actual (emulator): SamplingTargetDocuments[0] == {'RuleName': 'sim2real-bh-xr5-<id>', 'FixedRate': 0.1} — ReservoirQuota absent.
Cause 1 — xray.e2e-sampling-rule-drives-target-allocation:
  Expected (AWS): a brand-new client reporting against the (now deleted) rule is still handed a target, with UnprocessedStatistics empty and ReservoirQuota == 0 because the whole reservoir is already claimed.
  Actual (emulator): the target document has no ReservoirQuota member at all — the check reading fresh_target['ReservoirQuota'] raises KeyError: 'ReservoirQuota'.

Cause 2 — xray.get-insight-summaries-start-older-than-30-days-rejected:
  Request: GetInsightSummaries(GroupName=<insights-enabled group>, StartTime=now-31d, EndTime=now-31d+3600).
  Expected (AWS): HTTP 400, Error.Code 'InvalidRequestException', Error.Message 'StartTime parameter cannot be earlier than 30 days ago' (fixed text, no request-derived values).
  Actual (emulator): HTTP 200, body {'InsightSummaries': []}, no error raised. The in-range control (StartTime=now-29d) is answered with an empty list, as AWS does.

## Steps to Reproduce
Cause 1:
1. CreateSamplingRule with ReservoirSize=5, FixedRate=0.1, all matchers '*', Version=1 (and a second rule with ReservoirSize=1).
2. GetSamplingTargets with one SamplingStatisticsDocument for client A (RequestCount=100, SampledCount=10, BorrowCount=0); the first report correctly carries no ReservoirQuota.
3. Keep reporting for client A every ~2 s until its target document carries ReservoirQuota (expected 5 for the size-5 rule, 1 for the size-1 rule, with a future ReservoirQuotaTTL and Interval > 0).
4. GetSamplingTargets with one SamplingStatisticsDocument for a NEW client B against the same rule (RequestCount=0, SampledCount=0).
5. Observe B's SamplingTargetDocuments[0]: it contains only RuleName and FixedRate; AWS returns ReservoirQuota=0. Repeating step 4 after DeleteSamplingRule for a never-seen client shows the same omission (KeyError: 'ReservoirQuota').

Cause 2:
1. CreateGroup with InsightsConfiguration={'InsightsEnabled': True}.
2. GetInsightSummaries(GroupName=<that group>, StartTime=now-29*86400, EndTime=now-29*86400+3600) — answered 200 with InsightSummaries == [] (correct).
3. GetInsightSummaries(GroupName=<that group>, StartTime=now-31*86400, EndTime=now-31*86400+3600).
4. Observe HTTP 200 with {'InsightSummaries': []} instead of HTTP 400 InvalidRequestException 'StartTime parameter cannot be earlier than 30 days ago'.
