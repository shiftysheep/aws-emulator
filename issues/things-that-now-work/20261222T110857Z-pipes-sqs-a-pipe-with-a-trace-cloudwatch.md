Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes__sqs.pipes-trace-log-configuration-records-the-message-payload
Issue-Key: pipes__sqs.pipes-trace-log-configuration-records-the-message-payload|_poll_until#24|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: c99a7fac7ae9a29a13a8120f2abae230d2707e05

# pipes__sqs: a pipe with a TRACE CloudWatch Logs LogConfiguration writes no execution log records at all

> _Note: this issue was identified against the code base at commit `c99a7fac7ae9a29a13a8120f2abae230d2707e05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
One net-new root cause of service `pipes__sqs`, grounded in one failing behavioral check.

Cause 1 of 1: a RUNNING pipe configured with LogConfiguration.CloudwatchLogsLogDestination, Level=TRACE and IncludeExecutionData=['ALL'] never writes any execution log record to its log group, so no record of an execution — payload-bearing or TRACE-level — can be read back. Failing check: pipes__sqs.pipes-trace-log-configuration-records-the-message-payload.

AWS: Smithy (pipes) `PipeLogConfigurationParameters` requires `Level` (LogLevel enum OFF|ERROR|INFO|TRACE, "The level of logging detail to include. This applies to all log destinations for the pipe.") and accepts `IncludeExecutionData` (IncludeExecutionDataOption, single value ALL, "Specify ALL to include the execution data (specifically, the payload, awsRequest, and awsResponse fields) in the log messages for this pipe"). The per-record shape is documented prose/recorded behavior: each delivered source record produces execution log records in the CloudWatch Logs group, each a JSON line carrying `executionId`, `resourceArn` naming the pipe, and `logLevel`; with IncludeExecutionData=['ALL'] the record's own `payload` field carries the source record, and a Level=TRACE pipe emits at least one record with logLevel=TRACE for that execution. A marker never sent through the pipe appears in no record.

Emulator: nothing appears. The check exhausts its budget ("Check timed out after 60.0s") while waiting on the pipe's log group — either on the delivery that must precede the log assertion or on FilterLogEvents for the payload marker, both polled with generous caps (150 s each). No log stream or event is produced for the execution, so `payload`, `resourceArn`, `executionId` and the TRACE level are all unobservable. Hypothesis (neither the model nor the recording states it): the LogConfiguration is persisted but no execution-logging writer is wired into the pipes delivery path.

Why: pipe execution logs are the only way a client can observe or troubleshoot what a pipe did with a record — which executions ran, what payload they carried, and at what level. With the destination silent, the Level and IncludeExecutionData a client sets have no effect and a pipe is a black box.

Fix: the pipes execution-logging path (the CloudWatch Logs log-destination writer and its LogConfiguration.Level / IncludeExecutionData filtering) in the pipes crate's delivery component. Related OPEN issue 20261217T085433Z-pipes-data-plane-gaps-batch-and-eventbridge-bus.md reports the same silent log destinations as its cause 4 of 4, grounded in a different check (pipes.pipe-info-log-level-governs-cloudwatch-and-s3-destinations-alike) under the `pipes` token; it does not carry this check's replay key, so this check is reported here and should be re-replayed with it. 20261217T032104Z-logs-pipes-an-eventbridge-pipe-with-a-cloudwatch.md covers a CloudWatch Logs TARGET, a different path.

Traces: pipes__sqs.pipes-trace-log-configuration-records-the-message-payload.

## Evidence
Failing check pipes__sqs.pipes-trace-log-configuration-records-the-message-payload ([mismatch]):

  Error: Check timed out after 60.0s

What the check sets up (all accepted by the emulator): a source and target SQS queue; a log group `/aws/vendedlogs/pipes/<name>` (CreateLogGroup + DescribeLogGroups both answer); a pipe role granting logs:CreateLogStream/logs:PutLogEvents on that group; CreatePipe with SourceParameters {SqsQueueParameters: {BatchSize: 1}} and LogConfiguration {CloudwatchLogsLogDestination: {LogGroupArn: <group arn>}, Level: "TRACE", IncludeExecutionData: ["ALL"]}.

Then one message {"marker": "<nonce>"} is sent to the source and the check waits, with 150 s caps, for (a) the target queue to receive it and (b) logs.FilterLogEvents(logGroupName=<group>, filterPattern='"<nonce>"') to return an event. The 60 s harness budget expires inside those waits.

Expected, per execution, in the configured log group:
  - at least one JSON record whose `payload` field carries the source record (so a FilterLogEvents on the payload marker matches),
  - `resourceArn` naming the pipe,
  - a stable `executionId` shared by every record of that execution,
  - at least one record with `logLevel` == "TRACE",
  - and no record for a marker never sent through the pipe.
Actual: no log events at all; the waits never satisfy their predicate. (The nonce, group name and pipe name shown are per-run values.)

Smithy (pipes): PipeLogConfigurationParameters.Level is @required, LogLevel ∈ {OFF, ERROR, INFO, TRACE}; IncludeExecutionData is a uniqueItems list of IncludeExecutionDataOption with the single value ALL.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateQueue a source and a target queue; CreateLogGroup `/aws/vendedlogs/pipes/<name>` and read its ARN from DescribeLogGroups (strip the trailing ':*').
3. Create a pipe role allowing the source/target actions plus logs:CreateLogStream and logs:PutLogEvents on that group and `<group arn>:*`.
4. CreatePipe source=<source queue arn>, target=<target queue arn>, SourceParameters={"SqsQueueParameters": {"BatchSize": 1}}, LogConfiguration={"CloudwatchLogsLogDestination": {"LogGroupArn": <group arn>}, "Level": "TRACE", "IncludeExecutionData": ["ALL"]}; start it.
5. SendMessage {"marker": "<nonce>"} to the source and confirm the target receives it.
6. FilterLogEvents on the log group with filterPattern '"<nonce>"'.
   Expected: at least one JSON record whose payload field carries the marker, whose resourceArn names the pipe, and, searching by that record's executionId, at least one record with logLevel TRACE; a marker never sent matches nothing.
   Observed: the group holds no events; the poll never satisfies its predicate and the check exhausts its budget.
7. Replay the check in trace_ids.
