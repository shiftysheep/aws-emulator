Issue-Source: trace-sweep-divergence
Issue-Trace: xray-get-insight-summaries-window
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: xray-get-insight-summaries-window xray-insights-investigation
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray|GetInsightSummaries|2xx->4xx|$.InsightSummaries
Issue-Key: xray|GetInsightSummaries|2xx->4xx|status
Issue-Key: xray|GetInsightSummaries|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 9946ec6b8a93e8aff6ae1435bd2f05eef28e12b9

# xray: GetInsightSummaries refuses requests AWS accepts with an invented 30-day StartTime precondition

> _Note: this issue was identified against the code base at commit `9946ec6b8a93e8aff6ae1435bd2f05eef28e12b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInsightSummaries

## Description
The emulator's GetInsightSummaries handler applies a StartTime "not more than 30 days old" precondition that fires on time windows AWS accepts, and it evaluates that precondition before the group-parameter validation AWS performs, so it also substitutes its own sentence for AWS's refusal message. Two causes, one root: the precondition and its position in the validation order.

Cause 1 of 2: GetInsightSummaries answers 400 for a window AWS accepts.
  AWS: Smithy GetInsightSummaries (POST /InsightSummaries, success code 200) takes required StartTime/EndTime timestamps, optional GroupName (@length 1..32) / GroupARN (@length 1..400) / States (@length 0..1) / MaxResults (@range 1..100) / NextToken, and models only InvalidRequestException (400) and ThrottledException (429). GetInsightSummariesRequest.StartTime is documented "The beginning of the time frame in which the insights started. The start time can't be more than 30 days old." The recording shows AWS accepting the fixture's window and answering 200 with an EMPTY InsightSummaries list ([]) rather than refusing it — a window with no insights in it is a successful empty result, not an error. The same fixture goes on to make a further call on the same window that AWS validates on its GROUP parameters (see Cause 2), which confirms AWS considered that window acceptable.
  Emulator: HTTP 400 with Message "StartTime parameter cannot be earlier than 30 days ago" and no InsightSummaries member at all, for the same request.
  Why: a client listing insights for a group over any window the emulator judges stale gets a hard InvalidRequestException instead of a 200 with an empty list. Because the whole operation fails, there is no InsightSummaries array and no NextToken to page from, so insight discovery is unusable and error handling fires on a non-error.
  Fix: the GetInsightSummaries handler's request validation in the xray service crate — the window precondition must not reject requests the service accepts; an in-range window with no matching insights returns 200 with InsightSummaries: [].
  Hypothesis: the check compares the request's StartTime against the replay-time wall clock with the wrong sign or an off-by-one boundary, so any window it does not recognise as recent is refused.
  Traces: xray-get-insight-summaries-window#task#2 (representative), xray-insights-investigation#task#2.

Cause 2 of 2: the group-parameter refusal carries the StartTime sentence instead of AWS's message.
  AWS: for a request whose GroupName/GroupARN combination is not acceptable, AWS answers 400 InvalidRequestException with the Message "Provide either GroupName or GroupARN". That text is entirely FIXED — it has no variable part taken from the request or from state. The model exposes GroupName and GroupARN as separate optional members with no constraint expressing their relationship, so this ordering and wording is recorded behavior only.
  Emulator: the status (400) is right but the body carries Message "StartTime parameter cannot be earlier than 30 days ago" — its own window precondition, evaluated first, masking the group-parameter check entirely.
  Why: a client that passes the wrong combination of group selectors is told its time window is stale. The message names a member the caller did not get wrong, so the caller "fixes" StartTime, retries, and is refused again; no amount of correcting the actual fault (the group selectors) changes the response.
  Fix: validation order in the GetInsightSummaries handler of the xray service crate — the GroupName/GroupARN check must be evaluated and reported before any time-window precondition, and must emit AWS's fixed sentence verbatim.
  Traces: xray-get-insight-summaries-window#task#3.

No open issue covers GetInsightSummaries; the other xray divergences in this replay are owned by 20261022T142349Z-xray-x-ray-group-and-trace-segment-destination-responses.md, 20261215T082000Z-xray-x-ray-resource-policy-revision-errors-and-returned.md and the 20261217T092056Z-xray-* issues, none of which mention this operation.

## Evidence
Cause 1 — fixture xray-get-insight-summaries-window, step task#2 (also xray-insights-investigation#task#2):
  expected: status 200, body $.InsightSummaries = []
  actual:   status 400, $.InsightSummaries missing (None)
  detail:   "status: expected 200, got 400 / $.InsightSummaries: missing (expected [], got None)"
  emulator Message: "StartTime parameter cannot be earlier than 30 days ago"

Cause 2 — fixture xray-get-insight-summaries-window, step task#3:
  status matches (400 both sides), body diverges:
  expected: $.Message = "Provide either GroupName or GroupARN"
  actual:   $.Message = "StartTime parameter cannot be earlier than 30 days ago"
  detail:   "$.Message: value_mismatch (expected 'Provide either GroupName or GroupARN', got 'StartTime parameter cannot be earlier than 30 days ago')"

Model evidence (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json): GetInsightSummaries http {POST /InsightSummaries, code 200}; output members InsightSummaries (InsightSummaryList) and NextToken; errors InvalidRequestException (400, defaulted) and ThrottledException (429); GetInsightSummariesRequest.StartTime doc: "The start time can't be more than 30 days old."

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture xray-get-insight-summaries-window step task#2 (and xray-insights-investigation step task#2): POST /InsightSummaries with a group selector and the fixture's StartTime/EndTime window. Expect 200 with {"InsightSummaries": []}; observe 400 with Message "StartTime parameter cannot be earlier than 30 days ago" and no InsightSummaries member.
3. Replay fixture xray-get-insight-summaries-window step task#3: POST /InsightSummaries with the same window and a GroupName/GroupARN combination AWS refuses. Expect 400 InvalidRequestException with Message "Provide either GroupName or GroupARN"; observe 400 whose Message is "StartTime parameter cannot be earlier than 30 days ago" instead.
