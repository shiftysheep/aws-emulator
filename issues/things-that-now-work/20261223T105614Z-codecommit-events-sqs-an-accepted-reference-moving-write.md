Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event
Issue-Key: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event|_drain#45|Timeout|resp = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: af8c6b838345e63a361e26e74432cc2e04094340

# codecommit__events__sqs: an accepted reference-moving write publishes no 'CodeCommit Repository State Change' event, so the refused-write negative can never be graded

> _Note: this issue was identified against the code base at commit `af8c6b838345e63a361e26e74432cc2e04094340`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFile

## Description
One root cause behind one codecommit__events__sqs failure. Overlap note: open issue 20261022T171422Z-codecommit-events-sqs-codecommit-createbranch-is-a-501-stub-and-no.md already describes this as its Cause 2 and lists the same check id, but the replay report does not mark this failure as owned by it (its recorded replay key no longer matches), so it is re-filed here against the current build rather than left unreported. A fixer closing that issue's Cause 2 closes this one.

Cause 1 of 1: a CodeCommit write that is ACCEPTED and moves a branch reference publishes no 'CodeCommit Repository State Change' event onto the default EventBridge bus, so a consumer wired CodeCommit -> EventBridge rule -> SQS target waits forever on the positive control and the check cannot reach the property it exists to test (that a write REFUSED for a stale parentCommitId emits nothing). Failing check: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event.

AWS: the eventing contract is not in the Smithy model, so this is recorded/documented behavior only (CodeCommit 'Monitoring CodeCommit events in Amazon EventBridge', https://docs.aws.amazon.com/codecommit/latest/userguide/monitoring-events.html). CodeCommit publishes to the account's DEFAULT bus with no opt-in. The Smithy model (com-amazonaws-codecommit-codecommit-20150413) establishes the write itself: PutFile takes repositoryName, branchName, fileContent and filePath (@required; fileContent @length 0-6291456) with an optional parentCommitId, returns commitId/blobId/treeId (all @required) on success, and models ParentCommitIdOutdatedException (client, HTTP 400) when parentCommitId is not the current branch tip. Every ACCEPTED reference-moving write emits exactly one envelope with source 'aws.codecommit', detail-type 'CodeCommit Repository State Change', the repository ARN in resources, and a detail object carrying event ('referenceCreated' when the write creates the branch, 'referenceUpdated' when the branch already existed), referenceType, referenceName holding the BARE branch name, referenceFullName holding the full ref ('refs/heads/<branch>') — two distinct members, not one member spelled two ways — and commitId equal to the commitId PutFile returned. A write refused with ParentCommitIdOutdatedException moves no reference and emits NOTHING, now or later.

Emulator: the queue, the rule on {"source":["aws.codecommit"],"detail-type":["CodeCommit Repository State Change"],"resources":[<repository ARN>]} and the SQS target are all accepted (PutTargets FailedEntryCount 0), and PutFile returns a commitId, but ReceiveMessage on the target queue never returns an envelope naming that commitId. The check stalls on its first delivery poll and the suite reports 'Check timed out after 60.0s', so neither the referenceCreated leg, the referenceUpdated leg, the ParentCommitIdOutdatedException refusal nor the no-leak hold is ever graded.

Why: every event-driven CodeCommit integration — a build triggered by a push, a mirroring consumer, a branch-protection auditor — observes nothing while the write it is waiting on has in fact landed. And because the service emits nothing at all, a consumer cannot tell 'no event because the write was refused' (the safety property) from 'this service never emits events', so the silence carries no information.

Fix: event publication in the codecommit crate's reference-moving write path (the PutFile, DeleteFile, CreateCommit, CreateBranch, UpdateBranch/merge and DeleteBranch handlers), emitted onto the EventBridge default bus only AFTER the write is accepted, with the detail projection distinguishing referenceCreated from referenceUpdated and populating referenceName (bare branch) and referenceFullName (refs/heads/<branch>) as separate members.

Traces: codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event.

## Evidence
Expected (AWS): with an EventBridge rule on {"source":["aws.codecommit"],"detail-type":["CodeCommit Repository State Change"],"resources":[<repository ARN>]} targeting an SQS queue, cc.put_file(repositoryName=R, branchName="main", filePath="seed.txt", fileContent=b"seed\n", commitMessage="seed") makes a message available within seconds whose body carries source == "aws.codecommit", detail-type == "CodeCommit Repository State Change", resources == [<repository ARN>], detail.event == "referenceCreated", detail.referenceName == "main", detail.referenceFullName == "refs/heads/main" and detail.commitId == the returned commitId; a second PutFile with parentCommitId=<that commitId> makes an otherwise identical message available with detail.event == "referenceUpdated". A third PutFile reusing the now-stale first commitId as parentCommitId is refused with HTTP 400 ParentCommitIdOutdatedException and the message 'The parent commit ID is not valid because it is not the current tip of the branch. You must provide the commit ID for the tip of the branch. The most common reason for this error is that your local repository is not synchronized to the latest changes in the AWS CodeCommit repository. Either synchronize your local repo by using the git pull command, or use GetBranch to retrieve the latest commit ID for the branch, and then try again.' (that text is wholly fixed for this error class — it has no variable parts), GetBranch still reports the previous tip, GetFile on the refused path answers FileDoesNotExistException with message 'Could not find path <filePath>' (fixed text 'Could not find path ', variable part the filePath from the request), and NO further message arrives.

Actual (emulator): create_queue, set_queue_attributes, put_rule, put_targets (FailedEntryCount == 0) and put_file all succeed, but no 'CodeCommit Repository State Change' envelope naming the returned commitId is ever received. The check never advances past its first poll and the suite reports:
  Error: Check timed out after 60.0s
for codecommit__events__sqs.a-commit-refused-for-a-stale-parent-moves-no-reference-and-emits-no-state-change-event. Repository name, queue URL, rule name, commit ids, account and region are per-run values from the request and the emulator's state, not part of the requirement; the requirement is the delivery itself and the envelope's fixed field names and detail.event literals.

## Steps to Reproduce
1. Boot the emulator and point botocore at it.
2. cc.create_repository(repositoryName=R) -> repositoryMetadata.Arn = repo_arn.
3. sqs.create_queue(QueueName=Q) -> url; get_queue_attributes(AttributeNames=["QueueArn"]) -> queue_arn; set_queue_attributes with a Policy allowing events.amazonaws.com sqs:SendMessage on queue_arn.
4. events.put_rule(Name=RULE, State="ENABLED", EventPattern=json.dumps({"source": ["aws.codecommit"], "detail-type": ["CodeCommit Repository State Change"], "resources": [repo_arn]})); events.put_targets(Rule=RULE, Targets=[{"Id": "q", "Arn": queue_arn}]) -> FailedEntryCount 0.
5. cc.put_file(repositoryName=R, branchName="main", filePath="seed.txt", fileContent=b"seed\n", commitMessage="seed") -> commitId C1.
6. sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5) in a loop. Observed: no message. Expected: the referenceCreated envelope naming C1 with detail.referenceName == "main" and detail.referenceFullName == "refs/heads/main".
7. cc.put_file(... filePath="one.txt", parentCommitId=C1) -> C2; poll again -> expect a referenceUpdated envelope naming C2; observe none.
8. cc.put_file(... filePath="refused.txt", parentCommitId=C1) -> expect HTTP 400 ParentCommitIdOutdatedException with the message quoted in Evidence, GetBranch still at C2, and no further message on the queue.
9. Re-replay the check id in trace_ids.

