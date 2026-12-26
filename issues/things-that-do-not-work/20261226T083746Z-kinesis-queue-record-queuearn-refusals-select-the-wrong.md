Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused kinesis-receive-queue-records-queue-arn-pattern-refused kinesis-update-queue-records-visibility-queue-arn-pattern-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.message
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.message
Issue-Related: 20261224T174121Z-kinesis-queue-arn-structural-refusals-still-answer-validationexception.md
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 5fbd468bd771a9b5e95929e85c08409d041264fe

# kinesis queue-record QueueARN refusals select the wrong reason clause and the wrong error family

> _Note: this issue was identified against the code base at commit `5fbd468bd771a9b5e95929e85c08409d041264fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveQueueRecords

## Description
This issue bundles 3 net-new root causes that share ONE fault: when a QueueARN is refused by the two queue-record operations (ReceiveQueueRecords, UpdateQueueRecordsVisibility), the emulator picks its refusal from the wrong rule and from the wrong validation layer, so the body carries a reason clause or an error family AWS does not use for that input. The HTTP status 400 is correct in all three causes; $.message is wrong in all three and $.__type is wrong in two.

Shared model evidence (smithy_query query=operation operation=ReceiveQueueRecords,UpdateQueueRecordsVisibility, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): QueueARN is required on both operations with @length 1..2048 and @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$. Modelled errors of ReceiveQueueRecords: AccessDeniedException, InternalFailureException, InvalidArgumentException, KMSAccessDeniedException, KMSDisabledException, KMSInvalidStateException, KMSNotFoundException, KMSOptInRequired, KMSThrottlingException, ResourceNotFoundException, ThrottlingException. Modelled errors of UpdateQueueRecordsVisibility: AccessDeniedException, InternalFailureException, InvalidArgumentException, ResourceNotFoundException, ThrottlingException. The two refusal wordings below are recorded behavior only; the model states only the pattern/length constraints and the error sets.

Two refusal templates are in play and must not be confused. (a) The HANDLER's parameter refusal: __type 'InvalidArgumentException', message "Value for parameter <MemberName> is invalid. Reason: <reason clause>." — fixed text is "Value for parameter ", " is invalid. Reason: " and the terminating period; the member name is the request's input member in API casing (QueueARN) and the reason clause names the single rule that failed (e.g. "region must be '<request region>'."). No request value is echoed. (b) The REQUEST-CONSTRAINT layer's refusal: __type 'ValidationException', message "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — its only variable parts are the member path (lowerCamel, 'queueARN') and the modelled pattern.

Cause 1 of 3: ReceiveQueueRecords with a QueueARN past its maximum length whose region segment is also wrong.
  AWS:      400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: region must be '<region>'." — the fixed text is "Value for parameter QueueARN is invalid. Reason: region must be '" plus "'."; the region is the variable part and is the region the request was signed for / the endpoint's region (the recording shows us-west-2). AWS evaluates the ARN's region segment first and reports THAT rule, not a queue-name rule. (Smithy: ReceiveQueueRecords.QueueARN required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; error InvalidArgumentException modelled. Message text recorded behavior only.)
  Emulator: 400, __type 'InvalidArgumentException' (correct family), message "Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters." — it reports the queue-name charset rule instead of the region rule.
  Why:      the client is told the wrong thing is wrong with its ARN. A caller that parses or logs the reason clause to repair its input edits the queue name, which is not the defect; the actual defect (an ARN for the wrong region, i.e. a cross-region call that AWS will never serve) is never surfaced, so the retry loops on an unfixable request.
  Fix:      the ordering/precedence of the ARN-segment rules inside ReceiveQueueRecords' handler-side QueueARN parsing — the region check must be evaluated (and reported) before the queue-name charset check.
  Traces:   kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused#task#6.

Cause 2 of 3: ReceiveQueueRecords with a QueueARN that violates the modelled @pattern and must be refused by the request-constraint layer.
  AWS:      400, __type 'ValidationException', message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+" — fixed text is "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; variable parts are the member path and the modelled pattern, both taken from the model. (Smithy: QueueARN @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$. Message text recorded behavior only.)
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'." — it answers with the handler's parameter template for an input AWS rejects at the generic constraint layer.
  Why:      __type is the field clients branch on. A client expecting the generic ValidationException for a malformed member (botocore errorfactory, typed Java/Go exceptions, SDK-level request-validation reporting) takes no matching branch and degrades to an unknown-error path; the message also no longer names the member path or the pattern it broke.
  Fix:      the ownership boundary between the generic request-constraint pass and ReceiveQueueRecords' handler-side ARN parsing — inputs failing the modelled @pattern must be refused by the constraint pass with the ValidationException template, before the handler's parameter checks run.
  Traces:   kinesis-receive-queue-records-queue-arn-pattern-refused#task#8 (cluster of 2: also #task#9).

Cause 3 of 3: UpdateQueueRecordsVisibility with the same @pattern-violating QueueARN.
  AWS:      400, __type 'ValidationException', same generic constraint message as cause 2 with member path 'queueARN' and the same modelled pattern. (Smithy: UpdateQueueRecordsVisibility.QueueARN required, @length 1..2048, same @pattern; errors AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling.)
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."
  Why:      same as cause 2; a batching client's per-request error handling has no branch for the wrong error family, and the refusal no longer identifies the member path.
  Fix:      the same constraint-pass/handler boundary for UpdateQueueRecordsVisibility.
  Traces:   kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#8 (cluster of 2: also #task#9).

Note on existing issues. 20261218T190917Z-kinesis-queue-api-input-refusals-come-from-the-wrong.md is marked FIXED and previously carried exactly these two fixtures' task#8/task#9 steps; the replay now reports owned_by EMPTY for both clusters and the divergence has inverted (ValidationException was expected, InvalidArgumentException is served), so that resolved issue does not cover causes 2 and 3 — the layers appear to have been swapped globally rather than separated. The still-open 20261224T174121Z-kinesis-queue-arn-structural-refusals-still-answer-validationexception.md is the MIRROR of causes 2/3 at steps task#6/task#7 of the same two fixtures, where a structural rule the HANDLER owns must answer InvalidArgumentException; both sets of steps must pass at once, so the fix must distinguish the modelled-@pattern failures (ValidationException) from the handler's structural rules (InvalidArgumentException) instead of switching one template for the other. 20261217T044347Z-kinesis-visibility-and-restore-batch-entries-report-resourcenotfoundexception-instead.md and 20261226T010446Z-kinesis-acknowledgedeadletterqueuerecords-queuearn-invalid-name-refusal-interpolates-the.md concern per-entry batch messages and the AcknowledgeDeadLetterQueueRecords invalid-name wording, and carry none of these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 1041 passed, 20 mismatched, score 98.1%, bootstrap_signal false, emulator_up true, divergence_count 12). All three clusters: verdict mismatch, expected_status 400, actual_status 400 — the status is correct; stub_path and owned_by are EMPTY for all three.

Cause 1 — fixture kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused, step task#6, divergence_key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.message, affected_count 1:
  $.message expected "Value for parameter QueueARN is invalid. Reason: region must be 'us-west-2'."
            got      "Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters."
  Fixed vs variable: "Value for parameter QueueARN is invalid. Reason: region must be '" + <region> + "'." — the region literal in the recording (us-west-2) is the request/endpoint region, not a constant of the requirement. $.__type is correct (InvalidArgumentException) and is not part of this cause.

Cause 2 — fixture kinesis-receive-queue-records-queue-arn-pattern-refused, step task#8, divergence_key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.__type,$.message, affected_count 2 (also #task#9):
  $.__type  expected 'ValidationException', got 'InvalidArgumentException'
  $.message expected "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"
            got      "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."

Cause 3 — fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused, step task#8, divergence_key service=kinesis|UpdateQueueRecordsVisibility|status=400->400|keys=$.__type,$.message, affected_count 2 (also #task#9): identical expected/actual pair on UpdateQueueRecordsVisibility.

Model evidence: smithy_query query=operation operation=ReceiveQueueRecords,UpdateQueueRecordsVisibility (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json) — QueueARN required on both, @length min 1 max 2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; ReceiveQueueRecords errors = AccessDeniedException, InternalFailureException, InvalidArgumentException, KMSAccessDeniedException, KMSDisabledException, KMSInvalidStateException, KMSNotFoundException, KMSOptInRequired, KMSThrottlingException, ResourceNotFoundException, ThrottlingException; UpdateQueueRecordsVisibility errors = AccessDeniedException, InternalFailureException, InvalidArgumentException, ResourceNotFoundException, ThrottlingException.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: call ReceiveQueueRecords with a QueueARN of the recorded shape that exceeds the 2048-character maximum and whose region segment is not the request's region. Expect HTTP 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: region must be '<request region>'."; observe the reason clause "queue name contains invalid characters." instead. Equivalently replay fixture kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused step task#6 asserting $.message.
3. Cause 2: call ReceiveQueueRecords with a QueueARN that violates the modelled @pattern as recorded. Expect HTTP 400, __type 'ValidationException' and the "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: ..." message; observe __type 'InvalidArgumentException' with "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'.". Equivalently replay fixture kinesis-receive-queue-records-queue-arn-pattern-refused steps task#8 and task#9.
4. Cause 3: repeat step 3 against UpdateQueueRecordsVisibility with any single Entries element; replay fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused steps task#8 and task#9.
5. Regression guard: steps task#6/task#7 of the same two pattern fixtures (owned by 20261224T174121Z) must STILL answer __type 'InvalidArgumentException' with the parameter template, so verify both step pairs after the change rather than swapping the two templates.
