Issue-Source: trace-sweep-divergence
Issue-Trace: guardduty-all-set-types-coexist-on-detector
Issue-Step: task#19
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: guardduty-all-set-types-coexist-on-detector guardduty-threatentityset-lifecycle-with-metadata guardduty-trusted-entity-set-lifecycle guardduty-trustedentityset-lifecycle-with-metadata guardduty-error-paths-invalid-ids guardduty-threat-entity-set-lifecycle
Issue-Shape-Id: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$.__type
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$.message
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$.type
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|status
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$.__type
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$.message
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$.type
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|status
Issue-Key: guardduty|GetThreatEntitySet|4xx->4xx|$.__type
Issue-Key: guardduty|GetThreatEntitySet|4xx->4xx|$.type
Issue-Key: guardduty|GetThreatEntitySet|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: guardduty|GetThreatEntitySet|4xx->4xx|status
Issue-Key: guardduty|GetTrustedEntitySet|4xx->4xx|$.__type
Issue-Key: guardduty|GetTrustedEntitySet|4xx->4xx|$.type
Issue-Key: guardduty|GetTrustedEntitySet|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: guardduty|GetTrustedEntitySet|4xx->4xx|status
Issue-Key: guardduty|DeleteThreatEntitySet|4xx->4xx|$.__type
Issue-Key: guardduty|DeleteThreatEntitySet|4xx->4xx|$.type
Issue-Key: guardduty|DeleteThreatEntitySet|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: guardduty|DeleteThreatEntitySet|4xx->4xx|status
Issue-Key: guardduty|DeleteTrustedEntitySet|4xx->4xx|$.__type
Issue-Key: guardduty|DeleteTrustedEntitySet|4xx->4xx|$.type
Issue-Key: guardduty|DeleteTrustedEntitySet|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: guardduty|DeleteTrustedEntitySet|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Trace-Services: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Commit: fb9ba4d1f018e793fa3b1ab5c8365f535249df68

# guardduty entity-set absence is never reported as ResourceNotFoundException 404

> _Note: this issue was identified against the code base at commit `fb9ba4d1f018e793fa3b1ab5c8365f535249df68`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetThreatEntitySet

## Description
Six divergences, ALL of them the same root fault: for the trusted- and threat-entity-set families the emulator never answers the absence of an entity set the way GuardDuty does. GuardDuty answers an entity-set id that resolves to no set of the named detector with HTTP 404, error code ResourceNotFoundException and the one fixed sentence 'The specified entity set does not exist.' (the sentence has NO variable parts — it names neither the member nor the id), serialized as `$.__type` = 'ResourceNotFoundException', `$.type` = 'ResourceNotFoundException', `$.message` = 'The specified entity set does not exist.' and the header `x-amzn-errortype: ResourceNotFoundException`. The emulator instead either answers a 200 success body (read of a set whose delete was already accepted) or a 400 in a different error class. All six causes are one service, one family of operations and one decision point, and a fixer must close all six.

Cause 1 of 6 — GetThreatEntitySet on a set whose delete has been accepted answers 200 instead of 404.
  AWS: recorded behavior only. The model's `errors` for GetThreatEntitySet lists only BadRequestException (400) and InternalServerErrorException (500) and does NOT list ResourceNotFoundException, so the model says nothing here; the recording is what states the behavior. The recorded response is HTTP 404 with `$.__type`/`$.type` = 'ResourceNotFoundException', `$.message` = 'The specified entity set does not exist.' and `x-amzn-errortype: ResourceNotFoundException`. Once DeleteThreatEntitySet has been accepted, the id is gone for the READ too — AWS does not keep serving the deleted record.
  Emulator: HTTP 200 with the entity set's body; all four error fields are absent. This is deliberate in the handler (services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/get_threat_entity_set.rs), which retains the deleted record so the read can report DELETE_PENDING settling to DELETED while every WRITE treats the id as absent.
  Why: a client that deletes an entity set and then polls the read to confirm the deletion never observes it: it keeps getting 200 and never the ResourceNotFoundException branch it is written against, so a 'wait until gone' loop never terminates and a delete-then-recreate flow is misled about what the detector holds.
  Fix: GetThreatEntitySet's handler — the branch that resolves the retained, already-deleted record must treat it as the same absence the writes do (`crate::state::EntitySetRecord::is_deleting`) and refuse through the not-found envelope.
  Traces: guardduty-all-set-types-coexist-on-detector#task#19 (also guardduty-threatentityset-lifecycle-with-metadata#task#6).

