Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-receive-dead-letter-queue-records-queue-arn-past-2048-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-receive-dead-letter-queue-records-queue-arn-past-2048-refused kinesis-receive-queue-records-queue-arn-pattern-refused kinesis-update-queue-records-visibility-queue-arn-pattern-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|ReceiveDeadLetterQueueRecords|4xx->4xx|$.message
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.__type
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.__type
Issue-Related: 20261226T083746Z-kinesis-queue-record-queuearn-refusals-select-the-wrong.md
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: b0bd77254126c901139d5fcc82f2420997402a78

# ReceiveDeadLetterQueueRecords and the pattern layer still refuse QueueARN with the wrong reason clause and error family

> _Note: this issue was identified against the code base at commit `b0bd77254126c901139d5fcc82f2420997402a78`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveDeadLetterQueueRecords

## Description
This issue bundles 3 net-new root causes that share ONE fault: when a QueueARN is refused, the emulator selects its refusal from the wrong rule or from the wrong validation layer, so the 400 body carries a reason clause or an error family AWS does not use for that input. The HTTP status 400 is correct in all three causes; $.message is wrong in all three and $.__type is wrong in two.

Shared model evidence (smithy_query query=operation operation=ReceiveDeadLetterQueueRecords,ReceiveQueueRecords,UpdateQueueRecordsVisibility, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): QueueARN is required on all three with @length min 1 max 2048 and @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$. ReceiveDeadLetterQueueRecords and ReceiveQueueRecords model AccessDeniedException, InternalFailureException, InvalidArgumentException, the KMS family (KMSAccessDenied, KMSDisabled, KMSInvalidState, KMSNotFound, KMSOptInRequired, KMSThrottling), ResourceNotFoundException and ThrottlingException; UpdateQueueRecordsVisibility models AccessDenied, InternalFailure, InvalidArgument, ResourceNotFound, Throttling. ValidationException is not on any of those lists because it belongs to the generic request-constraint layer, not the operation. The two refusal wordings are recorded behavior only.

Two refusal templates are in play and must not be confused. (a) The HANDLER's parameter refusal: __type 'InvalidArgumentException', message "Value for parameter <MemberName> is invalid. Reason: <reason clause>." - fixed text is "Value for parameter ", " is invalid. Reason: " and the terminating period; the member name is the input member in API casing (QueueARN) and the reason clause names the single rule that failed. (b) The REQUEST-CONSTRAINT layer's refusal: __type 'ValidationException', message "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" - its only variable parts are the member path in lowerCamel ('queueARN') and the modelled pattern, both taken from the model.

Cause 1 of 3: ReceiveDeadLetterQueueRecords with a QueueARN past the modelled 2048-character maximum whose queue-name segment also carries characters outside the queue-name charset.
  AWS:      400, __type 'InvalidArgumentException' (correct in the emulator), message "Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters." - the whole reason clause here is fixed text; nothing from the request is echoed. AWS reports the queue-NAME rule for this input.
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: region must be 'us-west-2'." - it reports the ARN's region-segment rule instead, with the endpoint/request region interpolated (that region literal is a variable, never a constant of the requirement).
  Why:      the client is told the wrong thing is wrong with its ARN. A caller that reads the reason clause to repair its input rewrites the region - which is not the defect - while the actual defect (an unusable queue name in an over-long ARN) is never surfaced, so the retry loops on a request that can never succeed.
  Fix:      the precedence of the ARN-segment rules in ReceiveDeadLetterQueueRecords' handler-side QueueARN parsing: for this input class the queue-name charset rule must be the one evaluated and reported, matching the sibling receive operation's recorded ordering rather than a fixed region-first order.
  Traces:   kinesis-receive-dead-letter-queue-records-queue-arn-past-2048-refused#task#1.

