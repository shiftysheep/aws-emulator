Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event
Issue-Key: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event|_drain#45|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: a184ca37b409253fd5dfa836896ffbacde69cb50

# codecommit__events__sqs: a PutFile commit publishes no 'CodeCommit Repository State Change' event, so the stale-parent negative-delivery check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `a184ca37b409253fd5dfa836896ffbacde69cb50`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFile

## Description
Cause 1 of 1: a commit made through PutFile emits no repository-state-change event to EventBridge, so the positive control of the stale-parent negative-delivery scenario can never be satisfied and the check consumes its whole budget.

  AWS: EventBridge event payloads are not part of the CodeCommit Smithy model, so this is AWS-documented plus recorded behavior only (CodeCommit User Guide 'Monitoring CodeCommit events in Amazon EventBridge', API_PutFile). A commit that creates or moves a branch reference publishes one event on the default bus with source 'aws.codecommit', detail-type 'CodeCommit Repository State Change' and resources = [the repository ARN]. Its detail carries, as distinct fields: event = 'referenceCreated' for the commit that creates the branch and 'referenceUpdated' for one that moves an existing tip; referenceName = the BARE branch name ('main'); referenceFullName = the full ref ('refs/heads/main'); referenceType = 'branch'; commitId = the commitId PutFile returned; and the repository name/id. Fixed parts of that payload are the source, detail-type, event literals and the ref spelling rule; the variable parts (repository name/ARN, branch name, commitId) come from the request and the service's state. A PutFile refused for a stale parentCommitId emits nothing at all, and is refused with InvalidParentCommitIdException whose message is AWS's fixed sentence 'The parent commit ID is not valid because it is not the current tip of the branch. You must provide the commit ID for the tip of the branch. ...' (no variable parts).
  Emulator: the check is killed at the suite's 60 s budget ('Check timed out after 60.0s'). Every call before the first wait is a single fast request (CreateRepository, CreateQueue/SetQueueAttributes, PutRule, PutTargets — PutTargets reported FailedEntryCount 0 — then PutFile), and the only unbounded wait reached before that point is the 240 s poll for the branch-creating commit's 'CodeCommit Repository State Change' event on the rule's SQS target. That poll never completes: no state-change event is delivered for the commit. Hypothesis: CodeCommit has no EventBridge publication path for reference changes at all, so neither the positive control nor the referenceCreated/referenceUpdated distinction, nor the negative assertion that a stale-parent refusal emits nothing, can ever be graded.
  Why: a client that drives CI/CD off repository-state-change events (the documented integration — rule on 'CodeCommit Repository State Change' -> queue/pipeline/Lambda) is never triggered by a commit; a pipeline wired this way simply never runs, and the service appears healthy because the commit itself succeeds.
  Fix: the CodeCommit commit path (PutFile and the other reference-moving operations) must publish a 'CodeCommit Repository State Change' event to the default event bus, with the detail members above, when and only when a reference actually moves; its event-publication component is what is missing.
  Traces: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event.

Related but not covering: the open issue 20261022T171422Z-codecommit-events-sqs-codecommit-createbranch-is-a-501-stub-and-no.md bundles a CreateBranch 501 stub with missing repository/pull-request events, and 20261223T105614Z-codecommit-events-sqs-codecommit-publishes-no-codecommit-approval.md covers approval-rule-template events. Neither carries this check's replay key, and neither is scoped to PutFile's referenceCreated/referenceUpdated events.

## Evidence
Check codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event [mismatch]

Expected: after PutFile(repositoryName=<repo>, branchName='main', filePath='seed.txt', fileContent=b'seed\n', commitMessage='seed') returns a commitId, the rule {"source":["aws.codecommit"],"detail-type":["CodeCommit Repository State Change"],"resources":[<repo ARN>]} delivers one message to its SQS target whose detail has event='referenceCreated', referenceName='main', referenceFullName='refs/heads/main' and commitId equal to the returned commitId.

Actual: 'Error: Check timed out after 60.0s' — the check was killed inside its first bounded wait (a 240 s poll, interval 0, for that event), with no message ever received. All preceding single-shot calls succeeded (PutTargets reported FailedEntryCount 0, PutFile returned a commitId), so the budget was consumed by the unsatisfiable event poll.

## Steps to Reproduce
1. CreateRepository(repositoryName=<repo>) and note repositoryMetadata.Arn.
2. CreateQueue + SetQueueAttributes with a policy allowing events.amazonaws.com sqs:SendMessage for arn:*:events:<region>:<account>:rule/*.
3. PutRule(Name=<rule>, EventPattern={"source":["aws.codecommit"],"detail-type":["CodeCommit Repository State Change"],"resources":[<repo ARN>]}, State='ENABLED') and PutTargets with the queue ARN (FailedEntryCount is 0).
4. PutFile(repositoryName=<repo>, branchName='main', filePath='seed.txt', fileContent=b'seed\n', commitMessage='seed') — the commit succeeds and GetBranch shows the new tip.
5. ReceiveMessage on the queue (long poll, repeatedly) — no 'CodeCommit Repository State Change' message ever arrives; the wait runs until the harness kills the check.