Cause 2 of 6 — GetTrustedEntitySet on a set whose delete has been accepted answers 200 instead of 404. Same fault in the trusted family.
  AWS: recorded behavior only (GetTrustedEntitySet models only BadRequestException 400 / InternalServerErrorException 500). Recorded: HTTP 404, `$.__type`/`$.type` = 'ResourceNotFoundException', `$.message` = 'The specified entity set does not exist.', `x-amzn-errortype: ResourceNotFoundException'.
  Emulator: HTTP 200 with the set body and no error fields.
  Why: identical to cause 1, for the trusted-entity-set family.
  Fix: GetTrustedEntitySet's handler, same branch as cause 1.
  Traces: guardduty-all-set-types-coexist-on-detector#task#21 (also guardduty-trusted-entity-set-lifecycle#task#6, guardduty-trustedentityset-lifecycle-with-metadata#task#6).

Cause 3 of 6 — GetThreatEntitySet on an id that names no set answers 400 BadRequestException/InvalidInputException instead of 404 ResourceNotFoundException.
  AWS: recorded behavior only; recorded HTTP 404 with `$.__type`/`$.type` = 'ResourceNotFoundException' and `x-amzn-errortype: ResourceNotFoundException'. The message is already correct in the emulator ('The specified entity set does not exist.' — fixed text, no request- or state-derived parts), so ONLY the status and the error class diverge.
  Emulator: HTTP 400 with `$.__type`/`$.type` = 'InvalidInputException' and `x-amzn-errortype: BadRequestException' — note the body code and the header code do not even agree with each other.
  Why: an SDK unmarshals the response by its error code, so the caller's ResourceNotFoundException branch is never taken; the absence of a resource is reported as a malformed request, and retry/branching logic that distinguishes 4xx-not-found from 4xx-invalid behaves wrongly.
  Fix: the shared classification `crate::state::entity_set_not_found` (services/service-com-amazonaws-guardduty-guarddutyapiservice/src/state/entity_sets.rs:112), which routes the absence through `Scaffolded::invalid_input`; it must use the not-found envelope (`Scaffolded::not_found`) that the sibling path already provides, and the operations' error channels must carry that shape.
  Traces: guardduty-error-paths-invalid-ids#task#4.

Cause 4 of 6 — GetTrustedEntitySet on an id that names no set answers 400 instead of 404, exactly as cause 3.
  AWS: recorded behavior only; HTTP 404, `$.__type`/`$.type` = 'ResourceNotFoundException', `x-amzn-errortype: ResourceNotFoundException'.
  Emulator: HTTP 400, `$.__type`/`$.type` = 'InvalidInputException', `x-amzn-errortype: BadRequestException'.
  Why: same as cause 3, for the trusted family.
  Fix: same shared classification as cause 3, reached from GetTrustedEntitySet's handler.
  Traces: guardduty-error-paths-invalid-ids#task#5.

Cause 5 of 6 — DeleteThreatEntitySet of an id that resolves to no live set answers 400 instead of 404.
  AWS: recorded behavior only (DeleteThreatEntitySet models only BadRequestException 400 / InternalServerErrorException 500); recorded HTTP 404, `$.__type`/`$.type` = 'ResourceNotFoundException', `x-amzn-errortype: ResourceNotFoundException', message 'The specified entity set does not exist.' (matched already).
  Emulator: HTTP 400, `$.__type`/`$.type` = 'InvalidInputException', `x-amzn-errortype: BadRequestException'.
  Why: a client making a delete idempotent by swallowing ResourceNotFoundException on the second delete sees a BadRequestException instead and treats a benign repeat as a request defect.
  Fix: same shared classification as cause 3, reached from DeleteThreatEntitySet's handler.
  Traces: guardduty-threat-entity-set-lifecycle#task#6 (also guardduty-threatentityset-lifecycle-with-metadata#task#7).

Cause 6 of 6 — DeleteTrustedEntitySet of an id that resolves to no live set answers 400 instead of 404.
  AWS: recorded behavior only; HTTP 404, `$.__type`/`$.type` = 'ResourceNotFoundException', `x-amzn-errortype: ResourceNotFoundException'.
  Emulator: HTTP 400, `$.__type`/`$.type` = 'InvalidInputException', `x-amzn-errortype: BadRequestException' (services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/delete_trusted_entity_set.rs:202 returns `crate::state::entity_set_not_found()`).
  Why: same as cause 5, for the trusted family.
  Fix: same shared classification as cause 3, reached from DeleteTrustedEntitySet's handler.
  Traces: guardduty-trustedentityset-lifecycle-with-metadata#task#7.

No open issue covers this: the open guardduty issues concern the malware-scan e2e flow and CloudFormation resource types, not entity-set absence reporting.

## Evidence
Replay of trace set simparity-wire-aws-v1 (88 fixtures, 562 steps, 12 mismatched).

Cause 1 — guardduty-all-set-types-coexist-on-detector#task#19, GetThreatEntitySet: status expected 404, got 200; $.message missing (expected 'The specified entity set does not exist.'); $.__type missing (expected 'ResourceNotFoundException'); $.type missing (expected 'ResourceNotFoundException'); $headers.x-amzn-errortype missing (expected 'ResourceNotFoundException'). Cluster also covers guardduty-threatentityset-lifecycle-with-metadata#task#6.

Cause 2 — guardduty-all-set-types-coexist-on-detector#task#21, GetTrustedEntitySet: identical diff (404->200, all four error fields missing). Cluster also covers guardduty-trusted-entity-set-lifecycle#task#6 and guardduty-trustedentityset-lifecycle-with-metadata#task#6.

Cause 3 — guardduty-error-paths-invalid-ids#task#4, GetThreatEntitySet: status expected 404, got 400; $.__type expected 'ResourceNotFoundException', got 'InvalidInputException'; $.type expected 'ResourceNotFoundException', got 'InvalidInputException'; $headers.x-amzn-errortype expected 'ResourceNotFoundException', got 'BadRequestException'. $.message matched.

Cause 4 — guardduty-error-paths-invalid-ids#task#5, GetTrustedEntitySet: identical diff.

Cause 5 — guardduty-threat-entity-set-lifecycle#task#6, DeleteThreatEntitySet: identical diff; cluster also covers guardduty-threatentityset-lifecycle-with-metadata#task#7.

Cause 6 — guardduty-trustedentityset-lifecycle-with-metadata#task#7, DeleteTrustedEntitySet: identical diff.

Smithy (services/service-com-amazonaws-guardduty-guarddutyapiservice/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json): GetThreatEntitySet / GetTrustedEntitySet / DeleteThreatEntitySet / DeleteTrustedEntitySet each declare errors [BadRequestException (400), InternalServerErrorException (500)] only; ResourceNotFoundException exists in the model (httpError 404, members message/type) and is declared by e.g. GetInvestigation. The recordings show the entity-set families answering that 404 shape, so the emulator's reliance on the model's errors list as an exhaustive envelope set is what produces the divergence.

## Steps to Reproduce
1. Create a detector (CreateDetector).
2. Cause 1/2: CreateThreatEntitySet (resp. CreateTrustedEntitySet), then DeleteThreatEntitySet (resp. DeleteTrustedEntitySet) for that id, then GET /detector/{DetectorId}/threatentityset/{id} (resp. /trustedentityset/{id}). Expect 404 ResourceNotFoundException with message 'The specified entity set does not exist.'; the emulator answers 200 with the set body in DELETE_PENDING/DELETED.
3. Causes 3/4: GET /detector/{DetectorId}/threatentityset/{id} (resp. /trustedentityset/{id}) with a well-formed id no create minted. Expect 404 ResourceNotFoundException; the emulator answers 400 with __type 'InvalidInputException' and x-amzn-errortype 'BadRequestException'.
4. Causes 5/6: DELETE the same non-existent id (or delete an already-deleted id a second time). Expect 404 ResourceNotFoundException; the emulator answers the same 400.
5. Re-replay fixtures guardduty-all-set-types-coexist-on-detector (task#19, task#21), guardduty-error-paths-invalid-ids (task#4, task#5), guardduty-threat-entity-set-lifecycle (task#6) and guardduty-trustedentityset-lifecycle-with-metadata (task#7).
