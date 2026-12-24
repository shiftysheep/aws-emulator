Issue-Source: trace-sweep-divergence
Issue-Trace: get-sampling-targets-statistics-document-count-edge
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-sampling-targets-statistics-document-count-edge xray-sampling-targets-statistics-document-count-bound xray-get-sampling-targets-boost-statistics-count-bound xray-sampling-targets-boost-unknown-rule-unprocessed
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray|GetSamplingTargets|2xx->2xx|$.SamplingTargetDocuments[*]
Issue-Key: xray|GetSamplingTargets|4xx->4xx|$.message
Issue-Key: xray|GetSamplingTargets|2xx->2xx|$.SamplingTargetDocuments[*].Interval
Issue-Key: xray|GetSamplingTargets|2xx->2xx|$.SamplingTargetDocuments[*].ReservoirQuota
Issue-Key: xray|GetSamplingTargets|2xx->2xx|$.SamplingTargetDocuments[*].ReservoirQuotaTTL
Issue-Key: xray|GetSamplingTargets|2xx->2xx|$.SamplingTargetDocuments[*].SamplingBoost.BoostRate
Issue-Key: xray|GetSamplingTargets|2xx->2xx|$.SamplingTargetDocuments[*].SamplingBoost.BoostRateTTL
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 481f74e9e41a566ebd3e26ecd6ed3c0f880fd010

# X-Ray GetSamplingTargets drops statistics documents, synthesizes quota fields AWS leaves null, and miscomputes BoostRate

> _Note: this issue was identified against the code base at commit `481f74e9e41a566ebd3e26ecd6ed3c0f880fd010`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSamplingTargets

## Description
Four causes in GetSamplingTargets: the response collapses many statistics documents to one target document, the over-limit refusal is worded differently, unallocated quota fields are filled in instead of left null, and the sampling boost rate is computed differently from AWS.

Cause 1 of 4: only one SamplingTargetDocument is returned for many statistics documents.
AWS: Smithy: GetSamplingTargets.SamplingStatisticsDocuments @length 0..25, output SamplingTargetDocuments is a SamplingTargetDocumentList. The recording shows X-Ray returning ONE SamplingTargetDocument per submitted SamplingStatisticsDocument — including repeats for the same RuleName, one per reporting client — each carrying RuleName and FixedRate (status 200).
Emulator: returns status 200 but only SamplingTargetDocuments[0]; every further index is missing, so a request carrying 25 statistics documents comes back with a single target document.
Why: a sampling client (or a fleet of them) that submits per-client statistics gets no target for all but one client, so those clients never receive their reservoir/rate allocation and fall back to local defaults.
Fix: the GetSamplingTargets handler — emit one target document per accepted statistics document rather than per distinct rule.
Traces: get-sampling-targets-statistics-document-count-edge#task#2 (also xray-sampling-targets-statistics-document-count-bound#task#2).

