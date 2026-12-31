Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events.put-events-blank-source-and-detail-type-route-verbatim-and-a-padded-detail-arrives-parsed events.put-events-empty-string-members-fail-as-missing-and-a-blank-detail-as-malformed-rejected events.put-events-entries-without-source-detail-type-or-detail-fail-each-entry-not-the-request-rejected events.put-events-missing-members-report-source-then-detail-type-then-detail-ahead-of-malformed-detail-rejected events.put-events-detail-integer-one-past-int64-range-rejected events.put-events-empty-and-hundred-entry-requests-rejected-whole-while-one-entry-delivers events.put-rule-and-create-archive-or-patterns-over-one-thousand-combinations-rejected events.put-rule-anything-but-wildcard-list-holding-a-number-rejected-while-an-all-string-list-is-stored events.numeric-equality-folds-negative-zero-and-separates-doubles-past-the-sixth-decimal
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events.put-events-blank-source-and-detail-type-route-verbatim-and-a-padded-detail-arrives-parsed|run#20|AssertionError|assert sent["FailedEntryCount"] == 0, f"the exact entry failed: {sent['Entries']!r}"
Issue-Key: events.put-events-empty-string-members-fail-as-missing-and-a-blank-detail-as-malformed-rejected|run#31|AssertionError|assert got == refused[label], f"entry {label} answered {result!r}, expected {refused[label]!r}"
Issue-Key: events.put-events-entries-without-source-detail-type-or-detail-fail-each-entry-not-the-request-rejected|run#25|AssertionError|assert _results(whole) == [(*_SOURCE_MISSING, False)] * len(bare), (
Issue-Key: events.put-events-missing-members-report-source-then-detail-type-then-detail-ahead-of-malformed-detail-rejected|run#25|AssertionError|assert (got.get("ErrorCode"), got.get("ErrorMessage")) == want and "EventId" not in got, (
Issue-Key: events.put-events-detail-integer-one-past-int64-range-rejected|run#22|AssertionError|assert resp["FailedEntryCount"] == 2, f"FailedEntryCount {resp['FailedEntryCount']!r}: {results!r}"
Issue-Key: events.put-events-empty-and-hundred-entry-requests-rejected-whole-while-one-entry-delivers|run#31|AssertionError|assert got == over, (
Issue-Key: events.put-rule-and-create-archive-or-patterns-over-one-thousand-combinations-rejected|_refusal#16|AssertionError|raise AssertionError(f"the request was accepted, but AWS refuses it: {answer!r}")
Issue-Key: events.put-rule-anything-but-wildcard-list-holding-a-number-rejected-while-an-all-string-list-is-stored|run#17|AssertionError|assert got == expected, f"PutRule with a number in the glob list answered {got!r}, not {expected!r}"
Issue-Key: events.numeric-equality-folds-negative-zero-and-separates-doubles-past-the-sixth-decimal|run#7|AssertionError|assert verdicts == expected, (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82

# events: 8 net-new causes in PutEvents entry validation, PutRule/CreateArchive pattern limits and the numeric matcher

