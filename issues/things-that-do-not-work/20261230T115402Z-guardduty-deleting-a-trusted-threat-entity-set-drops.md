Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: guardduty.trustedentityset-lifecycle-create-delete guardduty.threatentityset-lifecycle
Issue-Shape-Id: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Key: guardduty.trustedentityset-lifecycle-create-delete|run#13|AssertionError|assert result in ("DELETE_PENDING", "DELETED", "BadRequestException"), (
Issue-Key: guardduty|GetThreatEntitySet|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Trace-Services: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Commit: b73825a1632ff7e115945a8256a67835afd21737

# guardduty: deleting a trusted/threat entity set drops the record immediately, so the DELETE_PENDING/DELETED window is unobservable and the post-delete read is a not-found

> _Note: this issue was identified against the code base at commit `b73825a1632ff7e115945a8256a67835afd21737`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteTrustedEntitySet

## Description
One root cause, grounded in two failing guardduty checks.

Cause 1 of 1: DeleteTrustedEntitySet / DeleteThreatEntitySet remove the entity-set record from the store the instant the delete is served, so GetTrustedEntitySet / GetThreatEntitySet never report a deletion status for the id. Failing checks: guardduty.trustedentityset-lifecycle-create-delete, guardduty.threatentityset-lifecycle.

AWS: a Delete of an entity set is accepted and the deletion then PROGRESSES, with the set still readable while it does. Smithy: TrustedEntitySetStatus and ThreatEntitySetStatus both enumerate INACTIVE | ACTIVATING | ACTIVE | DEACTIVATING | ERROR | DELETE_PENDING | DELETED, and Status is a required member of GetTrustedEntitySetResponse / GetThreatEntitySetResponse — the two delete members exist precisely to be reported by the read after a delete has been accepted. Recorded behavior: immediately after an accepted DeleteTrustedEntitySet, GetTrustedEntitySet answers HTTP 200 with Status DELETE_PENDING (then DELETED); only once the deletion has run its course does the id resolve to nothing, and that later refusal is HTTP 404 / ResourceNotFoundException / "The specified entity set does not exist." (entirely fixed text for that error class — it names neither the member nor the id, so it has no request- or state-derived parts). The sibling check guardduty.threatentityset-lifecycle-create-delete (which passes, and whose recorded contract is restated in open issue 20261229T081051Z-guardduty-getthreatentityset-refuses-a-deleted-entity-set-with--r2.md) records exactly that end state, and guardduty.trustedentityset-lifecycle-create-delete records the window before it; the two are consistent only if a readable deletion status precedes the absence.

Emulator: the shared state helper crate::state::delete_entity_set is `sets.remove(id)` — nothing is retained — so from the instant the delete is served the detector holds no record at all and the very next read is refused with ResourceNotFoundException "The specified entity set does not exist.". No read can ever observe Status DELETE_PENDING or DELETED, making both modeled enum members unreachable through the API. This contradicts the emulator's own deleted-set retention rule (DELETED_SET_RETENTION_MILLIS = 15 s, "every family keeps a record reporting the delete members of its own status enum, so the deletion is reported rather than being an absence"), which the IP-set / threat-intel-set families honour and the entity-set family opts out of. Replay evidence: guardduty.trustedentityset-lifecycle-create-delete — "expected DELETE_PENDING/DELETED status or BadRequestException after delete, got ResourceNotFoundException"; guardduty.threatentityset-lifecycle — the post-delete poll for Status DELETED instead raises botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetThreatEntitySet operation: The specified entity set does not exist.

Note on the error class: this issue does NOT claim the refusal's code or message is wrong. Once the deletion status is reported for a bounded window, the refusal that follows it is the 404 ResourceNotFoundException the sibling check records; the defect is that the window does not exist at all, so the absence is served in its place.

Why: a client that deletes an entity set and then waits for the deletion — the documented read-back for an asynchronous delete — gets no terminal status to wait for. A waiter polling Get for Status DELETE_PENDING/DELETED sees an exception on its first probe instead (the threat check crashes outright on it), and code that branches on the reported Status can never take its deletion branch, because two required-member enum values the model declares are unreachable. Callers also cannot distinguish "this delete is in progress" from "this id never existed", since both answer the same absence.

Fix: the shared entity-set deletion in the guardduty service crate's state (the helper both Delete*EntitySet handlers call) must mark the record deleted and retain it for the family's bounded retention span — the same clock-owed step the other set families already use — instead of removing it, and the entity-set settle must move a retained record to its terminal deleted status and then reap it, so the reads report DELETE_PENDING → DELETED and only afterwards the absence.

