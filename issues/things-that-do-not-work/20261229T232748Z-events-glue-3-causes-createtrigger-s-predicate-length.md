Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__glue.conditional-trigger-predicate-over-500-conditions-rejected events__glue.event-trigger-batching-condition-without-batch-size-rejected events__glue.event-started-workflow-relays-its-event-id-through-a-conditional-chain
Issue-Key: events__glue.conditional-trigger-predicate-over-500-conditions-rejected|run#38|AssertionError|assert got == expected, (
Issue-Key: events__glue.event-trigger-batching-condition-without-batch-size-rejected|run#30|AssertionError|assert got == ("ValidationException",
Issue-Key: events__glue.event-started-workflow-relays-its-event-id-through-a-conditional-chain|run#34|AssertionError|assert batching == {"BatchSize": 1, "BatchWindow": _DOCUMENTED_DEFAULT_WINDOW_S}, (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.glue#AWSGlue
Issue-Commit: 4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82

# events__glue: 3 causes — CreateTrigger's predicate-length and batchSize refusals are reworded and an EVENT trigger's BatchWindow default is never stored

> _Note: this issue was identified against the code base at commit `4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTrigger

## Description
Three net-new root causes in Glue's EventBridge-trigger surface, each grounded in a failing check of this suite. No open issue covers them.

Cause 1 of 3: the predicate-condition length refusal does not echo the rejected value.
AWS: Smithy Glue Predicate.Conditions targets `ConditionList` with @length min 0, max 500, and CreateTrigger answers `ValidationException` for a violation. Recorded behavior — a CONDITIONAL trigger whose Predicate.Conditions holds 501 conditions is refused `ValidationException` with `1 validation error detected: Value '[<condition>, <condition>, ...]' at 'predicate.conditions' failed to satisfy constraint: Member must have length less than or equal to 500`, where each element is rendered `Condition(logicalOperator=<LogicalOperator>, jobName=<JobName>, state=<State>, crawlerName=<CrawlerName|null>, crawlState=<CrawlState|null>)`. The fixed text is that frame and the per-condition field names; the values come from the request. The refused trigger is not created (GetTrigger answers EntityNotFoundException).
Emulator: the message is `1 validation error detected: Value at 'predicate.conditions' failed to satisfy constraint: Member must have length less than or equal to 500` — the `Value '<echoed list>'` clause is dropped entirely (140 characters where AWS sends the echoed list).
Why: a client that parses the echoed value to report which conditions were refused gets nothing, and the message does not match AWS's documented validation frame.
Fix: the CreateTrigger handler's request validation / the shared list-length validation message builder — echo the rendered list value.
Traces: events__glue.conditional-trigger-predicate-over-500-conditions-rejected

Cause 2 of 3: an omitted EventBatchingCondition.BatchSize is refused as null instead of as 0 below the range bound.
AWS: Smithy Glue EventBatchingCondition.BatchSize is `required` with @range min 1, max 100. Recorded behavior — CreateTrigger with Type=EVENT and EventBatchingCondition={BatchWindow:<n>} and no BatchSize is refused `ValidationException` with `1 validation error detected: Value '0' at 'eventBatchingCondition.batchSize' failed to satisfy constraint: Member must have value greater than or equal to 1` (the absent integer is defaulted to 0 and then fails the range bound), and the trigger is not created and adds no node to the workflow graph.
Emulator: the refusal is `1 validation error detected: Value null at 'eventBatchingCondition.batchSize' failed to satisfy constraint: Member must not be null` — a required/not-null refusal rather than the range refusal, with `null` where AWS echoes `'0'`.
Why: a client matching on the constraint text ('greater than or equal to 1') to distinguish a bad value from a missing member takes the wrong branch, and the echoed value differs.
Fix: the CreateTrigger handler's EventBatchingCondition validation — default the absent integer to 0 and run the range check.
Traces: events__glue.event-trigger-batching-condition-without-batch-size-rejected

Cause 3 of 3: an EVENT trigger created without BatchWindow reads back with no BatchWindow instead of the 900-second default.
AWS: Smithy EventBatchingCondition.BatchWindow has @range min 1, max 900 and is documented as the window after which the trigger fires; AWS documents 900 seconds as the default when it is omitted. Recorded behavior — a trigger created with EventBatchingCondition={BatchSize: 1} and no BatchWindow reads back from GetTrigger as EventBatchingCondition {BatchSize: 1, BatchWindow: 900}.
Emulator: GetTrigger answers EventBatchingCondition {'BatchSize': 1} — BatchWindow is absent.
Why: a client reading the trigger back cannot see the window the trigger will actually use, and round-tripping the read value changes the trigger's meaning.
Fix: the CreateTrigger handler's state write (or the GetTrigger serializer) — materialize the documented BatchWindow default of 900 when the member is omitted.
Traces: events__glue.event-started-workflow-relays-its-event-id-through-a-conditional-chain

## Evidence
Cause 1 — expected a 50780-character ValidationException whose message ends `... state=SUCCEEDED, crawlerName=null, crawlState=null)]' at 'predicate.conditions' failed to satisfy constraint: Member must have length less than or equal to 500`; actual a 140-character message ending `1 validation error detected: Value at 'predicate.conditions' failed to satisfy constraint: Member must have length less than or equal to 500`.
Cause 2 — expected `('ValidationException', "1 validation error detected: Value '0' at 'eventBatchingCondition.batchSize' failed to satisfy constraint: Member must have value greater than or equal to 1")`; actual `('ValidationException', "1 validation error detected: Value null at 'eventBatchingCondition.batchSize' failed to satisfy constraint: Member must not be null")`.
Cause 3 — expected GetTrigger EventBatchingCondition `{'BatchSize': 1, 'BatchWindow': 900}`; actual `{'BatchSize': 1}`.

## Steps to Reproduce
1. Create a Glue workflow and a job.
2. Cause 1: CreateTrigger Type=CONDITIONAL with Predicate={Logical:'ANY', Conditions:[501 conditions of {LogicalOperator:'EQUALS', JobName:<job>, State:'SUCCEEDED'}]} and read the ValidationException message; then GetTrigger to confirm it was not created.
3. Cause 2: CreateTrigger Type=EVENT with EventBatchingCondition={'BatchWindow': <1..900>} and no BatchSize (bypassing client-side validation) and read the message.
4. Cause 3: CreateTrigger Type=EVENT with EventBatchingCondition={'BatchSize': 1} only, then GetTrigger and read EventBatchingCondition.
