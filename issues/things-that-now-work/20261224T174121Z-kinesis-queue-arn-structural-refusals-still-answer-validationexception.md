Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-receive-queue-records-queue-arn-pattern-refused
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-receive-queue-records-queue-arn-pattern-refused kinesis-update-queue-records-visibility-queue-arn-pattern-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.__type
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.__type
Issue-Related: 20261222T024941Z-kinesis-queue-arn-refusals-the-handler-owns-are-answered.md
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 5a5c1e46da8fe63b5058782322a88324c70cc004

# kinesis queue ARN structural refusals still answer ValidationException on the two queue-record read/visibility operations

> _Note: this issue was identified against the code base at commit `5a5c1e46da8fe63b5058782322a88324c70cc004`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveQueueRecords

## Description
This issue bundles 2 net-new root causes that share ONE fault: a QueueARN whose ARN STRUCTURE is wrong in a way AWS polices inside the operation handler (the resource segment does not begin with 'queue/') is refused by the emulator's generic request-level constraint pass instead of by the handler, so the response carries __type 'ValidationException' and the generic regex-constraint template rather than __type 'InvalidArgumentException' and AWS's parameter-refusal sentence. The HTTP status 400 is correct in both causes; $.__type and $.message are both wrong.

Shared model evidence (smithy_query query=operation operation=ReceiveQueueRecords,UpdateQueueRecordsVisibility, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): QueueARN is required on both operations with @length 1..2048 and @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$. The modelled error set of ReceiveQueueRecords is AccessDeniedException/InternalFailureException/InvalidArgumentException/KMSAccessDeniedException/KMSDisabledException/KMSInvalidStateException/KMSNotFoundException/KMSOptInRequired/KMSThrottlingException/ResourceNotFoundException/ThrottlingException; of UpdateQueueRecordsVisibility it is AccessDeniedException/InternalFailureException/InvalidArgumentException/ResourceNotFoundException/ThrottlingException. ValidationException is in NEITHER set, which is exactly why it is the wrong answer for a defect AWS reports from inside the handler. The two message texts are recorded behavior only.

The two templates must not be swapped. AWS's handler-level parameter refusal, which is the requirement here: __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: <reason clause>." — the fixed text is "Value for parameter QueueARN is invalid. Reason: " plus the terminating period; the member is named in its API casing (QueueARN, taken from the request's input member) and the reason clause states the structural rule that failed, here "resource must start with 'queue/'". No value from the request is echoed. AWS's generic constraint refusal, which the emulator substitutes, is __type 'ValidationException', message "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — the member path and the pattern are its only variable parts.

