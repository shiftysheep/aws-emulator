Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-receive-queue-records-queue-arn-pattern-refused
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-receive-queue-records-queue-arn-pattern-refused kinesis-update-queue-records-visibility-queue-arn-pattern-refused kinesis-get-shard-iterator-sequence-number-pairing kinesis-put-record-carries-one-record-per-request
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|ReceiveQueueRecords|4xx->4xx|$.__type
Issue-Key: kinesis|UpdateQueueRecordsVisibility|4xx->4xx|$.__type
Issue-Key: kinesis|GetShardIterator|4xx->4xx|$.message
Issue-Key: kinesis|PutRecord|4xx->4xx|$.message
Issue-Related: 20261229T033305Z-kinesis-queue-arn-pattern-refusals-answer-the-handler-s.md
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 056aa3de1da122be19852282d7c52662bbf796be

# kinesis request-constraint refusals use the wrong error family and emulator wording (4 causes)

> _Note: this issue was identified against the code base at commit `056aa3de1da122be19852282d7c52662bbf796be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveQueueRecords

## Description
This issue bundles 4 net-new root causes in the kinesis service that share ONE fault: a request the emulator correctly REFUSES with HTTP 400 is refused in the wrong error family or with emulator-authored wording, so the $.__type and/or $.message of the refusal diverge from AWS while the status is right. Each cause needs its own fix and must be closed separately.

Model evidence used throughout (smithy_query query=operation operation=GetShardIterator,PutRecord,ReceiveQueueRecords,UpdateQueueRecordsVisibility and query=shape shape=ShardIteratorType,ValidationException,InvalidArgumentException, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json). Two refusal templates are in play and must not be swapped: (a) the generic REQUEST-CONSTRAINT layer answers __type 'ValidationException' (modelled: client error, httpError 400 defaulted, single `message` member) with the framework sentence "<n> validation error(s) detected: Value <value-token> at '<memberPath>' failed to satisfy constraint: <constraint clause>" — fixed text, with the lowerCamel member path and the modelled constraint as its only variable parts; (b) the HANDLER's own parameter/structural checks answer __type 'InvalidArgumentException' with "Value for parameter <MemberName> is invalid. Reason: <reason clause>.".

Cause 1 of 4: ReceiveQueueRecords with a QueueARN that violates the MODELLED @pattern is refused by the handler's parameter template instead of the constraint layer.
  AWS:      400, __type 'ValidationException', message "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+". Fixed text is "1 validation error detected: Value at '" + "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; its variable parts are the member path (lowerCamel 'queueARN') and the modelled pattern, both read from the model and never from the request. Smithy: ReceiveQueueRecords.QueueARN required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+$; ValidationException modelled as a 400 client error and NOT on this operation's error list, because it belongs to the request-constraint layer rather than to the operation. Message text: recorded behavior only.
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'." — the handler's structural-ARN template for an input AWS refuses before the handler runs.
  Why:      $.__type is the field clients branch on. A client expecting the generic ValidationException for a malformed member (botocore's error factory, typed Java/Go exceptions, SDK-level request validation) finds no matching branch and falls through to an unknown-error path; the message also names neither the member path nor the pattern broken, so a caller cannot see which constraint failed.
  Fix:      the ownership boundary between the generic request-constraint pass and ReceiveQueueRecords' handler-side ARN parsing — an input failing the modelled @pattern must be refused by the constraint pass before the handler's structural parameter checks run. The handler's own structural rules (steps task#6/task#7 of the same fixture) must KEEP answering InvalidArgumentException, so distinguish the two instead of swapping templates.
  Traces:   kinesis-receive-queue-records-queue-arn-pattern-refused#task#8 (cluster of 2, also #task#9).

Cause 2 of 4: UpdateQueueRecordsVisibility with the same @pattern-violating QueueARN, same wrong family.
  AWS:      400, __type 'ValidationException', the same generic constraint sentence with member path 'queueARN' and the same modelled pattern. Smithy: UpdateQueueRecordsVisibility.QueueARN required, @length 1..2048, @pattern ^arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+$; Entries required, @length 1..10; ValidationException is likewise not on this operation's error list. Message text: recorded behavior only.
  Emulator: 400, __type 'InvalidArgumentException', message "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'.".
  Why:      same as cause 1 — a batching client's per-request error handling has no branch for the wrong error family, and the refusal no longer identifies the rejected member path.
  Fix:      the same constraint-pass / handler boundary for UpdateQueueRecordsVisibility.
  Traces:   kinesis-update-queue-records-visibility-queue-arn-pattern-refused#task#8 (cluster of 2, also #task#9).

Cause 3 of 4: the GetShardIterator iterator-type/sequence-number pairing refusal drops the "also a" phrasing of AWS's sentence.
  AWS:      400, __type 'InvalidArgumentException' (modelled on GetShardIterator), message fixed text "Must either specify (1) AT_SEQUENCE_NUMBER or AFTER_SEQUENCE_NUMBER and StartingSequenceNumber or (2) TRIM_HORIZON or LATEST and no StartingSequenceNumber. Request specified <iteratorType> and also a StartingSequenceNumber." — the only variable part is the ShardIteratorType the request carried (Smithy ShardIteratorType values: AT_SEQUENCE_NUMBER, AFTER_SEQUENCE_NUMBER, TRIM_HORIZON, LATEST, AT_TIMESTAMP); GetShardIterator.ShardIteratorType is required and StartingSequenceNumber is the optional member @pattern ^(0|([1-9]\\d{0,128}))$. Message text: recorded behavior only.
  Emulator: 400, __type 'InvalidArgumentException' (correct), message "... Request specified TRIM_HORIZON and StartingSequenceNumber." — the trailing clause is rendered "<iteratorType> and StartingSequenceNumber", dropping the fixed words "also a" before "StartingSequenceNumber".
  Why:      clients and test fixtures that match AWS's refusal sentence (exact-string assertions, log scrapers, error-classification rules) do not recognise the refusal, even though the status and error code are right.
  Fix:      the GetShardIterator handler's iterator-type/StartingSequenceNumber pairing-check message template.
  Traces:   kinesis-get-shard-iterator-sequence-number-pairing#task#7 (cluster of 2, also #task#8).

Cause 4 of 4: the required-member (nullability) ValidationException sentence omits AWS's `null` value token.
  AWS:      400, __type 'ValidationException', message "1 validation error detected: Value null at '<memberPath>' failed to satisfy constraint: Member must not be null" — the literal word `null` stands for the absent value and is part of the FIXED text for a nullability violation; the only variable part is the lowerCamel member path taken from the request ('data' for PutRecord). Smithy: PutRecordInput$Data required, blob, @length 0..10485760; ValidationException is a 400 client error. Message text: recorded behavior only.
  Emulator: 400, __type 'ValidationException' (correct), message "1 validation error detected: Value at 'data' failed to satisfy constraint: Member must not be null" — the `null` value token between "Value" and "at" is missing.
  Why:      a client matching AWS's nullability sentence does not recognise the refusal, and the message no longer states that the member carried no value at all rather than a bad one.
  Fix:      the kinesis input-validation / ValidationException message formatter that renders nullability violations (the member path is already correct; only the rendered value token is missing).
  Traces:   kinesis-put-record-carries-one-record-per-request#task#4.

Note on existing open issues (none of which the replay reports as owning these clusters — owned_by is EMPTY for all four, so they are re-filed here with step-bound replay keys and must be closed explicitly): 20261229T033305Z-kinesis-queue-arn-pattern-refusals-answer-the-handler-s.md describes causes 1 and 2 in prose and even carries kinesis-receive-queue-records-queue-arn-pattern-refused#task#8 as its pointer, yet both clusters still diverge and still report no owner; 20261224T174121Z-kinesis-queue-arn-structural-refusals-still-answer-validationexception.md is the MIRROR of causes 1/2 at steps task#6/task#7 of the same two fixtures and is the regression guard for the boundary. 20261229T133256Z-kinesis-3-net-new-causes-null-member-validation.md describes the same formatter defect as cause 4 from the BEHAVIORAL corpus, with no wire replay key; cause 4 here binds it to a wire fixture step.

## Evidence
Replay of trace set simparity-wire-aws-v1 against this checkout: 137 fixtures, 1093 steps, 1070 passed, 23 mismatched, 0 errored, 0 blocked, score 97.9%, emulator_up true, bootstrap_signal false, divergence_count 17. All four clusters below: verdict mismatch, stub_path EMPTY, owned_by EMPTY.

Cause 1 — fixture kinesis-receive-queue-records-queue-arn-pattern-refused, step task#8, divergence_key service=kinesis|ReceiveQueueRecords|status=400->400|keys=$.__type,$.message, affected_count 2 (also #task#9):
  $.__type  expected 'ValidationException', got 'InvalidArgumentException'
  $.message expected "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"
            got      "Value for parameter QueueARN is invalid. Reason: resource must start with 'queue/'."

Cause 2 — fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused, step task#8, divergence_key service=kinesis|UpdateQueueRecordsVisibility|status=400->400|keys=$.__type,$.message, affected_count 2 (also #task#9): identical expected/actual pair on UpdateQueueRecordsVisibility.

Cause 3 — fixture kinesis-get-shard-iterator-sequence-number-pairing, step task#7, divergence_key service=kinesis|GetShardIterator|status=400->400|keys=$.message, affected_count 2 (also #task#8), expected_status 400, actual_status 400:
  $.message expected "Must either specify (1) AT_SEQUENCE_NUMBER or AFTER_SEQUENCE_NUMBER and StartingSequenceNumber or (2) TRIM_HORIZON or LATEST and no StartingSequenceNumber. Request specified TRIM_HORIZON and also a StartingSequenceNumber."
            got      "Must either specify (1) AT_SEQUENCE_NUMBER or AFTER_SEQUENCE_NUMBER and StartingSequenceNumber or (2) TRIM_HORIZON or LATEST and no StartingSequenceNumber. Request specified TRIM_HORIZON and StartingSequenceNumber."
  (TRIM_HORIZON is the iterator type this recording sent; it is the variable part, the missing words "also a" are fixed text.)

Cause 4 — fixture kinesis-put-record-carries-one-record-per-request, step task#4, divergence_key service=kinesis|PutRecord|status=400->400|keys=$.message, affected_count 1, expected_status 400, actual_status 400:
  $.message expected "1 validation error detected: Value null at 'data' failed to satisfy constraint: Member must not be null"
            got      "1 validation error detected: Value at 'data' failed to satisfy constraint: Member must not be null"

Model evidence: smithy_query query=operation operation=GetShardIterator,PutRecord,ReceiveQueueRecords,UpdateQueueRecordsVisibility — QueueARN required on both queue ops with @length 1..2048 and @pattern ^arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+$, neither listing ValidationException among its errors; GetShardIterator.ShardIteratorType required (enum AT_SEQUENCE_NUMBER|AFTER_SEQUENCE_NUMBER|TRIM_HORIZON|LATEST|AT_TIMESTAMP) with optional StartingSequenceNumber; PutRecordInput$Data required blob @length 0..10485760. query=shape shape=ValidationException,InvalidArgumentException — both 400 client errors with a single `message` member.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: call ReceiveQueueRecords with a QueueARN that violates the modelled @pattern as recorded (an ARN whose resource segment is not 'queue/<name>'). Expect 400 / __type 'ValidationException' / "1 validation error detected: Value at 'queueARN' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws.*:kinesis:.*:\\d{12}:queue/\\S+"; observe __type 'InvalidArgumentException' with the parameter template. Equivalently replay fixture kinesis-receive-queue-records-queue-arn-pattern-refused steps task#8 and task#9.
3. Cause 2: repeat against UpdateQueueRecordsVisibility with one Entries element and the same @pattern-violating QueueARN; replay fixture kinesis-update-queue-records-visibility-queue-arn-pattern-refused steps task#8 and task#9.
4. Regression guard for causes 1/2: steps task#6/task#7 of those SAME two fixtures must STILL answer __type 'InvalidArgumentException' with the "Value for parameter QueueARN is invalid. Reason: ..." template (handler-owned structural rules), so verify both step pairs after the change.
5. Cause 3: create a stream, then call GetShardIterator with ShardIteratorType='TRIM_HORIZON' AND a StartingSequenceNumber. Expect the refusal sentence ending "Request specified TRIM_HORIZON and also a StartingSequenceNumber."; observe the clause rendered without "also a". Replay fixture kinesis-get-shard-iterator-sequence-number-pairing steps task#7 and task#8.
6. Cause 4: with client-side parameter validation disabled, call PutRecord(StreamARN=<stream>, PartitionKey='pk-1') omitting the required Data member; expect "1 validation error detected: Value null at 'data' failed to satisfy constraint: Member must not be null", observe the sentence without the `null` token. Replay fixture kinesis-put-record-carries-one-record-per-request step task#4.
