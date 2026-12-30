Issue-Source: trace-sweep-divergence
Issue-Trace: internetmonitor-health-event-id-pattern
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: internetmonitor-health-event-id-pattern internetmonitor-internet-event-id-errors internetmonitor-list-health-events-page-size-bounds internetmonitor-list-tags-resource-arn-pattern internetmonitor-untag-key-length-bounds internetmonitor-untag-resource-tag-key-count-bounds
Issue-Shape-Id: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Key: internetmonitor|GetHealthEvent|4xx->4xx|$.code
Issue-Key: internetmonitor|GetHealthEvent|4xx->4xx|$.message
Issue-Key: internetmonitor|GetInternetEvent|4xx->4xx|$.code
Issue-Key: internetmonitor|GetInternetEvent|4xx->4xx|$.message
Issue-Key: internetmonitor|ListHealthEvents|4xx->4xx|$.code
Issue-Key: internetmonitor|ListHealthEvents|4xx->4xx|$.message
Issue-Key: internetmonitor|ListTagsForResource|4xx->4xx|$.message
Issue-Key: internetmonitor|UntagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Trace-Services: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# internetmonitor input validation answers generic BadRequestException/'Invalid request body' instead of the modeled error and message

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHealthEvent

## Description
Five distinct constraint violations across five internetmonitor operations all collapse to the same canned reply: HTTP 400 with code 'BadRequestException' and message 'Invalid request body'. The status is right; the error code and the message are not. This issue bundles 5 causes - all 5 must be closed.

Cause 1 of 5: GetHealthEvent rejects a malformed EventId with the wrong error shape.
AWS: Smithy GetHealthEvent.EventId targets HealthEventName with @pattern ^[a-zA-Z0-9/_.-]+$ and @length 1..255; the operation models ValidationException (@httpError 400, member `message`) and does NOT model BadRequestException. Recorded response: 400, code 'ValidationException', message 'Health event ID contains invalid characters' - that text is entirely fixed for this error class (no request values interpolated).
Emulator: 400 with code 'BadRequestException' and message 'Invalid request body'.
Why: an SDK client matches on the error code to branch; ValidationException is modeled on GetHealthEvent and BadRequestException is not, so a typed catch of ValidationException never fires and the SDK surfaces the response as an unmodeled/unknown error. The message also carries no indication of which field was bad.
Fix: GetHealthEvent's input validation plus the restJson1 error serializer in the internetmonitor service crate - reject the label against the modeled pattern and raise ValidationException with AWS's text.
Traces: internetmonitor-health-event-id-pattern#task#3.

Cause 2 of 5: GetInternetEvent rejects a malformed EventId with the wrong error shape.
AWS: Smithy GetInternetEvent.EventId targets InternetEventId with @pattern ^[a-zA-Z0-9-]+$ and @length 1..255; errors are ValidationException/ThrottlingException/InternalServerException - again no BadRequestException. Recorded response: 400, code 'ValidationException', message 'invalid internet event id' (fully fixed text, lower-cased as AWS words it for this operation).
Emulator: 400 with code 'BadRequestException' and message 'Invalid request body'.
Why: same typed-error mismatch; a client that distinguishes a bad event id from a throttle or a server fault cannot, and the diagnostic text is lost.
Fix: GetInternetEvent's input validation / error serializer.
Traces: internetmonitor-internet-event-id-errors#task#1.

Cause 3 of 5: ListHealthEvents does not report an over-limit page size as a ValidationException.
AWS: Smithy ListHealthEvents.MaxResults targets MaxResults with @range min 1 max 25, bound as httpQuery 'MaxResults'; errors include ValidationException. Recorded response for a value above the maximum: 400, code 'ValidationException', message 'PageSize must be less than or equal to 25' - fixed text apart from the limit, which is the modeled maximum (25), not a value from the request.
Emulator: 400 with code 'BadRequestException' and message 'Invalid request body'.
Why: a paginating client that trims its page size on a range error cannot recognise the condition, and nothing tells it what the ceiling is.
Fix: ListHealthEvents' input validation (query-parameter range check) and the error serializer.
Traces: internetmonitor-list-health-events-page-size-bounds#task#5 (cluster also covers #task#6).

