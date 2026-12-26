Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: a2879f7605b296459659116e176fa0321e333cfc

# kinesis QueueARN invalid-name refusal drops the offending ARN from AWS's parameter message

> _Note: this issue was identified against the code base at commit `a2879f7605b296459659116e176fa0321e333cfc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDeadLetterQueueRecordsVisibility

## Description
Cause 1 of 1: UpdateDeadLetterQueueRecordsVisibility refuses a QueueARN whose queue-name segment contains characters the service does not allow with the right status (400) and the right error class, but its message omits the interpolated value: AWS's parameter-refusal sentence for this reason clause echoes the offending ARN between "Value" and "for parameter", and the emulator emits the valueless variant of the template.

  AWS:      400, __type 'InvalidArgumentException', message "Value <QueueARN> for parameter QueueARN is invalid. Reason: queue name contains invalid characters." — the fixed text is "Value " + " for parameter QueueARN is invalid. Reason: queue name contains invalid characters."; the single interpolated part is the request's own QueueARN value, reproduced verbatim (recorded behavior only; the Smithy model states only the constraint that is violated, not the message). Smithy (smithy_query query=operation operation=UpdateDeadLetterQueueRecordsVisibility, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): QueueARN required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; modelled errors AccessDenied/InternalFailure/InvalidArgument/ResourceNotFound/Throttling, so InvalidArgumentException — which the emulator does return — is the right class.
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters." — the member name and reason clause are correct, but the request's QueueARN is not interpolated, so the sentence reads "Value for parameter ..." with no value.
  Why:      the message is the only place the refusal names WHICH ARN was rejected. A caller passing several queue ARNs across a batch of calls (or logging the failure for an operator) cannot tell from the emulator's text which value broke the rule, where AWS's text identifies it exactly; any client, test or log scraper that matches or extracts the echoed ARN finds nothing.
  Fix:      the error-message construction for the handler-owned QueueARN name validation on UpdateDeadLetterQueueRecordsVisibility — the parameter-refusal template must take the 'Value <value> for parameter <Member>' form for this reason clause, interpolating the request's QueueARN, rather than the valueless form.
  Traces:   kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused#task#6 (single-member cluster).

Note: the valueless form IS correct for the structural reason clause "resource must start with 'queue/'" recorded elsewhere in this corpus, so this must not be fixed by appending the value to every reason clause. Note on existing issues: 20261222T024941Z-kinesis-queue-arn-refusals-the-handler-owns-are-answered.md and 20261224T174121Z-kinesis-queue-arn-structural-refusals-still-answer-validationexception.md cover the WRONG ERROR CLASS (ValidationException instead of InvalidArgumentException) on ReceiveQueueRecords/UpdateQueueRecordsVisibility for the structural defect; neither carries this replay key and neither covers the message's missing value on the name-character defect — the emulator already answers the correct class here. 20261217T044347Z-kinesis-visibility-and-restore-batch-entries-report-resourcenotfoundexception-instead.md owns task#5 of this same fixture (a per-entry receipt-handle message), not task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 134 fixtures, 1061 steps, 1040 passed, 21 mismatched, score 98.0%, bootstrap_signal false, emulator_up true. Cluster verdict 'mismatch', stub_path EMPTY, owned_by EMPTY.

Fixture kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused, step task#6, divergence_key service=kinesis|UpdateDeadLetterQueueRecordsVisibility|status=400->400|keys=$.message:
  status:   expected 400, got 400 (correct)
  $.__type: not reported as diverging — 'InvalidArgumentException' on both sides (correct)
  $.message: expected 'Value arn:aws:kinesis:us-west-2:000000000000:queue/ff7cc45d03ad6c2dd1137a8e665ccf4a/extra for parameter QueueARN is invalid. Reason: queue name contains invalid characters.'
             got      'Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters.'

Fixed vs variable: fixed text is "Value " ... " for parameter QueueARN is invalid. Reason: queue name contains invalid characters." with the member named in API casing (QueueARN); the only variable part is the request's own QueueARN value echoed after "Value ". The region, the all-zeros account id and the queue-name hash in the recorded expectation are that recording's request values, not requirements — the requirement is that whatever QueueARN the request carried is echoed.

Model evidence: smithy_query query=operation operation=UpdateDeadLetterQueueRecordsVisibility (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json) — QueueARN required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; errors AccessDeniedException/InternalFailureException/InvalidArgumentException/ResourceNotFoundException/ThrottlingException. The message text is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Call UpdateDeadLetterQueueRecordsVisibility with a QueueARN that satisfies the modelled pattern but whose queue-name segment contains characters the service rejects (the recorded case appends an extra '/<segment>' after the queue name), plus any single Entries element.
3. Expect HTTP 400, __type 'InvalidArgumentException', message "Value <the QueueARN you sent> for parameter QueueARN is invalid. Reason: queue name contains invalid characters."; observe the same status and class but the message "Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters." with the ARN missing.
4. Equivalently replay fixture kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused at step task#6 and assert $.message.
5. After the fix, confirm the structural-ARN refusals elsewhere in the corpus (reason clause "resource must start with 'queue/'") still use the VALUELESS "Value for parameter QueueARN is invalid. ..." form, i.e. the value is interpolated per reason clause rather than globally.
