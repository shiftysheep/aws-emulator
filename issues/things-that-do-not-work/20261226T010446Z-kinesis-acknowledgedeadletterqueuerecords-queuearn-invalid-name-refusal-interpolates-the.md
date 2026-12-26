Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected|run#23|AssertionError|assert (code, message) == ("InvalidArgumentException", want), (
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: d71daf5337c65e0ea04c8330f82a3d07771a53ed

# kinesis: AcknowledgeDeadLetterQueueRecords' QueueARN invalid-name refusal interpolates the offending ARN into a message AWS words value-free

> _Note: this issue was identified against the code base at commit `d71daf5337c65e0ea04c8330f82a3d07771a53ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AcknowledgeDeadLetterQueueRecords

## Description
Cause 1 of 1: AcknowledgeDeadLetterQueueRecords refuses a QueueARN that is inside the modelled length bound but whose queue-name segment carries characters the service does not allow with the right HTTP status (400) and the right error class (InvalidArgumentException), but it builds the parameter-refusal sentence from the VALUED template — it echoes the request's own QueueARN between "Value" and "for parameter" — where the behavioral corpus records the VALUELESS template for this operation.
Failing check: kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected.

AWS:      HTTP 400, error code InvalidArgumentException, message exactly "Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters." — recorded behavior only (the Smithy model states the constraint that is violated, not the prose). The whole sentence is FIXED text apart from two parts that come off the API and the model and never off one run: the member name as the API spells it (QueueARN) and the reason clause for this defect class. There is NO variable part taken from the request: the offending ARN is not echoed. Smithy (smithy_query query=operation operation=AcknowledgeDeadLetterQueueRecords, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): QueueARN required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$; Entries required, @length 1..10; modelled errors AccessDeniedException / InternalFailureException / InvalidArgumentException / ResourceNotFoundException / ThrottlingException — so InvalidArgumentException, which the emulator does return, is the right class, and 2048 is the bound the sibling length refusal names.
Emulator: HTTP 400 and error code InvalidArgumentException (both correct), but the message is the valued form, "Value <the QueueARN the request carried> for parameter QueueARN is invalid. Reason: queue name contains invalid characters." — the replayed value is the queue's own ARN extended by a further '/<padding>' segment to exactly 2048 characters, and the whole of it appears inside the message (the assertion's 120-character message tail is a run of the padding characters immediately before " for parameter QueueARN is invalid. Reason: queue name contains invalid characters."). The emulator gets the neighbouring beats of the same check right: the 2049-character QueueARN is refused InvalidArgumentException "Value for parameter QueueARN is invalid. Reason: must have length less than or equal to 2048.", and the unissued receipt handle on the queue's own ARN is reported in Failed as InvalidArgumentException "The receipt handle is not valid." — so the defect is isolated to WHICH parameter-refusal template this one reason clause is built from on this operation.
Why:      a client, SDK test, retry wrapper or log/alert aggregator that matches AWS's sentence never matches, and because the emulator interpolates a caller-supplied value the message is no longer a constant — it changes with every request, so grouping or de-duplicating the refusal by message explodes per ARN. Here the interpolated value is up to 2048 characters, so a single refusal message is two kilobytes of echoed request instead of a fixed sentence.
Fix:      the QueueARN name-character validation on the AcknowledgeDeadLetterQueueRecords handler (the queue record surface's shared QueueARN validation) and the parameter-refusal template it selects — service_common::validation_message::parameter_value_refusal is the valued form; this reason clause on this operation must use the valueless form instead. This MUST be scoped per operation and per reason clause rather than flipped globally: see the reconciliation note below.
Traces:   kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected (the 2048-character at-limit beat; the 2049-character length beat immediately before it passes).

RECONCILIATION — this conflicts with a RESOLVED issue and must not be fixed by flipping one shared template. The fixed wire issue 20261225T133356Z-kinesis-queuearn-invalid-name-refusal-drops-the-offending.md asserted the OPPOSITE requirement for the SAME reason clause on a DIFFERENT operation: for UpdateDeadLetterQueueRecordsVisibility the recorded message is "Value <QueueARN> for parameter QueueARN is invalid. Reason: queue name contains invalid characters." WITH the ARN interpolated. Its fix appears to have been applied to the shared template, which is why AcknowledgeDeadLetterQueueRecords now emits the valued form too. Both recordings are ground truth, so the valued/valueless choice is per operation (and, as that issue already noted, per reason clause — the structural "resource must start with 'queue/'" clause is valueless). A fixer must make this behavioral check pass WITHOUT regressing fixture kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused step task#6.

Other open issues named for orientation, none of which cover this: 20261225T073848Z-kinesis-queues-3-net-new-causes-acknowledgement-batch.md carries this same check id in its trace list but for an EARLIER assertion (the per-entry Failed ErrorMessage for an unresolvable receipt handle, which the emulator now answers correctly — the check advanced past it to this assertion, and the suite marked this failure neither ALREADY FILED nor OWNED); its own text predicted this tail as "not reached". 20261217T044347Z and 20261220T045851Z concern per-entry ErrorCode/visibility classification, not this parameter message.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 636/689 passed (92.3%); kinesis 311/341 (91%), 30 failed, of which 29 are OWNED by open issues and this one is net-new.

[mismatch] kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected
  File "check_kinesis_acknowledge_dead_letter_records_queue_arn_past_2048_characters_rejected.py", line 151, in run
    assert (code, message) == ("InvalidArgumentException", want), (
  AssertionError: a 2048-character QueueARN was refused with 'InvalidArgumentException', message ending 'ppppppppppppppppppppppppppppppppppppp for parameter QueueARN is invalid. Reason: queue name contains invalid characters.'

Expected (AWS, recorded):
  HTTP 400, Error.Code 'InvalidArgumentException',
  Error.Message 'Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters.'

Actual (emulator):
  HTTP 400, Error.Code 'InvalidArgumentException' (correct),
  Error.Message 'Value <request QueueARN> for parameter QueueARN is invalid. Reason: queue name contains invalid characters.'
  — the assertion prints only message[-120:], whose head is the tail of the echoed 2048-character ARN ('ppp...p', the padding the check appended), proving the request value is interpolated before ' for parameter'.

Fixed text vs variable parts: the required sentence is 'Value for parameter ' + <member name> + ' is invalid. Reason: queue name contains invalid characters.'; its only non-literal part is the member name QueueARN in API casing, which comes off the model. The echoed ARN the emulator inserts is a per-run request value (the check builds it as the queue's own generated ARN plus a '/'+'p'*n padding to exactly 2048 characters) and is not part of the requirement at all.

Passing neighbours in the same check, which bound the defect:
  - a 2049-character QueueARN -> InvalidArgumentException 'Value for parameter QueueARN is invalid. Reason: must have length less than or equal to 2048.' (matches; valueless form, model bound 2048)
  - AcknowledgeDeadLetterQueueRecords on the queue's own ARN with ReceiptHandle 'handle-this-queue-never-issued' -> 200 with Successful [] and Failed [{ReceiptHandle echoed, ErrorCode 'InvalidArgumentException', ErrorMessage 'The receipt handle is not valid.'}] (matches; services/service-com-amazonaws-kinesis-kinesis-20131202/src/state/queues/refusals.rs RECEIPT_HANDLE_NOT_VALID_MESSAGE line 186, selected at unresolvable_receipt_handle_message lines 240-248)
The assertion the check never reached: after the two refusals, describe_queue must still report the queue's QueueName and QueueStatus 'ACTIVE'.

Model evidence: smithy_query query=operation operation=AcknowledgeDeadLetterQueueRecords, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json -> input QueueARN (required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$), Entries (required, @length 1..10); output required Successful and Failed lists; errors AccessDeniedException(400)/InternalFailureException(500)/InvalidArgumentException(400)/ResourceNotFoundException(400)/ThrottlingException(400). The message prose is not modelled — recorded behavior only.

Source orientation (not a patch): the valued parameter-refusal template is service_common::validation_message::parameter_value_refusal, used for the queue record surface's parameter refusals (e.g. services/service-com-amazonaws-kinesis-kinesis-20131202/src/state/queues/refusals.rs lines 358-367 and 377-386 for VisibilityTimeoutSeconds, which legitimately DO carry their value). The QueueARN name-character check on the acknowledgement handlers must not reach that valued form.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay kinesis.acknowledge-dead-letter-records-queue-arn-past-2048-characters-rejected (or the whole simparity-behavioral-aws-v1 suite).
2. kinesis.create_stream(StreamName=<name>, StreamModeDetails={'StreamMode': 'ON_DEMAND'}) and wait for StreamStatus ACTIVE.
3. kinesis.create_queue(QueueName=<qname>, StreamConfigurationList=[{'StreamARN': <that stream's ARN>, 'StartingPosition': {'Type': 'LATEST'}}]) and wait for QueueStatus ACTIVE; keep the returned QueueARN.
4. With a client built with Config(parameter_validation=False) so the SDK does not reject it locally, call acknowledge_dead_letter_queue_records(QueueARN=<that ARN> + '/' + 'p'*n padded to EXACTLY 2048 characters, Entries=[{'ReceiptHandle': 'handle-this-queue-never-issued'}]).
   Expect: HTTP 400, Error.Code 'InvalidArgumentException', Error.Message exactly 'Value for parameter QueueARN is invalid. Reason: queue name contains invalid characters.'
   Observe: the same status and code, but 'Value <the 2048-character QueueARN you sent> for parameter QueueARN is invalid. Reason: queue name contains invalid characters.'
5. Confirm the 2049-character sibling still answers the valueless length sentence 'Value for parameter QueueARN is invalid. Reason: must have length less than or equal to 2048.' (it does today and must keep doing so).
6. Confirm describe_queue(QueueARN=<the real ARN>) still reports the queue's QueueName and QueueStatus 'ACTIVE' after both refusals — the tail of the check that was never reached.
7. Regression gate: re-replay wire fixture kinesis-dead-letter-visibility-update-queue-arn-with-invalid-name-refused step task#6, which requires the VALUED form of the same reason clause on UpdateDeadLetterQueueRecordsVisibility (resolved issue 20261225T133356Z). Both must pass simultaneously, so the valued/valueless choice has to be made per operation, not in one shared branch.
