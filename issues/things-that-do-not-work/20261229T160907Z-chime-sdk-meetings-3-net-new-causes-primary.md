Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-meetings.delete-primary-meeting-removes-attached-replicas chime-sdk-meetings.meeting-tag-count-beyond-fifty-rejected chime-sdk-meetings.replica-named-as-primary-meeting-rejected
Issue-Shape-Id: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Key: chime-sdk-meetings.delete-primary-meeting-removes-attached-replicas|run#11|AssertionError|raise AssertionError(f"replica {n} still answers GetMeeting after its primary was deleted")
Issue-Key: chime-sdk-meetings.meeting-tag-count-beyond-fifty-rejected|run#12|AssertionError|assert got == _TAG_REFUSED, f"TagResource past {_LIMIT} tags answered {got!r}, expected {_TAG_REFUSED!r}"
Issue-Key: chime-sdk-meetings.replica-named-as-primary-meeting-rejected|run#10|AssertionError|assert got == _NOT_A_PRIMARY, f"a replica named as primary answered {got!r}, expected {_NOT_A_PRIMARY!r}"
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Trace-Services: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 8b268fd3e6bb7f149e97a500f5878be1098455c6

# chime-sdk-meetings: 3 net-new causes — primary delete does not cascade to its replicas, over-limit TagResource uses an unmodeled error code/message, and CreateMeeting accepts a replica as PrimaryMeetingId

