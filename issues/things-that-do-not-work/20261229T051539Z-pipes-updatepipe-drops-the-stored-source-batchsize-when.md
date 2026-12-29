Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.update-pipe-sqs-queue-parameters-window-only-keeps-unsent-batch-size pipes.kinesis-source-parallelization-factor-reads-back-only-once-an-update-sets-it
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.update-pipe-sqs-queue-parameters-window-only-keeps-unsent-batch-size|run#15|AssertionError|assert got["SqsQueueParameters"] == {"BatchSize": 4, "MaximumBatchingWindowInSeconds": 7}, (
Issue-Key: pipes.kinesis-source-parallelization-factor-reads-back-only-once-an-update-sets-it|run#31|AssertionError|assert params.get("BatchSize") == 1, f"the update dropped BatchSize: {params!r}"
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 0dca765c2ee597391cb350b411d14a9b19c6d27b

# pipes: UpdatePipe drops the stored source BatchSize when the request's service-specific source object omits it, reporting a constant 10 instead of the value in force

> _Note: this issue was identified against the code base at commit `0dca765c2ee597391cb350b411d14a9b19c6d27b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipe

## Description
This issue has 1 root cause, observed on two different source-parameter objects (SqsQueueParameters and KinesisStreamParameters); both failing checks must pass before submitting.

Cause 1 of 1: when UpdatePipe carries a service-specific object inside SourceParameters that does NOT name BatchSize, the emulator discards the BatchSize the pipe was configured with and DescribePipe reports the fixed value 10 in its place. Failing checks: pipes.update-pipe-sqs-queue-parameters-window-only-keeps-unsent-batch-size and pipes.kinesis-source-parallelization-factor-reads-back-only-once-an-update-sets-it.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) — UpdatePipeSourceSqsQueueParameters$BatchSize and UpdatePipeSourceKinesisStreamParameters$BatchSize both target LimitMax10000 (integer, @range min 1 / max 10000) and carry NO @default trait; the read shapes PipeSourceSqsQueueParameters/PipeSourceKinesisStreamParameters are what DescribePipe projects. Recorded behavior: (a) a pipe created with SourceParameters={SqsQueueParameters:{BatchSize:<b>, MaximumBatchingWindowInSeconds:<w1>}} and then updated with SourceParameters={SqsQueueParameters:{MaximumBatchingWindowInSeconds:<w2>}} reads back, on a 200 DescribePipe, SqsQueueParameters == {BatchSize:<b>, MaximumBatchingWindowInSeconds:<w2>} — the window the update named moved, the batch size it did not name is the one the pipe was created with; (b) a pipe created with SourceParameters={KinesisStreamParameters:{StartingPosition:<pos>, BatchSize:<b>}} and then updated with SourceParameters={KinesisStreamParameters:{ParallelizationFactor:<f>}} reads back BatchSize:<b>, StartingPosition:<pos> and the new ParallelizationFactor:<f>. So whatever the operation's documented "atomic override" sentence resets for an omitted optional member (a retry limit, a record-age limit, a batching window — those read back ABSENT), it never turns BatchSize into the literal 10: the batch size in force survives an update that changes only a sibling member of the same object.

Emulator: UpdatePipe answers 200 and the named member is applied, but the omitted BatchSize comes back as 10 on both source kinds. SQS leg: created {BatchSize:4, MaximumBatchingWindowInSeconds:20}, updated with only {MaximumBatchingWindowInSeconds:7}, DescribePipe reports {'BatchSize': 10, 'MaximumBatchingWindowInSeconds': 7} instead of {'BatchSize': 4, 'MaximumBatchingWindowInSeconds': 7}. Kinesis leg: created {StartingPosition:'TRIM_HORIZON', BatchSize:1}, updated with only {ParallelizationFactor:1}, DescribePipe reports {'BatchSize': 10, 'ParallelizationFactor': 1, 'StartingPosition': 'TRIM_HORIZON'} — StartingPosition and the new factor are right, the created BatchSize of 1 is gone and 10 (a constant unrelated to the request or the pipe's state) stands in its place. The values 4/20/7 and 1/TRIM_HORIZON are the examples the checks used; the requirement is that ANY in-range BatchSize a pipe holds survives an update whose source object does not restate it.

Why: a client that tunes one source bound — widening a batching window, raising the parallelization factor — silently has the pipe's batch size rewritten to 10 behind it. A pipe deliberately built for single-record delivery (BatchSize 1) starts reporting, and polling with, ten-record batches after an unrelated update, which changes downstream batch handling, ordering assumptions and per-batch failure blast radius. Infrastructure tools that read DescribePipe as current state see permanent spurious drift on BatchSize and try to "correct" it on every apply, and a client relying on AWS's behavior loses a configuration value it never touched.

Fix: the UpdatePipe handler's source-parameter rewrite — services/service-com-amazonaws-pipes-pipes/src/ops/update_pipe.rs, fn updated_source_parameters (the KinesisStreamParameters, DynamoDBStreamParameters and SqsQueueParameters branches), which today takes `batch_size: new.batch_size` from the request object alone, plus the effective-batch-size reporting path it documents (crate::state::SourceTypeMember::report_effective_batch_size). The stored BatchSize must be carried over when the request's service-specific object omits it, and no constant may be substituted for it on the describe path; the atomic-override reset of the OTHER optional members (so they read back absent) that issue 20261226T021912Z-pipes-updatepipe-merges-an-amazon-web-services-service.md established must stay as it is. Related issues a reader will find that do NOT cover this: 20261226T212535Z-pipes-describepipe-reports-a-hardcoded-sqs-source-batchsize.md is the same constant 10 on the CreatePipe-then-describe path (no update involved), and 20261226T021912Z (fixed) is about omitted members SURVIVING the override, the opposite direction, and it says nothing about BatchSize being replaced by a value.

Traces: pipes.update-pipe-sqs-queue-parameters-window-only-keeps-unsent-batch-size, pipes.kinesis-source-parallelization-factor-reads-back-only-once-an-update-sets-it.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): 232/243 passed; pipes passed 124/130, so the pipes control plane was serving (CreatePipe, UpdatePipe, DescribePipe, DeletePipe answered, as did SQS/Kinesis/IAM in these checks). Both failures below are verdict 'mismatch' with HTTP 200 on every call — the divergence is purely which value the stored source object reports.

[mismatch] pipes.update-pipe-sqs-queue-parameters-window-only-keeps-unsent-batch-size
  check_pipes_update_pipe_sqs_queue_parameters_window_only_keeps_unsent_batch_size.py, line 168:
  AssertionError: SqsQueueParameters after sending only the window: {'BatchSize': 10, 'MaximumBatchingWindowInSeconds': 7}; expected the new window beside the unsent BatchSize 4
  Expected: DescribePipe().SourceParameters.SqsQueueParameters == {'BatchSize': 4, 'MaximumBatchingWindowInSeconds': 7} after CreatePipe({'BatchSize': 4, 'MaximumBatchingWindowInSeconds': 20}) and UpdatePipe(SourceParameters={'SqsQueueParameters': {'MaximumBatchingWindowInSeconds': 7}}).
  Actual: BatchSize read back as 10.

[mismatch] pipes.kinesis-source-parallelization-factor-reads-back-only-once-an-update-sets-it
  check_pipes_kinesis_source_parallelization_factor_reads_back_only_once_an_update_sets_it.py, line 178:
  AssertionError: the update dropped BatchSize: {'BatchSize': 10, 'ParallelizationFactor': 1, 'StartingPosition': 'TRIM_HORIZON'}
  Expected: after CreatePipe(SourceParameters={'KinesisStreamParameters': {'StartingPosition': 'TRIM_HORIZON', 'BatchSize': 1}}) and UpdatePipe(SourceParameters={'KinesisStreamParameters': {'ParallelizationFactor': 1}}), DescribePipe reports BatchSize 1, StartingPosition 'TRIM_HORIZON', ParallelizationFactor 1.
  Actual: BatchSize read back as 10 (StartingPosition and ParallelizationFactor are correct).

Model reference: UpdatePipeSourceSqsQueueParameters$BatchSize and UpdatePipeSourceKinesisStreamParameters$BatchSize -> LimitMax10000 (integer, @range 1..10000, no @default); MaximumBatchingWindowInSeconds @range 0..300; ParallelizationFactor -> LimitMax10 (@range 1..10).

Generated pipe/queue/stream/role names, ARNs, request ids and timestamps differ every run and are examples only; the constant 10 does not — it is independent of the request and of the pipe's stored state.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and run the behavioral suite (run_behavioral_suite); both checks above fail.
2. SQS leg, by hand: create a source and a target SQS queue and a role trusting pipes.amazonaws.com (sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the source, sqs:SendMessage on the target). CreatePipe(Name, RoleArn, Source=<src arn>, Target=<dst arn>, DesiredState='STOPPED', SourceParameters={'FilterCriteria': {'Filters': [{'Pattern': '{"body": {"kind": ["wanted"]}}'}]}, 'SqsQueueParameters': {'BatchSize': 4, 'MaximumBatchingWindowInSeconds': 20}}).
3. Poll DescribePipe until CurrentState=='STOPPED'; confirm SqsQueueParameters == {'BatchSize': 4, 'MaximumBatchingWindowInSeconds': 20}.
4. UpdatePipe(Name, RoleArn, SourceParameters={'SqsQueueParameters': {'MaximumBatchingWindowInSeconds': 7}}) and poll DescribePipe back to STOPPED. Expected SqsQueueParameters == {'BatchSize': 4, 'MaximumBatchingWindowInSeconds': 7}; observe 'BatchSize': 10 — this is the defect. FilterCriteria, which the update did not send, must also be unchanged.
5. Kinesis leg: create a 1-shard stream and an SQS target plus a role allowing kinesis:DescribeStream/GetRecords/GetShardIterator/ListShards on the stream and sqs:SendMessage on the queue. CreatePipe(..., DesiredState='RUNNING', SourceParameters={'KinesisStreamParameters': {'StartingPosition': 'TRIM_HORIZON', 'BatchSize': 1}}); poll to RUNNING and confirm BatchSize reads 1 and ParallelizationFactor is absent.
6. UpdatePipe(Name, RoleArn, DesiredState='RUNNING', SourceParameters={'KinesisStreamParameters': {'ParallelizationFactor': 1}}); poll DescribePipe until ParallelizationFactor appears. Expected KinesisStreamParameters == {'BatchSize': 1, 'ParallelizationFactor': 1, 'StartingPosition': 'TRIM_HORIZON'}; observe BatchSize 10.
7. Repeat with other in-range batch sizes (e.g. 7, 500) to confirm the reported value is the constant 10 and does not track the stored configuration.
8. Re-replay both check ids to confirm the fix.