Why (common): __type is the field clients branch on. A client that handles InvalidArgumentException for a bad queue argument (botocore's errorfactory, typed Java/Go exceptions, any retry or reporting wrapper) takes no matching branch at all, because it is handed an error class that is not even in the operation's modelled error set and degrades to a generic unknown-error path. The message is equally unmatchable, and the diagnostic is strictly worse: AWS names the exact structural rule the ARN broke, while the emulator only restates the modelled regex.

Fix (common): the ownership boundary between the generic request-constraint pass and the queue handlers' ARN parsing for ReceiveQueueRecords and UpdateQueueRecordsVisibility — ARN-structure rules the handler owns must be evaluated in the handler and answered InvalidArgumentException with the parameter template, instead of being swept up by the request-level @pattern check and answered ValidationException.

Cause 1 of 2: ReceiveQueueRecords with a QueueARN whose resource segment does not start with 'queue/'.
  AWS:      400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'." (Smithy: ReceiveQueueRecords.QueueARN required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; error InvalidArgumentException modelled, ValidationException not modelled; message text recorded behavior only.)
  Emulator: 400, __type 'ValidationException', message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\d{12}:queue/\S+".
  Why:      the caller receives an error class outside the operation's modelled error set and a message that restates a regex instead of naming the structural rule its ARN broke.
  Fix:      ReceiveQueueRecords' handler-side queue-ARN parsing must own this rule and emit the parameter template.
  Traces:   kinesis-receive-queue-records-queue-arn-pattern-refused#task#6 (cluster of 2: also #task#7).

Cause 2 of 2: UpdateQueueRecordsVisibility with the same structural QueueARN defect.
  AWS:      400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'." (Smithy: UpdateQueueRecordsVisibility.QueueARN required, same @length/@pattern; errors AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling — no ValidationException.)
  Emulator: 400, __type 'ValidationException', with the same generic regex-constraint message as cause 1.
  Why:      same as cause 1; a batching client's per-request error handling has no branch for an error family the operation does not model.
  Fix:      the same handler-owned ARN parsing for UpdateQueueRecordsVisibility.
  Traces:   kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#6 (cluster of 2: also #task#7).

Note on existing issues: 20261222T024941Z-kinesis-queue-arn-refusals-the-handler-owns-are-answered.md describes the same two operations and fixtures, but the replay reports owned_by empty for both clusters — it carries only the $.message replay keys, while the live divergence keys are service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.__type,$.message and service=kinesis|UpdateQueueRecordsVisibility|status=400->400|keys=$.__type,$.message, so these steps are still un-gated and still diverging on BOTH fields. 20261218T190917Z-kinesis-queue-api-input-refusals-come-from-the-wrong.md is the MIRROR IMAGE on the same two fixtures at different steps (#task#8/#task#9), where the recorded answer is ValidationException and the emulator returns InvalidArgumentException: a global switch of the two templates would fix these two steps and break those, so the two layers must be separated rather than swapped. 20261217T044347Z-kinesis-malformed-queue-arns-that-satisfy-their-constraints-are.md covers ARNs that PASS the @pattern and are answered ResourceNotFoundException — a different wrong answer on ARNs that reach the handler — and carries neither of these keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 1039 passed, 22 mismatched, score 97.9%, bootstrap_signal false, emulator_up true). Both clusters: verdict mismatch, expected_status 400, actual_status 400 — the status is correct, $.__type and $.message both diverge; stub_path and owned_by are EMPTY for both.

Cause 1 — fixture kinesis-receive-queue-records-queue-arn-pattern-refused, step task#6, divergence_key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.__type,$.message:
  $.__type  expected 'InvalidArgumentException', got 'ValidationException'
  $.message expected "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."
            got      "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"
  affected_count 1 further member: kinesis-receive-queue-records-queue-arn-pattern-refused#task#7.

Cause 2 — fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused, step task#6, divergence_key service=kinesis|UpdateQueueRecordsVisibility|status=400->400|keys=$.__type,$.message: identical expected/actual pair on UpdateQueueRecordsVisibility. affected_count 1 further member: #task#7.

Fixed vs variable in the expected message: the fixed text is "Value for parameter QueueARN is invalid. Reason: " and the terminating period; the member name QueueARN is the request's input member in API casing; the reason clause "resource must start with 'queue/'" states the structural rule that failed. AWS interpolates no request value, and in particular does not echo the offending ARN. In the emulator's message the variable parts are the member path ('queueARN') and the modelled pattern.

Model evidence: smithy_query query=operation operation=ReceiveQueueRecords,UpdateQueueRecordsVisibility (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json) — QueueARN required, @length min 1 max 2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$ on both; errors on ReceiveQueueRecords = AccessDeniedException, InternalFailureException, InvalidArgumentException, KMSAccessDeniedException, KMSDisabledException, KMSInvalidStateException, KMSNotFoundException, KMSOptInRequired, KMSThrottlingException, ResourceNotFoundException, ThrottlingException; on UpdateQueueRecordsVisibility = AccessDeniedException, InternalFailureException, InvalidArgumentException, ResourceNotFoundException, ThrottlingException. ValidationException appears in neither modelled error set.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: call ReceiveQueueRecords with a QueueARN of the recorded structural shape whose resource segment does not begin with 'queue/' (e.g. arn:aws:kinesis:<region>:<12-digit account>:stream/<name>). Expect HTTP 400 with __type 'InvalidArgumentException' and message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."; observe __type 'ValidationException' with "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+".
3. Cause 2: repeat step 2 against UpdateQueueRecordsVisibility with any single Entries element; the same wrong error family and message are returned.
4. Equivalently replay fixture kinesis-receive-queue-records-queue-arn-pattern-refused steps task#6 and task#7, and fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused steps task#6 and task#7, asserting $.__type and $.message on each.
5. Re-check steps task#8/task#9 of the same two fixtures (owned by 20261218T190917Z-kinesis-queue-api-input-refusals-come-from-the-wrong.md): those inputs must STILL answer ValidationException with the generic constraint template, so the fix must separate the request-constraint layer from the handler's ARN parsing rather than globally switching the two error families.
