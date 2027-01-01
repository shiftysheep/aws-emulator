Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative
Issue-Key: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative|run#18|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: deeb0857dcc345907db5cf43876809bec3dd7baa

# lambda__s3__sqs: the SQS event-source-mapping enable/disable delivery cycle never settles, so the disabled-mapping non-delivery and the re-enabled redelivery are never graded

> _Note: this issue was identified against the code base at commit `deeb0857dcc345907db5cf43876809bec3dd7baa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventSourceMapping

## Description
Cause 1 of 1: the check that grades an SQS event-source mapping's disabled-state non-delivery and its re-enabled redelivery is killed at its 60 s budget before reaching a verdict — the ESM's own delivery latency, measured against the same wiring, never lands inside the budget. Failing check id: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.

AWS: Smithy (com.amazonaws.lambda#AWSGirApiService) models CreateEventSourceMapping/UpdateEventSourceMapping with Enabled and GetEventSourceMapping returning State; AWS reports Disabling then Disabled after Enabled=false and Enabling then Enabled after Enabled=true. While the mapping is Disabled its pollers stop, so a message sent to the source queue is neither received nor deleted and stays on the queue (ApproximateNumberOfMessages >= 1); re-enabling the same mapping resumes polling and the still-queued message is delivered to the function. Recorded behavior only for the wall-clock: in the recording the calibration message is delivered while the mapping is Enabled, fast enough that the check's absence window (3x the measured latency) and the re-enabled redelivery both complete inside its budget.

Emulator: the check times out after 60.0 s. The first thing it does is calibrate — send one message with the mapping Enabled and poll the function's S3 report objects for it — and the run never gets past the enable/disable cycle, so neither the negative leg (no invocation while Disabled, the message still on the queue) nor the positive control (the re-enabled mapping delivering the message queued while it was disabled) is observed.

Why: a client that disables an ESM to pause consumption, and re-enables it to drain what accumulated, cannot tell whether the pause held or whether the backlog is ever drained — the mapping reports a State but the delivery behaviour behind that State is not observable within any usable latency. A consumer built on enable/disable as a throttle has no guarantee at all.

Fix: the SQS event-source-mapping poller in the Lambda service's state and its CreateEventSourceMapping/UpdateEventSourceMapping handlers — the poller must actually receive and dispatch queued messages while the mapping is Enabled (and stop while Disabled) on the latency AWS delivers on, rather than leaving the pipeline unsettled.

Traces: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.

## Evidence
Check lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative, verdict mismatch:

  Error: Check timed out after 60.0s

Expected (AWS): with an enabled SQS ESM (batch size 1) the calibration message is delivered to the function and recorded in its S3 report within seconds; after UpdateEventSourceMapping Enabled=false and GetEventSourceMapping reporting State "Disabled", a message sent to the queue produces no invocation for a window sized at 3x that measured latency and remains on the queue (ApproximateNumberOfMessages >= 1); after UpdateEventSourceMapping Enabled=true and State "Enabled", that same message is delivered.
Actual (emulator): the check is killed at 60.0 s with no leg graded — the calibrated delivery cycle does not complete, so neither the non-delivery guarantee nor the redelivery is observable.

## Steps to Reproduce
1. Create a bucket, an execution role, an SQS queue and a Python function that writes each received record's body to an S3 report object.
2. Create an event source mapping from the queue to the function with BatchSize=1, Enabled=true.
3. Send one message and poll for its report object to measure delivery latency.
4. UpdateEventSourceMapping Enabled=false, wait for GetEventSourceMapping State=="Disabled", send a second message and sample the report prefix for a window of 3x the measured latency: no report naming it may appear and GetQueueAttributes must still show the message queued.
5. UpdateEventSourceMapping Enabled=true, wait for State=="Enabled", and poll for the second message's report.
6. Observe the cycle does not complete in any usable time and the check is killed at its budget.
7. Equivalently: replay behavioral check lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.
