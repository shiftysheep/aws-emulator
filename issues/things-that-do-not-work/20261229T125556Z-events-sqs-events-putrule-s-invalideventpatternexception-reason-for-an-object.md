Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__sqs.put-rule-or-given-an-object-rejected-while-the-array-form-delivers
Issue-Key: events__sqs.put-rule-or-given-an-object-rejected-while-the-array-form-delivers|run#14|AssertionError|assert got == expected, f"PutRule with an object $or answered {got!r}, not {expected!r}"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 21b5ee04752c1c61ac384eda50036e7caee6638d

# events PutRule's InvalidEventPatternException reason for an object-valued $or is reworded

> _Note: this issue was identified against the code base at commit `21b5ee04752c1c61ac384eda50036e7caee6638d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRule

## Description
One cause.

Cause 1 of 1: the refusal reason for an event pattern whose "$or" is an object rather than an array uses emulator wording.

AWS: PutRule refuses such a pattern with HTTP 400 InvalidEventPatternException and the message 'Event pattern is not valid. Reason: It must be an Array followed with $or.\n at [Source: (String)"<the pattern as submitted>"; line: 1, column: <column just past the offending token>]'. Fixed text: "Event pattern is not valid. Reason: It must be an Array followed with $or." plus the " at [Source: (String)\"...\"; line: 1, column: N]" trailer; variable text: the submitted pattern string and the column. The code (InvalidEventPatternException), status and the Source/line/column trailer are already correct — only the Reason sentence diverges. Recorded behavior for the sentence.

Emulator: answers InvalidEventPatternException with Reason '"$or" must be an array of patterns' instead of 'It must be an Array followed with $or.'

Why: a client or test that matches AWS's documented reason sentence (or a user reading it) sees a different diagnosis for the same fault; tooling that classifies pattern faults by reason text misroutes it.

Fix: the PutRule event-pattern validator's reason string for a non-array $or.

Traces: events__sqs.put-rule-or-given-an-object-rejected-while-the-array-form-delivers.

## Evidence
Expected (AWS): ('InvalidEventPatternException', 'Event pattern is not valid. Reason: It must be an Array followed with $or.\n at [Source: (String)"{...}"; line: 1, column: 52]').
Actual (emulator): ('InvalidEventPatternException', 'Event pattern is not valid. Reason: "$or" must be an array of patterns\n at [Source: (String)"{...}"; line: 1, column: 52]').

## Steps to Reproduce
1. Call PutRule with EventPattern = {"source": ["<src>"], "$or": {"a": {"detail": {"tier": ["gold"]}}, "b": {"detail": {"region-code": ["eu"]}}}}.
2. Read the InvalidEventPatternException Message: the Reason clause differs from AWS's 'It must be an Array followed with $or.'
