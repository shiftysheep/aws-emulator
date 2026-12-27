Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.pipe-info-log-level-governs-cloudwatch-and-s3-destinations-alike
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.pipe-info-log-level-governs-cloudwatch-and-s3-destinations-alike|_await_steps#28|Timeout|records = read()
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: a049adc128659dd8c9cd86eaca34f7ab30e802a3

# pipes: a pipe's LogConfiguration.Level governs no destination — neither the CloudWatch Logs log group nor the S3 bucket ever receives an execution log record

> _Note: this issue was identified against the code base at commit `a049adc128659dd8c9cd86eaca34f7ab30e802a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
One net-new root cause of service `pipes`, grounded in one failing behavioral check.

Cause 1 of 1: a RUNNING pipe that carries a LogConfiguration with BOTH a CloudwatchLogsLogDestination and an S3LogDestination writes no execution log record to either destination, at any Level, so the Level that AWS applies uniformly across destinations has no observable effect. Failing check: pipes.pipe-info-log-level-governs-cloudwatch-and-s3-destinations-alike.

AWS: Smithy (pipes) `PipeLogConfigurationParameters.Level` is @required, target `LogLevel` with values OFF|ERROR|INFO|TRACE, documented "The level of logging detail to include. This applies to all log destinations for the pipe."; `PipeLogConfigurationParameters.CloudwatchLogsLogDestination` (CloudwatchLogsLogDestinationParameters.LogGroupArn @required) and `PipeLogConfigurationParameters.S3LogDestination` (S3LogDestinationParameters: BucketName @required @length 3..63, BucketOwner @required @pattern ^\d{12}$, OutputFormat S3OutputFormat, Prefix @length max 256) may both be set on one pipe; `IncludeExecutionData` is documented as applying "to all log destinations for the pipe". The per-record content is documented prose / recorded behavior only (EventBridge User Guide, eb-pipes-logs.html): each pipe execution writes JSON log records carrying a stable `executionId`, a `messageType` naming the execution step and a `logLevel` drawn from ERROR|INFO|TRACE; at Level INFO the execution's steps include EXECUTION_STARTED, EXECUTION_SUCCEEDED, TARGET_STAGE_ENTERED and TARGET_STAGE_SUCCEEDED and NO TRACE-only step (TARGET_INVOCATION_STARTED, TARGET_INVOCATION_SUCCEEDED, TARGET_TRANSFORMATION_STARTED, TARGET_TRANSFORMATION_SUCCEEDED); at Level TRACE the same record additionally yields the target-invocation steps. Crucially, the SAME set of records is written to every configured destination, so the CloudWatch Logs group and the S3 prefix hold the same steps for one execution, and no record of an INFO pipe is labelled logLevel TRACE.

Emulator: nothing is written to either destination. CreateQueue, CreateLogGroup, CreateBucket, PutBucketPolicy, CreateRole/PutRolePolicy and CreatePipe with the dual-destination LogConfiguration are all accepted, DescribePipe echoes LogConfiguration.Level and S3LogDestination.BucketName, and the record is delivered to the target queue — but the poll for execution records on the log group (FilterLogEvents) and on the S3 prefix (ListObjectsV2/GetObject) never satisfies its predicate, and the check is cut at the harness ceiling: "Check timed out after 60.0s". Both destinations are empty, so the INFO/TRACE step sets, the per-record `logLevel`, and the equality of the two destinations are all unobservable. Hypothesis (neither the model nor the recording states it): the LogConfiguration is persisted as state only and no execution-logging writer is wired into the pipes delivery path for either destination.

Why: pipe execution logs are the only way a client observes what a pipe did with a record — which executions ran, which stage they reached, and at what level. With both destinations silent, the Level a client sets is inert, an S3 log destination produces no objects at all, and a pipe is a black box with no troubleshooting surface; log-driven alarms and metric filters over the vended log group never fire.

Fix: the pipes execution-logging path in the pipes crate's delivery component — the per-execution record emitter (executionId, messageType/step, logLevel), its LogConfiguration.Level filtering shared across destinations, and both the CloudWatch Logs log-destination writer and the S3 log-destination writer (json OutputFormat under the configured Prefix).

Traces: pipes.pipe-info-log-level-governs-cloudwatch-and-s3-destinations-alike. Two related OPEN issues name this path but do not carry this check's replay key for this run: 20261217T085433Z-pipes-data-plane-gaps-batch-and-eventbridge-bus.md lists this check id but keys it on a different failure signature (`_await_steps#28|Timeout|assert time.monotonic() < deadline`), whereas this run is cut at the harness budget with no frame; and 20261222T110857Z-pipes-sqs-a-pipe-with-a-trace-cloudwatch.md covers the CloudWatch-Logs-only TRACE/payload case under the `pipes__sqs` token. 20261217T032104Z-logs-pipes-an-eventbridge-pipe-with-a-cloudwatch.md covers a CloudWatch Logs TARGET, a different path. None of them covers the S3 log destination or the cross-destination Level equality reported here.

