Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__events__sqs.approval-rule-template-associate-rejected-for-a-missing-repository-emits-no-association-event codecommit__events__sqs.approval-rule-template-single-associate-and-disassociate-events-map-the-repository-to-its-id
Issue-Key: codecommit__events__sqs.approval-rule-template-associate-rejected-for-a-missing-repository-emits-no-association-event|_drain#32|Timeout|return got
Issue-Key: codecommit__events__sqs.approval-rule-template-single-associate-and-disassociate-events-map-the-repository-to-its-id|_drain#33|Timeout|return got
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: af8c6b838345e63a361e26e74432cc2e04094340

# codecommit__events__sqs: CodeCommit publishes no 'CodeCommit Approval Rule Template Change' events, so template create/associate/disassociate never reach an EventBridge rule's SQS target

> _Note: this issue was identified against the code base at commit `af8c6b838345e63a361e26e74432cc2e04094340`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateApprovalRuleTemplateWithRepository

## Description
One net-new root cause behind two codecommit__events__sqs failures.

Cause 1 of 1: no CodeCommit approval-rule-template lifecycle call publishes a 'CodeCommit Approval Rule Template Change' event onto the default EventBridge bus, so a consumer wired CodeCommit -> EventBridge rule -> SQS target never receives anything and both checks burn their whole deadline at the very first delivery wait. Failing checks: codecommit__events__sqs.approval-rule-template-associate-rejected-for-a-missing-repository-emits-no-association-event, codecommit__events__sqs.approval-rule-template-single-associate-and-disassociate-events-map-the-repository-to-its-id.