Cause 2 of 3: ReceiveQueueRecords with a QueueARN that violates the modelled @pattern and must be refused by the request-constraint layer.
  AWS:      400, __type 'ValidationException', message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+" - member path and pattern are the variable parts and both come from the model. (Smithy: QueueARN @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$. Message text recorded behavior only.)
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'." - it answers with the handler's parameter template for an input AWS rejects at the generic constraint layer.
  Why:      __type is the field clients branch on. A client expecting the generic ValidationException for a malformed member (botocore's error factory, typed Java/Go exceptions, SDK-level request-validation reporting) takes no matching branch and falls through to an unknown-error path; the message also no longer names the member path or the pattern that was broken.
  Fix:      the ownership boundary between the generic request-constraint pass and ReceiveQueueRecords' handler-side ARN parsing - inputs failing the modelled @pattern must be refused by the constraint pass with the ValidationException template before the handler's parameter checks run.
  Traces:   kinesis-receive-queue-records-queue-arn-pattern-refused#task#8 (cluster of 2: also #task#9).

Cause 3 of 3: UpdateQueueRecordsVisibility with the same @pattern-violating QueueARN.
  AWS:      400, __type 'ValidationException', the same generic constraint message as cause 2 with member path 'queueARN' and the same modelled pattern. (Smithy: UpdateQueueRecordsVisibility.QueueARN required, @length 1..2048, same @pattern; errors AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling.)
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."
  Why:      same as cause 2; a batching client's per-request error handling has no branch for the wrong error family, and the refusal no longer identifies the member path.
  Fix:      the same constraint-pass/handler boundary for UpdateQueueRecordsVisibility.
  Traces:   kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#8 (cluster of 2: also #task#9).

Note on existing issues. The open 20261226T083746Z-kinesis-queue-record-queuearn-refusals-select-the-wrong.md describes the same boundary and names these two pattern fixtures in prose, but its replay pointer binds only kinesis-receive-queue-records-queue-arn-past-its-maximum-length-refused#task#6 (its Issue-Trace-Ids carry bare fixture ids with no #step), so the replay reports owned_by EMPTY for causes 2 and 3 and they are re-filed here with the step-bound keys; a fixer must close them explicitly rather than assume that issue's replay covers them. 20261224T174121Z-kinesis-queue-arn-structural-refusals-still-answer-validationexception.md is the MIRROR of causes 2/3 at steps task#6/task#7 of the same two fixtures, where a STRUCTURAL rule the handler owns must answer InvalidArgumentException - both step pairs must pass at once, so the fix must distinguish modelled-@pattern failures (ValidationException) from the handler's structural rules (InvalidArgumentException) instead of swapping one template for the other. 20261226T010446Z-kinesis-acknowledgedeadletterqueuerecords-queuearn-invalid-name-refusal-interpolates-the.md concerns a different operation's invalid-name wording and carries none of these keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 1033 passed, 28 mismatched, score 97.4%, bootstrap_signal false, emulator_up true, divergence_count 17). All three clusters: verdict mismatch, expected_status 400, actual_status 400 - the status is correct; stub_path and owned_by EMPTY for all three.

Cause 1 - fixture kinesis-receive-dead-letter-queue-records-queue-arn-past-2048-refused, step task#1, divergence_key service=kinesis|ReceiveDeadLetterQueueRecords|status=400->400|keys=$.message, affected_count 1:
  $.message expected "Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters."
            got      "Value for parameter QueueARN is invalid. Reason: region must be 'us-west-2'."
  $.__type is correct (InvalidArgumentException) and is not part of this cause. The 'us-west-2' literal in the served message is the endpoint/request region, a per-environment value.

Cause 2 - fixture kinesis-receive-queue-records-queue-arn-pattern-refused, step task#8, divergence_key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.__type,$.message, affected_count 2 (also #task#9):
  $.__type  expected 'ValidationException', got 'InvalidArgumentException'
  $.message expected "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"
            got      "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."

Cause 3 - fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused, step task#8, divergence_key service=kinesis|UpdateQueueRecordsVisibility|status=400->400|keys=$.__type,$.message, affected_count 2 (also #task#9): identical expected/actual pair on UpdateQueueRecordsVisibility.

Model evidence: smithy_query query=operation operation=ReceiveDeadLetterQueueRecords,ReceiveQueueRecords,UpdateQueueRecordsVisibility, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json - QueueARN required on all three, @length min 1 max 2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; ReceiveDeadLetterQueueRecords/ReceiveQueueRecords errors = AccessDeniedException, InternalFailureException, InvalidArgumentException, KMSAccessDeniedException, KMSDisabledException, KMSInvalidStateException, KMSNotFoundException, KMSOptInRequired, KMSThrottlingException, ResourceNotFoundException, ThrottlingException; UpdateQueueRecordsVisibility errors = AccessDeniedException, InternalFailureException, InvalidArgumentException, ResourceNotFoundException, ThrottlingException.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: call ReceiveDeadLetterQueueRecords with a QueueARN of the recorded shape that exceeds the 2048-character maximum and whose queue-name segment contains characters outside the queue-name charset. Expect HTTP 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters."; observe the reason clause "region must be '<endpoint region>'." instead. Equivalently replay fixture kinesis-receive-dead-letter-queue-records-queue-arn-past-2048-refused step task#1 asserting $.message.
3. Cause 2: call ReceiveQueueRecords with a QueueARN that violates the modelled @pattern as recorded. Expect HTTP 400, __type 'ValidationException' and the message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"; observe __type 'InvalidArgumentException' with "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'.". Equivalently replay fixture kinesis-receive-queue-records-queue-arn-pattern-refused steps task#8 and task#9.
4. Cause 3: repeat step 3 against UpdateQueueRecordsVisibility with any single Entries element; replay fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused steps task#8 and task#9.
5. Regression guard: steps task#6/task#7 of the same two pattern fixtures (owned by 20261224T174121Z) must STILL answer __type 'InvalidArgumentException' with the parameter template, so verify both step pairs after the change rather than swapping the two templates; likewise keep the region-first reason clause for the ReceiveQueueRecords over-length input recorded in 20261226T083746Z, which cause 1 does not contradict.
