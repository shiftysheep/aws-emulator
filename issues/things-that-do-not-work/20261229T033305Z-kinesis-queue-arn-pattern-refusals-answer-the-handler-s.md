Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-receive-queue-records-queue-arn-pattern-refused
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-receive-queue-records-queue-arn-pattern-refused kinesis-update-queue-records-visibility-queue-arn-pattern-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.message
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.message
Issue-Related: 20261228T073823Z-kinesis-receivedeadletterqueuerecords-and-the-pattern-layer-still-refuse-queuearn.md
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 50f741634ae7620b36cbcb33132165675792988a

# Queue-ARN @pattern refusals answer the handler's InvalidArgumentException parameter template instead of ValidationException

> _Note: this issue was identified against the code base at commit `50f741634ae7620b36cbcb33132165675792988a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveQueueRecords

## Description
This issue bundles 2 net-new root causes that share ONE fault: when a QueueARN violates the MODELLED @pattern, the refusal is produced by the operation handler's own parameter-check template (InvalidArgumentException, "Value for parameter ... is invalid. Reason: ...") instead of by the generic request-constraint layer AWS refuses such an input at (ValidationException, "1 validation error detected: ..."). The HTTP status 400 is correct in both causes; $.__type and $.message are wrong in both.

Shared model evidence (smithy_query query=operation operation=ReceiveQueueRecords,UpdateQueueRecordsVisibility and query=shape shape=QueueARN,ValidationException,InvalidArgumentException, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): QueueARN is required on both operations with @length min 1 max 2048 and @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$. ReceiveQueueRecords models AccessDeniedException, InternalFailureException, InvalidArgumentException, the KMS family, ResourceNotFoundException and ThrottlingException; UpdateQueueRecordsVisibility models AccessDeniedException, InternalFailureException, InvalidArgumentException, ResourceNotFoundException and ThrottlingException. ValidationException is modelled (client error, httpError 400 defaulted, single `message` member) but is NOT on either operation's error list, because it belongs to the generic request-constraint layer rather than to the operation. The two refusal wordings themselves are recorded behavior only.

Two templates are in play and must not be swapped. (a) REQUEST-CONSTRAINT layer: __type 'ValidationException', message "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — the fixed text is "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; its only variable parts are the member path in lowerCamel ('queueARN') and the modelled pattern, both read from the model, never from the request. (b) HANDLER parameter refusal: __type 'InvalidArgumentException', message "Value for parameter <MemberName> is invalid. Reason: <reason clause>." — reserved for the handler's own structural ARN rules, not for modelled-@pattern failures.

Cause 1 of 2: ReceiveQueueRecords with a QueueARN that violates the modelled @pattern.
  AWS:      400, __type 'ValidationException', message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+". (Smithy: ReceiveQueueRecords.QueueARN required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; ValidationException is a 400 client error. Message text: recorded behavior only.)
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'." — the handler's parameter template for an input AWS refuses before the handler runs.
  Why:      $.__type is the field clients branch on. A client expecting the generic ValidationException for a malformed member (botocore's error factory, typed Java/Go exceptions, SDK-level request-validation reporting) finds no matching branch and falls through to an unknown-error path; the message also no longer names the member path or the pattern that was broken, so a caller cannot see which constraint failed.
  Fix:      the ownership boundary between the generic request-constraint pass and ReceiveQueueRecords' handler-side ARN parsing — an input failing the modelled @pattern must be refused by the constraint pass with the ValidationException template before the handler's structural parameter checks run.
  Traces:   kinesis-receive-queue-records-queue-arn-pattern-refused#task#8 (cluster of 2, also #task#9).

Cause 2 of 2: UpdateQueueRecordsVisibility with the same @pattern-violating QueueARN.
  AWS:      400, __type 'ValidationException', the same generic constraint message with member path 'queueARN' and the same modelled pattern. (Smithy: UpdateQueueRecordsVisibility.QueueARN required, @length 1..2048, same @pattern; Entries required, @length 1..10.)
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."
  Why:      same as cause 1 — a batching client's per-request error handling has no branch for the wrong error family, and the refusal no longer identifies the member path that was rejected.
  Fix:      the same constraint-pass / handler boundary for UpdateQueueRecordsVisibility.
  Traces:   kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#8 (cluster of 2, also #task#9).

Note on existing issues. The open 20261228T073823Z-kinesis-receivedeadletterqueuerecords-and-the-pattern-layer-still-refuse-queuearn.md describes exactly these two causes in prose, but its replay pointer binds only kinesis-receive-dead-letter-queue-records-queue-arn-past-2048-refused#task#1 — its Issue-Trace-Ids carry BARE fixture ids with no #step — so this replay again reports owned_by EMPTY for both clusters and they are re-filed here with step-bound keys. A fixer must close them explicitly rather than assume that issue's replay covers them. 20261224T174121Z-kinesis-queue-arn-structural-refusals-still-answer-validationexception.md is the MIRROR of these two causes at steps task#6/task#7 of the SAME two fixtures, where a structural rule the handler owns must answer InvalidArgumentException: both step pairs must pass at once, so the change must DISTINGUISH modelled-@pattern failures (ValidationException) from the handler's structural rules (InvalidArgumentException) instead of swapping one template for the other. 20261226T083746Z-kinesis-queue-record-queuearn-refusals-select-the-wrong.md names the same boundary with no step-bound keys either.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 1042 passed, 19 mismatched, score 98.2%, bootstrap_signal false, emulator_up true, divergence_count 15). Both clusters: verdict mismatch, expected_status 400, actual_status 400 (status correct), stub_path EMPTY and owned_by EMPTY.

Cause 1 — fixture kinesis-receive-queue-records-queue-arn-pattern-refused, step task#8, divergence_key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.__type,$.message, affected_count 2 (also kinesis-receive-queue-records-queue-arn-pattern-refused#task#9):
  $.__type  expected 'ValidationException', got 'InvalidArgumentException'
  $.message expected "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"
            got      "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."

Cause 2 — fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused, step task#8, divergence_key service=kinesis|UpdateQueueRecordsVisibility|status=400->400|keys=$.__type,$.message, affected_count 2 (also kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#9): identical expected/actual pair on UpdateQueueRecordsVisibility.

Model evidence: smithy_query query=operation operation=ReceiveQueueRecords,UpdateQueueRecordsVisibility, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json — QueueARN required on both, @length min 1 max 2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; neither operation lists ValidationException among its errors, while query=shape shape=ValidationException shows it modelled as a 400 client error with a single `message` member.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: call ReceiveQueueRecords with a QueueARN that violates the modelled @pattern as recorded (an ARN whose resource segment is not 'queue/<name>'). Expect HTTP 400, __type 'ValidationException' and message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"; observe __type 'InvalidArgumentException' with "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'.". Equivalently replay fixture kinesis-receive-queue-records-queue-arn-pattern-refused steps task#8 and task#9.
3. Cause 2: repeat against UpdateQueueRecordsVisibility with any single Entries element and the same @pattern-violating QueueARN; replay fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused steps task#8 and task#9.
4. Regression guard: steps task#6/task#7 of the SAME two fixtures must STILL answer __type 'InvalidArgumentException' with the parameter template (they are the handler's structural rules, owned by 20261224T174121Z), so verify both step pairs after the change instead of swapping the two templates.