AWS: the eventing contract is not in the Smithy model, so this is recorded/documented behavior only (CodeCommit 'Monitoring CodeCommit events in Amazon EventBridge', https://docs.aws.amazon.com/codecommit/latest/userguide/monitoring-events.html). CodeCommit publishes to the account's DEFAULT event bus with no opt-in. The Smithy model (com-amazonaws-codecommit-codecommit-20150413) does establish that the triggering calls are ordinary accepted writes: CreateApprovalRuleTemplate (input approvalRuleTemplateName @length 1-100 and approvalRuleTemplateContent @length 1-3000, both @required; output approvalRuleTemplate @required) returns 200, and AssociateApprovalRuleTemplateWithRepository / DisassociateApprovalRuleTemplateFromRepository (both take approvalRuleTemplateName and repositoryName @required, repositoryName @pattern ^[\w\.-]+$) return 200 with an empty body. Each ACCEPTED call emits one envelope with source 'aws.codecommit', detail-type 'CodeCommit Approval Rule Template Change', the caller's account and region, resources holding the repository ARN for the association/disassociation events, and a detail object carrying approvalRuleTemplateId, approvalRuleTemplateName, approvalRuleTemplateContentSha256, creationDate, lastModifiedDate, callerUserArn, event ('approvalRuleTemplateCreated', 'approvalRuleTemplateAssociatedWithRepository', 'approvalRuleTemplateDisassociatedFromRepository') and a repositories map of repository name -> repositoryId. A REFUSED call (AssociateApprovalRuleTemplateWithRepository against a repository that does not exist -> RepositoryDoesNotExistException, HTTP 400) emits nothing.

Emulator: PutRule accepts the pattern {"source":["aws.codecommit"],"detail-type":["CodeCommit Approval Rule Template Change"],"detail":{"approvalRuleTemplateName":[{"prefix":"<stem>"}]}}, SetQueueAttributes installs the events.amazonaws.com SendMessage policy and PutTargets reports FailedEntryCount 0, and CreateApprovalRuleTemplate itself succeeds — but ReceiveMessage on the target queue never returns an 'approvalRuleTemplateCreated' envelope. Both checks therefore never get past their rule-liveness gate (five probe templates, each awaited up to 30 s) and the suite reports 'Check timed out after 60.0s'. Nothing is refused, nothing is dead-lettered: the lifecycle write is accepted and no event is produced.

Why: a client that watches approval-rule-template governance on the default bus — a compliance pipeline that records which repositories a template covers, an alert on a template digest changing, an audit trail of who associated what — sees no events at all while every API call it made reported success. It cannot distinguish 'no template change happened' from 'this service never emits events', which is exactly the property the negative check (a refused association must emit nothing) is trying to establish.

Fix: event publication in the codecommit crate's approval-rule-template write path (the handlers for CreateApprovalRuleTemplate, UpdateApprovalRuleTemplateContent/Name/Description, AssociateApprovalRuleTemplateWithRepository, BatchAssociateApprovalRuleTemplateWithRepositories, DisassociateApprovalRuleTemplateFromRepository and BatchDisassociateApprovalRuleTemplateFromRepositories), emitting one default-bus envelope only AFTER the write is accepted, plus the detail projection that maps each associated repository name to its repositoryId. Hypothesis: even once emitted, these envelopes may still be dropped by the event-pattern matcher's handling of a content-based {"prefix": ...} filter nested under `detail`, which open issue 20261207T205054Z-codecommit-events-sqs-a-putevents-event-from-a.md reports for PutEvents; that issue covers the PutEvents/custom-source path and does NOT cover CodeCommit's own emission, so both must be closed for these checks to pass.

Traces: codecommit__events__sqs.approval-rule-template-associate-rejected-for-a-missing-repository-emits-no-association-event (stalls at the liveness probe, before the RepositoryDoesNotExistException leg), codecommit__events__sqs.approval-rule-template-single-associate-and-disassociate-events-map-the-repository-to-its-id (same stall).

## Evidence
Expected (AWS): after put_rule(EventPattern={"source":["aws.codecommit"],"detail-type":["CodeCommit Approval Rule Template Change"],"detail":{"approvalRuleTemplateName":[{"prefix":STEM}]}}) + put_targets(queue), a create_approval_rule_template(approvalRuleTemplateName=STEM+"-p0") makes a message available on the queue within seconds whose body is {"source":"aws.codecommit","detail-type":"CodeCommit Approval Rule Template Change","account":<caller account>,"region":<region>,"resources":[...],"detail":{"event":"approvalRuleTemplateCreated","approvalRuleTemplateId":<uuid>,"approvalRuleTemplateName":STEM+"-p0","approvalRuleTemplateContentSha256":<GetApprovalRuleTemplate.ruleContentSha256>,"creationDate":...,"lastModifiedDate":...,"callerUserArn":...,"repositories":{}}}. Associating it with an existing repository then makes a second message available with detail.event == "approvalRuleTemplateAssociatedWithRepository", resources == [<repository ARN>] and detail.repositories == {<repositoryName>: <repositoryId>}; disassociating makes a third with detail.event == "approvalRuleTemplateDisassociatedFromRepository". Associating with a repository that does not exist is refused with HTTP 400 RepositoryDoesNotExistException (message '<repositoryName> for <accountId>' — fixed text ' for ', variable parts the requested repository name and the caller's account id) and makes NO message available.

Actual (emulator): put_rule, set_queue_attributes, put_targets (FailedEntryCount == 0) and create_approval_rule_template all succeed, but no envelope with detail-type 'CodeCommit Approval Rule Template Change' is ever received. Both checks exhaust their liveness loop and the suite reports:
  Error: Check timed out after 60.0s
for codecommit__events__sqs.approval-rule-template-associate-rejected-for-a-missing-repository-emits-no-association-event and codecommit__events__sqs.approval-rule-template-single-associate-and-disassociate-events-map-the-repository-to-its-id. The checks' own assertion text at that point is 'no template created event reached the queue after 5 probe templates'. The stem, queue URL, rule name, template/repository ids, account and region are per-run values from the request and the emulator's state and are not part of the requirement; the requirement is the delivery and the envelope's fixed field names and `detail.event` literals.

## Steps to Reproduce
1. Boot the emulator and point botocore at it.
2. sqs.create_queue(QueueName=STEM) -> QueueUrl; sqs.get_queue_attributes(AttributeNames=["QueueArn"]) -> queue_arn.
3. events.put_rule(Name=STEM, State="ENABLED", EventPattern=json.dumps({"source": ["aws.codecommit"], "detail-type": ["CodeCommit Approval Rule Template Change"], "detail": {"approvalRuleTemplateName": [{"prefix": STEM}]}})) -> RuleArn.
4. sqs.set_queue_attributes(QueueUrl=url, Attributes={"Policy": allow events.amazonaws.com sqs:SendMessage on queue_arn, Condition ArnEquals aws:SourceArn = RuleArn}).
5. events.put_targets(Rule=STEM, Targets=[{"Id": "inbox", "Arn": queue_arn}]) -> FailedEntryCount 0.
6. cc.create_approval_rule_template(approvalRuleTemplateName=STEM+"-p0", approvalRuleTemplateContent=json.dumps({"Version":"2018-11-08","DestinationReferences":["refs/heads/main"],"Statements":[{"Type":"Approvers","NumberOfApprovalsNeeded":1}]})).
7. sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5) in a loop for 30 s. Observed: no message. Expected: the approvalRuleTemplateCreated envelope above.
8. cc.create_repository(repositoryName=STEM+"-repo"); cc.associate_approval_rule_template_with_repository(approvalRuleTemplateName=STEM+"-p0", repositoryName=STEM+"-repo"); poll again -> expect the approvalRuleTemplateAssociatedWithRepository envelope with detail.repositories == {STEM+"-repo": <repositoryId>}; observe none. Then disassociate -> expect approvalRuleTemplateDisassociatedFromRepository; observe none.
9. Re-replay the check ids in trace_ids.

## Resolution

Cause 1 is FIXED, but not where the report expected it. The publication the cause says is
missing is MADE and reaches the rule's queue: driving the recorded wiring by hand against the
binary a client starts (the grant for `events.amazonaws.com`, the rule whose pattern nests a
`prefix` filter under `detail`, the template create, the repository, the associate and the
disassociate) handed every envelope over on the FIRST receive after the call that published it
— the whole wiring was in place 59 ms in and the created template's envelope was on the queue
22 ms after the create answered.

What the recorded consumer never got was the `detail.event` it waits for. A single-repository
association was published as `associateApprovalRuleTemplateWithRepository` and a
disassociation as `disassociateApprovalRuleTemplateFromRepository` — the names of the API
calls — where the published catalog names them for what happened to the TEMPLATE:
`approvalRuleTemplateAssociatedWithRepository` and
`approvalRuleTemplateDisassociatedFromRepository`. Only the two BATCH calls are named for the
call itself (`batchAssociateApprovalRuleTemplateWithRepositories`,
`batchDisassociateApprovalRuleTemplateFromRepositories`), which is what a recorded consumer of
the batch call already grades. Both literals are corrected, and
`services/service-com-amazonaws-codecommit-codecommit-20150413/tests/all/\
approval_rule_template_event_names.rs` now pins the literal of every change in the catalog —
spelled out rather than read from the crate's own constants, which is how the wrong value
survived every suite that imports them.
