Issue-Source: trace-sweep-divergence
Issue-Trace: create-pipe-enrichment-input-template-length-bounds
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-pipe-enrichment-input-template-length-bounds pipes-create-pipe-cloudwatch-logs-target-log-stream-name-length-bounds pipes-create-pipe-description-line-terminator-grammar pipes-create-pipe-filter-pattern-length-bound pipes-create-pipe-log-group-arn-length-bound pipes-create-pipe-tag-key-length-bound pipes-create-pipe-tag-value-length-bound pipes-delete-pipe-name-outside-pattern-answers-not-found pipes-error-conflict-and-source-notfound pipes-filter-criteria-nested-json-preserved pipes-list-pipes-filtering pipes-list-pipes-name-prefix-length-bound pipes-list-pipes-pagination pipes-pipe-creation-and-modification-time-epoch-seconds pipes-pipe-error-paths pipes-pipe-tag-management pipes-s3-log-destination-bucket-name-length-bound pipes-sqs-source-eventbus-target pipes-start-stop-round-trip pipes-update-keeps-unspecified-fields pipes-update-pipe-config pipes-update-pipe-role-arn-resource-type-grammar pipes-update-pipe-workflow pipes-validation-and-conflict-errors pipes-dynamodb-stream-source-parallelization-factor-bound pipes-kinesis-source-parallelization-factor-bounds pipes-update-pipe-kinesis-parallelization-factor-limit
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes|DescribePipe|2xx->2xx|$.SourceParameters.SqsQueueParameters.BatchSize
Issue-Key: pipes|DescribePipe|2xx->2xx|$.SourceParameters.DynamoDBStreamParameters.BatchSize
Issue-Key: pipes|DescribePipe|2xx->2xx|$.SourceParameters.KinesisStreamParameters.BatchSize
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 53b21ab171623d29cafae6c58a97f70795fa201e

# pipes: DescribePipe fills an absent source BatchSize with 1 instead of the service default 10

