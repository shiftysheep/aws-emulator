Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs.send-message-attribute-missing-its-type-value-or-name-rejected sqs.fifo-send-refused-for-an-untyped-attribute-leaves-its-deduplication-id-unused sqs.send-message-batch-entry-with-an-incomplete-attribute-fails-alone-rejected sqs.message-attribute-type-without-a-dot-before-its-label-rejected sqs.message-attribute-with-both-value-fields-rejected sqs.send-message-list-valued-attribute-rejected sqs.trace-header-with-a-list-or-second-value-field-rejected sqs.fifo-list-valued-attribute-refusal-leaves-its-deduplication-ids-unclaimed sqs.empty-receipt-handle-rejected-and-the-message-kept
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs.send-message-attribute-missing-its-type-value-or-name-rejected|run#10|AssertionError|assert got == ("InvalidParameterValue", no_type), f"{label}: got {got!r}, expected {no_type!r}"
Issue-Key: sqs.fifo-send-refused-for-an-untyped-attribute-leaves-its-deduplication-id-unused|run#8|AssertionError|assert got == want, f"the untyped send gave {got!r}, expected {want!r}"
Issue-Key: sqs|SendMessageBatch|MissingParameter
Issue-Key: sqs|SendMessage|InvalidParameterValue
Issue-Key: sqs.message-attribute-with-both-value-fields-rejected|run#9|AssertionError|assert got == want_err, (
Issue-Key: sqs.send-message-list-valued-attribute-rejected|run#8|AssertionError|assert got == (_CODE, _SEND_MESSAGE), (
Issue-Key: sqs.trace-header-with-a-list-or-second-value-field-rejected|run#12|AssertionError|assert got == (_LIST_CODE, _LIST_ON_SEND), (
Issue-Key: sqs.fifo-list-valued-attribute-refusal-leaves-its-deduplication-ids-unclaimed|run#12|AssertionError|assert single == ("AWS.SimpleQueueService.UnsupportedOperation",
Issue-Key: sqs.empty-receipt-handle-rejected-and-the-message-kept|run#22|AssertionError|assert failed == [("blank", "ReceiptHandleIsInvalid", missing, True)], (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 21b5ee04752c1c61ac384eda50036e7caee6638d

# sqs: 6 causes — message-attribute refusals pick the wrong fault class and wording, a dotted custom type is rejected, a batch entry's fault fails the whole request, and list-valued attributes use a home-grown code