> _Note: this issue was identified against the code base at commit `4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Eight net-new root causes in the EventBridge `events` surface, all grounded in failing behavioral checks of this suite. None is covered by an open issue: the only neighbouring open issues are 20261229T125556Z-events-sqs-events-putrule-s-invalideventpatternexception-reason-for-an-object.md (the $or-object reason, a different reason string), 20261222T145136Z-events-putevents-through-a-global-endpoint-endpointid-set.md (global endpoints) and 20261102T091831Z-events-lambda-s3-the-health-event-export-pipeline.md (filed under a different service heading); they do not cover anything below.

Cause 1 of 8: a whitespace-only Source/DetailType is refused as missing.
AWS: Smithy PutEventsRequestEntry.Source and .DetailType are plain `String` members with no length or pattern constraint; the modelled note says Detail, DetailType and Source are 'required for EventBridge to successfully send an event to an event bus' — i.e. the member must be PRESENT, not non-blank. Recorded behavior: an entry whose Source is a single space and whose DetailType is two spaces is accepted (FailedEntryCount 0), delivered with `source` and `detail-type` carrying those exact blank strings verbatim, and matched by a rule whose pattern is {"source":[" "],"detail-type":["  "]}. Only the exact spacing matches; wider/narrower spacing does not.
Emulator: the entry is failed with ErrorCode `InvalidArgument` and ErrorMessage `Parameter DetailType is not valid. Reason: DetailType is a required argument.` (fixed text is `Parameter <Member> is not valid. Reason: <Member> is a required argument.`; the variable part is the member name taken from the request).
Why: a client that uses blank strings as a routing value gets every such event refused, and blank-value rules can never be exercised.
Fix: the PutEvents handler's per-entry validation — treat only an ABSENT member (and, per Cause 2, the empty string) as missing; never trim before the presence test.
Traces: events.put-events-blank-source-and-detail-type-route-verbatim-and-a-padded-detail-arrives-parsed

Cause 2 of 8: an empty-string Detail is answered MalformedDetail instead of the required-argument refusal.
AWS: recorded behavior — Detail="" is failed with ErrorCode `InvalidArgument` and ErrorMessage `Parameter Detail is not valid. Reason: Detail is a required argument.`, while a whitespace-only Detail ("  \t ") is failed with ErrorCode `MalformedDetail` and ErrorMessage `Detail is malformed.` (both strings are fixed text; `Detail` is the member name). The same request shows Source="" and DetailType="" also answered as required-argument refusals, which the emulator gets right.
Emulator: Detail="" is failed with ErrorCode `MalformedDetail`, ErrorMessage `Detail is malformed.` — the empty string is classified as malformed JSON instead of as an absent member.
Why: a client branching on ErrorCode (retry vs. fix-the-payload) takes the wrong branch for an empty Detail.
Fix: the PutEvents handler's per-entry validation — the empty string collapses to 'missing'; only a non-empty string that is not a JSON object is MalformedDetail.
Traces: events.put-events-empty-string-members-fail-as-missing-and-a-blank-detail-as-malformed-rejected

Cause 3 of 8: missing required members are reported in the wrong precedence.
AWS: recorded behavior — when one entry is missing more than one of Source, DetailType and Detail, exactly one failure is reported and the member named follows the fixed precedence Source, then DetailType, then Detail, and any of those outranks MalformedDetail. So an entry carrying only {EventBusName} answers `Parameter Source is not valid. Reason: Source is a required argument.`, and an entry carrying Detail but neither Source nor DetailType also answers the Source refusal.
Emulator: the order is inverted. A bare entry ({EventBusName} only, also with Resources or Time) answers `Parameter Detail is not valid. Reason: Detail is a required argument.`, and an entry with Detail only answers `Parameter DetailType is not valid. Reason: DetailType is a required argument.` — Detail is reported ahead of DetailType, which is reported ahead of Source.
Why: a client that surfaces the first reported member to its user is told to add the wrong field, and a test asserting AWS's reported member fails on every multi-omission entry.
Fix: the PutEvents handler's per-entry validation — evaluate the presence checks in the order Source, DetailType, Detail and return on the first miss, before the Detail JSON parse.
Traces: events.put-events-entries-without-source-detail-type-or-detail-fail-each-entry-not-the-request-rejected, events.put-events-missing-members-report-source-then-detail-type-then-detail-ahead-of-malformed-detail-rejected

Cause 4 of 8: a Detail JSON integer outside the signed 64-bit range is accepted.
AWS: recorded behavior — in one PutEvents batch carrying Detail bodies whose integer is 2^63-1, 2^63, -(2^63) and -(2^63)-1, the two out-of-range entries are failed with ErrorCode `MalformedDetail` and ErrorMessage `Detail is malformed.` (fixed text) and carry no EventId, FailedEntryCount is 2, and the two in-range entries are accepted and delivered with their integer intact. Resending only the in-range entries succeeds.
Emulator: all four entries are accepted, FailedEntryCount 0, each with an EventId.
Why: a client relying on EventBridge to reject a detail it cannot represent gets the event accepted and then delivered (or silently altered) downstream, with no error to act on.
Fix: the PutEvents handler's Detail parse — a JSON number that is an integer outside i64 range makes the detail malformed for that entry only.
Traces: events.put-events-detail-integer-one-past-int64-range-rejected

Cause 5 of 8: the Entries length refusal does not echo the rejected value.
AWS: Smithy PutEvents.Entries is `PutEventsRequestEntryList` with @length min 1, max 10. Recorded behavior — a 100-entry request is refused `ValidationException` with `1 validation error detected: Value '[<entry>, <entry>, ...]' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 10`, where the echoed value is the whole list rendered one entry per element as `PutEventsRequestEntry(time=<Time|null>, source=<Source>, resources=<Resources|null>, detailType=<DetailType>, eventGroupId=null, detail=<Detail>, eventBusName=<EventBusName>, traceHeader=<TraceHeader|null>, kmsKeyIdentifier=null, internalMetadata=null)`; the fixed text is the `1 validation error detected: Value '...' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 10` frame and the per-entry field names, and the variable parts are the member values taken from the request. The empty-list refusal (`Value '[]' at 'entries' ... length greater than or equal to 1`), which the emulator gets right, shows the same frame echoes the value.
Emulator: the refusal is `ValidationException` with `1 validation error detected: Value '100 items' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 10` — a placeholder item count replaces the echoed list.
Why: a client (or a test) that parses the echoed value out of the message to report which entries were refused gets a count instead.
Fix: the shared request-validation message builder for list-length constraints — render the list value, not a count.
Traces: events.put-events-empty-and-hundred-entry-requests-rejected-whole-while-one-entry-delivers

Cause 6 of 8: a pattern whose $or arrays multiply past 1000 combinations is stored instead of refused.
AWS: Smithy PutRule and CreateArchive both model `InvalidEventPatternException` (client, HTTP 400) and an EventPattern of up to 4096 characters. Recorded behavior — a pattern with three nested `$or` arrays yielding 10*10*10 = 1000 combinations is accepted and read back verbatim by DescribeRule/DescribeArchive, while the same shape at 10*10*11 = 1100 (still under the size bound) is refused `InvalidEventPatternException` with `Event pattern is not valid. Reason: Or operator is producing over 1000 rule combinations` (fixed text). The refused rule is never created (DescribeRule answers `ResourceNotFoundException` `Rule <name> does not exist on EventBus <bus>.`), a refused replacement leaves the existing rule's pattern unchanged, and CreateArchive draws the same line (DescribeArchive answers `ResourceNotFoundException` `Archive <name> does not exist.`).
Emulator: PutRule returns 200 with a RuleArn and stores the 1100-combination pattern; the bound is never computed.
Why: a client is allowed to create a rule AWS would reject, so the same template fails only against real AWS, and the emulator then has to evaluate a pattern AWS would never hold.
Fix: the event-pattern validator shared by the PutRule and CreateArchive handlers — multiply the per-level `$or` arm counts and refuse past 1000.
Traces: events.put-rule-and-create-archive-or-patterns-over-one-thousand-combinations-rejected

Cause 7 of 8: the anything-but/wildcard non-string refusal is reworded and its source clause is emitted twice.
AWS: recorded behavior — PutRule with a pattern whose `{"anything-but": {"wildcard": [...]}}` list holds a number is refused `InvalidEventPatternException` with `Event pattern is not valid. Reason: Unsupported anything-but pattern: wildcard` followed by ONE location clause ` at [Source: (String)"<the EventPattern sent>"; line: 1, column: <column of the anything-but key>]`. The fixed text is the reason `Unsupported anything-but pattern: wildcard` and the `at [Source: (String)"..."; line: N, column: N]` frame; the pattern text, line and column are taken from the request.
Emulator: the reason is replaced by `wildcard match pattern must be a string`, and the location clause is appended TWICE (the identical ` at [Source: (String)"..."; line: 1, column: ...]` repeated), with a column pointing at the wildcard list rather than at the anything-but key.
Why: a client matching on the reason text to tell 'unsupported anything-but operand' from other pattern faults sees an unknown reason, and the duplicated clause makes the message unparseable by anything splitting on ' at [Source:'.
Fix: the event-pattern validator's anything-but branch and the error-message assembler that appends the source location (append it once).
Traces: events.put-rule-anything-but-wildcard-list-holding-a-number-rejected-while-an-all-string-list-is-stored

Cause 8 of 8: the numeric `=` matcher equates a value with the adjacent double.
AWS: recorded behavior (TestEventPattern over {"numeric": ["=", 0]} / {"numeric": ["=", 0.1]}) — equality folds the spellings of the same double (0, -0, -0.0, 0e5 all match 0; 0.1, 0.10000000000000001, 1e-1 all match 0.1) and separates every distinct double, including the next double BELOW one tenth, 0.09999999999999999, which must NOT match `= 0.1`; 1e-7, 1e-300, 4.9e-324, -1e-300, 0.1000001 and 0.1000000001 likewise do not match.
Emulator: every verdict matches AWS except `next-double-below-one-tenth` (0.09999999999999999), which is reported as matching `= 0.1` — the comparison rounds or compares at reduced precision instead of comparing the parsed doubles.
Why: a rule filtering on an exact numeric value also matches its neighbouring double, so a near-miss event is delivered to a target that must not receive it.
Fix: the event-pattern matcher's numeric comparator — compare the two values as parsed f64s for exact equality, with no epsilon or decimal rounding.
Traces: events.numeric-equality-folds-negative-zero-and-separates-doubles-past-the-sixth-decimal

## Evidence
Cause 1 — expected: entry accepted (FailedEntryCount 0) and delivered with source " " / detail-type "  "; actual: `[{'ErrorCode': 'InvalidArgument', 'ErrorMessage': 'Parameter DetailType is not valid. Reason: DetailType is a required argument.'}]`.
Cause 2 — expected `('InvalidArgument', 'Parameter Detail is not valid. Reason: Detail is a required argument.')` for Detail=""; actual `{'ErrorCode': 'MalformedDetail', 'ErrorMessage': 'Detail is malformed.'}`.
Cause 3 — expected `('InvalidArgument', 'Parameter Source is not valid. Reason: Source is a required argument.')` for a bare entry and for an entry carrying only Detail; actual `Parameter Detail is not valid. Reason: Detail is a required argument.` (bare) and `Parameter DetailType is not valid. Reason: DetailType is a required argument.` (Detail only).
Cause 4 — expected FailedEntryCount 2 with `('MalformedDetail', 'Detail is malformed.')` on the 2^63 and -(2^63)-1 entries; actual FailedEntryCount 0 and four EventIds returned.
Cause 5 — expected a ValidationException message echoing the 100 entries as `Value '[PutEventsRequestEntry(time=null, source=..., resources=null, detailType=..., eventGroupId=null, detail=..., eventBusName=..., traceHeader=null, kmsKeyIdentifier=null, internalMetadata=null), ...]' at 'entries' ... less than or equal to 10'; actual a 138-character message ending `1 validation error detected: Value '100 items' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 10`.
Cause 6 — expected `('InvalidEventPatternException', 'Event pattern is not valid. Reason: Or operator is producing over 1000 rule combinations')`; actual HTTP 200 with a RuleArn for the 1100-combination pattern.
Cause 7 — expected `Event pattern is not valid. Reason: Unsupported anything-but pattern: wildcard\n at [Source: (String)"<pattern>"; line: 1, column: 84]`; actual `Event pattern is not valid. Reason: wildcard match pattern must be a string\n at [Source: (String)"<pattern>"; line: 1, column: 96]\n at [Source: (String)"<pattern>"; line: 1, column: 96]`.
Cause 8 — expected verdict False for detail.level 0.09999999999999999 against {"numeric": ["=", 0.1]}; actual True (all thirteen other spellings agree with AWS).

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite; all eight causes are reproduced by the check ids in trace_ids.
2. Cause 1: create a bus and a rule with EventPattern {"source":[" "],"detail-type":["  "]}, target an SQS queue, then PutEvents one entry with Source=" ", DetailType="  " and a padded JSON Detail — expect FailedEntryCount 0 and delivery with the blank values verbatim.
3. Cause 2/3: PutEvents a batch holding {Source:"",DetailType:"g",Detail:"{}"}, {Source:"s",DetailType:"",Detail:"{}"}, {Source:"s",DetailType:"d",Detail:""}, {Source:"s",DetailType:"b",Detail:"  \t "}, plus a bare {EventBusName:<bus>} entry and an entry carrying only Detail — compare each result's ErrorCode/ErrorMessage with the precedence Source > DetailType > Detail > MalformedDetail.
4. Cause 4: PutEvents four entries whose Detail is '{"slot":"x","total":<v>}' for v in 2^63-1, 2^63, -(2^63), -(2^63)-1 — expect FailedEntryCount 2 with MalformedDetail on the out-of-range two.
5. Cause 5: PutEvents with 100 valid entries (no client-side validation) and read the ValidationException message.
6. Cause 6: PutRule / CreateArchive with a pattern whose nested $or arrays yield 10*10*11 combinations (JSON under 2048 bytes) — expect InvalidEventPatternException and no rule/archive created.
7. Cause 7: PutRule with EventPattern {"source":["example.storage"],"detail":{"path":[{"anything-but":{"wildcard":["*/tmp/*",7]}}]}} and read the message.
8. Cause 8: TestEventPattern the pattern {"detail":{"level":[{"numeric":["=",0]},{"numeric":["=",0.1]}]}} against a detail whose level is 0.09999999999999999 — expect no match.