Traces: guardduty.trustedentityset-lifecycle-create-delete, guardduty.threatentityset-lifecycle. Code: services/service-com-amazonaws-guardduty-guarddutyapiservice/src/state/entity_sets.rs lines 430-462 (delete_entity_set = sets.remove(id), with the doc stating "Nothing of it is kept to be reported"; settle_entity_sets knows no deletion status) and its unit tests lines 491-544 which pin the current behavior; services/service-com-amazonaws-guardduty-guarddutyapiservice/src/state/deleted_set_retention.rs lines 1-45 (the retention rule the entity-set family does not use); services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/delete_trusted_entity_set.rs lines 213-232; services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/get_trusted_entity_set.rs lines 205-214 and src/ops/get_threat_entity_set.rs lines 209-218 (the store-miss arms returning crate::state::entity_set_not_found()).

## Evidence
Failing check 1: guardduty.trustedentityset-lifecycle-create-delete [mismatch]
  check_guardduty_trustedentityset_lifecycle_create_delete.py line 61:
    assert result in ("DELETE_PENDING", "DELETED", "BadRequestException")
  AssertionError: expected DELETE_PENDING/DELETED status or BadRequestException after delete, got ResourceNotFoundException

Failing check 2: guardduty.threatentityset-lifecycle [error]
  botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetThreatEntitySet operation: The specified entity set does not exist.
  (raised by the unguarded post-delete poll `_poll_until(lambda: gd.get_threat_entity_set(...), lambda r: r["Status"] == "DELETED", timeout_s=200)`)

Expected (AWS), immediately after an accepted Delete{Trusted,Threat}EntitySet:
  HTTP 200 from Get{Trusted,Threat}EntitySet
  Status = DELETE_PENDING, then DELETED
  and only once the deletion has run its course:
    HTTP 404, Error.Code = ResourceNotFoundException,
    Error.Message = "The specified entity set does not exist." (wholly fixed text for this error class)

Actual (emulator), on the FIRST read after the delete:
  HTTP 404, Error.Code = ResourceNotFoundException,
  Error.Message = "The specified entity set does not exist."
  — no 200 with a deletion status is ever served.

Model evidence (services/service-com-amazonaws-guardduty-guarddutyapiservice/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json):
  com.amazonaws.guardduty#TrustedEntitySetStatus = [INACTIVE, ACTIVATING, ACTIVE, DEACTIVATING, ERROR, DELETE_PENDING, DELETED]
  com.amazonaws.guardduty#ThreatEntitySetStatus  = [INACTIVE, ACTIVATING, ACTIVE, DEACTIVATING, ERROR, DELETE_PENDING, DELETED]
  GetTrustedEntitySet / GetThreatEntitySet output: Status required (jsonName "status"); errors = [BadRequestException 400, InternalServerErrorException 500]

Code evidence:
  state/entity_sets.rs:445-450  pub fn delete_entity_set(...) -> Option<EntitySetRecord> { sets.remove(id) }
  state/entity_sets.rs:441-444  doc: "Nothing of it is kept to be reported ... an entity set's read answers an absence instead."
  state/entity_sets.rs:458-462  settle_entity_sets only settles ACTIVATING/DEACTIVATING; it knows no deletion status.
  state/deleted_set_retention.rs:3-45  states the opposite rule for set families: "the id it named stays READABLE: every family keeps a record reporting the delete members of its own status enum", DELETED_SET_RETENTION_MILLIS = 15_000, chosen so "a caller that deletes a set and then polls the read every few seconds sees that status rather than finding the id gone before it ever looked, which would make the delete members of each Status enum unreachable through the API".
  ops/delete_trusted_entity_set.rs:221-229 calls detector.delete_trusted_entity_set(...), i.e. the removing helper.

## Steps to Reproduce
1. Boot the emulator and point a GuardDuty client at it.
2. detector_id = ListDetectors()[0], or CreateDetector(Enable=true).
3. Put a newline-separated list object in an S3 bucket the emulator serves.
4. CreateTrustedEntitySet(DetectorId=detector_id, Name=<unique>, Format="TXT", Location="s3://<bucket>/<key>", Activate=true); capture TrustedEntitySetId.
5. GetTrustedEntitySet(DetectorId, TrustedEntitySetId) -> HTTP 200, Status ACTIVATING/ACTIVE.
6. DeleteTrustedEntitySet(DetectorId, TrustedEntitySetId) -> accepted (HTTP 200).
7. Immediately poll GetTrustedEntitySet(DetectorId, TrustedEntitySetId) every 5 s.
   Expected: HTTP 200 with Status DELETE_PENDING and then DELETED for a bounded window, and only after that HTTP 404 ResourceNotFoundException "The specified entity set does not exist."
   Observed: the very first probe is refused with HTTP 404 ResourceNotFoundException; no deletion status is ever reported.
8. Repeat steps 4-7 with CreateThreatEntitySet / DeleteThreatEntitySet / GetThreatEntitySet: identical behavior, and a poll that waits for Status DELETED raises ResourceNotFoundException instead.

Equivalently: run the behavioral checks guardduty.trustedentityset-lifecycle-create-delete and guardduty.threatentityset-lifecycle.