> _Note: this issue was identified against the code base at commit `8b268fd3e6bb7f149e97a500f5878be1098455c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteMeeting

## Description
Three independent root causes in the chime-sdk-meetings emulator, all grounded in failing behavioral checks. None is marked ALREADY FILED or OWNED, and no open issue covers them (the nearest open issues — 20261229T001600Z-chime-sdk-meetings-tagresource-wrong-behavior--r2 on the absent-meeting census in state.rs, 20261228T083639Z-chime-sdk-meetings-createmeeting-wrong-behavior--r5 on MediaPlacement composition, and 20261227T162028Z-chime-sdk-meetings-getmeeting-wrong-behavior — concern other behavior).

Cause 1 of 3: DeleteMeeting on a primary meeting does not end the replica meetings attached to it.
AWS: media replication ties a replica meeting to its primary through CreateMeeting's PrimaryMeetingId (Smithy: CreateMeeting.PrimaryMeetingId, target PrimaryMeetingId, @length 2..64, doc "When specified, replicates the media from the primary meeting to the new meeting"). Per the Chime SDK media-replication guide, deleting the primary meeting also deletes every replica attached to it: after the primary is deleted, GetMeeting on each replica is refused with NotFoundException (Smithy: GetMeeting errors include NotFoundException, httpError 404) and message "Meeting <MeetingId> not found" — fixed text "Meeting <", "> not found" with the replica's MeetingId from the request — and CreateAttendee on a replica is refused the same way. Unrelated meetings are unaffected. The recorded behavior for the deleted primary itself is NotFoundException / "The meeting has ended", which the emulator already serves.
Emulator: after DeleteMeeting on the primary succeeds, GetMeeting on each replica keeps returning 200 with the meeting body (the check polls to a deadline and reports "replica 0 still answers GetMeeting after its primary was deleted"). The replicas stay live and still accept CreateAttendee, so the primary→replica link is recorded at create time but never consulted on delete.
Why: a client that deletes a primary to tear down a replicated session is left with orphaned replica meetings that still read back and still admit new attendees, so sessions the client believes are gone keep accepting joins and never reach the NotFoundException state the client polls for.
Fix: DeleteMeeting's handler and the meetings state it deletes from — the delete must cascade to every meeting whose stored PrimaryMeetingId equals the deleted MeetingId, leaving those replicas absent so the shared absent-meeting refusal serves GetMeeting and CreateAttendee.
Traces: chime-sdk-meetings.delete-primary-meeting-removes-attached-replicas.

Cause 2 of 3: TagResource past the 50-tag ceiling is refused with the wrong error code and a wrong message.
AWS: Smithy: TagResource.Tags target TagList @length 0..50; TagResource's modeled errors are BadRequestException (400), ForbiddenException, LimitExceededException, ResourceNotFoundException, ServiceFailureException, ServiceUnavailableException, ThrottlingException, TooManyTagsException, UnauthorizedException — ResourceLimitExceededException is not among them and is not a shape in this service's model. Recorded behavior: adding a new key to a resource already holding 50 tags is refused with code BadRequestException and message "The resultant tag set must not have more than 50 user tags." — the whole sentence is fixed text, with the limit (50) being this service's tag ceiling; it names neither the ARN nor the requested count.
Emulator: answers code ResourceLimitExceededException with message "51 tags were requested for arn:aws:chime:<region>:<account>:meeting/<meeting-id>, which is more than the maximum of 50 tags per resource" — an error code the model does not declare for this operation, and a message that interpolates the resource ARN and the resultant tag count, neither of which AWS's message mentions.
Why: a client that branches on the error code (botocore's Error.Code, a retry/except clause on BadRequestException, or a catch of the modeled error set) never matches ResourceLimitExceededException, so the over-limit tag refusal escapes as an unhandled client error; a client matching the documented sentence also fails.
Fix: TagResource's validation / error construction for the per-resource tag ceiling — raise this service's BadRequestException with the fixed sentence instead of a borrowed generic quota error with an interpolated ARN and count.
Traces: chime-sdk-meetings.meeting-tag-count-beyond-fifty-rejected.

Cause 3 of 3: CreateMeeting accepts a replica meeting's MeetingId as PrimaryMeetingId, so replicas chain.
AWS: Smithy: CreateMeeting.PrimaryMeetingId @length 2..64, doc "When specified, replicates the media from the primary meeting to the new meeting"; CreateMeeting's modeled errors include BadRequestException (httpError 400). Per the media-replication guide a replica cannot itself be replicated: naming a meeting that is already a replica as PrimaryMeetingId is refused with code BadRequestException and message "Invalid primary meeting" (the whole message is fixed text), and nothing is persisted under that request's ClientRequestToken — the same token reused with a genuine primary's id then creates a replica normally.
Emulator: the call succeeds, returning 200 and a fresh MeetingId (the check records ('ok', '<new-guid>') where ('BadRequestException', 'Invalid primary meeting') was expected), so a chain of replicas is created and the request's idempotency token is consumed by a meeting AWS would never have made.
Why: a client that relies on the service rejecting a replica-of-a-replica gets a second-level meeting that real AWS would refuse, and because the refused request's ClientRequestToken is instead bound to a created meeting, a retry of that token against the real primary returns the wrong meeting rather than creating the replica.
Fix: CreateMeeting's validation of PrimaryMeetingId — resolve the named meeting in state and refuse with BadRequestException "Invalid primary meeting" when that meeting itself carries a PrimaryMeetingId, before the idempotency token is recorded or the meeting is minted.
Traces: chime-sdk-meetings.replica-named-as-primary-meeting-rejected.

## Evidence
Suite: 33/36 passed, 3 mismatched, all under ### chime-sdk-meetings.

Cause 1 — chime-sdk-meetings.delete-primary-meeting-removes-attached-replicas:
  AssertionError: replica 0 still answers GetMeeting after its primary was deleted
  Expected (per replica, after DeleteMeeting on the primary): GetMeeting and CreateAttendee refused with ('NotFoundException', 'Meeting <replica-id> not found').
  Actual: GetMeeting on the replica keeps returning the meeting for the whole poll window (up to 60s); the replica never ends. GetMeeting on the deleted primary itself correctly answers ('NotFoundException', 'The meeting has ended'), and the unrelated bystander meeting correctly stays live.

Cause 2 — chime-sdk-meetings.meeting-tag-count-beyond-fifty-rejected:
  AssertionError: TagResource past 50 tags answered ('ResourceLimitExceededException', '51 tags were requested for arn:aws:chime:us-west-2:000000000000:meeting/f6eca671-c34e-4713-a143-f6a78dc640f5, which is more than the maximum of 50 tags per resource'), expected ('BadRequestException', 'The resultant tag set must not have more than 50 user tags.')
  Expected code: BadRequestException (400). Expected message, entirely fixed text: "The resultant tag set must not have more than 50 user tags."
  Actual code: ResourceLimitExceededException — not a modeled error of TagResource in this service's Smithy model. Actual message interpolates the resource ARN and the resultant count; the ARN, region, account and meeting id shown above are this run's values and are not part of any requirement.
  (CreateMeeting with 50 tags, the ListTagsForResource round-trip, and the rewrite of a held key all passed; the check stopped before reaching its 51-tag CreateMeeting assertion.)

Cause 3 — chime-sdk-meetings.replica-named-as-primary-meeting-rejected:
  AssertionError: a replica named as primary answered ('ok', 'ea3f5151-7e23-4308-bddf-dbae404e7e1b'), expected ('BadRequestException', 'Invalid primary meeting')
  Expected: CreateMeeting with PrimaryMeetingId = an existing replica's MeetingId refused with BadRequestException / "Invalid primary meeting", with nothing persisted under that ClientRequestToken.
  Actual: 200 with a newly minted MeetingId (the GUID above is this run's value, not a requirement), binding the token to a meeting AWS would not have created.

## Steps to Reproduce
Cause 1:
1. CreateMeeting (primary) with ClientRequestToken/MediaRegion/ExternalMeetingId.
2. CreateMeeting twice more with PrimaryMeetingId = the primary's MeetingId (two replicas); confirm GetMeeting on each replica reports PrimaryMeetingId = the primary, and CreateAttendee on each succeeds.
3. CreateMeeting a fourth, unrelated meeting (no PrimaryMeetingId).
4. DeleteMeeting(MeetingId = primary).
5. GetMeeting(MeetingId = primary) -> NotFoundException / "The meeting has ended" (correct today).
6. GetMeeting(MeetingId = each replica) -> expected NotFoundException / "Meeting <replica-id> not found"; observed 200 with the meeting body. CreateAttendee on a replica -> expected the same NotFoundException; observed success.
7. GetMeeting on the unrelated meeting still succeeds (correct today).

Cause 2:
1. CreateMeeting with exactly 50 Tags; read MeetingArn from the response.
2. ListTagsForResource(ResourceARN = that ARN) -> 50 tags (correct today).
3. TagResource(ResourceARN = that ARN, Tags = [one NEW key]) -> expected BadRequestException / "The resultant tag set must not have more than 50 user tags."; observed ResourceLimitExceededException with an ARN- and count-interpolated message.

Cause 3:
1. CreateMeeting (primary) -> primary MeetingId.
2. CreateMeeting with PrimaryMeetingId = primary -> replica MeetingId (succeeds, correct).
3. CreateMeeting with a fresh ClientRequestToken and PrimaryMeetingId = the REPLICA's MeetingId -> expected BadRequestException / "Invalid primary meeting"; observed 200 with a new MeetingId.
4. Reuse that same ClientRequestToken with PrimaryMeetingId = the primary -> expected a new replica of the primary; today the token is already bound to the meeting step 3 wrongly created.
