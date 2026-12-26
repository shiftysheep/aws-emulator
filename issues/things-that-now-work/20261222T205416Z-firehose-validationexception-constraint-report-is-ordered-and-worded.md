Issue-Source: trace-sweep-divergence
Issue-Trace: firehose-delete-delivery-stream-name-length-bounds
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: firehose-delete-delivery-stream-name-length-bounds firehose-kfi-traj-kinesis-source-mistakes
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose|DeleteDeliveryStream|4xx->4xx|$.message
Issue-Key: firehose|CreateDeliveryStream|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: 7e9345e54a502b668a63ee055ed2c02715b1429a

# firehose: ValidationException constraint report is ordered and worded unlike AWS (2 causes)

> _Note: this issue was identified against the code base at commit `7e9345e54a502b668a63ee055ed2c02715b1429a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDeliveryStream

## Description
Two net-new root causes in how the Firehose emulator renders the shared ValidationException constraint report for input members. In both the HTTP status (400) and the error type are right, but the message body — which is part of the error class and therefore a requirement — differs from AWS: the per-violation clauses are emitted in a different order for one member, and a different set of clauses is emitted for another request. Both are distinct from the open issue 20261217T024104Z-firehose-updatedestination-and-untagdeliverystream-validation-accepts-refused-values.md (which owns UpdateDestination/UntagDeliveryStream wording and the TagKey pattern-lookahead defect) and from 20261028T075033Z-firehose-3-net-new-root-causes-the-resourcenotfoundexception.md (ResourceNotFoundException/InvalidKMSResourceException wording); neither covers the two operations below. Each cause must be closed before submitting.

Cause 1 of 2: when one member violates BOTH its length bound and its pattern, the emulator lists the pattern clause before the length clause, the reverse of AWS's order.
AWS: Smithy com.amazonaws.firehose#DeliveryStreamName @length min 1, max 64, @pattern ^[a-zA-Z0-9_.-]+$, reached through DeleteDeliveryStream.DeliveryStreamName (@required). A value violating both constraints (e.g. the empty string) is refused HTTP 400 with __type "ValidationException" and the standard constraint report: the prefix "<n> validation errors detected: " followed by one "Value at '<wire member path>' failed to satisfy constraint: Member must ..." clause per violation joined by "; ", with the LENGTH clauses first and the regular-expression clause last — "... Member must have length greater than or equal to 1; ... Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+". Fixed text: the "<n> validation error(s) detected:" prefix, the "Value at '...' failed to satisfy constraint: Member must ..." clause skeleton, the constraint wording and the clause ORDER. Variable parts taken from the request and the model: the violation count, the lower-camel wire member path ('deliveryStreamName'), the bound (1) and the pattern as the model declares it minus its anchors.
Emulator: emits the same prefix, the same two clauses and the same member path, but in the opposite order — regular-expression clause first, length clause second.
Why: the message is part of the error class. A client or test that matches AWS's refusal text (or shows the first reported violation to a user) sees a different sentence and a different "first" problem, so AWS-written validation handling and assertions do not match here.
Fix: the shared ValidationException constraint-report renderer used by DeleteDeliveryStream's input validation — clauses must be ordered by constraint kind (length bounds, then pattern) the way AWS orders them, not in the order the checks happen to run.
Traces: firehose-delete-delivery-stream-name-length-bounds#task#7.

Cause 2 of 2: CreateDeliveryStream reports only a deliveryStreamType enum-set violation where the recorded refusal's message is a different one.
AWS: recorded behavior only for the exact text — the recording asserts this step's message by shape, not literally. Smithy com.amazonaws.firehose#DeliveryStreamType is an enum with values [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource] and CreateDeliveryStream models InvalidArgumentException; the recorded step is a Kinesis-source mistake sequence that AWS refuses HTTP 400 with the same error type the emulator uses, but with a message the emulator's text does not match.
Emulator: refuses HTTP 400 with message "1 validation error detected: Value at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]" — a single enum-set clause naming only deliveryStreamType, so whatever else the request got wrong about its Kinesis source configuration is never reported, and the clause is the only one emitted.
Why: a client driving CreateDeliveryStream with a bad Kinesis-source request is told the stream type is the problem (and only that), instead of the refusal AWS reports, so it cannot correct the request from the message and any retry keyed on the reported member fixes the wrong field.
Fix: CreateDeliveryStream's input validation / constraint-report construction — the enum check must not pre-empt or replace the source-configuration refusal AWS reports for this request, and all violations the request carries must be aggregated into the report.
Traces: firehose-kfi-traj-kinesis-source-mistakes#task#10.

## Evidence
Cause 1 — firehose-delete-delivery-stream-name-length-bounds#task#7 (DeleteDeliveryStream, expected 400, got 400): $.message value_mismatch — expected "2 validation errors detected: Value at 'deliveryStreamName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'deliveryStreamName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+", got "2 validation errors detected: Value at 'deliveryStreamName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+; Value at 'deliveryStreamName' failed to satisfy constraint: Member must have length greater than or equal to 1". Identical clauses, inverted order. Divergence key service=firehose|DeleteDeliveryStream|status=400->400|keys=$.message.
Cause 2 — firehose-kfi-traj-kinesis-source-mistakes#task#10 (CreateDeliveryStream, expected 400, got 400): $.message value_mismatch — expected '<shaped-not-asserted>' (the recording asserts the message by shape), got "1 validation error detected: Value at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]". Divergence key service=firehose|CreateDeliveryStream|status=400->400|keys=$.message.
Model grounding: smithy_query operation DeleteDeliveryStream/CreateDeliveryStream and shape DeliveryStreamName (@length 1..64, @pattern ^[a-zA-Z0-9_.-]+$) and DeliveryStreamType (enum DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource) in services/service-com-amazonaws-firehose-firehose-20150804/smithy-model/com-amazonaws-firehose-firehose-20150804.json.

## Steps to Reproduce
1. Replay fixture firehose-delete-delivery-stream-name-length-bounds, step task#7: call DeleteDeliveryStream with DeliveryStreamName = "" (violating both the @length min 1 and the @pattern). Compare $.message clause ORDER against AWS's report — length clause must precede the regular-expression clause.
2. Replay fixture firehose-kfi-traj-kinesis-source-mistakes, step task#10: issue the recorded CreateDeliveryStream of that Kinesis-source mistake sequence and compare $.message — the emulator answers a lone deliveryStreamType enum-set clause instead of the recorded refusal message.
