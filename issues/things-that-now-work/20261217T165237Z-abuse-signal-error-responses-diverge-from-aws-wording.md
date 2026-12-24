Issue-Source: trace-sweep-divergence
Issue-Trace: abuse-signal-report-status-query-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: abuse-signal-report-status-query-bounds abuse-signal-report-status-reads-by-unused-correlation-id abuse-signal-report-status-reads-unknown-and-malformed-ids
Issue-Shape-Id: com.amazonaws.abusesignal#AbuseReportApi
Issue-Key: abuse-signal|ListAbuseReportStatuses|4xx->4xx|$.fieldList
Issue-Key: abuse-signal|ListAbuseReportStatuses|4xx->4xx|$.message
Issue-Key: abuse-signal|GetAbuseReportStatus|4xx->4xx|$.message
Issue-Key: abuse-signal|GetAbuseReportStatus|4xx->4xx|$.fieldList
Issue-Finder-Service: com.amazonaws.abusesignal#AbuseReportApi
Issue-Trace-Services: com.amazonaws.abusesignal#AbuseReportApi
Issue-Commit: 2676a4adae65a73d1d5d0066b0781fd658c51a30

# abuse-signal error responses diverge from AWS wording and omit fieldList

> _Note: this issue was identified against the code base at commit `2676a4adae65a73d1d5d0066b0781fd658c51a30`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAbuseReportStatuses

## Description
Four distinct causes, all in the abuse-signal (AbuseReportApi, restJson1) error channel: the emulator returns the right HTTP status for every one of them, but the error BODY it serializes is not the one AWS serializes - the ValidationException message is written in the generic smithy framework form and carries no fieldList, the pagination-token message is the emulator's own prose, and the ResourceNotFoundException message is the model's doc sentence instead of AWS's per-resource message. 4 causes must be closed before this issue is resubmitted.

