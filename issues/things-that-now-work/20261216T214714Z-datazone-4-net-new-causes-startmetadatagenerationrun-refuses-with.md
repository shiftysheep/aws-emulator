Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.metadata-generation-run-target-of-other-project-rejected datazone.metadata-generation-run-unminted-asset-revision-rejected datazone.project-profile-duplicate-name-rejected datazone.subscription-request-reject-by-requester-denied
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.metadata-generation-run-target-of-other-project-rejected|run#12|AssertionError|assert got == ("ValidationException", _OTHER_PROJECT), (
Issue-Key: datazone.metadata-generation-run-unminted-asset-revision-rejected|run#14|AssertionError|assert got == expected, f"revision 2 before it existed was answered {got!r}, expected {expected!r}"
Issue-Key: datazone.project-profile-duplicate-name-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: datazone.subscription-request-reject-by-requester-denied|_err#11|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded with {got!r}")
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 421aa6a1696254e339c3888bf541332a390cb40b

# datazone: 4 net-new causes — StartMetadataGenerationRun refuses with the wrong message/error class, CreateProjectProfile admits a duplicate name, and RejectSubscriptionRequest is not authorized

> _Note: this issue was identified against the code base at commit `421aa6a1696254e339c3888bf541332a390cb40b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartMetadataGenerationRun

## Description
Four net-new root causes in the datazone emulator, all grounded in failing behavioral checks of the simparity-behavioral-aws-v1 suite. None of them is marked ALREADY FILED or OWNED by an open issue in the replay report. A fixer must close all four before submitting.

Cause 1 of 4: StartMetadataGenerationRun refuses a target that belongs to another project with its own ad-hoc ownership message instead of AWS's cross-project message.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models StartMetadataGenerationRun as POST /v2/domains/{domainIdentifier}/metadata-generation-runs, HTTP 200, with required input members target (MetadataGenerationRunTarget) and owningProjectIdentifier (ProjectId), and binds ValidationException (client, httpError 400). When the target entity is owned by a project other than owningProjectIdentifier, AWS refuses with HTTP 400 ValidationException and the message "Target entity is in a different project from your input project, try start metadata generation run from the same project which owns the target entity". That sentence is entirely FIXED text for this error class — it interpolates nothing from the request, so no asset id or project id appears in it (recorded behavior for the message text; the status and error class are the model's).
  Emulator: answers HTTP 400 ValidationException (correct class) but with a different message: "Asset <assetId> is not owned by project <projectId>", where the two ids are values taken from the request/state. Example from the replay: 'Asset 0mxqnppbo00008 is not owned by project 0mxqnppay00007' (those ids are per-run values, not part of any template).
  Why: a client that matches on the error message to distinguish "wrong project, retry from the owning project" from a generic ownership failure never recognises the condition, and anything that surfaces the message to an operator shows wording AWS never emits — including an asset id in an error class where AWS deliberately names none.
  Fix: the StartMetadataGenerationRun handler's validation (the cross-project ownership branch), which must raise ValidationException with AWS's fixed sentence instead of composing its own.
  Traces: datazone.metadata-generation-run-target-of-other-project-rejected.

Cause 2 of 4: StartMetadataGenerationRun against an asset revision that was never minted answers a 400 ValidationException instead of a 404 ResourceNotFoundException.
  AWS: same operation; its modeled errors include BOTH ResourceNotFoundException (client, httpError 404) and ValidationException (client, httpError 400). A target naming an asset revision that does not exist is a missing resource, and AWS answers HTTP 404 ResourceNotFoundException with the message "The given Asset doesn't exist. Try creating Asset before accessing it." — fixed text for this error class, naming the entity kind ("Asset") and nothing from the request.
  Emulator: answers HTTP 400 ValidationException with "revision 2 is not a revision of asset <assetId>" (the revision number and the asset id are request/state values; the replay recorded 'revision 2 is not a revision of asset 0mxqnkum600007').
  Why: a client distinguishes a retryable/creatable "not there yet" (404 ResourceNotFoundException) from a malformed request (400 ValidationException) by status and error code. Here a wait-for-the-revision-to-appear loop that catches ResourceNotFoundException sees a ValidationException and aborts as if the request itself were invalid, and an SDK's retry/classification layer routes the failure into the wrong bucket.
  Fix: the StartMetadataGenerationRun handler's target resolution — an unresolvable asset revision must take the ResourceNotFoundException (404) path with the Asset not-found message, not the revision-mismatch ValidationException branch.
  Traces: datazone.metadata-generation-run-unminted-asset-revision-rejected.

Cause 3 of 4: CreateProjectProfile accepts a second project profile whose name the domain already holds, instead of refusing it as a conflict.
  AWS: Smithy models CreateProjectProfile as POST /v2/domains/{domainIdentifier}/project-profiles, HTTP 201, with required name (ProjectProfileName, @length 1..64, @pattern ^[\w -]+$) and binds ConflictException (client, httpError 409). A create that re-uses the name of an existing profile in the same domain is refused with HTTP 409 ConflictException and the message "Conflict with projectProfile <projectProfileId>": the fixed text is "Conflict with projectProfile " and the only variable part is the id of the EXISTING profile holding the name, read from the emulator's own state. Nothing is created by the refused call, and after the holder is deleted the same name is accepted again.
  Emulator: answers HTTP 201 and mints a second profile with the same name (the replay's second create returned status 201 with a fresh id and status DISABLED alongside the first ENABLED profile).
  Why: a caller that relies on the service to keep profile names unique inside a domain silently ends up with duplicates; the usual way a duplicate name arrives is a retry of a create, and that retry mints an extra profile instead of being told the first already exists.
  Fix: the CreateProjectProfile handler's validation — a name-uniqueness check over the domain's stored project profiles before insertion, raising ConflictException (409) with that message.
  Note: this is the same root cause as Cause 5 of the open WIRE issue 20261216T000653Z-datazone-project-profile-create-read-update-and-delete.md (which found it from the wire corpus). The replay report did not mark this behavioral check as owned by it, so it is filed here with its behavioral check id; a fixer closing that issue's Cause 5 should re-replay this check too rather than treating it as a second code change.
  Traces: datazone.project-profile-duplicate-name-rejected.

Cause 4 of 4: RejectSubscriptionRequest is not authorized — the consumer-project requester can reject its own PENDING request.
  AWS: Smithy models RejectSubscriptionRequest as PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/reject, HTTP 200, and binds AccessDeniedException (client, httpError 403). Only a reviewer on the producer (owning) side of the listing may decide a subscription request; the requester — even with the IAM action datazone:RejectSubscriptionRequest allowed — is refused with HTTP 403 AccessDeniedException and the message "User is not permitted to perform operation: RejectSubscriptionRequest" (fixed text; the only variable part is the operation name, which is the operation being called). The request must stay PENDING with no decisionComment written, and the producer's identical reject then succeeds with status REJECTED and the echoed decisionComment.
  Emulator: answers HTTP 200 for the requester's call and performs the rejection — the replay shows the requester's reject returning status 'REJECTED' with decisionComment 'not needed after all' and reviewerId set to the requester's own user id. No authorization check on the DataZone side distinguishes the requesting principal from a reviewer.
  Why: subscription approval is a two-party control. A consumer can unilaterally decide its own request, so a producer's audit of who rejected a request records the wrong reviewer, and any workflow that waits for a producer decision is satisfied by the consumer's own write. A client testing the refusal path never sees the 403 it must handle.
  Fix: the RejectSubscriptionRequest handler's authorization/validation — it must compare the calling identity's project membership against the listing's owning project and raise AccessDeniedException (403) with that message before mutating the request; the same guard belongs on the sibling decision path (AcceptSubscriptionRequest).
  Traces: datazone.subscription-request-reject-by-requester-denied.

No open issue covers Causes 1, 2 or 4; the nearest ones (20261215T073144Z-datazone-mutation-refusals-missing-and-error-responses-carry.md for missing mutation refusals, 20261215T073144Z-datazone-subscription-request-responses-project-the-asset-s.md for the SubscribedAssetListing.forms projection) name other operations and members.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 71/121 passed; datazone 71/101 (70%).

Cause 1 — [mismatch] datazone.metadata-generation-run-target-of-other-project-rejected:
  check_datazone_metadata_generation_run_target_of_other_project_rejected.py:174
  assert got == ("ValidationException", _OTHER_PROJECT)
  AssertionError: starting from the non-owning project was answered ('ValidationException', 'Asset 0mxqnppbo00008 is not owned by project 0mxqnppay00007')
  Expected: ('ValidationException', 'Target entity is in a different project from your input project, try start metadata generation run from the same project which owns the target entity').
  The ids in the actual message are per-run values; the divergence is the message template itself.

Cause 2 — [mismatch] datazone.metadata-generation-run-unminted-asset-revision-rejected:
  check_datazone_metadata_generation_run_unminted_asset_revision_rejected.py:173
  AssertionError: revision 2 before it existed was answered ('ValidationException', 'revision 2 is not a revision of asset 0mxqnkum600007'), expected ('ResourceNotFoundException', "The given Asset doesn't exist. Try creating Asset before accessing it.")
  i.e. HTTP 400/ValidationException where AWS answers HTTP 404/ResourceNotFoundException.

Cause 3 — [mismatch] datazone.project-profile-duplicate-name-rejected:
  check_datazone_project_profile_duplicate_name_rejected.py:232 -> _refusal() line 51
  AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'domainId': 'dzd_...', 'id': '0mxqnok4b00007', 'name': 'sim2real-behav-pp-3c25ad61db12', 'status': 'DISABLED', ...}
  The check asserts code == 'ConflictException' and a message that is exactly 'Conflict with projectProfile ' + <id of the first profile>.

Cause 4 — [mismatch] datazone.subscription-request-reject-by-requester-denied:
  check_datazone_subscription_request_reject_by_requester_denied.py:44 -> _err() line 78
  AssertionError: expected a refusal, the call succeeded with {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'id': '0mxqnpkl60000b', 'status': 'REJECTED', 'reviewerId': 'e398d0a2-f1b6-4c5d-8e7a-0b9c1d2e3f40', 'decisionComment': 'not needed after all', ...}
  The check asserts code == 'AccessDeniedException' and message == 'User is not permitted to perform operation: RejectSubscriptionRequest', then that GetSubscriptionRequestDetails still reports status PENDING with no decisionComment.

Smithy cited (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json):
  StartMetadataGenerationRun -> POST /v2/domains/{domainIdentifier}/metadata-generation-runs, http 200; required target (MetadataGenerationRunTarget) and owningProjectIdentifier (ProjectId); errors include ValidationException (400), ResourceNotFoundException (404), AccessDeniedException (403), ConflictException (409).
  CreateProjectProfile -> POST /v2/domains/{domainIdentifier}/project-profiles, http 201; required name (ProjectProfileName, length 1..64, pattern ^[\w -]+$); errors include ConflictException (409), ValidationException (400), ResourceNotFoundException (404).
  RejectSubscriptionRequest -> PUT /v2/domains/{domainIdentifier}/subscription-requests/{identifier}/reject, http 200; output members status (SubscriptionRequestStatus, required), reviewerId, decisionComment; errors include AccessDeniedException (403), ValidationException (400), ConflictException (409).

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-behavioral-aws-v1 behavioral suite (run_behavioral_suite).
3. Cause 1 — check datazone.metadata-generation-run-target-of-other-project-rejected: create a domain, two projects, mint an asset in project A, then call StartMetadataGenerationRun with owningProjectIdentifier = project B and target = the asset of project A. The emulator answers 400 ValidationException 'Asset <id> is not owned by project <id>'; AWS answers 400 ValidationException 'Target entity is in a different project from your input project, try start metadata generation run from the same project which owns the target entity'.
4. Cause 2 — check datazone.metadata-generation-run-unminted-asset-revision-rejected: with an asset that has only revision 1, call StartMetadataGenerationRun with a target naming revision 2. The emulator answers 400 ValidationException 'revision 2 is not a revision of asset <id>'; AWS answers 404 ResourceNotFoundException "The given Asset doesn't exist. Try creating Asset before accessing it.".
5. Cause 3 — check datazone.project-profile-duplicate-name-rejected: CreateProjectProfile in an AVAILABLE domain with name N and status ENABLED, then CreateProjectProfile again with the SAME name N. The emulator answers 201 and mints a second profile; AWS answers 409 ConflictException 'Conflict with projectProfile <id of the first profile>', lists only the first profile under that name, and accepts N again only after the first profile is deleted.
6. Cause 4 — check datazone.subscription-request-reject-by-requester-denied: create a producer project with a published listing and a consumer project; as a consumer-project identity whose IAM policy allows datazone:RejectSubscriptionRequest, open a subscription request and then call RejectSubscriptionRequest on it. The emulator answers 200 and sets status REJECTED; AWS answers 403 AccessDeniedException 'User is not permitted to perform operation: RejectSubscriptionRequest', leaves the request PENDING with no decisionComment, and only the producer's identical reject succeeds.
7. Re-replay the four checks in trace_ids to confirm the fix.
