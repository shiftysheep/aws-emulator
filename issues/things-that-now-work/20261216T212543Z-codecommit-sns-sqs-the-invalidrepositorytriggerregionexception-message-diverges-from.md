Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__sns__sqs.trigger-naming-a-topic-in-another-region-rejected-and-the-stored-trigger-keeps-firing codecommit__sns__sqs.trigger-event-types-route-branch-create-push-and-delete-notifications
Issue-Key: codecommit__sns__sqs.trigger-naming-a-topic-in-another-region-rejected-and-the-stored-trigger-keeps-firing|run#30|AssertionError|assert (code, message) == ("InvalidRepositoryTriggerRegionException", _REGION_MESSAGE), (
Issue-Key: codecommit__sns__sqs.trigger-event-types-route-branch-create-push-and-delete-notifications|_pull#46|Timeout|got = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10,
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: d34b5b5da31b5b49e51c4b081363ade26a1a1fe2

# codecommit__sns__sqs: the InvalidRepositoryTriggerRegionException message diverges from AWS's, and the trigger-event-type routing scenario reaches no verdict (2 causes)

> _Note: this issue was identified against the code base at commit `d34b5b5da31b5b49e51c4b081363ade26a1a1fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRepositoryTriggers

## Description
TWO net-new root causes. A fixer must close BOTH before submitting.

=== Cause 1 of 2: PutRepositoryTriggers refuses a cross-Region destination with the wrong message ===
AWS: Smithy PutRepositoryTriggers models InvalidRepositoryTriggerRegionException (client, httpError 400). Recorded behavior: a trigger whose destinationArn names an SNS topic in a Region other than the repository's is refused with the message 'Repository trigger destination arn must be for the same region as your repository' (entirely fixed text), and the previously stored trigger set is unchanged and keeps publishing.
Emulator: the correct code with 'The Amazon Web Services Region for the trigger target does not match the Amazon Web Services Region for the repository. Triggers must be created in the same Amazon Web Services Region as the target for the trigger.' — a different sentence.
Why: a client asserting on, logging or translating CodeCommit's refusal text sees a message AWS does not produce for this error class; the refusal itself is correct, only its wording diverges.
Fix: the destination-Region check in the PutRepositoryTriggers handler's validation — use AWS's sentence for InvalidRepositoryTriggerRegionException.
Traces: codecommit__sns__sqs.trigger-naming-a-topic-in-another-region-rejected-and-the-stored-trigger-keeps-firing.

=== Cause 2 of 2: the per-event-type trigger routing scenario never reaches a verdict ===
AWS: Smithy RepositoryTriggerEventEnum = all | updateReference | createReference | deleteReference. Recorded behavior: each trigger fires only on its own event type — createReference on a new branch, updateReference on a commit, deleteReference on a branch deletion — while a trigger with 'all' fires on every one, and each delivered record carries the repository ARN, the trigger configuration id and the trigger's customData; the notifications reach the subscribed SQS queue through SNS within the check's arrival budget.
Emulator: the check exceeded its 60-second budget with no verdict — recorded behavior only, since the replay reports a timeout rather than a response. It is the emulator's: the check drives CodeCommit PutRepositoryTriggers plus SNS/SQS setup and then waits for records on the queue, so nothing was delivered in time.
Why: CodeCommit→SNS→SQS trigger notifications cannot be observed at all, so a consumer that routes on event type (the documented reason the event types exist) cannot be developed or tested against the emulator.
Fix: the reference-change notification path of the codecommit service and its SNS publish — publish one record per matching trigger, filtered by event type, carrying the repository ARN, configuration id and customData. Diagnose by driving the scenario by hand against a booted emulator and checking whether PutRepositoryTriggers stores the set, whether SNS receives a publish, and whether the SQS subscription delivers.
Traces: codecommit__sns__sqs.trigger-event-types-route-branch-create-push-and-delete-notifications.

## Evidence
Behavioral suite replay against the emulator built from this checkout (232/307 passed; codecommit__sns__sqs 8/10, 2 failed; bootstrap_signal false).

- Cause 1: codecommit__sns__sqs.trigger-naming-a-topic-in-another-region-rejected-and-the-stored-trigger-keeps-firing (mismatch): AssertionError "expected InvalidRepositoryTriggerRegionException with 'Repository trigger destination arn must be for the same region as your repository', got 'InvalidRepositoryTriggerRegionException' 'The Amazon Web Services Region for the trigger target does not match the Amazon Web Services Region for the repository. Triggers must be created in the same Amazon Web Services Region as the target for the trigger.'".
- Cause 2: codecommit__sns__sqs.trigger-event-types-route-branch-create-push-and-delete-notifications (mismatch): 'Check timed out after 60.0s'. The check creates a topic and an SQS subscription, puts createReference/updateReference/deleteReference/all triggers and waits for the records naming each commit.

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json — PutRepositoryTriggers models InvalidRepositoryTriggerRegionException (client, httpError 400 [defaulted]); RepositoryTriggerEventEnum [all, updateReference, createReference, deleteReference].

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point botocore at it.
2. Cause 1: create a repository and an SNS topic in ANOTHER Region, then put_repository_triggers with destinationArn=<that topic arn> — expect ('InvalidRepositoryTriggerRegionException', 'Repository trigger destination arn must be for the same region as your repository') and the previously stored trigger set unchanged; observe the long alternative sentence.
2b. Cause 2: create a topic, subscribe an SQS queue to it, put four triggers (createReference, updateReference, deleteReference and all) with customData, then create a branch, commit to it and delete it; expect one record per matching trigger on the queue carrying the repository ARN, configurationId and customData. Observe no records within the budget.
3. Re-replay the two check ids in trace_ids; both must pass.