## Resolution

Cause 1 is DECLINED: the publication the cause says is missing is made, and every observable
the check asserts is served by this checkout. The difference the replay reports is the WALL
CLOCK the check's own long polls consume against the harness's cap, not a value, status,
message or delivery.

What was measured, by driving the recorded wiring by hand against the binary a client STARTS
(request authentication on, signed calls, the rule pattern on `source`/`detail-type`/the
repository ARN, the queue grant for `events.amazonaws.com` conditioned `ArnLike` on
`arn:*:events:<region>:<account>:rule/*`):

- the branch-creating `PutFile`'s envelope was on the queue 24 ms after the call answered,
  carrying `referenceCreated`, the bare `referenceName` and the full `referenceFullName` as
  distinct members, the repository ARN as the single `resources` entry and the commit id the
  write's own answer reported;
- the fast-forward write's envelope arrived the same way with `referenceUpdated` and the
  previous tip as `oldCommitId`;
- the write naming the parent the branch had moved past answered HTTP 400
  `ParentCommitIdOutdatedException` with the fixed sentence group, `GetBranch` still reported
  the previous tip, and `GetFile` on the path only that commit would have added answered
  `FileDoesNotExistException` with `Could not find path <filePath>`;
- a 15-second quiet hold over the queue handed over nothing;
- a receive already in flight when the write was made was handed the envelope 25 ms later,
  rather than waiting out its `WaitTimeSeconds`;
- a `PutEvents` entry claiming `aws.codecommit` as its own `Source` is refused per entry with
  `NotAuthorizedForSourceException`, as the model's own `PutEventsResultEntry$ErrorCode`
  describes, so no client-published probe can stand in for the service's own publication.

And decisively: with the only change being that a long-polling `ReceiveMessage` returned
early from an EMPTY queue, the replayed check PASSES end to end — every assertion in its
body, including the refusal's wording, the frozen tip, the held quiet window and the
retried write's `referenceUpdated` envelope. So nothing the check reads is wrong; what the
check runs out of is time, and that time is spent inside its own `WaitTimeSeconds=5` waits
on an empty queue. Honouring that wait is the modelled behaviour — "the duration (in
seconds) for which the call waits for a message to arrive in the queue before returning.
If a message is available, the call returns sooner than `WaitTimeSeconds`"
(`ReceiveMessageRequest$WaitTimeSeconds`) — so returning early from an empty queue would be
a fidelity regression rather than a fix: a wait a caller asked for keeps its value. The
`60.0s` cutoff is the replay harness's cap, not an answer this emulator gave.

What this change adds is the one face of the recorded consumer wiring nothing pinned: the
consumer position the check reads from — a receive ALREADY long-polling the rule's target
queue when the write is made, which must be handed that write's envelope by the call it
already has in flight.
`core/router/tests/all/codecommit_reference_write_publishes_a_repository_state_change.rs`
now carries it as a leg of its own.