## Evidence
Failing check pipes.pipe-info-log-level-governs-cloudwatch-and-s3-destinations-alike ([mismatch]):

  Error: Check timed out after 60.0s

What the check sets up (all accepted by the emulator): an S3 bucket with a delivery.logs.amazonaws.com PutObject/GetBucketAcl/ListBucket bucket policy; per level (INFO and TRACE) a source queue, a target queue, a log group `/aws/vendedlogs/pipes/<name>` and an S3 prefix `pipe-logs-<level>`; one pipe role granting the SQS actions, logs:CreateLogStream/logs:PutLogEvents on both groups and s3:PutObject on the bucket; then two CreatePipe calls, each with SourceParameters {SqsQueueParameters: {BatchSize: 1}} and LogConfiguration {Level: <INFO|TRACE>, CloudwatchLogsLogDestination: {LogGroupArn: <group arn>}, S3LogDestination: {BucketName: <bucket>, BucketOwner: <account>, OutputFormat: "json", Prefix: "pipe-logs-<level>"}}. DescribePipe echoes Level and S3LogDestination.BucketName for both pipes, and one message per pipe reaches its target queue.

Expected, for one execution of each pipe:
  - CloudWatch Logs (FilterLogEvents on the group) holds JSON records for that executionId whose steps include {EXECUTION_STARTED, EXECUTION_SUCCEEDED, TARGET_STAGE_ENTERED, TARGET_STAGE_SUCCEEDED};
  - the S3 prefix holds objects (json, one record per line, optionally gzipped) with the SAME step set for the SAME executionId;
  - the INFO pipe logs NONE of {TARGET_INVOCATION_STARTED, TARGET_INVOCATION_SUCCEEDED, TARGET_TRANSFORMATION_STARTED, TARGET_TRANSFORMATION_SUCCEEDED} to either destination;
  - the TRACE pipe adds {TARGET_INVOCATION_STARTED, TARGET_INVOCATION_SUCCEEDED} over INFO in both destinations;
  - every record carries a `logLevel` in {ERROR, INFO, TRACE}, and no record of the INFO pipe is labelled TRACE.
Actual: both destinations stay empty for both pipes. The wait (`the <level> CloudWatch Logs destination never held [...] for one execution; records []`, then the same for S3) never satisfies its predicate and the check exhausts its 60 s budget. (Bucket names, log-group names, pipe names, markers and execution ids shown in any single run are per-run values, not requirements.)

Smithy (pipes): PipeLogConfigurationParameters.Level @required, LogLevel ∈ {OFF, ERROR, INFO, TRACE}, "This applies to all log destinations for the pipe."; S3LogDestinationParameters.BucketName @required @length 3..63; BucketOwner @required @pattern ^\d{12}$; OutputFormat ∈ {json, plain, w3c}; CloudwatchLogsLogDestinationParameters.LogGroupArn @required.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateBucket a log bucket and PutBucketPolicy allowing delivery.logs.amazonaws.com s3:PutObject on <bucket>/* plus s3:GetBucketAcl/s3:ListBucket on <bucket>.
3. For each level in (INFO, TRACE): CreateQueue a source and a target queue, CreateLogGroup `/aws/vendedlogs/pipes/<name>`.
4. CreateRole trusting pipes.amazonaws.com and PutRolePolicy allowing sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the sources, sqs:SendMessage on the targets, logs:CreateLogStream/logs:PutLogEvents on both groups (and `<group arn>:*`), and s3:PutObject on <bucket>/*.
5. For each level: CreatePipe Source=<source arn>, Target=<target arn>, SourceParameters={"SqsQueueParameters": {"BatchSize": 1}}, LogConfiguration={"Level": <level>, "CloudwatchLogsLogDestination": {"LogGroupArn": <group arn>}, "S3LogDestination": {"BucketName": <bucket>, "BucketOwner": <account>, "OutputFormat": "json", "Prefix": "pipe-logs-<level lowercased>"}}; wait for CurrentState RUNNING.
6. SendMessage one JSON body to each source queue and confirm each target queue receives it.
7. Read both destinations for each pipe: logs.FilterLogEvents(logGroupName=<group>) and s3.ListObjectsV2(Bucket=<bucket>, Prefix=<prefix>) + GetObject, parsing each object as JSON-per-line (gzip-aware).
   Expected: for one executionId per pipe, both destinations hold the INFO step set; the INFO pipe logs no TRACE-only step to either destination; the TRACE pipe adds TARGET_INVOCATION_STARTED/TARGET_INVOCATION_SUCCEEDED in both; every record carries a logLevel in {ERROR, INFO, TRACE} and no INFO-pipe record is labelled TRACE.
   Observed: both destinations hold nothing for either pipe; the polls never satisfy their predicate and the check is cut at its budget.
8. Replay the check in trace_ids.
