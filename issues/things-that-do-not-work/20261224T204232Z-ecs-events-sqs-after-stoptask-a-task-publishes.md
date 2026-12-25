Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__sqs.a-runtask-that-failed-placement-emits-no-task-state-change-event
Issue-Key: ecs__events__sqs.a-runtask-that-failed-placement-emits-no-task-state-change-event|run#38|AssertionError|assert later, (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# ecs__events__sqs: after StopTask, a task publishes no further 'ECS Task State Change' event — the delivery path goes silent, so the failed-placement negative cannot be attributed

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopTask

## Description
Cause 1 of 1: a task that exists and is explicitly stopped emits no subsequent ECS Task State Change event, so the rule's SQS target receives nothing for the rest of the run.

AWS: recorded behavior only (the ECS Smithy model carries StopTask(cluster, task, reason) -> Task and says nothing about event emission; the event contract is AWS's documented 'ECS Task State Change' detail on source aws.ecs). Against real AWS a task whose lifecycle advances publishes an event per transition: the first event for the placed task arrives (this check measures its latency as the positive control, asserting source aws.ecs, detail-type 'ECS Task State Change' and detail.clusterArn equal to the rule's pinned cluster), and after StopTask the task's further transitions toward STOPPED each publish another event, so a hold of 3x the measured latency (at least 15s) still receives traffic naming that task, and detail.lastStatus eventually reads STOPPED.

Emulator: the positive control event for the placed task does arrive, but after StopTask the queue receives NOTHING during the hold — AssertionError: "the queue received NOTHING during the 26s hold, not even a further state change for the control task <task arn>". The task's post-stop transitions publish no event, so the delivery path cannot be shown to have stayed live and the check's real subject (that a RunTask which placed nothing emits no event) can never be attributed.

Why: an event-driven consumer gets the task's first state change and then silence: it never learns the task stopped, never sees stopCode/stoppedReason in the event detail, and any workflow gated on a STOPPED Task State Change (cleanup, retry, alarm, job completion) stalls forever. Worse, the silence is indistinguishable from a dead rule, so operators cannot tell a withheld event from a broken subscription.

Fix: the ECS task state machine's event emission — every lastStatus transition, including the DEACTIVATING/STOPPING/STOPPED sequence a StopTask forces, must publish an 'ECS Task State Change' event on source aws.ecs with the task's current detail, which the EventBridge rule then delivers to its SQS target.

Traces: ecs__events__sqs.a-runtask-that-failed-placement-emits-no-task-state-change-event (the fixed text of the failing assertion is "the queue received NOTHING during the Ns hold, not even a further state change for the control task <arn>"; the hold length and the task ARN are per-run values, the silence is the defect).

## Evidence
Suite report, ### ecs__events__sqs:
  [mismatch] ecs__events__sqs.a-runtask-that-failed-placement-emits-no-task-state-change-event
  File "check_ecs__events__sqs_a_runtask_that_failed_placement_emits_no_task_state_change_event.py", line 336, in run
    assert later, (...)
  AssertionError: the queue received NOTHING during the 26s hold, not even a further state change for the control task arn:aws:ecs:us-west-2:000000000000:task/sim2real-nd-ecs-<cluster>/<task-id> — the delivery path may have died, in which case the absence of stranger events is not attributable to the failed placement

Expected: during a hold of 3x the measured delivery latency, the queue keeps receiving 'ECS Task State Change' events for the stopped control task (source aws.ecs, detail.clusterArn = the pinned cluster), ending at detail.lastStatus STOPPED.
Actual: zero messages for the whole hold; the only event ever delivered was the first one for the placed task, before StopTask.

## Steps to Reproduce
1. Create an SQS queue with a policy allowing events.amazonaws.com to SendMessage, and an EventBridge rule on detail-type 'ECS Task State Change' pinned to a cluster ARN, targeting that queue.
2. RunTask a FARGATE/awsvpc task on that cluster (count 1) and drain the queue until the first event for the task arrives (this is the positive control and measures latency L).
3. StopTask(cluster, task=<control task arn>, reason="...").
4. Drain the queue for max(3L, 15s).
5. Observed: nothing is received at all. AWS keeps delivering that task's further state changes, ending with detail.lastStatus STOPPED.
