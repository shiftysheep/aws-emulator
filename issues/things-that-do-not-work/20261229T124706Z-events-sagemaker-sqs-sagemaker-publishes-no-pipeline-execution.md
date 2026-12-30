Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__sagemaker__sqs.pipeline-execution-status-events-carry-execution-detail events__sagemaker__sqs.pipeline-execution-status-events-reach-a-rule-queue events__sagemaker__sqs.pipeline-success-event-not-routed-to-failure-status-rule
Issue-Key: events__sagemaker__sqs.pipeline-execution-status-events-carry-execution-detail|run#43|AssertionError|raise AssertionError(f"no Succeeded status event reached the queue in {budget:.0f}s; saw {statuses!r}")
Issue-Key: events__sagemaker__sqs.pipeline-execution-status-events-reach-a-rule-queue|run#28|AssertionError|assert matched is not None, (
Issue-Key: events__sagemaker__sqs.pipeline-success-event-not-routed-to-failure-status-rule|_wait_success_event#40|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.sagemaker#SageMaker com.amazonaws.sqs#AmazonSQS
Issue-Commit: 1781c76032057eb3a60d0d91d8df0dd6352207a2

# events__sagemaker__sqs: SageMaker publishes no pipeline execution/step status-change events to EventBridge, so every rule-queue delivery and negative-routing assertion is unverifiable

> _Note: this issue was identified against the code base at commit `1781c76032057eb3a60d0d91d8df0dd6352207a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPipelineExecution

## Description
Cause 1 of 1: SageMaker emits no pipeline status-change events at all onto the default event bus — neither 'SageMaker Model Building Pipeline Execution Status Change' nor 'SageMaker Model Building Pipeline Execution Step Status Change' — so every EventBridge rule built on them, positive or negative, sees an empty target queue. Failing checks: events__sagemaker__sqs.pipeline-execution-status-events-carry-execution-detail, events__sagemaker__sqs.pipeline-execution-status-events-reach-a-rule-queue, events__sagemaker__sqs.pipeline-success-event-not-routed-to-failure-status-rule.

AWS: event emission is not modelled on any Smithy operation, so this is recorded behavior only (AWS documents it under "Automating Amazon SageMaker with Amazon EventBridge"). The recording shows that a started pipeline execution publishes to the default bus, with source 'aws.sagemaker': (a) 'SageMaker Model Building Pipeline Execution Status Change' events whose detail carries the execution's pipelineArn/pipelineExecutionArn and its currentPipelineExecutionStatus for each transition up to and including 'Succeeded', and (b) 'SageMaker Model Building Pipeline Execution Step Status Change' events for the execution's steps. A rule whose pattern matches the detail-type (optionally narrowed by currentPipelineExecutionStatus) delivers them to its SQS target; a rule narrowed to a FAILURE status must receive none of them, which is only meaningful once the Succeeded event is actually delivered to the sibling rule.

Emulator: zero events are delivered in all three flows — the replay reports "no Succeeded status event reached the queue in 15s; saw []", "no Succeeded execution and step event pair arrived for 3 execution(s); received []", and "the sibling rule queue got no Succeeded event for its execution within 15s; it saw 0 event(s) with statuses []". The rules and SQS targets are created without error, so the gap is the missing publish, not rule matching or target permissions.

Why: a client that reacts to pipeline progress through EventBridge (fan-out to a queue, a Lambda, or a status-scoped rule) is never notified, so downstream automation that AWS drives on every transition is never driven. Worse, status-scoped negative routing cannot be relied on at all: a rule that must NOT see a success event reports clean for the wrong reason, so the emulator cannot distinguish correct filtering from no events whatsoever.

Fix: publish to the default event bus from the pipeline-execution state machine, where execution and step statuses are written — emit source 'aws.sagemaker' events with detail-type 'SageMaker Model Building Pipeline Execution Status Change' (detail: pipelineArn, pipelineExecutionArn, currentPipelineExecutionStatus, previous status where AWS carries it) and 'SageMaker Model Building Pipeline Execution Step Status Change' (detail naming the step and its status) for every transition, and let the existing EventBridge rule matching and target delivery carry them. Status-scoped filtering must then follow from the published detail rather than from there being nothing to filter.

Traces: the three failing checks listed in trace_ids. Related open issues that do NOT cover these (the report marks none of them ALREADY FILED or OWNED): 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md and 20261227T021916Z-sagemaker-a-started-pipeline-execution-is-already-terminal.md concern whether pipeline work runs and how quickly it settles, not the missing event publish.

## Evidence
events__sagemaker__sqs.pipeline-execution-status-events-carry-execution-detail:
  AssertionError: "no Succeeded status event reached the queue in 15s; saw []" — expected at least one event with source 'aws.sagemaker', detail-type 'SageMaker Model Building Pipeline Execution Status Change' and detail.currentPipelineExecutionStatus 'Succeeded' naming this execution; actual: no events of any detail-type.

events__sagemaker__sqs.pipeline-execution-status-events-reach-a-rule-queue:
  AssertionError: "no Succeeded execution and step event pair arrived for 3 execution(s); received []" — expected, per execution, one execution-status event AND one step-status event; actual: nothing delivered across three executions.

events__sagemaker__sqs.pipeline-success-event-not-routed-to-failure-status-rule (check line 260):
  AssertionError: "the sibling rule queue got no Succeeded event for its execution within 15s; it saw 0 event(s) with statuses []" — the positive half of the differential (the success-scoped rule must receive the event) never happened, so the negative half (the failure-scoped rule receives none) is vacuous.

Queue URLs, rule names and execution ARNs are per-run values and are not part of the requirement; the requirement is that the events are published for the execution at all.

## Steps to Reproduce
1. Create two SQS queues and grant events.amazonaws.com SendMessage on them.
2. PutRule on the default bus with {"source": ["aws.sagemaker"], "detail-type": ["SageMaker Model Building Pipeline Execution Status Change"], "detail": {"currentPipelineExecutionStatus": ["Succeeded"]}} targeting queue A, and a sibling rule with the same pattern but ["Failed"] targeting queue B.
3. Create an IAM role SageMaker may assume and CreatePipeline with a trivial definition that has at least one step.
4. StartPipelineExecution and poll DescribePipelineExecution until PipelineExecutionStatus is Succeeded.
5. ReceiveMessage from queue A: AWS delivers the Succeeded execution-status event (and, on an unfiltered rule, a 'SageMaker Model Building Pipeline Execution Step Status Change' event for the step); the emulator delivers nothing.
6. ReceiveMessage from queue B: it must be empty — but confirm that emptiness only after step 5 has delivered, which it never does against the emulator.
