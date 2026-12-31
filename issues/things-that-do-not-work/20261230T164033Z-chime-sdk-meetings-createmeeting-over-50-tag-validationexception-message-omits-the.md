Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-meetings.meeting-tag-count-beyond-fifty-rejected
Issue-Shape-Id: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Key: chime-sdk-meetings.meeting-tag-count-beyond-fifty-rejected|run#24|AssertionError|assert got == expected, f"CreateMeeting with {_LIMIT + 1} tags answered {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Trace-Services: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: d5fd57dfc3899c9915771136bec489846b989615

# CreateMeeting over-50-tag ValidationException message omits the rendered offending value, emitting "Value at 'tags'" instead of "Value '[Tag(key=..., value=...), ...]' at 'tags'"

> _Note: this issue was identified against the code base at commit `d5fd57dfc3899c9915771136bec489846b989615`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMeeting

## Description
One net-new root cause in the chime-sdk-meetings emulator, grounded in the single failing behavioral check of this run. It is not marked ALREADY FILED and not OWNED by any open issue. The nearest neighbours are checked and do not cover it: the open wire issue 20261229T211115Z-chime-sdk-meetings-tag-rules-diverge-key-charset covers the tag-key charset rule and the TagResource ceiling (BadRequest/"The resultant tag set must not have more than 50 user tags."), not CreateMeeting's constraint-violation rendering; the fixed issue 20261229T160907Z-chime-sdk-meetings-3-net-new-causes-primary fixed the TagResource ceiling cause of this same check and states explicitly that "the check stopped before reaching its 51-tag CreateMeeting assertion" — that assertion is now reached for the first time and is what fails here, so this is a new defect, not a reopening (the call IS refused, with the right code; only the message text diverges).

Cause 1 of 1: the ValidationException raised for a CreateMeeting whose Tags list exceeds the modeled maximum does not render the offending value into the message.
AWS: Smithy: CreateMeeting.Tags targets TagList with @length(min: 0, max: 50) (services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice model, CreateMeeting input member Tags); a request whose Tags list is longer than 50 violates that modeled length constraint and is refused by the AWS SDK front-end before the operation's own modeled errors (BadRequestException/LimitExceededException) are reached. Recorded behavior: error code ValidationException with the standard AWS constraint-violation message, whose template is: "1 validation error detected: Value '<rendered value>' at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length less than or equal to ". Variable parts taken from the request and the model: <rendered value> is the offending list rendered as the service's shape toString — for TagList that is '[' + ', '.join('Tag(key=<Key>, value=<Value>)' for each tag, in request order) + ']'; <memberName> is the wire/serialized member name of the violating input member ('tags'); <max> is the member's modeled @length max (50). No value from any single recording is part of the template.
Emulator: answers the right code (ValidationException) and the right trailing clause, but drops the "'<rendered value>' " segment entirely, producing "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50" — note "Value at 'tags'" where AWS writes "Value '[Tag(key=sim2real, value=...), Tag(key=label-01, value=value-01), ...]' at 'tags'". The quoted value list in any one replay is that run's tag set; the requirement is that the list the request sent is rendered there at all.
Why: a client that asserts on, logs, or parses AWS's constraint-violation message — the ordinary way an SDK user or a test harness identifies WHICH value was rejected — cannot recover the offending value, because the message no longer contains it; any equality or regex match against AWS's wording fails, and a caller sending several list members cannot tell from the message what it sent.
Fix: the shared constraint-violation message construction used by chime-sdk-meetings' request validation (the length-constraint branch that formats "1 validation error detected: ..." for CreateMeeting's Tags member) — render the violating value into the message between "Value " and " at '<member>'", single-quoted, using the shape's rendering (Tag(key=..., value=...) items joined with ', ' inside square brackets for a TagList), rather than emitting the clause with the value omitted.
Traces: chime-sdk-meetings.meeting-tag-count-beyond-fifty-rejected.

## Evidence
Suite: 35/36 passed (97.2%), 1 mismatched, listed under ### chime-sdk-meetings.

Cause 1 — check chime-sdk-meetings.meeting-tag-count-beyond-fifty-rejected, operation CreateMeeting (51 Tags):
  AssertionError: CreateMeeting with 51 tags answered ('ValidationException', "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50"), expected ('ValidationException', "1 validation error detected: Value '[Tag(key=sim2real, value=meeting-tag-count-beyond-fifty-rejected), Tag(key=label-01, value=value-01), Tag(key=label-02, value=value-02), ... Tag(key=label-50, value=value-50)]' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50")
  Error code: ValidationException on both sides — matches.
  Message divergence: the emulator emits "Value at 'tags'"; AWS emits "Value '<rendered list>' at 'tags'".
  Fixed text required: "1 validation error detected: Value '" ... "' at '" ... "' failed to satisfy constraint: Member must have length less than or equal to ". Variable parts: the rendered value of the offending list (from the request), the member name 'tags' (from the model's wire member name), and the limit 50 (the modeled @length max of CreateMeeting.Tags). The specific tag keys/values quoted above are this check's request values and are not part of the requirement.
  Smithy: CreateMeeting input member Tags -> TagList, @length {min: 0, max: 50}; CreateMeeting modeled errors are BadRequestException(400), ConflictException(409), ForbiddenException(403), LimitExceededException(400), ServiceFailureException(500), ServiceUnavailableException(503), ThrottlingException(429), UnauthorizedException(401) — the pre-dispatch length-constraint refusal is ValidationException, which both sides agree on.
  Everything earlier in the check passed: CreateMeeting with exactly 50 tags, the MeetingArn shape, the ListTagsForResource round-trip, the TagResource refusal past 50 tags (BadRequestException / "The resultant tag set must not have more than 50 user tags.") and the rewrite of a held key.

## Steps to Reproduce
1. CreateMeeting with a valid ClientRequestToken, MediaRegion and ExternalMeetingId and a Tags list of exactly 50 entries -> succeeds (correct today).
2. CreateMeeting with a fresh ClientRequestToken/ExternalMeetingId and a Tags list of 51 entries (e.g. [{Key: "sim2real", Value: "<check>"}] plus {Key: "label-NN", Value: "value-NN"} for NN = 01..50).
3. Expected: refused with code ValidationException and message "1 validation error detected: Value '[Tag(key=<k1>, value=<v1>), Tag(key=<k2>, value=<v2>), ...]' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50", where the bracketed list renders the 51 tags of the request in request order.
4. Observed: code ValidationException with message "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50" — the "'<rendered value>' " segment is missing.
5. Replay behavioral check chime-sdk-meetings.meeting-tag-count-beyond-fifty-rejected.
