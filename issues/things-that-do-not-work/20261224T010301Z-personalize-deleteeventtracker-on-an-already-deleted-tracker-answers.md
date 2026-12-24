Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.second-event-tracker-rejected-until-delete-frees-dataset-group
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.second-event-tracker-rejected-until-delete-frees-dataset-group|run#45|AssertionError|assert _masked(redelete, first_arn) == (
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: fa1fd928fc9aa1a57e2f6141f7a3e74d54783d4f

# Personalize DeleteEventTracker on an already-deleted tracker answers the Arn-generic not-found sentence instead of "The given event tracker does not exist: <arn>"

> _Note: this issue was identified against the code base at commit `fa1fd928fc9aa1a57e2f6141f7a3e74d54783d4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteEventTracker

## Description
Cause 1 of 1: DeleteEventTracker's ResourceNotFoundException message is wrong. Failing check ids: personalize.second-event-tracker-rejected-until-delete-frees-dataset-group.

AWS: Smithy: DeleteEventTracker.eventTrackerArn (Arn, @required, @length 0..256, pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$); modeled errors InvalidInputException (400), ResourceInUseException (409), ResourceNotFoundException (404, "Could not find the specified resource."). The model does not fix the message text, so the wording is recorded behavior only: the recording shows that Amazon Personalize words the not-found refusal DIFFERENTLY per operation for an event tracker. DescribeEventTracker on a deleted tracker answers ResourceNotFoundException with the Arn-generic sentence "Resource Arn <arn> does not exist." (and the emulator already matches that), while DeleteEventTracker on the SAME already-deleted tracker answers ResourceNotFoundException with the kind-specific sentence "The given event tracker does not exist: <arn>". In that sentence the fixed text is "The given event tracker does not exist: " and the only variable part is the eventTrackerArn taken verbatim from the request (the check masks the run's ARN to {arn} before comparing, so only the template is graded; the ARN, account id and region in any one recording are per-run values, not requirements). Both refusals are HTTP 404 with code ResourceNotFoundException.

Emulator: the second DeleteEventTracker for the same ARN returns code ResourceNotFoundException with message "Resource Arn <arn> does not exist." — the Arn-generic sentence — instead of "The given event tracker does not exist: <arn>". Replay output: deleting the tracker a second time gave ('ResourceNotFoundException', 'Resource Arn arn:aws:personalize:<region>:<account>:event-tracker/<id> does not exist.'). The code and status are right; only the message text diverges.

Why: a client that keys off the refusal text — a teardown or retry loop that distinguishes "this tracker is already gone" from a generic ARN-resolution failure, or a test/assertion comparing the message AWS returns — sees a sentence AWS never emits for this operation. It cannot tell the emulator's delete-not-found apart from the generic ARN-not-found refusal other operations emit, so idempotent delete handling and error-message assertions written against AWS break.

Fix: the not-found wording selected on the DeleteEventTracker path. The per-kind message helper maps the EventTracker kind onto the Arn-generic sentence for EVERY operation, so the kind alone cannot express that delete and describe word it differently; the selection has to become per-operation (or the delete handler has to build its own sentence) for the event tracker. Only the message string changes — the 404 status and the ResourceNotFoundException code are already correct, and DescribeEventTracker's Arn-generic wording must stay as it is.

Traces: personalize.second-event-tracker-rejected-until-delete-frees-dataset-group (assertion at the re-delete step, after the first delete has already been observed as gone by DescribeEventTracker and ListEventTrackers).

## Evidence
Check: personalize.second-event-tracker-rejected-until-delete-frees-dataset-group [mismatch]

Sequence: create dataset group -> schema -> Interactions dataset -> CreateEventTracker (ACTIVE) -> second CreateEventTracker refused ResourceAlreadyExistsException -> DeleteEventTracker (200) -> DescribeEventTracker reads ResourceNotFoundException "Resource Arn {arn} does not exist." (PASSES) -> ListEventTrackers no longer lists it (PASSES) -> DeleteEventTracker again.

Expected (AWS, ARN masked as {arn}):
  ('ResourceNotFoundException', 'The given event tracker does not exist: {arn}')

Actual (emulator):
  ('ResourceNotFoundException', 'Resource Arn arn:aws:personalize:us-west-2:000000000000:event-tracker/3aff40c68f8e4ab08aee61b2c951e271 does not exist.')
  i.e. masked: ('ResourceNotFoundException', 'Resource Arn {arn} does not exist.')

Assertion raised: AssertionError: deleting the tracker a second time gave ('ResourceNotFoundException', 'Resource Arn arn:aws:personalize:us-west-2:000000000000:event-tracker/3aff40c68f8e4ab08aee61b2c951e271 does not exist.')

Message anatomy: fixed text "The given event tracker does not exist: "; variable part = the eventTrackerArn from the request. The region/account/tracker-id in the quoted ARN above are per-run values of this environment and are not part of the requirement.

Note: this is NOT covered by the open issue 20261210T010103Z-personalize-createeventtracker-arn-uses-the-tracker-name-and.md (the event-tracker ARN shape now passes this check) nor by the fixed issue 20261210T064126Z-personalize-mints-response-values-with-the-wrong-shape.md; both concern minted values, not the delete-path refusal wording.

## Steps to Reproduce
1. CreateDatasetGroup, wait ACTIVE; CreateSchema; CreateDataset(datasetType=Interactions), wait ACTIVE.
2. CreateEventTracker(name=..., datasetGroupArn=<group>); wait until DescribeEventTracker reports status ACTIVE. Keep its eventTrackerArn.
3. DeleteEventTracker(eventTrackerArn=<arn>) -> expect HTTP 200.
4. Poll DescribeEventTracker(eventTrackerArn=<arn>) until it refuses with ResourceNotFoundException (emulator already returns "Resource Arn <arn> does not exist.", matching AWS).
5. Call DeleteEventTracker(eventTrackerArn=<arn>) a SECOND time.
6. Observe the refusal: AWS answers 404 ResourceNotFoundException "The given event tracker does not exist: <arn>"; the emulator answers 404 ResourceNotFoundException "Resource Arn <arn> does not exist.".
