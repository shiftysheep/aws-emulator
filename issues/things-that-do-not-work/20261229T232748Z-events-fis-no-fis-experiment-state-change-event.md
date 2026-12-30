Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__fis.fis-experiment-completed-event-reaches-the-rule-queue-with-the-experiment-and-its-states
Issue-Key: events__fis.fis-experiment-completed-event-reaches-the-rule-queue-with-the-experiment-and-its-states|phase#2|AssertionError|raise AssertionError(f"{tag} {exc}") from exc
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.fis#FaultInjectionSimulator
Issue-Commit: 4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82

# events__fis: no 'FIS Experiment State Change' event is published to the EventBridge default bus

> _Note: this issue was identified against the code base at commit `4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExperiment

## Description
Cause 1 of 1: Fault Injection Simulator publishes no experiment state-change event.
AWS: recorded behavior only — an FIS experiment that runs to completion publishes events on the EventBridge default bus from source `aws.fis` with detail-type `FIS Experiment State Change`, whose detail names the experiment id, its template and the old and new experiment states, so a default-bus rule filtered on that detail-type delivers them to its target.
Emulator: the experiment is started and completes, but the rule's queue holds nothing — the check's trigger phase ran the experiment twice and the queue held 0 messages with no detail at all.
Why: a client that watches experiment progress through EventBridge (alarms, automatic rollback, chaos-run bookkeeping) never fires, and no FIS event can be routed or filtered.
Fix: the fis StartExperiment/StopExperiment handlers and the experiment state machine — publish the experiment state-change event to the EventBridge default bus on each transition.
Traces: events__fis.fis-experiment-completed-event-reaches-the-rule-queue-with-the-experiment-and-its-states

## Evidence
Expected: a `FIS Experiment State Change` event from source `aws.fis` at the rule's queue, naming the experiment and its old/new states.
Actual: `AssertionError: [phase 2/3 trigger] no 'FIS Experiment State Change' event for this run reached the queue after 2 trigger(s); it held 0 message(s) of [], the last with detail []`.

## Steps to Reproduce
1. Create an SQS queue with a policy allowing events.amazonaws.com and a default-bus EventBridge rule with pattern {"source":["aws.fis"],"detail-type":["FIS Experiment State Change"]} targeting it.
2. Create an FIS experiment template and call StartExperiment; wait for the experiment to reach a terminal state.
3. Poll the queue — expect the experiment state-change events; observe the queue stays empty.
