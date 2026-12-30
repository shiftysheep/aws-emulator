Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__events__sns.codebuild-build-succeeded-event-fans-out-through-an-sns-topic-to-its-queue-subscriber
Issue-Key: codebuild__events__sns.codebuild-build-succeeded-event-fans-out-through-an-sns-topic-to-its-queue-subscriber|run#2|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# codebuild__events__sns: a SUCCEEDED CodeBuild Build State Change event never reaches the rule's SNS topic or the topic's SQS subscriber

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1: the CodeBuild build-state-change fan-out produces nothing.

AWS: a NO_SOURCE build that completes emits a 'CodeBuild Build State Change' event on the default bus with source 'aws.codebuild', resources [<build id>] and detail fields build-id, project-name, build-status 'SUCCEEDED', current-phase 'COMPLETED' and additional-information.build-complete true; a default-bus rule routes it to an SNS topic whose policy admits events.amazonaws.com, and the topic delivers it to its SQS subscriber as a Notification envelope whose Message is the event (recorded behavior only; references cited in the check: CodeBuild build-notifications sample, EventBridge resource-based policy guide, SNS message-and-JSON-formats guide).
Emulator: nothing reaches the last hop. The check triggers a build and polls for the notification until its 60 s budget is exhausted, so neither the event nor the envelope can be graded.
Why: build notifications are the standard way CI pipelines report completion; against the emulator a correctly wired project/rule/topic/queue chain reports nothing and a client waits forever.
Fix: the CodeBuild build-lifecycle event emission onto the default EventBridge bus (and, if the event is produced, the rule's SNS target delivery) — the first hop that produces no event.
Traces: codebuild__events__sns.codebuild-build-succeeded-event-fans-out-through-an-sns-topic-to-its-queue-subscriber (check timed out after 60.0s, hit is None).

## Evidence
Verdict mismatch, detail: "Check timed out after 60.0s". The check's trigger phase fires the build up to ATTEMPTS times and polls the subscribed queue for a Notification whose inner event names one of the builds it started with build-status SUCCEEDED; the assert "nothing for this run reached the last hop after N trigger(s)" was never reached because the poll loop consumed the budget.

## Steps to Reproduce
1. Create a NO_SOURCE CodeBuild project, a default-bus rule matching {"source":["aws.codebuild"],"detail-type":["CodeBuild Build State Change"]} with an SNS topic target, a topic policy admitting events.amazonaws.com, and an SQS subscription on the topic.
2. codebuild.start_build(projectName=<project>) and wait for the build to succeed.
3. Poll the queue for a Notification whose Message is the build-state-change event with build-status 'SUCCEEDED' and current-phase 'COMPLETED'; the emulator delivers nothing.
