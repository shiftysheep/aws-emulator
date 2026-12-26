Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-receive-queue-records-queue-arn-pattern-refused
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-receive-queue-records-queue-arn-pattern-refused kinesis-update-queue-records-visibility-queue-arn-pattern-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.message
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.message
Issue-Related: 20261218T190917Z-kinesis-queue-api-input-refusals-come-from-the-wrong.md
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: e634b52e32cd5dbb6c492b32e8fe298a2077e5a1

# Queue ARN refusals the handler owns are answered ValidationException instead of InvalidArgumentException

> _Note: this issue was identified against the code base at commit `e634b52e32cd5dbb6c492b32e8fe298a2077e5a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveQueueRecords

## Description
This issue bundles 2 net-new root causes that share ONE fault: a QueueARN whose ARN STRUCTURE is wrong in a way AWS polices inside the operation handler (the resource segment does not start with 'queue/') is refused by the emulator's generic request-constraint pass instead, so the response carries __type 'ValidationException' and the generic constraint template rather than __type 'InvalidArgumentException' and AWS's parameter-refusal sentence. The HTTP status 400 is correct in both; $.__type and $.message are both wrong.

Shared model evidence (smithy_query query=operation operation=ReceiveQueueRecords,UpdateQueueRecordsVisibility, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): QueueARN is required on both operations, @length 1..2048 and @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$. The modelled error set of ReceiveQueueRecords is AccessDenied/InternalFailure/InvalidArgument/KMSAccessDenied/KMSDisabled/KMSInvalidState/KMSNotFound/KMSOptInRequired/KMSThrottling/ResourceNotFound/Throttling, and of UpdateQueueRecordsVisibility is AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling — ValidationException is in NEITHER set, because it is the protocol-level constraint error raised ahead of handler dispatch, which is precisely why it is the wrong answer for a defect AWS reports from inside the handler. The message texts are recorded behavior only.

The two templates must not be swapped. AWS's handler-level parameter refusal, which is the requirement here: __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: <reason clause>." — fixed text with the member named in API casing (QueueARN) and a per-defect reason clause; for the structural defect recorded here the clause is "resource must start with 'queue/'". AWS's generic constraint refusal, which the emulator substitutes: __type 'ValidationException', message "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". No value from the request is echoed in either template.

Why (common): __type is the field clients branch on. A client (botocore errorfactory, typed Java/Go exceptions, any retry/reporting wrapper) that handles InvalidArgumentException for a bad queue argument takes no matching branch at all here, because it receives an error class that is not even in the operation's modelled error set — it degrades to a generic unknown-error path. The message is equally unmatchable, and the diagnostic is strictly worse: AWS names the exact structural rule the ARN broke, while the emulator only restates the modelled regex.

Fix (common): the ownership boundary between the generic constraint pass and the queue handlers' ARN parsing for ReceiveQueueRecords and UpdateQueueRecordsVisibility — ARN-structure rules the handler owns must be evaluated in the handler and answered InvalidArgumentException with the parameter template, instead of being swept up by the request-level @pattern check and answered ValidationException.

Cause 1 of 2: ReceiveQueueRecords with a QueueARN whose resource segment does not start with 'queue/'.
  AWS:      400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'." — fixed text; the member name QueueARN and the reason clause are the only parts, and the offending ARN is not echoed.
  Emulator: 400, __type 'ValidationException', message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+" — the generic constraint pass answered first.
  Why:      the caller gets an error class outside the operation's modelled error set and a message that restates a regex instead of naming the structural rule its ARN broke.
  Fix:      let ReceiveQueueRecords' handler ARN parsing own this rule and emit the parameter template.
  Traces:   kinesis-receive-queue-records-queue-arn-pattern-refused#task#6 (cluster of 2: also #task#7).

Cause 2 of 2: UpdateQueueRecordsVisibility with the same structural QueueARN defect.
  AWS:      400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."
  Emulator: 400, __type 'ValidationException', message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+".
  Why:      same as cause 1; ValidationException is not in this operation's modelled error set either, so a batching client's per-request error handling has no branch for what it receives.
  Fix:      the same handler-owned ARN parsing for UpdateQueueRecordsVisibility.
  Traces:   kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#6 (cluster of 2: also #task#7).

Note on existing issues: 20261218T190917Z-kinesis-queue-api-input-refusals-come-from-the-wrong.md is the MIRROR IMAGE on the same two operations and the same two fixtures but different steps (#task#8/#task#9) — there the recorded answer is ValidationException and the emulator returns InvalidArgumentException. It carries only those replay keys, so it does not cover task#6/task#7, where the swap runs the other way; fixing only that issue leaves these steps diverging (and a naive fix of it would make these worse). 20261217T044347Z-kinesis-malformed-queue-arns-that-satisfy-their-constraints-are.md covers ARNs answered ResourceNotFoundException instead of a format refusal, a different wrong answer, and does not carry these keys either.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 1015 passed, 46 mismatched, score 95.7%). Both clusters: verdict mismatch, expected_status 400, actual_status 400 — status correct, $.__type and $.message both diverge; stub_path and owned_by are empty for both.

Cause 1 — kinesis-receive-queue-records-queue-arn-pattern-refused#task#6, divergence_key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.__type,$.message:
  $.__type  expected 'InvalidArgumentException', got 'ValidationException'
  $.message expected "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."
            got      "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"
  1 further member: #task#7.

Cause 2 — kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#6, divergence_key service=kinesis|UpdateQueueRecordsVisibility|status=400->400|keys=$.__type,$.message: identical expected/actual pair on UpdateQueueRecordsVisibility. 1 further member: #task#7.

Fixed vs variable: in the expected message the fixed text is "Value for parameter QueueARN is invalid. Reason: " plus the terminating period, the member name QueueARN comes from the request's input member (API casing), and the reason clause "resource must start with 'queue/'" states the structural rule that failed. No request value is interpolated by AWS.

Model evidence: smithy_query query=operation operation=ReceiveQueueRecords,UpdateQueueRecordsVisibility (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json) — QueueARN required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; errors on ReceiveQueueRecords = AccessDenied/InternalFailure/InvalidArgument/KMS*/ResourceNotFound/Throttling, on UpdateQueueRecordsVisibility = AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling. ValidationException appears in neither modelled error set.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: call ReceiveQueueRecords with a QueueARN of the recorded structural shape whose resource segment does not begin with 'queue/' (e.g. arn:aws:kinesis:<region>:<12-digit account>:stream/<name>). Expect HTTP 400 with __type 'InvalidArgumentException' and message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."; observe __type 'ValidationException' with the generic "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: ..." message.
3. Cause 2: repeat step 2 against UpdateQueueRecordsVisibility with any single Entries element; the same wrong error family is returned.
4. Equivalently replay fixtures kinesis-receive-queue-records-queue-arn-pattern-refused (task#6, task#7) and kinesis-update-queue-records-visibility-queue-arn-pattern-refused (task#6, task#7), asserting $.__type and $.message on each.
5. Check the fix against steps task#8/task#9 of the same two fixtures as well (owned by 20261218T190917Z-kinesis-queue-api-input-refusals-come-from-the-wrong.md): those inputs must still answer ValidationException, so the two layers must be separated rather than globally switched.
