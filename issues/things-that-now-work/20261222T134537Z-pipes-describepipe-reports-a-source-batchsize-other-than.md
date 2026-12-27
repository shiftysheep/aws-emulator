Issue-Source: trace-sweep-divergence
Issue-Trace: create-pipe-enrichment-input-template-length-bounds
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-pipe-enrichment-input-template-length-bounds pipes-create-pipe-log-group-arn-length-bound pipes-create-pipe-tag-key-length-bound pipes-delete-pipe-name-outside-pattern-answers-not-found pipes-error-conflict-and-source-notfound pipes-filter-criteria-nested-json-preserved pipes-list-pipes-filtering pipes-list-pipes-name-prefix-length-bound pipes-list-pipes-pagination pipes-pipe-creation-and-modification-time-epoch-seconds pipes-pipe-error-paths pipes-pipe-tag-management pipes-s3-log-destination-bucket-name-length-bound pipes-sqs-source-eventbus-target pipes-start-stop-round-trip pipes-update-pipe-config pipes-update-pipe-role-arn-resource-type-grammar pipes-update-pipe-workflow pipes-validation-and-conflict-errors pipes-dynamodb-stream-source-parallelization-factor-bound pipes-kinesis-source-parallelization-factor-bounds
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes|DescribePipe|2xx->2xx|$.SourceParameters.SqsQueueParameters.BatchSize
Issue-Key: pipes|DescribePipe|2xx->2xx|$.SourceParameters.DynamoDBStreamParameters.BatchSize
Issue-Key: pipes|DescribePipe|2xx->2xx|$.SourceParameters.KinesisStreamParameters.BatchSize
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 41f66b184b3e95aa5bb279de84932f47c261dcaa

# pipes: DescribePipe reports a source BatchSize other than the service default 10