> _Note: this issue was identified against the code base at commit `53b21ab171623d29cafae6c58a97f70795fa201e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePipe

## Description
This issue has 3 root causes, one per source-parameter variant, all sharing one fault: when a pipe's create request does not pin BatchSize inside its service-specific source object, DescribePipe reports the range minimum 1 instead of the service default EventBridge Pipes reports (10). All three must be closed before submitting; each is a separate cluster because each is a separate member on a separate source-parameter shape.

Cause 1 of 3 — SQS source (fixture create-pipe-enrichment-input-template-length-bounds, step task#11; 32 affected steps).
AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) PipeSourceParameters$SqsQueueParameters -> PipeSourceSqsQueueParameters$BatchSize targets LimitMax10000 (integer, @range min 1 / max 10000), doc "The maximum number of records to include in each batch."; the model declares NO @default, so the fill-in value is recorded behavior only. Recorded behavior: DescribePipe on an SQS-sourced pipe whose CreatePipe did not pin BatchSize answers HTTP 200 with $.SourceParameters.SqsQueueParameters.BatchSize == 10.
Emulator: answers HTTP 200 (no status or error divergence) but reports $.SourceParameters.SqsQueueParameters.BatchSize == 1 — the low end of the member's @range rather than the service default.
Why: a client that reads its own pipe configuration back, to diff desired against actual or to build an UpdatePipe body out of the current state, sees a batch size of 1 and either re-sends it (pinning the pipe to one record per batch and changing how records reach the target, its ordering assumptions and its per-batch failure blast radius) or reports configuration drift that does not exist on AWS.
Fix: the pipes source-parameter defaulting in the CreatePipe handler / state layer (the value written or projected when the member is absent) and the DescribePipe serializer that emits it: an absent BatchSize must be described as 10 for every source variant, while a supplied BatchSize must still be described unchanged.
Traces: create-pipe-enrichment-input-template-length-bounds#task#11, plus the same cluster at pipes-list-pipes-pagination#task#8/#10/#12, pipes-start-stop-round-trip#task#8/#10/#13, pipes-pipe-tag-management#task#8, pipes-sqs-source-eventbus-target#task#7 and 24 further steps.

Cause 2 of 3 — DynamoDB-stream source (fixture pipes-dynamodb-stream-source-parallelization-factor-bound, step task#7).
AWS: Smithy PipeSourceDynamoDBStreamParameters$BatchSize -> LimitMax10000 (@range 1..10000), no @default, so recorded behavior only. Recorded behavior: DescribePipe on a DynamoDB-stream-sourced pipe whose create request did not pin BatchSize answers HTTP 200 with $.SourceParameters.DynamoDBStreamParameters.BatchSize == 10.
Emulator: HTTP 200 reporting $.SourceParameters.DynamoDBStreamParameters.BatchSize == 1.
Why: same client impact as Cause 1, on the stream-source read-back path.
Fix: the same defaulting path, DynamoDB-stream variant.
Traces: pipes-dynamodb-stream-source-parallelization-factor-bound#task#7.

Cause 3 of 3 — Kinesis-stream source (fixture pipes-kinesis-source-parallelization-factor-bounds, step task#7; 4 affected steps).
AWS: Smithy PipeSourceKinesisStreamParameters$BatchSize -> LimitMax10000 (@range 1..10000), no @default, so recorded behavior only. Recorded behavior: DescribePipe on a Kinesis-sourced pipe whose create request did not pin BatchSize answers HTTP 200 with $.SourceParameters.KinesisStreamParameters.BatchSize == 10.
Emulator: HTTP 200 reporting $.SourceParameters.KinesisStreamParameters.BatchSize == 1.
Why: same as Cause 1 — the pipe reports a batching configuration the client never asked for and AWS would not report.
Fix: the same defaulting path, Kinesis-stream variant; the fill-in must not be derived from the member's range minimum or from a per-source-type poller default.
Traces: pipes-kinesis-source-parallelization-factor-bounds#task#7 and #task#9, pipes-update-pipe-kinesis-parallelization-factor-limit#task#9 and #task#12.

General form, not one recording's numbers: for every source variant an absent BatchSize must be described as the service default 10, and a supplied BatchSize must be described unchanged. Pipe names, ARNs, ids and timestamps in the fixtures are request values filling the template and are not part of the requirement.

Related issues that do NOT cover this: 20261222T134537Z-pipes-describepipe-reports-a-source-batchsize-other-than.md is RESOLVED and reported the same fault with different substituted values (SQS 1, DynamoDB 100, Kinesis 100) — a resolved issue covers no current failure, and the DynamoDB/Kinesis legs now substitute 1 as well, so the defaulting is still wrong on all three. Open issue 20261229T051539Z-pipes-updatepipe-drops-the-stored-source-batchsize-when.md is the UpdatePipe path replacing a STORED BatchSize with a constant 10 and says nothing about the absent-member default on the create-then-describe path.

## Evidence
Wire replay of simparity-wire-aws-v1 against this checkout: emulator_up=true, 1017 steps, 940 passed, 77 mismatched, score 92.4%. All three clusters are verdict 'mismatch' with HTTP 200 expected and HTTP 200 actual; only the BatchSize member's value differs.

Cause 1 — divergence_key service=pipes|DescribePipe|status=200->200|keys=$.SourceParameters.SqsQueueParameters.BatchSize; detail: "$.SourceParameters.SqsQueueParameters.BatchSize: value_mismatch (expected 10, got 1)"; representative create-pipe-enrichment-input-template-length-bounds#task#11; affected_count 32.
Cause 2 — divergence_key service=pipes|DescribePipe|status=200->200|keys=$.SourceParameters.DynamoDBStreamParameters.BatchSize; detail: "$.SourceParameters.DynamoDBStreamParameters.BatchSize: value_mismatch (expected 10, got 1)"; representative pipes-dynamodb-stream-source-parallelization-factor-bound#task#7; affected_count 1.
Cause 3 — divergence_key service=pipes|DescribePipe|status=200->200|keys=$.SourceParameters.KinesisStreamParameters.BatchSize; detail: "$.SourceParameters.KinesisStreamParameters.BatchSize: value_mismatch (expected 10, got 1)"; representative pipes-kinesis-source-parallelization-factor-bounds#task#7; affected_count 4 (also #task#9, pipes-update-pipe-kinesis-parallelization-factor-limit#task#9 and #task#12).

None of the three carries a stub_path or an owning open issue in the replay report.

Model reference: PipeSourceSqsQueueParameters$BatchSize, PipeSourceDynamoDBStreamParameters$BatchSize, PipeSourceKinesisStreamParameters$BatchSize all target LimitMax10000 (integer, @range 1..10000, no @default); the describe shapes are what DescribePipe projects.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus); the three DescribePipe BatchSize clusters mismatch.
2. Cause 1 by hand: create a source and a target SQS queue plus a role trusting pipes.amazonaws.com; CreatePipe(Name, RoleArn, Source=<src queue arn>, Target=<dst queue arn>, DesiredState=STOPPED) with SourceParameters that do NOT pin SqsQueueParameters.BatchSize. Poll DescribePipe to STOPPED and read $.SourceParameters.SqsQueueParameters.BatchSize: expect 10, observe 1.
3. Cause 2: create a DynamoDB table with a stream plus an SQS target; CreatePipe with SourceParameters.DynamoDBStreamParameters={'StartingPosition':'LATEST'} and no BatchSize. DescribePipe and read $.SourceParameters.DynamoDBStreamParameters.BatchSize: expect 10, observe 1.
4. Cause 3: create a Kinesis stream plus an SQS target; CreatePipe with SourceParameters.KinesisStreamParameters={'StartingPosition':'TRIM_HORIZON'} and no BatchSize. DescribePipe and read $.SourceParameters.KinesisStreamParameters.BatchSize: expect 10, observe 1.
5. Confirm the converse still holds after the fix: a CreatePipe that DOES pin an in-range BatchSize (e.g. 4, 7, 500) is described with exactly that value, with no default substituted.
6. Re-replay fixture create-pipe-enrichment-input-template-length-bounds step task#11, plus every fixture#step listed in trace_ids and in each cause's Traces line.
