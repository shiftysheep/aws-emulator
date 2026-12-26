Issue-Source: trace-sweep-divergence
Issue-Trace: firehose-kfi-traj-kinesis-source-mistakes
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: firehose-kfi-traj-kinesis-source-mistakes
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose|CreateDeliveryStream|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: 3b3f2e2269bfefe7eba769233da74e08912dbfb3

# firehose CreateDeliveryStream refusal message for an invalid deliveryStreamType diverges from AWS

> _Note: this issue was identified against the code base at commit `3b3f2e2269bfefe7eba769233da74e08912dbfb3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
One net-new root cause in Firehose CreateDeliveryStream refusal reporting. It is distinct from the open issue 20261217T024104Z-firehose-updatedestination-and-untagdeliverystream-validation-accepts-refused-values.md (UpdateDestination / UntagDeliveryStream validation) and from the open CreateDeliveryStream destination-configuration issues, none of which covers the deliveryStreamType / Kinesis-source refusal message below.

Cause 1 of 1: the refusal emitted when a CreateDeliveryStream names a Kinesis stream source incorrectly carries the emulator's own generic enum-constraint report instead of AWS's message for that refusal.
AWS: Smithy com.amazonaws.firehose#DeliveryStreamType is an enum whose values are exactly [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource], and CreateDeliveryStream.DeliveryStreamType targets it; CreateDeliveryStream's modelled error set is InvalidArgumentException, InvalidKMSResourceException, LimitExceededException and ResourceInUseException (no ValidationException is bound to the operation). The recorded AWS response for this request is HTTP 400 with the same error type the emulator sends (the __type key did not diverge), but a DIFFERENT message: the fixture asserts the recorded refusal's message shape, and the emulator's text does not conform to it. The requirement is therefore AWS's refusal sentence for a mis-specified Kinesis stream source on CreateDeliveryStream, whose fixed text is AWS's own wording and whose variable parts are taken from the request (the delivery stream name, the offending member path and the supplied value) and from emulator state — not a rendering of the modelled enum value set.
Emulator: refuses HTTP 400 with message "1 validation error detected: Value at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]". Fixed text here is the "<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [...]" template; the variable parts it fills are the lower-camel wire member name (deliveryStreamType) and the enum value list. Hypothesis: the handler routes the whole class of Kinesis-source mistakes at this step through the shared enum constraint-report renderer, so the specific refusal AWS raises for the source misconfiguration is replaced by a generic constraint report on deliveryStreamType.
Why: the message is part of the error class. A client (or a test, or a console surface) that matches or displays AWS's refusal text for a bad Kinesis stream source gets an unrelated enum-constraint sentence, so the operator is told the stream TYPE is unacceptable when the recorded refusal says something else about the request, and error handling written against AWS does not match.
Fix: the CreateDeliveryStream handler's input validation / refusal-message layer — the Kinesis-stream-source refusal path must emit AWS's message for that refusal rather than falling through to the generic enum constraint-report renderer for deliveryStreamType.
Traces: firehose-kfi-traj-kinesis-source-mistakes#task#10.

## Evidence
Cause 1 — firehose-kfi-traj-kinesis-source-mistakes#task#10 (CreateDeliveryStream, expected status 400, actual status 400; verdict mismatch; divergence_key service=firehose|CreateDeliveryStream|status=400->400|keys=$.message): $.message value_mismatch — expected the recorded refusal message (asserted by shape, '<shaped-not-asserted>'), got "1 validation error detected: Value at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]". Only $.message diverged: the HTTP status and the error __type both matched, so this is a message-content defect on an otherwise correctly classified refusal. Model support: DeliveryStreamType enum values = [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]; CreateDeliveryStream errors = InvalidArgumentException, InvalidKMSResourceException, LimitExceededException, ResourceInUseException.

## Steps to Reproduce
1. Replay fixture firehose-kfi-traj-kinesis-source-mistakes against the emulator.
2. At step task#10, a CreateDeliveryStream that mis-specifies its Kinesis stream source is issued.
3. Both AWS and the emulator refuse with HTTP 400 and the same __type; compare the response body's `message` field — the emulator returns the generic deliveryStreamType enum constraint report quoted above instead of AWS's recorded refusal message for that request.
