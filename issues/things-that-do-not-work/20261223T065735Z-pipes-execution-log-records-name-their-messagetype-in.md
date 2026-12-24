Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.s3-log-destination-receives-pipe-execution-records-as-json pipes.tag-resource-invalid-key-validation-rejected pipes.untag-resource-malformed-key-validation-rejected
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.s3-log-destination-receives-pipe-execution-records-as-json|run#31|AssertionError|raise AssertionError(
Issue-Key: pipes.tag-resource-invalid-key-validation-rejected|run#7|AssertionError|assert message == expected_message, f"unexpected TagResource message {message!r}"
Issue-Key: pipes.untag-resource-malformed-key-validation-rejected|run#8|AssertionError|assert message == expected_message, f"unexpected UntagResource message {message!r}"
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 0569627ea2c54297932d4c6b9fa2f4f88aa35d6b

# pipes: execution-log records name their messageType in SCREAMING_SNAKE_CASE, and tagging validation refusals omit the service's JSON message envelope

> _Note: this issue was identified against the code base at commit `0569627ea2c54297932d4c6b9fa2f4f88aa35d6b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Two net-new root causes under the service heading `pipes`. Both must be closed before this issue is submitted.

=== Cause 1 of 2: pipe execution-log records use a SCREAMING_SNAKE_CASE messageType vocabulary instead of AWS's PascalCase event names. Failing check id: pipes.s3-log-destination-receives-pipe-execution-records-as-json. ===

AWS: the Smithy model (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) models only the destination and the format of pipe logs — `LogConfiguration.Level` -> `LogLevel` (OFF|ERROR|INFO|TRACE), `LogConfiguration.S3LogDestination` -> `S3LogDestination{BucketName, Prefix, BucketOwner, OutputFormat -> S3OutputFormat (json|plain|w3c)}`, `IncludeExecutionData` -> `IncludeExecutionDataOption (ALL)`. The record CONTENT is recorded behavior only (documented at https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-pipes-logs.html): each newline-delimited JSON record in the gzip log object carries `resourceArn`, `timestamp`, `executionId`, `logLevel`, optional `payload`, and a `messageType` drawn from a PascalCase vocabulary — `ExecutionStarted`, `TargetStageEntered`, `TargetStageSucceeded`, `ExecutionSucceeded` for a successful one-message execution, and the failure forms in the same dialect (e.g. `EnrichmentInvocationFailed`). Those names are fixed text; only `resourceArn`, `executionId`, `timestamp` and `payload` carry per-run values.

Emulator: the S3 log destination now receives records of the right shape, in the right object count, and in the right number for one execution — the replay reports exactly 4 records in 1 object for a single relayed message, matching the four record types AWS emits — but the `messageType` values are rendered in SCREAMING_SNAKE_CASE rather than PascalCase. The sibling cross-service check shows one such record verbatim: `'messageType': 'ENRICHMENT_INVOCATION_FAILED'` where AWS writes `EnrichmentInvocationFailed`. Because no record matches `messageType == "ExecutionStarted"`, the check's lookup of the execution whose `payload` carries the sent SQS `messageId` returns None, and it never reaches the assertions on object layout (`<prefix>/AWSLogs/<account>/PipesLogs/<region>/<pipe>/…log.gz`), on `logLevel`, or on the required message-type set.

Why: every consumer of pipe execution logs — a log-analytics query, a metric filter, an alarm on a specific lifecycle event — keys off `messageType` by its exact AWS name. Against this emulator every such selector matches nothing, so an execution looks like it never started, never entered the target stage and never succeeded, even though the log object itself exists. The divergence is silent: nothing is refused and the record count is right, so the only symptom is that every name-based query comes back empty.

Fix: the pipes execution-log record serializer (the component that builds each log record for a pipe execution and writes it to the configured CloudWatch Logs / S3 / Firehose destination) — the `messageType` member must be emitted with the service's PascalCase event names, not a SCREAMING_SNAKE_CASE rendering of the internal enum. The same serializer feeds every destination, so fixing it at the record level fixes all of them.

Related already-filed work, named rather than relied on: the open issue 20261222T175545Z-pipes-a-pipe-s-logconfiguration-level-governs-no.md reports that neither the CloudWatch Logs group nor the S3 bucket receives ANY execution log; that is a different symptom from this one (records DO arrive here, with wrong names) and it does not carry this check's replay key. The open issue 20261222T110857Z-pipes-sqs-a-pipe-with-a-trace-cloudwatch.md is under a different service heading and likewise does not cover this check.

Traces: pipes.s3-log-destination-receives-pipe-execution-records-as-json.

=== Cause 2 of 2: TagResource/UntagResource validation refusals carry the bare constraint sentence where AWS sends it wrapped in a `{"message": …}` envelope. Failing check ids: pipes.tag-resource-invalid-key-validation-rejected, pipes.untag-resource-malformed-key-validation-rejected. ===

AWS: Smithy `TagMap` keys target `TagKey` (@length min 1 max 128) and `TagKeyList` members target the same shape; `TagResource` and `UntagResource` both refuse an over-long key. Recorded behavior for the envelope: the refusal is HTTP 400 with error code `BadRequestException` (NOT the modeled `ValidationException`), and `Error.Message` is the literal JSON document `{"message": "<sentence>"}`. For TagResource the sentence is `1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]`; for UntagResource it is `1 validation error detected: Value '[<key>]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]`. Everything outside the angle brackets is fixed text (the two bounds are the model's @length min/max and the member names `addedTags`/`removedTagKeys` are the service's own); `<key>` and `<value>` are taken from the request — the 200-character `k`-repetition in the replay is one run's filler, not part of the requirement.

