Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__lambda.trigger-combining-all-with-another-event-rejected-while-all-alone-delivers codecommit__lambda.trigger-event-outside-the-documented-types-rejected-while-delete-reference-filters
Issue-Key: codecommit__lambda.trigger-combining-all-with-another-event-rejected-while-all-alone-delivers|_poll_tags#22|AssertionError|raise AssertionError(f"{what} never reached the function; its tags were {seen!r}")
Issue-Key: codecommit__lambda.trigger-event-outside-the-documented-types-rejected-while-delete-reference-filters|run#11|AssertionError|assert got == ("InvalidRepositoryTriggerEventsException",
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: d34b5b5da31b5b49e51c4b081363ade26a1a1fe2

# codecommit__lambda: a branch creation is delivered to a Lambda trigger as an update rather than a creation, and the off-enum trigger-event refusal carries the wrong message (2 causes)

> _Note: this issue was identified against the code base at commit `d34b5b5da31b5b49e51c4b081363ade26a1a1fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRepositoryTriggers

## Description
TWO net-new root causes. A fixer must close BOTH before submitting.

=== Cause 1 of 2: a reference CREATION delivered by an 'all' trigger is reported as an update, not a creation ===
AWS: Smithy RepositoryTriggerEventEnum = all | updateReference | createReference | deleteReference. Recorded behavior: a trigger whose events are ['all'] fires on every reference change and each delivered record distinguishes the kind — for a new branch the record's codecommit.references entry carries created: true (and no updated semantics), for a commit on an existing branch it is an update, and for a branch deletion deleted: true with the deleted ref's former tip as commit.
Emulator: the commit on main and the branch DELETION were delivered, but CreateBranch was delivered as an UPDATE of the new ref: the recorder function's tags held 'everything:updated:topic' = <tip commit> and never 'everything:created:topic'. So the created flag is not set for a reference that did not exist before.
Why: every consumer that branches on created/updated/deleted — the documented shape of a CodeCommit trigger record, and the reason the createReference event type exists — mis-routes a new branch as a push to an existing one, so branch-creation automation (policy checks, environment provisioning) never fires while push automation fires spuriously.
Fix: the trigger record assembly in the codecommit service's reference-change notification path — set created when the old ref id is absent (and deleted when the new one is), instead of reporting every non-delete change as an update.
Traces: codecommit__lambda.trigger-combining-all-with-another-event-rejected-while-all-alone-delivers (its refusal half — 'all' beside deleteReference refused with InvalidRepositoryTriggerEventsException 'Repository trigger events cannot contain 'all' and additional event types simultaneously', the stored set unchanged — passed, as did the commit and deletion deliveries).

=== Cause 2 of 2: PutRepositoryTriggers refuses an event outside the enum with the wrong message ===
AWS: Smithy PutRepositoryTriggers models InvalidRepositoryTriggerEventsException (client, httpError 400) and RepositoryTriggerEventEnum enumerates all, updateReference, createReference, deleteReference. Recorded behavior: a trigger whose events name something outside that set is refused with the message '<event> is not an allowed repository trigger event type' — fixed text ' is not an allowed repository trigger event type' preceded by the offending event value exactly as supplied in the request — and no trigger is stored.
Emulator: the correct code with the generic 'One or more events specified for the trigger is not valid. Check to make sure that all events specified match the requirements for allowed events.', which never names the offending value.
Why: with several triggers and several events per trigger, AWS's message is the only thing identifying WHICH value was rejected; a client (or a user) cannot locate the bad entry from the emulator's message, and message-matching tests diverge.
Fix: the events validation in the PutRepositoryTriggers handler — format AWS's sentence with the rejected event value.
Traces: codecommit__lambda.trigger-event-outside-the-documented-types-rejected-while-delete-reference-filters.

## Evidence
Behavioral suite replay against the emulator built from this checkout (232/307 passed; codecommit__lambda 4/6, 2 failed; bootstrap_signal false).

- Cause 1: codecommit__lambda.trigger-combining-all-with-another-event-rejected-while-all-alone-delivers (mismatch): AssertionError 'the creation of branch topic never reached the function; its tags were {..., "everything:repo": "<repo>", "everything:updated:main": "<commit>", "everything:updated:topic": "<commit>", ...}' — the check polls for 'everything:created:topic' == <tip>; the recorder instead holds 'everything:updated:topic' for the same commit, i.e. the CreateBranch record was delivered without created set. The earlier assertions (mixed-'all' refusal and its message, the unchanged stored trigger set, 'all' alone stored, and the commit delivery on main) passed.
- Cause 2: codecommit__lambda.trigger-event-outside-the-documented-types-rejected-while-delete-reference-filters (mismatch): events=['deleteBranch'] got ('InvalidRepositoryTriggerEventsException', 'One or more events specified for the trigger is not valid. Check to make sure that all events specified match the requirements for allowed events.'); expected ('InvalidRepositoryTriggerEventsException', 'deleteBranch is not an allowed repository trigger event type').

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json — RepositoryTriggerEventEnum [all, updateReference, createReference, deleteReference]; PutRepositoryTriggers models InvalidRepositoryTriggerEventsException (client, httpError 400 [defaulted]).

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point botocore at it.
2. Cause 1: create a Lambda function that records what it receives, allow codecommit.amazonaws.com to invoke it for the repository, put_repository_triggers with one trigger events=['all'] destinationArn=<function arn>, then (a) put_file on main, (b) create_branch('topic', commitId=<tip>), (c) delete_branch('topic'). Inspect the delivered records: expect the branch creation to arrive with created true for refs/heads/topic; observe it arrive as an update of that ref.
3. Cause 2: put_repository_triggers with events=['deleteBranch'] — expect ('InvalidRepositoryTriggerEventsException', 'deleteBranch is not an allowed repository trigger event type') and no stored trigger; observe the generic message.
4. Re-replay the two check ids in trace_ids; both must pass.