Cause 4 of 5: ListTagsForResource reports a syntactically invalid ResourceArn with the wrong message.
AWS: Smithy ListTagsForResource.ResourceArn targets MonitorArn with @pattern ^arn:.* and @length 20..512; the tagging operations model BadRequestException (@httpError 400), so the code is right here but the text is not. Recorded response: 400, message 'Invalid input resource arn: bad syntax' - fixed text for a value that does not parse as an ARN.
Emulator: 400 with message 'Invalid request body'.
Why: the client is told only that the body was unacceptable - while the fault is in the URI label - so a caller cannot tell a malformed ARN from any other rejection, and the operation has no request body at all.
Fix: ListTagsForResource's ResourceArn parsing/validation and its error message.
Traces: internetmonitor-list-tags-resource-arn-pattern#task#1.

Cause 5 of 5: UntagResource does not report an over-long tag key with the standard constraint-violation message.
AWS: Smithy UntagResource.TagKeys targets TagKeys (list, @length 0..200) whose member TagKey has @length 1..128, bound as httpQuery 'tagKeys'; BadRequestException is modeled. Recorded response: 400 with the standard Smithy constraint report "1 validation error detected: Value '[<offending key list>]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]". Fixed text: the count-and-location frame, the member name 'removedTagKeys' and the two constraint clauses with their modeled bounds 128 and 1; variable: the rendered list of offending key values taken from the request.
Emulator: 400 with message 'Invalid request body'.
Why: tooling and users rely on the constraint report to find which key is too long; 'Invalid request body' identifies neither the member nor the limit, and the operation carries its keys in the query string, not a body.
Fix: UntagResource's tagKeys length validation and the constraint-violation message formatter.
Traces: internetmonitor-untag-key-length-bounds#task#4 (cluster also covers #task#5 and internetmonitor-untag-resource-tag-key-count-bounds#task#3).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, 5 mismatch clusters (9 steps):
1. internetmonitor-health-event-id-pattern#task#3 GetHealthEvent: expected 400 $.code 'ValidationException' / $.message 'Health event ID contains invalid characters'; got 400 $.code 'BadRequestException' / $.message 'Invalid request body'.
2. internetmonitor-internet-event-id-errors#task#1 GetInternetEvent: expected $.code 'ValidationException' / $.message 'invalid internet event id'; got 'BadRequestException' / 'Invalid request body'.
3. internetmonitor-list-health-events-page-size-bounds#task#5 (+#task#6) ListHealthEvents: expected $.code 'ValidationException' / $.message 'PageSize must be less than or equal to 25'; got 'BadRequestException' / 'Invalid request body'.
4. internetmonitor-list-tags-resource-arn-pattern#task#1 ListTagsForResource: expected $.message 'Invalid input resource arn: bad syntax'; got 'Invalid request body'.
5. internetmonitor-untag-key-length-bounds#task#4 (+#task#5, internetmonitor-untag-resource-tag-key-count-bounds#task#3) UntagResource: expected $.message "1 validation error detected: Value '[...]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"; got 'Invalid request body'.
Model consulted: services/service-com-amazonaws-internetmonitor-internetmonitor20210603/smithy-model/com-amazonaws-internetmonitor-internetmonitor20210603.json (ValidationException @httpError 400; BadRequestException @httpError 400; the per-operation error lists quoted per cause).

## Steps to Reproduce
Boot the emulator and replay trace set simparity-wire-aws-v1, or issue the calls directly against the internetmonitor endpoint:
1. GET /v20210603/Monitors/<monitor>/HealthEvents/<id containing characters outside ^[a-zA-Z0-9/_.-]+$> -> expect 400 ValidationException 'Health event ID contains invalid characters'.
2. GET /v20210603/InternetEvents/<id containing characters outside ^[a-zA-Z0-9-]+$> -> expect 400 ValidationException 'invalid internet event id'.
3. GET /v20210603/Monitors/<monitor>/HealthEvents?MaxResults=<value greater than 25> -> expect 400 ValidationException 'PageSize must be less than or equal to 25'.
4. GET /tags/<non-ARN string> -> expect 400 BadRequestException 'Invalid input resource arn: bad syntax'.
5. DELETE /tags/<monitor ARN>?tagKeys=<key longer than 128 characters> -> expect 400 with the standard '1 validation error detected: ... at 'removedTagKeys' ...' constraint report.
Each currently answers 400 BadRequestException / 'Invalid request body'.