Emulator: returns the correct status and the correct code `BadRequestException`, and the correct sentence, but serialises `Error.Message` as the BARE sentence with no `{"message": …}` wrapper — i.e. `1 validation error detected: Value '{kkkk…=v}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]` for TagResource, and `1 validation error detected: Value '[kkkk…]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]` for UntagResource. Both checks abort on the message comparison before reaching their effect-absence and positive-control legs, so it is also unverified here that the malformed tag does not persist and that a well-formed tag/untag still succeeds.

Why: a client that reads `Error.Message` and parses it as the JSON document AWS sends gets a parse failure instead of the message object, and a client matching the envelope literally sees no match — so a refusal that is otherwise correct is unreportable in the shape AWS produces.

Fix: the pipes error serializer for `BadRequestException` on the tagging operations (TagResource/UntagResource) — the `message` member must carry the service's JSON envelope around the constraint sentence, not the bare sentence.

Related already-filed work, named rather than relied on: the open WIRE issue 20261218T201616Z-pipes-validation-refusals-carry-generic-constraint-engine-text.md describes TagResource message serialisation in its Cause 3, but asserts the OPPOSITE direction (that the emulator wraps and AWS sends bare). The behavioral recording graded here asserts AWS sends the wrapped `{"message": …}` document and the emulator now sends the bare sentence, so that issue's Cause 3 as written would drive the emulator further from the recording; whoever fixes either should reconcile the two against the recording before changing the serializer. Neither that issue nor 20261218T201616Z-pipes-pipename-length-and-pattern-are-enforced-where.md carries these two checks' replay keys.

Traces: pipes.tag-resource-invalid-key-validation-rejected, pipes.untag-resource-malformed-key-validation-rejected.

