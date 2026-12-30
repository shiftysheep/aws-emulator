Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__translate.create-parallel-data-emits-active-state-change-event
Issue-Key: events__translate.create-parallel-data-emits-active-state-change-event|run#19|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# events__translate: CreateParallelData emits no "Translate Parallel Data State Change" event to EventBridge

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateParallelData

## Description
Cause 1 of 1: a completed parallel-data import publishes no state-change event on the default event bus.
AWS: Translate publishes a Parallel Data State Change notification to the default EventBridge bus for each parallel-data lifecycle operation (https://docs.aws.amazon.com/translate/latest/dg/monitoring-with-eventbridge.html). The event carries source 'aws.translate', detail-type 'Translate Parallel Data State Change', account and region equal to the resource's own account and region, resources = [the resource's own ARN, i.e. arn:aws:translate:<region>:<account>:parallel-data/<name>], and a detail object whose 'operation' is the API that caused it ('CreateParallelData'), 'name' is the resource name from the request and 'status' is the status GetParallelData reports once the import settles ('ACTIVE' for a successful import). Smithy: CreateParallelData.Name (ResourceName) and output Status (ParallelDataStatus); the event envelope is recorded/documented behavior only.
Emulator: CreateParallelData succeeds and the resource settles ACTIVE (GetParallelData reports the right ARN and ImportedRecordCount), but no event with source 'aws.translate' and detail-type 'Translate Parallel Data State Change' ever reaches a default-bus rule that matches on detail.name. The same rule and SQS target do deliver the check's own PutEvents probe, so the rule, its target and the queue are live and the matching path works — only Translate's own emission is missing. The poll ends after its 300 s budget with the resource ACTIVE and zero matching events (1 non-matching event, the probe, was delivered).
Why: a client that drives its workflow from EventBridge (fan-out on import completion, alarms on FAILED imports, a Step Functions wait on the state change) never fires at all, and has no way to distinguish 'still importing' from 'done' other than polling GetParallelData — exactly the polling the event exists to replace.
Fix: the CreateParallelData handler / the parallel-data import state machine, which must publish the state-change event to the default bus when the resource reaches its terminal status (and likewise for the other parallel-data lifecycle operations).
Traces: events__translate.create-parallel-data-emits-active-state-change-event.

## Evidence
events__translate.create-parallel-data-emits-active-state-change-event: AssertionError: no CreateParallelData event for the resource arrived; 1 other(s) did.

The check first proves the delivery path by sending a PutEvents probe (source 'sim2real.probe', detail-type 'Rule Readiness Probe') through the same default-bus rule to the same SQS target and receiving it. It then creates the parallel data, confirms GetParallelData reports Status 'ACTIVE', an Arn matching arn:<partition>:translate:<region>:<account>:parallel-data/<name> and ImportedRecordCount equal to the CSV's pair count, and drains the queue for up to 300 s. No event with source 'aws.translate', detail-type 'Translate Parallel Data State Change', detail.name = <the resource name> and detail.operation = 'CreateParallelData' is ever delivered, so the subsequent assertions on detail.status == 'ACTIVE', resources == [the resource ARN], account and region are never reached.

## Steps to Reproduce
1. Create an SQS queue and a default-bus EventBridge rule whose pattern is {"source": ["aws.translate", "sim2real.probe"], "detail-type": ["Translate Parallel Data State Change", "Rule Readiness Probe"], "detail": {"name": ["<name>"]}}, target the queue, and grant events.amazonaws.com sqs:SendMessage on it.
2. PutEvents a probe with detail {"name": "<name>"} and confirm it reaches the queue (the rule is live).
3. Put a CSV of en,es pairs in S3 and call CreateParallelData(Name='<name>', ParallelDataConfig={S3Uri: <that object>, Format: 'CSV'}, ClientToken=...). Poll GetParallelData until Status is ACTIVE.
4. Drain the queue: no message with source 'aws.translate' and detail-type 'Translate Parallel Data State Change' naming the resource and operation 'CreateParallelData' ever arrives.