Cause 1 of 4 - ValidationException for an over-long correlationId on ListAbuseReportStatuses (fixture abuse-signal-report-status-query-bounds, step task#2; 8 steps in cluster).
AWS: Smithy: ListAbuseReportStatuses.correlationId targets CorrelationId with @length min 1 max 256 and @pattern ^[a-zA-Z0-9-_]{1,256}$, bound as httpQuery 'correlationId'; the modeled failure is ValidationException (httpError 400) whose members are message (required) and fieldList (list of ValidationExceptionField{path,message}, documented as 'A list of the specific input fields that failed validation', path documented as 'A JSON Pointer expression to the structure member whose value failed to satisfy the modeled constraints'). Recorded behavior: status 400, body message = "validation error detected. Value with length <N> at '/<member>' failed to satisfy constraint: Member must have length between <min> and <max>, inclusive" and fieldList = [{path: "/<member>", message: "Value with length <N> at '/<member>' failed to satisfy constraint: Member must have length between <min> and <max>, inclusive"}]. Fixed text: 'validation error detected. ', 'Value with length ', " at '", "' failed to satisfy constraint: Member must have length between ", ' and ', ', inclusive'; variable parts taken from the request and the model: <N> is the supplied value's length, <member> the JSON-Pointer path of the offending member (here /correlationId), <min>/<max> the member's modeled length bounds (1 and 256). AWS reports ONE entry for the length violation and does not also report the pattern violation implied by the same over-long value, and it does not echo the offending value.
Emulator: status 400 but message = "2 validation errors detected: Value '<value truncated>... [257 bytes]' at 'correlationId' failed to satisfy constraint: Member must have length less than or equal to 256; Value '<value truncated>... [257 bytes]' at 'correlationId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9-_]{1,256}$" and $.fieldList is absent entirely.
Why: a client that reads fieldList to point a user at the offending member sees nothing at all, and any client that matches on the message text sees a different sentence, a member name that is not a JSON Pointer, a constraint phrasing AWS never emits ('less than or equal to' instead of the inclusive-range wording), a second error AWS does not report, and an echo of the submitted value AWS withholds.
Fix: the shared constraint-validation / ValidationException serialization step of the centralized request walk as it applies to this service's inputs - it must emit AWS's single length-violation sentence, populate fieldList with the JSON-Pointer path, and suppress the redundant pattern violation and the value echo.

Cause 2 of 4 - invalid nextToken message on ListAbuseReportStatuses (fixture abuse-signal-report-status-query-bounds, step task#7).
AWS: the model constrains nextToken (NextToken, @length 1..1024, @pattern ^[\x00-\x7F]+$) and models ValidationException (400) for the operation but states no message text, so: recorded behavior only - status 400 with message exactly 'Invalid next token'. That message is entirely fixed text, with no variable part.
Emulator: status 400 with message 'The nextToken value is not a pagination token that this service issued.'
Why: a client or test that asserts on the pagination-token error message, or that distinguishes a stale cursor from other validation failures by its text, does not match.
Fix: the ListAbuseReportStatuses handler's invalid-cursor branch (its INVALID_NEXT_TOKEN wording), which also feeds the fieldList entry it builds.

Cause 3 of 4 - ResourceNotFoundException message on GetAbuseReportStatus (fixture abuse-signal-report-status-query-bounds, step task#10; 5 steps in cluster).
AWS: Smithy: GetAbuseReportStatus models ResourceNotFoundException (httpError 404) with required members message ('A description of the error') and resourceId ('The identifier of the resource that was not found'); the shape's own documentation sentence is 'The specified resource was not found. Verify that the reportId is correct.' - documentation, not the wire message. Recorded behavior: status 404 with message 'Report with ID <reportId> not found', whose fixed text is 'Report with ID ' and ' not found' and whose single variable part is the reportId taken from the request URI label.
Emulator: status 404 but message is the shape's documentation sentence, 'The specified resource was not found. Verify that the reportId is correct.', which names no id.
Why: the id that was looked up never appears in the message, so a client logging or surfacing the error loses which report was missing, and any assertion on AWS's per-resource wording fails.
Fix: the GetAbuseReportStatus handler's not-found branch - the REPORT_NOT_FOUND constant must become a template formatted with the requested reportId rather than the model's doc string.

Cause 4 of 4 - ValidationException for a too-short reportId on GetAbuseReportStatus (fixture abuse-signal-report-status-query-bounds, step task#11; 4 steps in cluster). Same defect as Cause 1 on the other operation and the other member, so it must be re-replayed separately after the fix.
AWS: Smithy: GetAbuseReportStatus.reportId targets ReportId with @length min 20 max 64 and @pattern ^[a-zA-Z0-9]{20,64}$, bound as an httpLabel and required; ValidationException (400) is the modeled failure. Recorded behavior: status 400 with message "validation error detected. Value with length <N> at '/reportId' failed to satisfy constraint: Member must have length between 20 and 64, inclusive" and fieldList = [{path: '/reportId', message: <that same sentence without the 'validation error detected. ' prefix>}]; <N> is the supplied label's length and 20/64 are the member's modeled bounds.
Emulator: status 400 with message "2 validation errors detected: Value '<value>' at 'reportId' failed to satisfy constraint: Member must have length greater than or equal to 20; Value '<value>' at 'reportId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9]{20,64}$" and no $.fieldList.
Why: same as Cause 1 - no machine-readable field pointer, a different sentence, a non-pointer member name, an extra pattern error AWS does not report, and the offending value echoed back.
Fix: same validation/serialization component as Cause 1, exercised through an httpLabel member rather than an httpQuery one.

No open issue covers any of these (list_existing_issues for 'abuse-signal' returns nothing).

## Evidence
Replay of trace set simparity-wire-aws-v1 (3 fixtures, 23 steps, 5 passed, 18 mismatched, score 21.7%). All four clusters are verdict=mismatch with expected status == actual status; only the body diverges.

Cause 1 (ListAbuseReportStatuses, abuse-signal-report-status-query-bounds#task#2, 400 -> 400):
  $.fieldList: expected [{'path': '/correlationId', 'message': "Value with length 257 at '/correlationId' failed to satisfy constraint: Member must have length between 1 and 256, inclusive"}], got None
  $.message: expected "validation error detected. Value with length 257 at '/correlationId' failed to satisfy constraint: Member must have length between 1 and 256, inclusive"
                got "2 validation errors detected: Value 'sim2real-probe-abuse-corr-000...[257 bytes]' at 'correlationId' failed to satisfy constraint: Member must have length less than or equal to 256; Value '...' at 'correlationId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9-_]{1,256}$"
  Cluster: abuse-signal-report-status-query-bounds#task#2, #task#4, #task#5, #task#6, #task#8, #task#9, abuse-signal-report-status-reads-by-unused-correlation-id#task#2, abuse-signal-report-status-reads-unknown-and-malformed-ids#task#3

Cause 2 (ListAbuseReportStatuses, abuse-signal-report-status-query-bounds#task#7, 400 -> 400):
  $.message: expected 'Invalid next token', got 'The nextToken value is not a pagination token that this service issued.'

Cause 3 (GetAbuseReportStatus, abuse-signal-report-status-query-bounds#task#10, 404 -> 404):
  $.message: expected 'Report with ID <reportId> not found' (recording: 'Report with ID sim2realprobe503370ed90808d79f96 not found'), got 'The specified resource was not found. Verify that the reportId is correct.'
  Cluster: abuse-signal-report-status-query-bounds#task#10, abuse-signal-report-status-reads-by-unused-correlation-id#task#3, abuse-signal-report-status-reads-unknown-and-malformed-ids#task#4, #task#5, #task#6

Cause 4 (GetAbuseReportStatus, abuse-signal-report-status-query-bounds#task#11, 400 -> 400):
  $.fieldList: expected [{'path': '/reportId', 'message': "Value with length 19 at '/reportId' failed to satisfy constraint: Member must have length between 20 and 64, inclusive"}], got None
  $.message: expected "validation error detected. Value with length 19 at '/reportId' failed to satisfy constraint: Member must have length between 20 and 64, inclusive"
                got "2 validation errors detected: Value 'sim2real7b6bee00e10' at 'reportId' failed to satisfy constraint: Member must have length greater than or equal to 20; Value 'sim2real7b6bee00e10' at 'reportId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9]{20,64}$"
  Cluster: abuse-signal-report-status-query-bounds#task#11, abuse-signal-report-status-reads-unknown-and-malformed-ids#task#7, #task#8, #task#9

Model grounding: services/service-com-amazonaws-abusesignal-abusereportapi/smithy-model/com-amazonaws-abusesignal-abusereportapi.json - ValidationException{message required, fieldList: ValidationExceptionFieldList}, ValidationExceptionField{path required, message required}, ResourceNotFoundException{message required, resourceId required}, CorrelationId @length 1..256 @pattern ^[a-zA-Z0-9-_]{1,256}$, ReportId @length 20..64 @pattern ^[a-zA-Z0-9]{20,64}$.
Code: services/service-com-amazonaws-abusesignal-abusereportapi/src/ops/get_abuse_report_status.rs:131-132 (REPORT_NOT_FOUND constant) and :181-187 (not-found branch); .../src/ops/list_abuse_report_statuses.rs:113-115 (INVALID_NEXT_TOKEN constant) and :171-182 (invalid-cursor branch). The ValidationException bodies of Causes 1 and 4 are produced by the centralized validate step, not by either handler.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus() for trace set simparity-wire-aws-v1 and inspect the four abuse-signal mismatch clusters.
2. Cause 1: GET /v1/abusestatuses?correlationId=<257-character value matching ^[a-zA-Z0-9-_]+$> (fixture abuse-signal-report-status-query-bounds step task#2). Expect 400 with message "validation error detected. Value with length 257 at '/correlationId' failed to satisfy constraint: Member must have length between 1 and 256, inclusive" and a one-entry fieldList with path '/correlationId'; observe the generic '2 validation errors detected: ...' message and no fieldList.
3. Cause 2: GET /v1/abusestatuses?nextToken=<a token this store never issued> (step task#7). Expect 400 with message 'Invalid next token'; observe 'The nextToken value is not a pagination token that this service issued.'
4. Cause 3: GET /v1/abuse/<a syntactically valid 20-64 char alphanumeric reportId that no CreateAbuseReport minted> (step task#10). Expect 404 with message 'Report with ID <that reportId> not found'; observe 'The specified resource was not found. Verify that the reportId is correct.'
5. Cause 4: GET /v1/abuse/<a 19-character reportId> (step task#11). Expect 400 with message "validation error detected. Value with length 19 at '/reportId' failed to satisfy constraint: Member must have length between 20 and 64, inclusive" plus the matching fieldList entry; observe the two-error generic message and no fieldList.
6. Re-replay all four fixture#step bindings listed in Issue-Trace/Issue-Step and trace_ids to confirm every cause is closed.
