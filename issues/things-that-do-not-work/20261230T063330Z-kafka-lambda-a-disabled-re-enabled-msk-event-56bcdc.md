Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records
Issue-Key: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records|_poll#3|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 15f8ed6b14eb51ddac8be34e75b10203cda2a31d

# kafka__lambda: a disabled/re-enabled MSK event source mapping still reaches no verdict — the MSK→Lambda poller delivers nothing and the check is killed at its ceiling

> _Note: this issue was identified against the code base at commit `15f8ed6b14eb51ddac8be34e75b10203cda2a31d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
One root cause, grounded in failing check kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records, which the suite report marked neither ALREADY FILED nor OWNED by an open issue.

AWS: recorded behavior only for the delivery timing (nothing in the Smithy model constrains poller latency); the contract the check exercises is Lambda's documented MSK event-source behavior — an event source mapping created over an MSK Serverless cluster (SASL/IAM over TLS on port 9098, the only listener MSK Serverless offers) with Enabled=false delivers NOTHING while records are produced to the topic, and once UpdateEventSourceMapping sets Enabled=true the poller resumes from the consumer group's committed position and delivers the records produced while it was disabled, each batch carrying the MSK event envelope (eventSource 'aws:kafka', eventSourceArn = the cluster ARN, records keyed '<topic>-<partition>' with base64 value/key, offset, timestamp).

Emulator: the check is killed with the bare detail 'Error: Check timed out after 60.0s' — no record is ever delivered to the function, so neither the disabled-delivers-nothing half nor the re-enabled catch-up half reaches any verdict. No HTTP error and no refusal is served; the MSK→Lambda path simply never produces an invocation inside a client-sized budget.

Why: the MSK event source mapping is how customers consume from MSK without running a consumer, and the disable/re-enable cycle is the standard operational lever (pause a consumer, drain, resume). Against this emulator a pipeline that pauses and resumes its mapping observes neither the pause working nor the catch-up happening, so an integration that is correct against AWS and one that silently drops every record are indistinguishable.

Fix: the MSK event-source poller behind lambda's CreateEventSourceMapping/UpdateEventSourceMapping for an MSK cluster source, together with whatever gates the serverless cluster's SASL/IAM 9098 data plane in the kafka service — a mapping with Enabled=true must fetch from the topic and invoke the function with the MSK event envelope within a few seconds of a produce, and a mapping with Enabled=false must hold its offset so the records produced while disabled are delivered on re-enable.

Traces: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records. Open issues on the same path that do NOT carry this check's replay key (named only so the fixer can see the overlap): 20261210T220840Z-kafka-lambda-both-msk-event-source-mapping-delivery.md, 20261214T025824Z-kafka-lambda-a-disabled-msk-event-source-mapping.md, 20261215T180119Z-kafka-lambda-a-disabled-re-enabled-msk-event.md and 20261228T130119Z-kafka-lambda-the-msk-event-source-mapping-filtercriteria--r2.md. Resolved issues that claimed this fixed and whose fix no longer holds: 20261209T013101Z-kafka-lambda-an-msk-event-source-mapping-s.md, 20261210T203131Z-kafka-lambda-an-msk-event-source-mapping-s-0e7bc2.md and 20261226T174005Z-kafka-lambda-the-msk-event-source-mapping-filtercriteria.md.

## Evidence
Suite: simparity-behavioral-aws-v1, 250/298 passed (83.9%); service heading '### kafka__lambda' (1/2, 1 failed).

Expected: with the event source mapping Enabled=false, records produced to the MSK topic cause zero invocations of the function; after UpdateEventSourceMapping(Enabled=true), the function is invoked with those same records (MSK envelope: eventSource 'aws:kafka', eventSourceArn = the cluster ARN, records keyed '<topic>-<partition>').
Actual: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records -> 'Error: Check timed out after 60.0s'. Nothing is delivered to the sink at any point, so the check never reaches either assertion; the detail carries no status, error code or response because none was served.

## Steps to Reproduce
Replay the behavioral suite against the emulator and re-run kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records.

Manually: create an MSK Serverless cluster (SASL/IAM, port 9098) and a topic on it; create a Lambda function that records every event it receives; CreateEventSourceMapping(EventSourceArn=<cluster arn>, FunctionName=<fn>, Topics=[<topic>], StartingPosition='TRIM_HORIZON', Enabled=False); produce a batch of records to the topic and confirm the function is NOT invoked; then UpdateEventSourceMapping(UUID=<uuid>, Enabled=True) and wait for the function to be invoked with exactly those records. Observed: no invocation ever occurs, in either phase, within the per-check budget.
