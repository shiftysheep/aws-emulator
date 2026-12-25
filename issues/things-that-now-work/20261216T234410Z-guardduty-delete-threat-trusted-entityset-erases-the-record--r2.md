Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: guardduty.trustedentityset-lifecycle-create-delete guardduty.threatentityset-lifecycle
Issue-Shape-Id: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Key: guardduty.trustedentityset-lifecycle-create-delete|run#13|AssertionError|assert result in ("DELETE_PENDING", "DELETED", "BadRequestException"), (
Issue-Key: guardduty|GetThreatEntitySet|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Trace-Services: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Commit: 138ddd8cba22faca337dae9e1d28bf7095887a3f

# guardduty: Delete{Threat,Trusted}EntitySet erases the record, so the post-delete read is refused ResourceNotFoundException instead of reporting DELETE_PENDING/DELETED (2 causes)

> _Note: this issue was identified against the code base at commit `138ddd8cba22faca337dae9e1d28bf7095887a3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTrustedEntitySet

## Description
REOPENS 20261211T194243Z-guardduty-delete-threat-trusted-entityset-erases-the-record.md: its fix left the call refused. An accepted Delete{Threat,Trusted}EntitySet still removes the record in the same breath, so the very next read of that id is refused instead of reporting the deletion in progress, and the refusal class is one neither Get models. Two causes, both on service guardduty, both rooted in src/state/entity_sets.rs.

Cause 1 of 2: DeleteTrustedEntitySet followed by GetTrustedEntitySet (failing check guardduty.trustedentityset-lifecycle-create-delete).
AWS: deleting a trusted entity set is ASYNCHRONOUS. The set stays resolvable and its read reports Status DELETE_PENDING, settling to DELETED. Smithy: GetTrustedEntitySet output member Status targets TrustedEntitySetStatus, whose values are INACTIVE | ACTIVATING | ACTIVE | DEACTIVATING | ERROR | DELETE_PENDING | DELETED — two members no transition other than a delete can produce, which is what makes the deletion observable through the read. Recorded behavior for this flow: after the delete is accepted, polling GetTrustedEntitySet yields DELETE_PENDING or DELETED; only once GuardDuty has reaped the record is the id refused, and that refusal is GuardDuty's BadRequestException (400) — the only client error GetTrustedEntitySet/DeleteTrustedEntitySet model (smithy_query(operation="GetTrustedEntitySet") -> errors BadRequestException httpError 400, InternalServerErrorException httpError 500; ResourceNotFoundException is NOT in either op's error list).
Emulator: the read immediately after the accepted delete is refused ResourceNotFoundException (404) with message "The specified entity set does not exist." — never DELETE_PENDING, never DELETED, and never the 400 class. The message's text itself is the fixed sentence for this absence class and carries no variable part; what diverges is that the id is absent at all, plus the status/class: expected 200 with status DELETE_PENDING|DELETED (or, once reaped, 400 BadRequestException), got 404 ResourceNotFoundException. src/state/entity_sets.rs:447 `delete_entity_set` does `sets.remove(id)` and its module doc states the record "is GONE when the delete is served"; EntitySetRecord::settle (same file, l.364) has no DELETE_PENDING arm at all (ENTITY_SET_DELETE_PENDING is named only in a doc comment), so no DELETE_PENDING status is ever written; src/ops/get_trusted_entity_set.rs then answers crate::state::entity_set_not_found(), which src/state/entity_sets.rs:74 builds as Scaffolded::not_found -> ResourceNotFoundException/404.
Why: a client confirming its delete the documented way — poll the Get until Status is DELETE_PENDING/DELETED — never sees either status, and the error it does get is a class the generated SDK for these operations cannot unmarshal as a modeled variant (the op models only BadRequestException), so a not-found branch written against the modeled errors never fires and the teardown reads as a hard failure. The DELETE_PENDING and DELETED members of the status enum are dead on this emulator.
Fix: the entity-set delete path and the status machine in src/state/entity_sets.rs (delete_entity_set must mark the record DELETE_PENDING and owe it DELETED on the clock rather than removing it; EntitySetRecord::settle must carry that transition), plus the not-found branch of the Get/Delete handlers for the family, whose absence refusal must be the family's modeled client class (BadRequestException, 400) once the record is genuinely gone.
Traces: guardduty.trustedentityset-lifecycle-create-delete.

Cause 2 of 2: DeleteThreatEntitySet followed by GetThreatEntitySet (failing check guardduty.threatentityset-lifecycle).
AWS: identical contract on the threat family — Smithy: GetThreatEntitySet output Status targets ThreatEntitySetStatus with the same values including DELETE_PENDING and DELETED; errors BadRequestException (400) and InternalServerErrorException (500) only. After the accepted DeleteThreatEntitySet the set keeps reading back, reporting DELETE_PENDING and then DELETED.
Emulator: GetThreatEntitySet for that id raises ResourceNotFoundException (404), message "The specified entity set does not exist." (fixed text, no request/state values in it), aborting the lifecycle check instead of letting it observe DELETED. Same two lines of code: delete_entity_set removes the record, and src/ops/get_threat_entity_set.rs:211-216 answers crate::state::entity_set_not_found() for the now-absent id.
Why: as Cause 1, on the threat family — the delete's progress is unobservable and the error class is unmodeled for the operation.
Fix: the same delete path/status machine plus the not-found branch of src/ops/get_threat_entity_set.rs and src/ops/delete_threat_entity_set.rs.
Traces: guardduty.threatentityset-lifecycle.

Relation to the open issue 20261216T052933Z-guardduty-entity-set-reads-and-deletes-never-answer.md: that issue asks for 404 ResourceNotFoundException on an ABSENT set and does not cover these two checks (the suite did not mark them owned). The two requirements are only reconcilable in that order: the accepted delete must first leave the set readable as DELETE_PENDING/DELETED for its window, and only a set that resolves to no record at all takes the absence refusal. Fixing absence by erasing the record at delete time is what breaks these two checks, as it did when 20261211T194243Z was filed.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: guardduty 77/80, 3 failed (one owned by 20261215T122122Z and skipped).

Cause 1 — guardduty.trustedentityset-lifecycle-create-delete [mismatch]:
`AssertionError: expected DELETE_PENDING/DELETED status or BadRequestException after delete, got ResourceNotFoundException`
(check_guardduty_trustedentityset_lifecycle_create_delete.py:61, after CreateTrustedEntitySet(Activate=True) read back ACTIVATING/ACTIVE, then DeleteTrustedEntitySet accepted, then polling GetTrustedEntitySet for 120 s).
Expected: GetTrustedEntitySet -> 200 with Status in {DELETE_PENDING, DELETED} (or 400 BadRequestException once reaped). Actual: 404 ResourceNotFoundException, message "The specified entity set does not exist."

Cause 2 — guardduty.threatentityset-lifecycle [error]:
`botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetThreatEntitySet operation: The specified entity set does not exist.`
(the post-delete poll of GetThreatEntitySet, which waits for Status == DELETED for 200 s, raises on its first probe).
Expected: GetThreatEntitySet -> 200 with Status DELETE_PENDING then DELETED. Actual: 404 ResourceNotFoundException.

Model evidence (model_path services/service-com-amazonaws-guardduty-guarddutyapiservice/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json): smithy_query(shape="TrustedEntitySetStatus,ThreatEntitySetStatus") -> enum values [INACTIVE, ACTIVATING, ACTIVE, DEACTIVATING, ERROR, DELETE_PENDING, DELETED]; smithy_query(operation="GetTrustedEntitySet,GetThreatEntitySet,DeleteTrustedEntitySet") -> errors = BadRequestException (errorKind client, httpError 400) and InternalServerErrorException (500) only; ResourceNotFoundException (httpError 404) is a service shape but is not in these operations' error lists.

Source evidence: src/state/entity_sets.rs:11-15 and :433-449 — "A delete TAKES THE RECORD AWAY when it is served", delete_entity_set = sets.remove(id); :364-380 settle() handles only ACTIVATING/DEACTIVATING (no DELETE_PENDING arm, and ENTITY_SET_DELETE_PENDING exists only in prose); :74 entity_set_not_found() = Scaffolded::not_found(ENTITY_SET_NOT_FOUND_MESSAGE) -> 404 ResourceNotFoundException; src/ops/get_threat_entity_set.rs:207-217 settles then returns that refusal for the absent id.

## Steps to Reproduce
1. git_clone() and boot the emulator from the checkout.
2. Cause 1: CreateDetector (or use the Region's detector), then CreateTrustedEntitySet(DetectorId, Name, Format=TXT, Location=s3://<bucket>/<key>, Activate=true); read it back (200, ACTIVATING/ACTIVE); call DeleteTrustedEntitySet; immediately call GetTrustedEntitySet with the same TrustedEntitySetId — observe 404 ResourceNotFoundException "The specified entity set does not exist." instead of 200 with Status DELETE_PENDING/DELETED.
3. Cause 2: the same sequence on the threat family (CreateThreatEntitySet / DeleteThreatEntitySet / GetThreatEntitySet) — same 404.
4. Confirm a fix by re-replaying guardduty.trustedentityset-lifecycle-create-delete and guardduty.threatentityset-lifecycle: each must observe DELETE_PENDING and/or DELETED after its accepted delete, and any refusal after the record is finally reaped must be the family's modeled BadRequestException (400) with GuardDuty's absence sentence.
