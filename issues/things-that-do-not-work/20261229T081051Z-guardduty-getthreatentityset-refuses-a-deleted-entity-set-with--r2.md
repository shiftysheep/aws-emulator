Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: guardduty.threatentityset-lifecycle-create-delete
Issue-Shape-Id: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Key: guardduty.threatentityset-lifecycle-create-delete|run#13|AssertionError|assert code == "ResourceNotFoundException", f"expected ResourceNotFoundException after delete, got {code}"
Issue-Finder-Service: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Trace-Services: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Commit: 29afc4321f9f1a6dbd5c889c9b7fd1e6c47f2b09

# guardduty: GetThreatEntitySet refuses a deleted entity set with BadRequestException 400 instead of ResourceNotFoundException 404

> _Note: this issue was identified against the code base at commit `29afc4321f9f1a6dbd5c889c9b7fd1e6c47f2b09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetThreatEntitySet

## Description
REOPENS 20261206T015340Z-guardduty-getthreatentityset-refuses-a-deleted-entity-set-with.md: its fix left the call refused. That issue carries this exact replay key (Issue-Trace-Ids: guardduty.threatentityset-lifecycle-create-delete) and is marked fixed, yet the post-delete read is still refused with the wrong error class and the wrong HTTP status. This is not a new defect; it is the same refusal, unresolved.

One root cause.

Cause 1 of 1: the absence refusal shared by both entity-set families is enveloped in the operation's BadRequestException instead of GuardDuty's not-found class, so a read of an entity set that no longer exists is reported as a malformed request rather than as a missing resource.

AWS: after an accepted DeleteThreatEntitySet has run its course, GetThreatEntitySet for that ThreatEntitySetId is refused with HTTP 404, error code `ResourceNotFoundException`, message `The specified entity set does not exist.` The whole message is FIXED text for this error class - it names neither the member nor the id, so it has no parts taken from the request or from state. Smithy: `com.amazonaws.guardduty#ResourceNotFoundException` -> errorKind client, httpError 404, members Message (jsonName `message`) / Type (jsonName `type`); `com.amazonaws.guardduty#BadRequestException` -> errorKind client, httpError 400, doc "A bad request exception object". GetThreatEntitySet's modeled `errors` list is coarse (BadRequestException 400, InternalServerErrorException 500 only) and does not bind ResourceNotFoundException, so for the not-found code and status this is recorded behavior only: the check asserts the 404 ResourceNotFoundException + that sentence, and the model supplies the shape, status and envelope to serialize it with.

Emulator: the post-delete poll's first refusal carries error code `BadRequestException` (HTTP 400, since that shape's httpError is 400). Replay assertion: "expected ResourceNotFoundException after delete, got BadRequestException". The accepted-delete branch is the one exercised - DeleteThreatEntitySet was accepted and the retained record was later taken away by the clock, so only the refusal reporting its absence is wrong. The message itself is already correct, so ONLY the status and the error code diverge.

Why: a client cannot tell "this resource is gone" from "you sent a bad request". An SDK unmarshals by error code, so the caller's ResourceNotFoundException branch is never taken: deletion waiters that treat ResourceNotFoundException as success loop to their deadline or abort on a spurious client error, and idempotent teardown helpers that swallow not-found propagate a failure instead. Retry classification also changes, because SDKs branch differently on 404 and 400.

Fix: the shared entity-set absence classification in the guardduty service crate's state helper - the one the GetThreatEntitySet handler's store-miss arm returns - must construct the not-found envelope (ResourceNotFoundException, HTTP 404) carrying the existing fixed sentence, rather than this service's invalid-input/BadRequestException 400 rejection class, and the operation's error channel must be able to carry that shape even though the modeled error list does not bind it. Per the helper's own doc comment this is the ONE refusal both entity-set families word an unresolvable id with, so the correction lands for the trusted-family read and both deletes at the same point.

Related but not covering this: open issue 20261229T044144Z-guardduty-entity-set-absence-is-never-reported-as.md is a WIRE issue grounded in fixture steps (guardduty-error-paths-invalid-ids etc.) and carries no behavioral replay key for this check; this behavioral check was not reported as owned by it.

Traces: guardduty.threatentityset-lifecycle-create-delete. Handler: services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/get_threat_entity_set.rs lines 223-229 (the `threat_entity_sets.get(...)` miss arm returning `crate::state::entity_set_not_found()`), doc note lines 94-99; helper: services/service-com-amazonaws-guardduty-guarddutyapiservice/src/state/entity_sets.rs lines 112-114 (`entity_set_not_found` -> `Scaffolded::invalid_input`).

## Evidence
Failing check: guardduty.threatentityset-lifecycle-create-delete [mismatch]

Replay output:
  File "check_guardduty_threatentityset_lifecycle_create_delete.py", line 67, in run
    assert code == "ResourceNotFoundException", f"expected ResourceNotFoundException after delete, got {code}"
  AssertionError: expected ResourceNotFoundException after delete, got BadRequestException

Expected (AWS, after an accepted DeleteThreatEntitySet):
  HTTP 404
  Error.Code    = ResourceNotFoundException
  Error.Message = "The specified entity set does not exist."   (entirely fixed text for this error class; no request- or state-derived parts)

Actual (emulator):
  HTTP 400
  Error.Code    = BadRequestException
  Error.Message = "The specified entity set does not exist."   (message matches; status and code do not)

Model evidence (services/service-com-amazonaws-guardduty-guarddutyapiservice/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json):
  com.amazonaws.guardduty#ResourceNotFoundException -> errorKind client, httpError 404, members Message(jsonName message), Type(jsonName type), doc "The requested resource can't be found."
  com.amazonaws.guardduty#BadRequestException       -> errorKind client, httpError 400
  GetThreatEntitySet errors: [BadRequestException 400, InternalServerErrorException 500]

Code evidence: ops/get_threat_entity_set.rs:223-229 returns crate::state::entity_set_not_found() for an id the detector holds no record for; state/entity_sets.rs:112-114 implements that helper as Scaffolded::invalid_input(ENTITY_SET_NOT_FOUND_MESSAGE), i.e. the operation's BadRequestException/400 envelope.

Prior filing: 20261206T015340Z-guardduty-getthreatentityset-refuses-a-deleted-entity-set-with.md (status fixed) names the same operation, the same check and the same refusal; the call is still refused with BadRequestException.

## Steps to Reproduce
1. Boot the emulator and point a GuardDuty client at it.
2. detector_id = CreateDetector(Enable=true), or reuse the account-singleton detector returned by ListDetectors.
3. Put a newline-separated list object in an S3 bucket, then CreateThreatEntitySet(DetectorId=detector_id, Name=<unique>, Format="TXT", Location="s3://<bucket>/<key>", Activate=true); capture ThreatEntitySetId.
4. GetThreatEntitySet(DetectorId, ThreatEntitySetId) -> Status is ACTIVATING or ACTIVE.
5. DeleteThreatEntitySet(DetectorId, ThreatEntitySetId). If it is refused with ConflictException while the set is ACTIVATING, retry until accepted.
6. Poll GetThreatEntitySet(DetectorId, ThreatEntitySetId) until it is refused and inspect the refusal.
   Expected: HTTP 404, Error.Code ResourceNotFoundException, Error.Message "The specified entity set does not exist."
   Observed: HTTP 400, Error.Code BadRequestException (message correct).

Equivalently: run the behavioral check guardduty.threatentityset-lifecycle-create-delete.
