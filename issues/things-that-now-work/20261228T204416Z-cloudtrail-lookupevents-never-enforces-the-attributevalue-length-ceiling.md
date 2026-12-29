Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.lookup-attribute-value-separators-count-twice-rejected
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.lookup-attribute-value-separators-count-twice-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected the lookup to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 636420932b62908ba2ea8bbca1cdb8d7a44c185b

# cloudtrail LookupEvents never enforces the AttributeValue length ceiling (nor the two-character weighing of '_', ' ', ',', '\n'), so an oversize lookup answers 200 with an empty page instead of InvalidLookupAttributesException

> _Note: this issue was identified against the code base at commit `636420932b62908ba2ea8bbca1cdb8d7a44c185b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Cause 1 of 1: LookupEvents accepts a LookupAttributes[].AttributeValue of any length and answers the page that filter selects, instead of refusing a value that measures past the published maximum. Failing check: cloudtrail.lookup-attribute-value-separators-count-twice-rejected.

AWS: Smithy (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/smithy-model/com-amazonaws-cloudtrail-cloudtrail-20131101.json) declares LookupAttribute.AttributeValue with @length min 1, max 2000, and the member's own documentation states the rule that qualifies it: "The maximum length for the AttributeValue is 2000 characters. The following characters ('_', ' ', ',', '\n') count as two characters towards the 2000 character limit." LookupEvents models InvalidLookupAttributesException (HTTP 400, awsQuery code InvalidLookupAttributes) as the refusal class for an attribute that is not valid. So a value whose weighed length exceeds the published maximum is refused with HTTP 400, Error.Code InvalidLookupAttributesException, and a message whose fixed text is "The maximum attribute value length is <limit> characters." — extended, when the value only crosses the ceiling because of the weighing, by the fixed sentence " The following characters ('_', ' ', ',', '\n') count as two characters towards this limit." The only variable part of that message is the limit the service publishes for the member (2000 in the current model); nothing from the request or from one run appears in it.

Emulator: every oversize value is accepted. The check binary-searches for the plain-character ceiling by growing a value of 'q' up to 4096 characters and finds no refusal at all, then the first refusal assertion fails: LookupEvents answered HTTP 200 with {'Events': []} (content-type application/x-amz-json-1.1, content-length 13) for a value past the ceiling, where a refusal was required. The handler says so in its own words: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/lookup_events.rs module doc lines 14-17 ("read as the filter it names whatever its LENGTH ... the only length that decides a lookup is the floor") and readable_attribute's doc lines 593-601 ("a lookup is never refused here for how long its value is ... which is why the member carries skip_validation ... and why neither end of the published bound is read anywhere in this handler"). readable_attribute refuses only an unsupported AttributeKey, an empty value, and a value outside its key's domain; no length ceiling and no weighing of '_', ' ', ',' or '\n' is applied anywhere. Consequently a lookup that AWS refuses as malformed is instead served as a successful empty result.

Why: a client that sends an over-long filter value — commonly by concatenating or templating a filter — gets HTTP 200 and an empty Events list on the emulator and reads it as "no matching events", a true negative, when against AWS the same call is a 400 InvalidLookupAttributesException telling it the filter was malformed. Error handling, retry/repair paths and input-validation tests for that refusal class are never exercised, and callers that alert on "zero events found" silently misreport. The weighing rule is additionally invisible, so a value of 1001 underscores (2002 weighed characters) looks acceptable here and is refused by AWS.

Fix: the LookupEvents handler's attribute validation — readable_attribute in services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/lookup_events.rs must also weigh the value (each of '_', ' ', ',', '\n' counting two, every other character one), compare it against the member's published maximum, and return InvalidLookupAttributesException with the fixed sentence above (plus the doubling sentence when the weighing is what crossed the ceiling); the member's skip_validation in crate::ops::types::lookup_events_types and the module doc asserting the ceiling is never read must be revised with it.

Traces: cloudtrail.lookup-attribute-value-separators-count-twice-rejected.

## Evidence
Check cloudtrail.lookup-attribute-value-separators-count-twice-rejected, assertion at check_cloudtrail_lookup_attribute_value_separators_count_twice_rejected.py line 88 -> _refusal() line 33:

  AssertionError: expected the lookup to be refused, but it succeeded: {'Events': [], 'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '13', ...}}}

Expected (AWS): HTTP 400, Error.Code 'InvalidLookupAttributesException', Error.Message 'The maximum attribute value length is 2000 characters.' for a value over the ceiling in plain characters, and 'The maximum attribute value length is 2000 characters. The following characters ('_', ' ', ',', '\n') count as two characters towards this limit.' for a value that crosses it only through the two-character weighing (e.g. 1001 underscores, 1001 spaces, 1999 'q' + one newline, 1999 'q' + one comma).
Fixed text: the two sentences above; variable part: only the published limit for LookupAttribute.AttributeValue (2000 per the on-disk model). No request-specific or run-specific value belongs in the message.

Actual (emulator): HTTP 200 with an empty Events list for every one of those values, and no ceiling found at all when probing up to 4096 characters.

Model: LookupAttribute.AttributeValue target LookupAttributeValue, required, @length {min:1, max:2000}; LookupEvents errors include InvalidLookupAttributesException (errorKind client, httpError 400, awsQueryError code InvalidLookupAttributes).
Handler: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/lookup_events.rs lines 14-17 and 593-614 — length is checked only at the floor (empty value); the ceiling and the weighing are explicitly not read.

## Steps to Reproduce
1. Boot the emulator and point a CloudTrail client at it.
2. Call LookupEvents with LookupAttributes=[{AttributeKey: 'EventName', AttributeValue: 'q' * 2001}], MaxResults=1.
   Expected: HTTP 400 InvalidLookupAttributesException, message 'The maximum attribute value length is 2000 characters.'
   Actual: HTTP 200, {'Events': []}.
3. Call LookupEvents with AttributeValue='_' * 1001 (2002 weighed characters), and again with ' ' * 1001, with 'q' * 1999 + '\n', and with 'q' * 1999 + ','.
   Expected: HTTP 400 InvalidLookupAttributesException, message 'The maximum attribute value length is 2000 characters. The following characters ('_', ' ', ',', '\n') count as two characters towards this limit.'
   Actual: HTTP 200, {'Events': []} for each.
4. Confirm the accepted side still holds: 'q' * 2000, '_' * 1000 and 'q' * 1998 + ',' are accepted and name no event.
5. Replay check cloudtrail.lookup-attribute-value-separators-count-twice-rejected.
