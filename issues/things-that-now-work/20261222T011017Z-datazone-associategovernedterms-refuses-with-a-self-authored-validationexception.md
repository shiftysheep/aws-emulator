Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-governed-terms-associate-disassociate
Issue-Step: task#16
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-governed-terms-associate-disassociate
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|AssociateGovernedTerms|4xx->4xx|$.message
Issue-Key: datazone|AssociateGovernedTerms|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: datazone|AssociateGovernedTerms|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: e84de4d0232870c597d209c754debe3a70cb9415

# datazone AssociateGovernedTerms refuses with a self-authored ValidationException instead of AWS's AccessDeniedException designation-policy refusal

> _Note: this issue was identified against the code base at commit `e84de4d0232870c597d209c754debe3a70cb9415`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateGovernedTerms

## Description
Cause 1 of 1: associating governed glossary terms with an asset is refused by the emulator for the wrong reason, with the wrong error class and the wrong HTTP status.

AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models AssociateGovernedTerms as PATCH /v2/domains/{domainIdentifier}/entities/{entityType}/{entityIdentifier}/associate-governed-terms with success 200 and an empty output; its modeled errors include AccessDeniedException (client, httpError 403, documented "You do not have sufficient access to perform this action"), ValidationException (400), ResourceNotFoundException (404) and ConflictException (409). Governed-term association on an ASSET entity is gated by the caller's DataZone designation policy, not by whether the referenced glossary term happens to live in a restricted glossary: a caller whose designation policy does not grant the action is refused AccessDeniedException with HTTP 403, x-amzn-errortype: AccessDeniedException, and the message "User is not permitted to perform operation: AssociateGovernedTerms DesignationPolicy does not allow access.". In that message the fixed text is "User is not permitted to perform operation: " ... " DesignationPolicy does not allow access."; the only variable part is the operation name, which is the operation the caller invoked (AssociateGovernedTerms here). It names no principal, domain, asset or glossary term. Recorded behavior for the status/error code/message is taken from the recorded response for this step.

Emulator: the request is refused with HTTP 400 and x-amzn-errortype: ValidationException, carrying the emulator-authored message "GlossaryTerm: <termId> is not in a restricted glossary" (recorded instance: "GlossaryTerm: 0mxxztew10000e is not in a restricted glossary" — the id there is one run's generated value, not part of any requirement). The emulator therefore implements a precondition AWS does not apply (that every governedGlossaryTerms entry must belong to a restricted glossary) and implements no designation-policy authorization at all for this operation, so the authorization layer that actually decides the call is never consulted.

Why: a client that handles AccessDeniedException as the signal that the caller's designation policy must be widened never sees it — it sees a ValidationException instead, a 4xx class that SDK retry/handling logic and error-dispatch code treat as a malformed-request bug on the caller's side. Code branching on the error type (grant a designation vs. fix the request) takes the wrong branch, and anything auditing "who may associate governed terms" on the emulator concludes the operation is governed by glossary restriction state rather than by the caller's designation policy.

Fix: the AssociateGovernedTerms handler's authorization step and its validation in services/service-com-amazonaws-datazone-datazone — the designation-policy check must run before (and instead of) the glossary-restriction precondition, and the refusal must be serialized as the modeled AccessDeniedException (HTTP 403, x-amzn-errortype: AccessDeniedException) with the message form above. The invented "is not in a restricted glossary" ValidationException has no counterpart in AWS and should not be raised for this input.

No open issue carries this step's replay key. The related open issue 20261219T114642Z-datazone-iam-2-net-new-causes-updateproject-ignores.md reports the same class of gap (missing designation/IAM authorization) on UpdateProject only and is grounded in behavioral check ids, not in this fixture step.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

Fixture datazone-asset-governed-terms-associate-disassociate, step task#16, operation AssociateGovernedTerms (verdict: mismatch, affected_count 1):
- status: expected 403, got 400
- $.message: value_mismatch — expected 'User is not permitted to perform operation: AssociateGovernedTerms DesignationPolicy does not allow access.', got 'GlossaryTerm: 0mxxztew10000e is not in a restricted glossary'
- $headers.x-amzn-errortype: shape_mismatch — expected an AccessDeniedException errortype (recorded as <shaped-not-asserted>), got 'ValidationException'

Every other step of this fixture replayed clean, so the emulator does serve the operation; only its refusal path diverges.

Smithy cited: AssociateGovernedTerms — PATCH /v2/domains/{domainIdentifier}/entities/{entityType}/{entityIdentifier}/associate-governed-terms, success 200, required input members domainIdentifier (pattern ^dzd[-_][a-zA-Z0-9_-]{1,36}$), entityIdentifier, entityType (enum GovernedEntityType, values: ASSET), governedGlossaryTerms (list, @length min 1 max 5); errors AccessDeniedException (403), ValidationException (400), ResourceNotFoundException (404), ConflictException (409), UnauthorizedException (401), ThrottlingException (429), InternalServerException (500). AccessDeniedException — structure, errorKind client, httpError 403, required member message, doc "You do not have sufficient access to perform this action."

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and look at fixture datazone-asset-governed-terms-associate-disassociate, step task#16.
3. Manually: CreateDomain (domainVersion V2) and wait AVAILABLE; create a project and an asset type, then CreateAsset in the domain; create a glossary and a glossary term in it (a NON-restricted glossary), under a caller whose designation policy does not grant governed-term association.
4. Call PATCH /v2/domains/{domainId}/entities/ASSET/{assetId}/associate-governed-terms with governedGlossaryTerms=[<that term id>].
5. Observed: HTTP 400, x-amzn-errortype: ValidationException, message 'GlossaryTerm: <termId> is not in a restricted glossary'.
6. Expected: HTTP 403, x-amzn-errortype: AccessDeniedException, message 'User is not permitted to perform operation: AssociateGovernedTerms DesignationPolicy does not allow access.' — the refusal reflects the caller's designation policy, independent of whether the term's glossary is restricted.
7. Re-replay datazone-asset-governed-terms-associate-disassociate#task#16 to confirm the fix.
