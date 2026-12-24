Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.batch-target-retry-strategy-overrides-the-job-definition-attempts pipes.update-pipe-event-bus-parameters-without-source-resets-the-delivered-event-source pipes.update-pipe-replaces-bus-parameters-whole-and-omitted-source-reverts-to-default pipes.kinesis-source-default-record-age-delivers-an-aged-record-a-60-s-cap-discards pipes.pipe-info-log-level-governs-cloudwatch-and-s3-destinations-alike
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.batch-target-retry-strategy-overrides-the-job-definition-attempts|_until#38|AssertionError|raise AssertionError(f"{what} did not settle; last read {value!r}")
Issue-Key: pipes.update-pipe-event-bus-parameters-without-source-resets-the-delivered-event-source|_event_for#38|AssertionError|raise AssertionError(f"no event carrying {marker!r} reached the sink queue in {cap:.0f} s")
Issue-Key: pipes.update-pipe-replaces-bus-parameters-whole-and-omitted-source-reverts-to-default|_await_body#22|AssertionError|raise AssertionError(f"nothing carrying {marker!r} reached the sink in {budget:.0f}s; others {others!r}")
Issue-Key: pipes.kinesis-source-default-record-age-delivers-an-aged-record-a-60-s-cap-discards|run#37|AssertionError|assert leaked == [], (
Issue-Key: pipes.pipe-info-log-level-governs-cloudwatch-and-s3-destinations-alike|_await_steps#28|Timeout|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 43c32ac38ea1c0ffd39e2c4c65cd556907c216e2

# pipes: data-plane gaps — Batch and EventBridge-bus targets never receive anything, the Kinesis MaximumRecordAgeInSeconds cap is never applied, and log destinations never carry execution records

