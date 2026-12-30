Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__sagemaker.sagemaker-pipeline-execution-succeeded-event-reaches-the-rule-queue-with-the-execution-and-its-statuses
Issue-Key: events__sagemaker.sagemaker-pipeline-execution-succeeded-event-reaches-the-rule-queue-with-the-execution-and-its-statuses|phase#2|AssertionError|raise AssertionError(f"{tag} {exc}") from exc
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.sagemaker#SageMaker
Issue-Commit: 1781c76032057eb3a60d0d91d8df0dd6352207a2

# events__sagemaker: a SageMaker pipeline execution publishes no 'SageMaker Model Building Pipeline Execution Status Change' event, so no EventBridge rule target ever receives it

> _Note: this issue was identified against the code base at commit `1781c76032057eb3a60d0d91d8df0dd6352207a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPipelineExecution

## Description
Cause 1 of 1: SageMaker never emits pipeline-execution status-change events onto the default event bus, so an EventBridge rule matching source 'aws.sagemaker' / detail-type 'SageMaker Model Building Pipeline Execution Status Change' never fires and its target queue stays empty for the whole life of an execution. Failing check: events__sagemaker.sagemaker-pipeline-execution-succeeded-event-reaches-the-rule-queue-with-the-execution-and-its-statuses.

AWS: there is no Smithy member for this — event emission is not modelled on any operation, so this is recorded behavior only (AWS documents it under "Automating Amazon SageMaker with Amazon EventBridge"). The recording shows that after StartPipelineExecution, SageMaker publishes events to the default bus with source 'aws.sagemaker' and detail-type 'SageMaker Model Building Pipeline Execution Status Change', whose detail carries the execution's identity (pipelineArn / pipelineExecutionArn) and its currentPipelineExecutionStatus, including the terminal 'Succeeded' transition; a rule on that pattern with an SQS target delivers them, and the queue holds at least that Succeeded event for the execution.

Emulator: the queue holds ZERO messages after three triggered executions — the replay reports "no 'SageMaker Model Building Pipeline Execution Status Change' event for this run reached the queue after 3 trigger(s); it held 0 message(s) of [], the last with detail []". The rule and its SQS target were created successfully, so the gap is the missing publish, not the routing.

Why: EventBridge is the only push notification path for pipeline progress. A client that waits on a rule target instead of polling DescribePipelineExecution never wakes up: downstream automation (a Lambda, a queue consumer, a Step Functions wait) that AWS would drive on every status change is simply never driven, and a negative test ("this event must NOT reach that rule") passes vacuously because nothing is ever published.

Fix: the pipeline-execution state machine must publish to the default event bus on every status transition it records — the publish belongs where the execution's status is written (StartPipelineExecution and the transitions that follow it), emitting source 'aws.sagemaker', detail-type 'SageMaker Model Building Pipeline Execution Status Change', the account/region/time envelope, a resources entry for the execution ARN, and a detail carrying pipelineArn, pipelineExecutionArn and currentPipelineExecutionStatus for each status the execution passes through, so that normal EventBridge rule matching and target delivery carry it the rest of the way.

Traces: the failing check listed in trace_ids. Related open issues that do NOT cover this one (the report marks this check neither ALREADY FILED nor OWNED): 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md and 20261227T021916Z-sagemaker-a-started-pipeline-execution-is-already-terminal.md concern whether pipeline work runs and how fast it settles, not the absence of the event publish.

## Evidence
Check events__sagemaker.sagemaker-pipeline-execution-succeeded-event-reaches-the-rule-queue-with-the-execution-and-its-statuses, phase 2/3 'trigger' (check line 199):
  AssertionError: "[phase 2/3 trigger] no 'SageMaker Model Building Pipeline Execution Status Change' event for this run reached the queue after 3 trigger(s); it held 0 message(s) of [], the last with detail []".
  Expected: at least one event on the rule's SQS target whose detail names this run's pipelineExecutionArn and reports currentPipelineExecutionStatus 'Succeeded'.
  Actual: 0 messages, no detail-types seen at all. The bucket/queue/rule names and the execution ARN are per-run values and are not part of the requirement; the requirement is that any event at all with that source and detail-type is published for the execution.

## Steps to Reproduce
1. Create an SQS queue and give events.amazonaws.com permission to send to it.
2. PutRule on the default event bus with the event pattern {"source": ["aws.sagemaker"], "detail-type": ["SageMaker Model Building Pipeline Execution Status Change"]} and PutTargets pointing at that queue.
3. Create an IAM role SageMaker may assume and CreatePipeline with a trivial (branchless) definition.
4. Call StartPipelineExecution and poll DescribePipelineExecution until it reports a terminal PipelineExecutionStatus of Succeeded.
5. ReceiveMessage from the queue: AWS delivers at least one event with source 'aws.sagemaker', detail-type 'SageMaker Model Building Pipeline Execution Status Change' and a detail naming the pipelineExecutionArn with currentPipelineExecutionStatus 'Succeeded'. The emulator's queue stays empty, even after repeating step 4 three times.
