Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__events.codebuild-build-succeeded-event-reaches-the-rule-queue-with-the-build-id-and-project
Issue-Key: codebuild__events.codebuild-build-succeeded-event-reaches-the-rule-queue-with-the-build-id-and-project|phase#2|AssertionError|raise AssertionError(f"{tag} {exc}") from exc
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: fd41ee292427ad83f1fcfac7310f658a72dcc039

# codebuild__events: the delivered CodeBuild Build State Change event omits additional-information.build-complete for a completed build

> _Note: this issue was identified against the code base at commit `fd41ee292427ad83f1fcfac7310f658a72dcc039`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1: the 'CodeBuild Build State Change' event that reaches an EventBridge rule's SQS target carries an additional-information object without build-complete.
AWS: recorded behavior only (documented at codebuild/sample-build-notifications). A terminal build publishes a default-bus event with source 'aws.codebuild', detail-type 'CodeBuild Build State Change', resources [<build ARN>] and detail {build-id, project-name, build-status: SUCCEEDED, current-phase: COMPLETED, additional-information: {build-complete: true, environment: {image: <the project's image>, ...}, ...}}. build-complete is the boolean true for a build that has finished.
Emulator: the event is delivered and its envelope, resources, project-name, build-status and current-phase all match — only additional-information.build-complete is absent, so the check reads it as None in the far_end phase. (This is a different defect from the open issue 20261022T172625Z-codebuild-events-codebuild-eventbridge-builds-fault-at-provisioning-so-no.md, which describes no event being published at all because builds FAULT at PROVISIONING; here the SUCCEEDED event does arrive.)
Why: a consumer that keys off additional-information.build-complete to decide whether a state-change event represents a finished build (rather than an intermediate phase transition) never sees a completed build, so downstream notification/promotion logic never fires.
Fix: the CodeBuild event publisher's detail serializer must populate additional-information.build-complete from the build's buildComplete flag (alongside the environment block it already emits).
Traces: codebuild__events.codebuild-build-succeeded-event-reaches-the-rule-queue-with-the-build-id-and-project

## Evidence
codebuild__events.codebuild-build-succeeded-event-reaches-the-rule-queue-with-the-build-id-and-project — AssertionError: [phase 3/3 far_end] build-complete was None. The check reached its last phase, meaning the rule, the queue policy, the delivery and the envelope/detail assertions (source aws.codebuild, detail-type 'CodeBuild Build State Change', version '0', account, region, resources == [<build ARN>], project-name, build-status SUCCEEDED, current-phase COMPLETED) all passed; the assertion that failed is `info.get('build-complete') is True` on detail.additional-information.

## Steps to Reproduce
1) CreateQueue and attach a policy allowing events.amazonaws.com sqs:SendMessage from the rule ARN; PutRule on the default bus with pattern {source: [aws.codebuild], detail-type: ['CodeBuild Build State Change'], detail: {project-name: [<project>]}} and PutTargets with the queue.
2) CreateProject (NO_SOURCE, NO_ARTIFACTS, logs disabled) and StartBuild.
3) ReceiveMessage from the queue and parse the body: detail.additional-information has no build-complete member (expected true), while every other asserted field matches.