> _Note: this issue was identified against the code base at commit `21b5ee04752c1c61ac384eda50036e7caee6638d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendMessage

## Description
Six net-new causes in SQS message-attribute validation.

Cause 1 of 6: a message attribute with NO DataType is answered as a missing request parameter instead of an invalid attribute.
AWS: SendMessage with a MessageAttributes entry that carries a value but an empty/absent DataType is refused HTTP 400 InvalidParameterValue with "Message (user) attribute '<attribute name>' must contain a non-empty attribute type." Fixed text: "Message (user) attribute '" ... "' must contain a non-empty attribute type."; variable: the attribute's name from the request.
Emulator: answers ('MissingParameter', 'The request must contain the parameter DataType.') — the wrong code, and a message that names a request parameter rather than the attribute at fault. (The sibling faults AWS words as "Message (user) attribute '<name>' must contain a non-empty value of type '<type>'." and "The request must contain non-empty message (user) attribute names.")
Why: a client retry/classification layer keyed on InvalidParameterValue treats a sender fault as a malformed request, and the operator cannot tell WHICH attribute was wrong.
Fix: the SendMessage message-attribute validator.
Traces: sqs.send-message-attribute-missing-its-type-value-or-name-rejected, sqs.fifo-send-refused-for-an-untyped-attribute-leaves-its-deduplication-id-unused.

Cause 2 of 6: SendMessageBatch refuses the WHOLE request for one entry's incomplete attribute.
AWS: a batch entry whose attribute lacks a type, a value or a name fails ALONE: the call answers 200 with that entry in Failed (Code InvalidParameterValue, SenderFault true, Message as in cause 1) while its well-formed siblings appear in Successful and are enqueued.
Emulator: the whole SendMessageBatch call is refused with HTTP 400 MissingParameter 'The request must contain the parameter DataType.', so no entry is accepted.
Why: one bad entry destroys a whole batch — a producer loses the sibling messages it believed were sent, and the per-entry Failed contract the batch API exists for is gone.
Fix: the SendMessageBatch handler — validate attributes per entry and report the fault in Failed.
Traces: sqs.send-message-batch-entry-with-an-incomplete-attribute-fails-alone-rejected.

Cause 3 of 6: a legal custom attribute type with a dot label is rejected as an unsupported type.
AWS: a DataType of the form <base>.<label> (String.ify, Number.s, Binary.Data, and even String..x) is ACCEPTED and stored verbatim; only a base type run straight into a label with no dot (Stringify, Numbers, BinaryData) is refused InvalidParameterValue "The type of message (user) attribute '<name>' is invalid. You must use only the following supported type prefixes: Binary, Number, String."
Emulator: refuses the dotted form too — the check's expected-to-succeed send raises ('InvalidParameterValue', "The type of message (user) attribute 'Shape' is invalid. You must use only the following supported type prefixes: Binary, Number, String.") — so custom labelled types cannot be used at all.
Why: every producer using the documented custom-type convention (String.json, Number.int, Binary.gzip) is refused outright.
Fix: the DataType parser in the message-attribute validator — admit <base>.<label>.
Traces: sqs.message-attribute-type-without-a-dot-before-its-label-rejected.

Cause 4 of 6: an attribute carrying BOTH value fields is refused with the wrong sentence.
AWS: a String attribute that supplies StringValue and BinaryValue together is refused InvalidParameterValue "Message (user) attribute '<name>' must have a single value." Fixed text apart from the attribute name.
Emulator: answers InvalidParameterValue "Message (user) attribute '<name>' with type 'String' must use field 'String'." — a different diagnosis (wrong field) for a two-values fault.
Why: the message misstates the fault, so a caller fixes the type rather than removing the second value.
Fix: the message-attribute validator's multi-value branch.
Traces: sqs.message-attribute-with-both-value-fields-rejected.

Cause 5 of 6: list-valued attributes are refused with an invented code and sentence.
AWS: SendMessage (and the FIFO/system-attribute forms) given StringListValues/BinaryListValues is refused with code AWS.SimpleQueueService.UnsupportedOperation and the message "Message attribute list values in SendMessage operation are not supported." — fixed text, no variable part.
Emulator: answers ('InvalidParameterValue', "Message (user) attribute '<name>' carries StringListValues, which is not implemented and is reserved for future use.") and, for AWSTraceHeader, "Message system attribute 'AWSTraceHeader' carries StringListValues, which is not implemented and is reserved for future use." — both the code and the whole sentence diverge.
Why: a client that keys retry/abort on AWS.SimpleQueueService.UnsupportedOperation sees a generic parameter fault instead; and because the refusal class differs, the FIFO side effects the recording asserts (the refused send must leave its deduplication id unclaimed) are judged against the wrong contract.
Fix: the message-attribute/system-attribute validator's list-value branch — use the UnsupportedOperation code and AWS's sentence.
Traces: sqs.send-message-list-valued-attribute-rejected, sqs.trace-header-with-a-list-or-second-value-field-rejected, sqs.fifo-list-valued-attribute-refusal-leaves-its-deduplication-ids-unclaimed.

Cause 6 of 6: an empty ReceiptHandle inside a batch fails with the wrong entry code and message.
AWS: ChangeMessageVisibilityBatch / DeleteMessageBatch with an entry whose ReceiptHandle is "" answer 200 with that entry in Failed as Code 'ReceiptHandleIsInvalid', SenderFault true, Message 'The request must contain the parameter ReceiptHandle.', while the sibling entry succeeds (the single-message forms are refused MissingParameter with the same sentence).
Emulator: the Failed entry reads ('blank', 'EmptyValue', 'No Value Found for ChangeMessageVisibilityBatchRequestEntry.1.ReceiptHandle.', True) — a non-AWS code and a serializer-shaped message naming the wire index.
Why: a consumer that branches on ReceiptHandleIsInvalid (to drop or re-receive the message) never sees it, and the message leaks the emulator's request-parsing structure.
Fix: the batch receipt-handle validation in the ChangeMessageVisibilityBatch/DeleteMessageBatch handlers.
Traces: sqs.empty-receipt-handle-rejected-and-the-message-kept.

## Evidence
C1: got ('MissingParameter', 'The request must contain the parameter DataType.'), expected ('InvalidParameterValue', "Message (user) attribute 'colour' must contain a non-empty attribute type.").
C2: SendMessageBatch raised ClientError (MissingParameter) 'The request must contain the parameter DataType.'; expected 200 with only the broken entry in Failed.
C3: SendMessage with DataType 'String.ify' raised ('InvalidParameterValue', "The type of message (user) attribute 'Shape' is invalid. You must use only the following supported type prefixes: Binary, Number, String."); AWS accepts it.
C4: got ('InvalidParameterValue', "Message (user) attribute 'payload' with type 'String' must use field 'String'."), expected ('InvalidParameterValue', "Message (user) attribute 'payload' must have a single value.").
C5: got ('InvalidParameterValue', "Message (user) attribute 'colour' carries StringListValues, which is not implemented and is reserved for future use."), expected ('AWS.SimpleQueueService.UnsupportedOperation', 'Message attribute list values in SendMessage operation are not supported.').
C6: Failed entries were [('blank', 'EmptyValue', 'No Value Found for ChangeMessageVisibilityBatchRequestEntry.1.ReceiptHandle.', True)], expected [('blank', 'ReceiptHandleIsInvalid', 'The request must contain the parameter ReceiptHandle.', True)].

## Steps to Reproduce
C1: with parameter validation off, SendMessage with MessageAttributes {'colour': {'StringValue': 'red'}} (no DataType).
C2: SendMessageBatch with two good entries and one entry whose attribute has no DataType.
C3: SendMessage with MessageAttributes {'Shape': {'DataType': 'String.ify', 'StringValue': 'text'}}.
C4: SendMessage with MessageAttributes {'payload': {'DataType': 'String', 'StringValue': 'a', 'BinaryValue': b'b'}}.
C5: SendMessage with MessageAttributes {'colour': {'DataType': 'String', 'StringListValues': ['a']}}, and with MessageSystemAttributes AWSTraceHeader carrying StringListValues.
C6: receive a message, then ChangeMessageVisibilityBatch with entries [{'Id':'blank','ReceiptHandle':'','VisibilityTimeout':0},{'Id':'real','ReceiptHandle':<handle>,'VisibilityTimeout':300}].
