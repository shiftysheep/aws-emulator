Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.tag-resource-invalid-key-rejected
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.tag-resource-invalid-key-rejected|run#18|AssertionError|assert message == expected_message, f"unexpected TagResource message {message!r}"
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 11eb4330505ddafaeacd628ac7e03e71e076e4e6

# pipes: TagResource validation refusal returns the whole JSON error body as Error.Message instead of the message sentence

> _Note: this issue was identified against the code base at commit `11eb4330505ddafaeacd628ac7e03e71e076e4e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
One root cause.

Cause 1 of 1: the pipes validation-error serializer double-encodes the error body, so the `message` member of a 4xx refusal carries a re-serialized `{"message": ...}` envelope rather than the plain sentence.

AWS: Smithy com.amazonaws.pipes#TagResource takes `tags` targeting TagMap, whose key targets TagKey with @length min 1 max 128 (value TagValue @length 0..256), and models ValidationException (httpError 400) with members `message` and `fieldList`. A TagResource request carrying a tag key longer than 128 characters is refused with an HTTP 4xx whose error message is the single sentence `1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]`. Its FIXED text is everything written there verbatim — `1 validation error detected: Value '`, `' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]` — including the member name `addedTags` and both bounds, which are the model's @length max and min for TagKey. Its only VARIABLE part is `<key>=<value>`, the offending map entry taken from the request. The 129-'k' key and the value `irrelevant` seen in the replay are one run's filler for that slot, not part of the template.

Emulator: the status and the error code are right (the check's `code == "BadRequestException"` assertion passes), but Error.Message is the literal string `{"message": "1 validation error detected: Value \'{<key>=<value>}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}` — the correct sentence wrapped in a JSON object and re-escaped. The sentence itself is produced correctly; it is then serialized a second time into the `message` member, so the body is double-encoded.

Why: every client reads Error.Message as a JSON document beginning `{"message":` instead of the sentence AWS sends. Message matching, user-facing error text and log scraping all break for any pipes refusal serialized down this path, and a caller that tries to parse the member name or the violated bound out of the message gets JSON punctuation instead.

Fix: the pipes error serializer for validation/BadRequest refusals (the path that renders ValidationException-class errors for the tagging operations) — the `message` member must carry the sentence itself, not a re-serialized copy of the whole response body. The oversized key is correctly NOT persisted and the pre-existing valid tag is intact, so only the serializer is at fault, not TagResource's validation or its state.

Related (does not cover this check): the open wire issue 20261218T201616Z-pipes-validation-refusals-carry-generic-constraint-engine-text.md describes the same double-encoding as its Cause 3, but it carries the replay keys of the wire fixture `pipes-tag-resource-key-length-limit` only and does not carry this behavioral check's key; the suite did not mark this check as owned by it.

Traces: check pipes.tag-resource-invalid-key-rejected (group error-semantics, plane:control, axis:rejection).

## Evidence
Check pipes.tag-resource-invalid-key-rejected, assertion at line 65 (`assert message == expected_message`).

Setup: create a pipe (DesiredState=STOPPED) between two SQS queues, wait for CurrentState STOPPED, confirm the positive control `pipes.tag_resource(resourceArn=<pipe arn>, tags={"valid-key": "valid-value"})` persists.

Expected Error.Message (one plain sentence):
  1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]

Actual Error.Message (the whole body, re-encoded):
  {"message": "1 validation error detected: Value \'{<key>=<value>}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}

Error code matched (BadRequestException), and the subsequent state assertions were never reached because the message assertion fails first. Note botocore's param validator enforces only the shape's @length min client-side, never the max, so the oversized key does reach the emulator and the refusal under test is the emulator's own.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create an IAM role and two SQS queues, and CreatePipe with Source=<source queue arn>, Target=<target queue arn>, RoleArn=<role arn>, DesiredState=STOPPED; poll DescribePipe until CurrentState is STOPPED.
3. Positive control: TagResource(resourceArn=<pipe arn>, tags={"valid-key": "valid-value"}) and confirm ListTagsForResource returns it.
4. Call TagResource(resourceArn=<pipe arn>, tags={<a 129-character key>: <any value>}).
5. Inspect Error.Message on the resulting client error: it is a `{"message": "..."}` JSON document instead of the bare sentence.
6. Re-replay check pipes.tag-resource-invalid-key-rejected to confirm the fix.
