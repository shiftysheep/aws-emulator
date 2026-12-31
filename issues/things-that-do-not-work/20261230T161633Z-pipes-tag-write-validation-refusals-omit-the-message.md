Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.tag-resource-invalid-key-validation-rejected pipes.untag-resource-malformed-key-validation-rejected
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.tag-resource-invalid-key-validation-rejected|run#7|AssertionError|assert message == expected_message, f"unexpected TagResource message {message!r}"
Issue-Key: pipes.untag-resource-malformed-key-validation-rejected|run#8|AssertionError|assert message == expected_message, f"unexpected UntagResource message {message!r}"
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 7a9cd0e278ac580815a0896ba870e159c6f8d988

# pipes: tag-write validation refusals omit the {"message": ...} envelope AWS returns as Error.Message (TagResource and UntagResource)

> _Note: this issue was identified against the code base at commit `7a9cd0e278ac580815a0896ba870e159c6f8d988`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Two net-new causes in the pipes tag-write refusal surface. Both are the same serializer stage (the BadRequestException body rendered for a tag-constraint refusal), but they are reached through two different operations and each has its own recorded message template, so both must be closed.

CONFLICT NOTE (read before fixing): the open issue 20261229T123704Z-pipes-tagresource-validation-refusal-returns-the-whole-json.md describes the SAME serializer stage in the OPPOSITE direction — it was grounded in check pipes.tag-resource-invalid-key-rejected and asked for the bare sentence, and that check now passes. The two checks disagree about the envelope, so whoever fixes this must reconcile both recordings (they differ in which pipes refusal path renders the body) rather than simply flipping the serializer and breaking the other check. The suite did not mark either of the checks below as OWNED by that issue.

Cause 1 of 2 — TagResource (check pipes.tag-resource-invalid-key-validation-rejected).
AWS: Smithy com.amazonaws.pipes#TagResource takes `tags` -> TagMap (@length 1..50) whose key targets TagKey with @length min 1 max 128; the operation models ValidationException (httpError 400) with members `message` and `fieldList`. Recorded behavior: a tag key longer than 128 characters is refused with error code BadRequestException (NOT the modeled ValidationException) and an Error.Message that is a JSON document, not a bare sentence:
  {"message": "1 validation error detected: Value \'{<key>=<value>}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
FIXED text of that template: the `{"message": "` ... `"}` wrapper, the backslash-escaped single quotes around the value, and everything written verbatim — `1 validation error detected: Value `, ` at `, `addedTags`, ` failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]` — including the member name `addedTags` and both bounds, which are TagKey's modeled @length max and min. The ONLY variable part is `<key>=<value>`, the offending map entry taken from the request; the 200-'k' key and the value `v` in the replay are one run's filler for that slot, not part of the template.
Emulator: status and error code are right (the check's `code == "BadRequestException"` assertion passes) but Error.Message is the bare sentence with no envelope and with unescaped quotes: `1 validation error detected: Value '{kkk…kkk=v}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]`.

Cause 2 of 2 — UntagResource (check pipes.untag-resource-malformed-key-validation-rejected).
AWS: Smithy com.amazonaws.pipes#UntagResource takes `tagKeys` -> TagKeyList whose member targets TagKey (@length 1..128), and models ValidationException (httpError 400). Recorded behavior: a tag key longer than 128 characters is refused with error code BadRequestException and Error.Message
  {"message": "1 validation error detected: Value \'[<key>]\' at \'removedTagKeys\' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
FIXED text: the same `{"message": "`…`"}` wrapper and escaped quotes, plus `1 validation error detected: Value `, ` at `, the member name `removedTagKeys`, and ` failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]` (note `Member must satisfy constraint` here, where TagResource says `Map keys must satisfy constraint`). The only variable part is `<key>`, the offending list element from the request, rendered inside `[...]`.
Emulator: code BadRequestException is right, but Error.Message is again the bare, unescaped sentence with no `{"message": ...}` envelope.

Why: a client that matches on Error.Message — error-handling branches, user-facing text, log scraping, and any code that parses the rejected value, the member name or the violated bound out of the message — sees a different document shape from the one AWS sends for these refusals. Since the emulator strips the envelope, a caller that does `json.loads(Error.Message)` to recover the sentence (a pattern these pipes refusals force on clients) fails outright.

Fix: the pipes tag-write refusal serializer — the component that renders the BadRequestException body for TagResource and UntagResource constraint violations — must emit the body in the shape the recording shows for both member names (`addedTags` with the `Map keys must satisfy constraint` clause, `removedTagKeys` with the `Member must satisfy constraint` clause), not just the inner sentence. Validation and state are correct on both paths: the oversized key never persists on TagResource, and the pre-existing `env` tag is untouched on UntagResource; only the rendered message diverges.

Traces: checks pipes.tag-resource-invalid-key-validation-rejected and pipes.untag-resource-malformed-key-validation-rejected (both group error-semantics, plane:control, axis:rejection).

## Evidence
Cause 1 — check pipes.tag-resource-invalid-key-validation-rejected, assertion at line 31: `assert message == expected_message, f"unexpected TagResource message {message!r}"`.
Expected Error.Message:
  {"message": "1 validation error detected: Value \'{<key>=v}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
Actual Error.Message (envelope and escaping absent):
  1 validation error detected: Value '{<key>=v}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]
Error code matched (BadRequestException). The later state assertions (oversized key absent, well-formed tag accepted) were never reached because the message assertion fails first.

Cause 2 — check pipes.untag-resource-malformed-key-validation-rejected, assertion at line 33: `assert message == expected_message, f"unexpected UntagResource message {message!r}"`.
Expected Error.Message:
  {"message": "1 validation error detected: Value \'[<key>]\' at \'removedTagKeys\' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
Actual Error.Message:
  1 validation error detected: Value '[<key>]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]
Error code matched (BadRequestException).

In both runs `<key>` is a 200-character key ('k' repeated), i.e. one run's filler for the template's variable slot. botocore's client-side param validator enforces only TagKey's @length min, never the max, so the oversized key does reach the emulator and the refusal under test is the emulator's own.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create an IAM role trusted by pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes/SendMessage, and two SQS queues (source, target).
3. CreatePipe(Name=<name>, Source=<source queue arn>, SourceParameters={SqsQueueParameters:{BatchSize:1}}, Target=<target queue arn>, RoleArn=<role arn>, DesiredState=STOPPED); poll DescribePipe until CurrentState is STOPPED.
4. Cause 1: TagResource(resourceArn=<pipe arn>, tags={<a key longer than 128 chars>: "v"}). Inspect Error.Message — the emulator returns the bare sentence; AWS returns it wrapped in a {"message": "..."} JSON document with escaped single quotes.
5. Cause 2: TagResource(resourceArn=<pipe arn>, tags={"env": "keep-me"}), then UntagResource(resourceArn=<pipe arn>, tagKeys=[<a key longer than 128 chars>]). Inspect Error.Message — same missing envelope, with member name 'removedTagKeys' and the 'Member must satisfy constraint' clause.
6. Re-replay checks pipes.tag-resource-invalid-key-validation-rejected and pipes.untag-resource-malformed-key-validation-rejected to confirm the fix, and re-replay pipes.tag-resource-invalid-key-rejected (which currently passes) so the reconciliation noted in the description is verified.
