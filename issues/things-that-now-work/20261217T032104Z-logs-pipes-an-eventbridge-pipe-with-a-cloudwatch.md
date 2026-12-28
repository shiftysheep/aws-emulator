Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs__pipes.cloudwatch-logs-target-static-timestamp-rejected logs__pipes.sqs-source-pipe-writes-each-message-to-the-named-log-stream-at-its-body-timestamp
Issue-Key: logs__pipes.cloudwatch-logs-target-static-timestamp-rejected|run#36|AssertionError|raise AssertionError("the accepted pipe delivered no log event to its log group")
Issue-Key: logs__pipes.sqs-source-pipe-writes-each-message-to-the-named-log-stream-at-its-body-timestamp|run#31|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.pipes#Pipes
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# logs__pipes: an EventBridge Pipe with a CloudWatch Logs target writes no log event to its log group

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe (CloudWatchLogsParameters target delivery)

## Description
Cause 1 of 1: a running pipe whose target is a CloudWatch Logs group never delivers a record to it.
AWS: recorded behavior only — a pipe with an SQS source and a CloudWatch Logs target writes one log event per consumed message into the configured log group and log stream (the rendered input template, or the whole record when no template is given), timestamped from the message where the pipe's timestamp parameter names a body field. Both checks read the delivered event: one as the positive control beside a refused static-timestamp configuration, the other as the whole point of the scenario.
Emulator: the group/stream stays empty. In the first check the accepted pipe `delivered no log event to its log group`; in the second the wait for one message times out with `the stream held 0 event(s)` while the source queue still reports visible='1' — so the message is not even consumed.
Why: a client that wires a queue to a log group through Pipes sees the pipe created and enabled, the source still holding its messages, and nothing in the destination — with no failure anywhere to say delivery is not happening. Anything downstream of those log events (metric filters, subscription filters, Insights queries) is silently dead, and the refusal leg of the first check cannot be trusted as a refusal because even the accepted twin delivers nothing.
Fix: the pipes execution path for a CloudWatch Logs target in the pipes handler — consume from the source and PutLogEvents the rendered record to the configured group/stream with the derived timestamp.
Traces: logs__pipes.cloudwatch-logs-target-static-timestamp-rejected, logs__pipes.sqs-source-pipe-writes-each-message-to-the-named-log-stream-at-its-body-timestamp

## Evidence
logs__pipes.cloudwatch-logs-target-static-timestamp-rejected:
  AssertionError: the accepted pipe delivered no log event to its log group
logs__pipes.sqs-source-pipe-writes-each-message-to-the-named-log-stream-at-its-body-timestamp:
  AssertionError: timed out waiting for 1 message(s) in the configured log stream: the stream held 0 event(s); queue visible='1' in flight='0'
Expected: each consumed source message becomes one log event in the pipe's target log group/stream.
Actual: the stream holds zero events and the source message is never consumed.

## Steps to Reproduce
1. Create an SQS queue, a log group and stream, and a role allowing the pipe to read the queue and write the group.
2. CreatePipe with the queue as Source and the log group as Target with CloudWatchLogsParameters (LogStreamName set, and a TimestampField naming a body field); wait for the pipe to be RUNNING.
3. SendMessage to the queue and poll the log stream — no event arrives and the message stays visible on the queue.