> _Note: this issue was identified against the code base at commit `41f66b184b3e95aa5bb279de84932f47c261dcaa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePipe

## Description
Three root causes around one shared fault: when a pipe's source-parameters struct does not pin BatchSize, DescribePipe reads the member back as a per-source-type number of the emulator's own choosing instead of the service default EventBridge Pipes reports (10). The number the emulator substitutes differs by source type, which is why this shows up as three clusters; all three must be closed before this issue is submitted.

Cause 1 of 3: an SQS source reads back BatchSize 1.
AWS: Smithy PipeSourceParameters.SqsQueueParameters -> PipeSourceSqsQueueParameters.BatchSize targets LimitMax10000 (@range 1..10000), doc "The maximum number of records to include in each batch."; the model declares NO @default, so the fill-in value is recorded behavior only. Recorded behavior: DescribePipe on an SQS-sourced pipe whose create request did not pin BatchSize answers HTTP 200 with $.SourceParameters.SqsQueueParameters.BatchSize == 10 — the service's default batch size for an SQS source.
Emulator: answers HTTP 200 but reports $.SourceParameters.SqsQueueParameters.BatchSize == 1, the low end of the member's @range rather than the service default.
Why: a client that reads its own pipe configuration back — to diff desired against actual, or to build an UpdatePipe body out of the current state — sees a batch size of 1 and either re-sends that value (pinning the pipe to one record per batch, changing how records reach the target) or reports a drift that does not exist on AWS.
Fix: the pipes CreatePipe/state layer's source-parameter defaulting for PipeSourceSqsQueueParameters (the value written when the member is absent), and the DescribePipe serializer that emits it — the default filled into an absent BatchSize must be the service default 10, not the range minimum. Note the resolved issue 20261218T201616Z-pipes-createpipe-neither-validates-nor-persists-source-batching.md covered the OPPOSITE direction (a supplied BatchSize being overwritten by 10) and does not cover this; a correct handler must both preserve a supplied value and fill an absent one with 10.
Traces: create-pipe-enrichment-input-template-length-bounds#task#11, reproduced across 27 fixture steps in the same cluster (pipes-list-pipes-pagination#task#8/#10/#12, pipes-start-stop-round-trip#task#8/#10/#13, pipes-update-pipe-config#task#10, pipes-pipe-tag-management#task#8, pipes-sqs-source-eventbus-target#task#7 and others).

Cause 2 of 3: a DynamoDB-stream source reads back BatchSize 100.
AWS: Smithy PipeSourceDynamoDBStreamParameters.BatchSize targets LimitMax10000 (@range 1..10000), no @default in the model, so recorded behavior only. Recorded behavior: DescribePipe on a DynamoDB-stream-sourced pipe whose create request did not pin BatchSize answers HTTP 200 with $.SourceParameters.DynamoDBStreamParameters.BatchSize == 10.
Emulator: answers HTTP 200 reporting $.SourceParameters.DynamoDBStreamParameters.BatchSize == 100.
Why: same client impact as Cause 1, and 100 additionally collides with the service's documented cross-field rule ("Value should be set to at least 1 when BatchSize is greater than the default 100 value."), so a read-modify-write that re-sends the described configuration sits right at the boundary of a validation AWS applies and the emulator does not.
Fix: the same source-parameter defaulting path, DynamoDB-stream variant.
Traces: pipes-dynamodb-stream-source-parallelization-factor-bound#task#7.

Cause 3 of 3: a Kinesis-stream source reads back BatchSize 100.
AWS: Smithy PipeSourceKinesisStreamParameters.BatchSize targets LimitMax10000 (@range 1..10000), no @default in the model, so recorded behavior only. Recorded behavior: DescribePipe on a Kinesis-sourced pipe whose create request did not pin BatchSize answers HTTP 200 with $.SourceParameters.KinesisStreamParameters.BatchSize == 10.
Emulator: answers HTTP 200 reporting $.SourceParameters.KinesisStreamParameters.BatchSize == 100.
Why: same as Cause 1 — the pipe reports a batching configuration the client never asked for and AWS would not report.
Fix: the same source-parameter defaulting path, Kinesis-stream variant; the fill-in value must not be derived per source type from a stream-poller default.
Traces: pipes-kinesis-source-parallelization-factor-bounds#task#7, plus pipes-kinesis-source-parallelization-factor-bounds#task#9 in the same cluster.

General form, not one recording's numbers: for every source variant, an absent BatchSize must be described as the service default 10, and a supplied BatchSize must be described unchanged. The names, ARNs and pipe ids in the fixtures are request values filling the template and are not part of the requirement.

## Evidence
Cause 1 — DescribePipe on an SQS-sourced pipe, HTTP 200 in both: expected $.SourceParameters.SqsQueueParameters.BatchSize == 10, got 1. Representative step create-pipe-enrichment-input-template-length-bounds#task#11; divergence key service=pipes|DescribePipe|status=200->200|keys=$.SourceParameters.SqsQueueParameters.BatchSize; 27 affected steps.
Cause 2 — DescribePipe on a DynamoDB-stream-sourced pipe, HTTP 200 in both: expected $.SourceParameters.DynamoDBStreamParameters.BatchSize == 10, got 100. Step pipes-dynamodb-stream-source-parallelization-factor-bound#task#7.
Cause 3 — DescribePipe on a Kinesis-sourced pipe, HTTP 200 in both: expected $.SourceParameters.KinesisStreamParameters.BatchSize == 10, got 100. Steps pipes-kinesis-source-parallelization-factor-bounds#task#7 and #task#9.
No status or error-code divergence is involved in any of the three: the responses are 200 and only the BatchSize member's value differs.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: create a source and a target SQS queue plus a pipes-assumable role; CreatePipe(Name=..., RoleArn=..., Source=<src queue arn>, Target=<dst queue arn>, DesiredState=STOPPED) with SourceParameters that do NOT pin SqsQueueParameters.BatchSize. DescribePipe that name and read $.SourceParameters.SqsQueueParameters.BatchSize: expect 10, observe 1.
3. Cause 2: create a DynamoDB table with a stream and an SQS target; CreatePipe with SourceParameters.DynamoDBStreamParameters {StartingPosition: LATEST} and no BatchSize. DescribePipe and read $.SourceParameters.DynamoDBStreamParameters.BatchSize: expect 10, observe 100.
4. Cause 3: create a Kinesis stream and an SQS target; CreatePipe with SourceParameters.KinesisStreamParameters {StartingPosition: TRIM_HORIZON} and no BatchSize. DescribePipe and read $.SourceParameters.KinesisStreamParameters.BatchSize: expect 10, observe 100.
5. Also confirm the converse still holds after the fix: a CreatePipe that DOES pin BatchSize is described with exactly that value (no default substituted).
6. Re-replay fixture create-pipe-enrichment-input-template-length-bounds step task#11 plus every fixture#step in trace_ids.