> _Note: this issue was identified against the code base at commit `43c32ac38ea1c0ffd39e2c4c65cd556907c216e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Four distinct data-plane root causes in the pipes emulator. Each is numbered with its own failing check ids; all four must be closed before this issue is submitted.

Cause 1 of 4: a pipe whose target is an AWS Batch job queue never submits a job.
AWS: recorded behavior only. A RUNNING pipe with a Batch job-queue target and BatchJobParameters (JobDefinition, JobName, RetryStrategy) submits one job per delivered record; ListJobs/DescribeJobs show a job of that JobName referencing the given job definition, and the pipe's RetryStrategy.attempts OVERRIDES the attempts on the job definition while the job definition itself keeps its own value.
Emulator: no job is ever submitted — polling for a job of the configured name settles on an empty list, so the retry-strategy override can never be observed.
Why: a client wiring a source to Batch through Pipes sees a RUNNING pipe that produces no work at all, and any per-pipe override of the job definition is silently inert.
Fix: the pipes delivery path's Batch target handler (job submission with the pipe's BatchJobParameters, including the RetryStrategy override).
Traces: pipes.batch-target-retry-strategy-overrides-the-job-definition-attempts.

Cause 2 of 4: a pipe whose target is an EventBridge event bus delivers nothing onto the bus.
AWS: recorded behavior only. A RUNNING pipe with an event-bus target puts an event on that bus for each source record, so a rule on the bus forwarding to a sink queue receives it; the event's Source reflects EventBridgeEventBusParameters.Source, and an UpdatePipe that replaces EventBridgeEventBusParameters WITHOUT naming Source resets the delivered event's source to the Pipes default (the parameters object is replaced whole), with the next record arriving under that default source.
Emulator: nothing carrying the test marker ever reaches the sink — the check waiting for the event times out with an empty sink both before and after the update, so neither the delivery nor the source-reset semantics can be observed.
Why: a client fanning records onto an event bus through a pipe gets a RUNNING pipe and no events, and bus-parameter updates have no observable effect.
Fix: the pipes delivery path's event-bus target handler (PutEvents onto the named bus, applying EventBridgeEventBusParameters, defaulted when the member is absent).
Traces: pipes.update-pipe-event-bus-parameters-without-source-resets-the-delivered-event-source, pipes.update-pipe-replaces-bus-parameters-whole-and-omitted-source-reverts-to-default.

Cause 3 of 4: MaximumRecordAgeInSeconds is accepted but never applied when polling a Kinesis source.
AWS: Smithy MaximumRecordAgeInSeconds is documented `Discard records older than the specified age. The default value is -1, which sets the maximum age to infinite.` A pipe with the default (-1) delivers a record older than any cap, while a sibling pipe with MaximumRecordAgeInSeconds = 60 DISCARDS a record whose approximate arrival time is older than 60 s and delivers nothing for it.
Emulator: the 60 s-capped pipe delivered the aged record to its target anyway (one record older than its cap arrived at the sink).
Why: the discard policy a client configures to protect a target from stale data does nothing, so aged records reach the target and ordering/freshness guarantees are wrong.
Fix: the Kinesis source poller in the pipes delivery path — compare each record's approximate arrival time against the source's MaximumRecordAgeInSeconds and drop records past it.
Traces: pipes.kinesis-source-default-record-age-delivers-an-aged-record-a-60-s-cap-discards.

Cause 4 of 4: a pipe's log destinations never carry its execution records, so the log-level check cannot reach a verdict.
AWS: recorded behavior only. LogConfiguration.Level governs both destinations alike: with CloudWatch Logs and S3 destinations configured on the same pipe, each execution writes records at the configured level to the log group AND to the S3 bucket, and lowering the level reduces both in the same way.
Emulator: the check exhausts its 60 s budget waiting on those destinations — no execution records appear, so neither destination is populated. Hypothesis: the log-configuration delivery path is not wired at all, consistent with the open CloudWatch-Logs-target issues 20261217T032104Z-logs-pipes-an-eventbridge-pipe-with-a-cloudwatch.md and 20261216T220230Z-logs-pipes-sqs-a-pipe-with-a-cloudwatch.md, which cover a Logs TARGET (a different path) under the logs__pipes / logs__pipes__sqs tokens and do not cover this pipes-service log-DESTINATION check.
Why: a client cannot observe or troubleshoot pipe executions at all — the log level it sets has no effect on either destination.
Fix: the pipes execution-logging path (LogConfiguration level filtering and the CloudWatch-Logs and S3 log-destination writers).
Traces: pipes.pipe-info-log-level-governs-cloudwatch-and-s3-destinations-alike.

## Evidence
Cause 1 — "a job named sim2real-brs-job-<id> did not settle; last read []" after polling for a submitted job; AWS shows one job of that name per delivered record, carrying the pipe's retryStrategy attempts while the job definition keeps its own.
Cause 2 — "no event carrying 'm-<marker>' reached the sink queue in 5 s" and "nothing carrying 'bp-new-<marker>' reached the sink in 10s; others []"; AWS delivers the event onto the bus so the bus rule's sink queue receives it.
Cause 3 — "the 60 s-capped pipe delivered 1 record(s) older than its cap: ['aged-<marker>']"; AWS delivers the aged record only through the default (-1) pipe and discards it on the 60 s-capped pipe.
Cause 4 — "Check timed out after 60.0s" while waiting for execution records in the pipe's CloudWatch Logs and S3 log destinations; AWS writes records at the configured LogConfiguration.Level to both.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: register a Batch job definition with retryStrategy attempts N, create a RUNNING pipe from an SQS queue to that job queue with BatchJobParameters naming a JobName and a different RetryStrategy, send a message, then ListJobs/DescribeJobs for that JobName.
3. Cause 2: create a RUNNING pipe from an SQS queue to an event bus that has a rule forwarding to a sink queue, send a record and read the sink; then UpdatePipe with EventBridgeEventBusParameters omitting Source and send another record.
4. Cause 3: write a record to a Kinesis stream, let it age past 60 s, then run two pipes off that stream — one with KinesisStreamParameters.MaximumRecordAgeInSeconds unset (-1) and one with 60 — and compare what reaches each sink.
5. Cause 4: create a pipe whose LogConfiguration has both a CloudwatchLogsLogDestination and an S3LogDestination at Level INFO, drive one execution, and read both destinations.
6. Replay the checks in trace_ids.