Cause 2 of 4: the over-limit refusal message is not AWS's validation sentence.
AWS: Smithy: SamplingStatisticsDocuments and SamplingBoostStatisticsDocuments both @length 0..25. Over that limit AWS returns HTTP 400 whose $.message is the protocol validation sentence: fixed text "1 validation error detected: Value '" + the submitted list rendered as [SamplingStatisticsDocument(ruleName=..., clientID=..., timestamp=..., requestCount=..., sampledCount=..., borrowCount=...), ...] + "' at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to 25". Fixed text is the "1 validation error detected: Value '...' at ... failed to satisfy constraint: Member must have length less than or equal to 25" frame and the per-element SamplingStatisticsDocument(...) rendering; the variable parts are the element field values and the member name, taken from the request.
Emulator: returns HTTP 400 but a $.message that does not match that text (it does not render the submitted documents in AWS's SamplingStatisticsDocument(...) form under the offending member).
Why: a client asserting on the validation message or parsing which member exceeded its limit cannot tell from the emulator's wording which list was over the limit.
Fix: the GetSamplingTargets input validation's message rendering for list @length violations.
Traces: get-sampling-targets-statistics-document-count-edge#task#3 (also #task#5, xray-get-sampling-targets-boost-statistics-count-bound#task#3, xray-sampling-targets-statistics-document-count-bound#task#4).

Cause 3 of 4: Interval, ReservoirQuota and ReservoirQuotaTTL are synthesized where AWS returns null.
AWS: Smithy: SamplingTargetDocument.ReservoirQuota and .Interval target NullableInteger, .ReservoirQuotaTTL targets Timestamp. The recording shows that when no reservoir quota is allocated to the reporting client, AWS returns the target document with RuleName and FixedRate set and Interval, ReservoirQuota and ReservoirQuotaTTL all null.
Emulator: fills all three in — Interval and ReservoirQuota with integers and ReservoirQuotaTTL with an epoch timestamp — where the recording has null. (The specific timestamp is a per-run value and is not the requirement; the requirement is that the three members are absent/null when no quota is allocated.)
Why: a sampling client reads a reservoir quota and a polling interval X-Ray never granted, so it borrows from a reservoir it does not have and re-polls on the wrong schedule.
Fix: the GetSamplingTargets response serializer / target-allocation state — leave the quota triple null when nothing is allocated.
Traces: get-sampling-targets-statistics-document-count-edge#task#4.

Cause 4 of 4: SamplingBoost.BoostRate is computed differently from AWS.
AWS: Smithy: SamplingTargetDocument.SamplingBoost carries BoostRate and BoostRateTTL; SamplingBoostStatisticsDocument carries AnomalyCount, TotalCount and SampledAnomalyCount. Recorded behavior only: for the submitted boost statistics AWS returns BoostRate 0.4 — a boost rate capped by the rule's SamplingRateBoost.MaxRate, not the raw anomaly ratio.
Emulator: returns BoostRate 0.3333333333333333 for the same input, i.e. the plain anomaly/total ratio (Hypothesis: it divides AnomalyCount by TotalCount and ignores the rule's configured boost ceiling/base rate). BoostRateTTL is likewise emitted as a bare epoch float where the recording holds a timestamp shape; the TTL's per-run instant is not a requirement, its shape is.
Why: a client applies a sampling boost materially below the one AWS would grant, so anomaly traffic is under-sampled exactly when the boost exists to over-sample it.
Fix: the GetSamplingTargets boost computation in the sampling-target allocation logic.
Traces: xray-sampling-targets-boost-unknown-rule-unprocessed#task#2.

## Evidence
Cause 1: status 200 both sides, but $.SamplingTargetDocuments[1] .. [24] expected {'RuleName': <rule>, 'FixedRate': <rate>, 'Interval': None, 'ReservoirQuota': None, 'ReservoirQuotaTTL': None} and got None (get-sampling-targets-statistics-document-count-edge#task#2, 2 steps in cluster).
Cause 2: status 400 both sides; $.message expected "1 validation error detected: Value '[SamplingStatisticsDocument(ruleName=..., clientID=..., timestamp=..., requestCount=..., sampledCount=..., borrowCount=...), ...]' ... failed to satisfy constraint: Member must have length less than or equal to 25", emulator's text differs (4 steps in cluster).
Cause 3: $.SamplingTargetDocuments[0].Interval expected None, got 10; .ReservoirQuota expected None, got 0; .ReservoirQuotaTTL expected None, got an epoch timestamp (get-sampling-targets-statistics-document-count-edge#task#4).
Cause 4: $.SamplingTargetDocuments[0].SamplingBoost.BoostRate expected 0.4, got 0.3333333333333333; .BoostRateTTL emitted as a bare epoch float (xray-sampling-targets-boost-unknown-rule-unprocessed#task#2).

## Steps to Reproduce
1. POST /SamplingTargets with 25 SamplingStatisticsDocuments for one rule from 25 distinct clientIDs -> AWS returns 25 SamplingTargetDocuments, emulator returns 1 (fixture get-sampling-targets-statistics-document-count-edge, task#2).
2. POST /SamplingTargets with more than 25 statistics (or boost statistics) documents -> compare $.message to AWS's list @length validation sentence (same fixture task#3/#task#5).
3. POST /SamplingTargets for a rule with no allocated reservoir and read SamplingTargetDocuments[0] -> Interval/ReservoirQuota/ReservoirQuotaTTL must be null (same fixture task#4).
4. POST /SamplingTargets with SamplingBoostStatisticsDocuments and compare SamplingBoost.BoostRate (fixture xray-sampling-targets-boost-unknown-rule-unprocessed, task#2).