## Evidence
Cause 1 — Check: pipes.s3-log-destination-receives-pipe-execution-records-as-json [mismatch]
  Expected (AWS, recorded): the S3 log objects hold an `ExecutionStarted` record whose `payload` Records array contains the sent SQS messageId, and that execution's records cover {ExecutionStarted, TargetStageEntered, TargetStageSucceeded, ExecutionSucceeded}, all at logLevel INFO, under <prefix>/AWSLogs/<account>/PipesLogs/<region>/<pipe>/ as *.log.gz.
  Actual (emulator): AssertionError: after 5s the logs hold 4 record(s) in 1 object(s); execution for the sent message: None
  (the 5s is the harness's remaining-budget cap, a per-run value; the graded fact is that 4 records exist yet none matches messageType == 'ExecutionStarted')
  Corroborating record emitted by the same serializer, captured verbatim in the sibling check:
    {'resourceArn': 'arn:aws:pipes:…:pipe/…', 'timestamp': '…', 'executionId': '…', 'logLevel': 'ERROR', 'messageType': 'ENRICHMENT_INVOCATION_FAILED', 'error': {…}, 'payload': '{"Records":[…]}'}
    AWS writes that messageType as 'EnrichmentInvocationFailed'.
  No status or error-code divergence: CreatePipe, DescribePipe (CurrentState RUNNING, S3LogDestination.OutputFormat 'json'), SendMessage, ListObjectsV2 and GetObject all succeed.

Cause 2a — Check: pipes.tag-resource-invalid-key-validation-rejected [mismatch]
  Status 400 and code BadRequestException: CORRECT.
  Expected Error.Message (AWS, recorded): {"message": "1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
  Actual Error.Message (emulator): 1 validation error detected: Value '{kkkk…(200 k's)…=v}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]
  AssertionError: unexpected TagResource message "1 validation error detected: Value '{kkk…=v}' at 'addedTags' failed to satisfy constraint: …"
  (fixed text: everything except <key>/<value>, which come from the request; the 200-character key and the value "v" are one run's filler)

Cause 2b — Check: pipes.untag-resource-malformed-key-validation-rejected [mismatch]
  Status 400 and code BadRequestException: CORRECT.
  Expected Error.Message (AWS, recorded): {"message": "1 validation error detected: Value '[<key>]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
  Actual Error.Message (emulator): 1 validation error detected: Value '[kkkk…(200 k's)]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]
  AssertionError: unexpected UntagResource message "1 validation error detected: Value '[kkk…]' at 'removedTagKeys' failed to satisfy constraint: …"
  Both checks abort here, so `the malformed tag never lands` and the positive controls (tag env=good applies; untag of the real key removes it) are ungraded.

## Steps to Reproduce
Cause 1:
1. Build and boot the emulator from this checkout.
2. s3:CreateBucket a bucket (with CreateBucketConfiguration.LocationConstraint outside us-east-1); sqs:CreateQueue a source and a target queue; iam:CreateRole trusting pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the source and sqs:SendMessage on the target.
3. pipes:CreatePipe with Source=<source arn>, Target=<target arn>, DesiredState=RUNNING, SourceParameters={'SqsQueueParameters':{'BatchSize':1}}, LogConfiguration={'Level':'INFO','S3LogDestination':{'BucketName':<bucket>,'BucketOwner':<account>,'Prefix':'pipe-logs'},'IncludeExecutionData':['ALL']}.
4. Poll pipes:DescribePipe until CurrentState=RUNNING, then sqs:SendMessage one body to the source queue and note the returned MessageId.
5. s3:ListObjectsV2 under the prefix and s3:GetObject each key; gunzip and parse the newline-delimited JSON records.
   Expected: a record with messageType 'ExecutionStarted' whose payload Records array holds that MessageId, plus 'TargetStageEntered', 'TargetStageSucceeded' and 'ExecutionSucceeded' records sharing its executionId.
   Actual: four records exist for the execution but their messageType values are SCREAMING_SNAKE_CASE, so no record matches any of those names.
6. Re-replay pipes.s3-log-destination-receives-pipe-execution-records-as-json.

Cause 2:
1. pipes:CreatePipe an SQS->SQS pipe and take its Arn.
2. pipes:TagResource(resourceArn=<arn>, tags={'k'*200: 'v'}) and read Error.Code and Error.Message.
   Expected: 400 / BadRequestException with Message = {"message": "1 validation error detected: Value '{<key>=v}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}.
   Actual: the same sentence with no {"message": …} wrapper.
3. pipes:TagResource(resourceArn=<arn>, tags={'env':'keep-me'}) then pipes:UntagResource(resourceArn=<arn>, tagKeys=['k'*200]) and read Error.Message.
   Expected: 400 / BadRequestException with Message = {"message": "1 validation error detected: Value '[<key>]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}.
   Actual: the same sentence with no wrapper.
4. Confirm the follow-on legs too: pipes:ListTagsForResource must not show the oversized key, must still show env=keep-me, and the well-formed tag/untag must succeed.
5. Re-replay pipes.tag-resource-invalid-key-validation-rejected and pipes.untag-resource-malformed-key-validation-rejected.
