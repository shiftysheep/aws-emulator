Issue-Source: trace-sweep-divergence
Issue-Trace: connecthealth-medical-coding-job-read-validation-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connecthealth-medical-coding-job-read-validation-bounds connecthealth-medical-coding-job-scoped-to-owning-domain connecthealth-medical-coding-job-start-rejects-invalid-context
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: connecthealth|GetMedicalCodingJob|4xx->4xx|$.Message
Issue-Key: connecthealth|GetMedicalCodingJob|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connecthealth|GetMedicalCodingJob|4xx->4xx|status
Issue-Key: connecthealth|StartMedicalCodingJob|4xx->4xx|$.Message
Issue-Key: connecthealth|StartMedicalCodingJob|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connecthealth|StartMedicalCodingJob|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth
Issue-Commit: 4aa668fe860738be6b023610b033a907188163ce

# connecthealth medical-coding runtime endpoint does not ask the domain authorization question: 3 net-new causes answer 400/404 from the handler instead of the 403 authorizer refusal

> _Note: this issue was identified against the code base at commit `4aa668fe860738be6b023610b033a907188163ce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMedicalCodingJob

## Description
3 net-new wire causes in the connecthealth medical-coding runtime endpoint (hostPrefix "runtime."). They share ONE root cause: the authorization layer that resolves the addressed domain BEFORE the request's own values are judged is mounted in front of the patient-insights operations only, so GetMedicalCodingJob and StartMedicalCodingJob fall straight through to their handlers and answer the modelled 400 ValidationException / 404 ResourceNotFoundException where the recorded endpoint answers its own HTTP 403 authorization refusal with a fixed sentence. All three causes must be closed before submitting.

Cause 1 of 3: GetMedicalCodingJob addressed at a domainId OUTSIDE the DomainId shape (e.g. an upper-cased id) is refused with a 400 ValidationException naming the value, instead of the 403 refusal "Domain is not valid.". Fixture connecthealth-medical-coding-job-read-validation-bounds, steps task#3 and task#4.

  AWS: recorded behavior only for the refusal STATUS, code and sentence — the model declares no shape with @httpError 403 for this service. Smithy (services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json, smithy_query query="operation"): GetMedicalCodingJob -> GET /domain/{domainId}/medical-coding-job/{jobId}, success 200, @readonly, endpoint.hostPrefix "runtime."; input domainId -> DomainId (@required, @httpLabel, @length 20..25, pattern ^(hai-|dom-)[a-z0-9]+$), jobId -> JobId (@required, @httpLabel, @length 1..36); errors [AccessDeniedException(401), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400)]. The recording shows the host in front of the operation resolving the domain first and refusing a value it cannot even read as a domain id with HTTP 403, body {"__type":"AccessDeniedException","Message":"Domain is not valid."} and x-amzn-errortype naming that code (the fixture does not assert the code, only the 403 and the sentence). The whole sentence "Domain is not valid." is FIXED text: it has NO variable parts, and in particular it names neither the offending value nor the member it was supplied for.

  Emulator: HTTP 400, x-amzn-errortype: ValidationException, $.Message = "<the requested domainId> is not a valid domain id." — in the replayed step, "DOM-UPPERCASEID000000 is not a valid domain id." (the trailing "(Service: HealthAgent, Status Code: 400, Request ID: ...) (SDK Attempt Count: 1)" is the SDK's own rendering and its request id is a per-run value, not part of the divergence). The authorization layer never runs for this operation, so the boundary/handler refusal of the URI label answers instead.

  Why: a client branching on the status routes a 400 to input correction and a 403 to credential and authorization handling. Against this emulator an unauthorizable domain id is reported as a malformed request, so retry/credential-refresh paths never fire; worse, the emulator's sentence ECHOES the domain id the caller supplied, where the recorded refusal deliberately discloses nothing about the value, so the emulator is an oracle AWS is not.

  Fix: mount the existing authorization wrapper in front of this operation — services/service-com-amazonaws-connecthealth-connecthealth/src/service/authorizer_refusal.rs (DomainAuthorized, refusal_response, DOMAIN_NOT_VALID_MESSAGE, UnresolvedDomain::AccountScoped for the READ path) via Service::override_operation in src/service/mod.rs, ahead of the handler in src/ops/get_medical_coding_job.rs. The module doc of authorizer_refusal.rs (lines 62-69) states the opposite assumption — "The other three operations this model binds to the same hostPrefix — GetMedicalCodingJob, StartMedicalCodingJob and SubmitFeedback — keep their handlers' modelled ResourceNotFoundException ... nothing recorded shows that host asking the AUTHORIZATION question ahead of them" — and these fixtures are the recording that shows it does, at least for the two medical-coding operations; that comment must be corrected with the code.

  Traces: connecthealth-medical-coding-job-read-validation-bounds#task#3 (representative) and #task#4.

Cause 2 of 3: GetMedicalCodingJob addressed at a well-formed domainId that resolves to no live domain of this account in the signed Region is refused with the modelled 404 ResourceNotFoundException naming the id, instead of the 403 refusal "Domain cannot be found for this account.". Fixture connecthealth-medical-coding-job-scoped-to-owning-domain, step task#9.

  AWS: recorded behavior only (same model citation as Cause 1 — ResourceNotFoundException is modelled at 404, and no 403 shape exists). The recording shows the READ path asking two questions in order: is the value a domain id at all, then does it resolve to a live domain this account holds in this Region. An id inside DomainId's shape that resolves to nothing is refused with HTTP 403 and the fixed sentence "Domain cannot be found for this account." — wholly fixed text, naming neither the id nor the account, so a deleted domain, one on its way out and one in another Region are indistinguishable to the caller.

  Emulator: HTTP 404, x-amzn-errortype: ResourceNotFoundException, $.Message = "Domain not found: <domainId>" (replayed: "Domain not found: dom-b36160d64b074179"; the id itself is that run's value). This is the handler's own resolution arm: src/ops/get_medical_coding_job.rs lines 230-237, the else branch of store.live_domain(&region, &input.domain_id), returning ResourceNotFoundException with crate::service::error_detail::domain_not_found_message.

  Why: the 404 tells a client the domain does not exist, where AWS refuses the call at the authorization layer without confirming or denying existence. Cross-account and cross-Region access faults are therefore surfaced as a missing resource: code that treats 404 as "create it / it was deleted" takes the wrong branch, and the emulator leaks the existence state of another account's domain that the fixed sentence is designed to hide.

  Fix: the same wrapper as Cause 1, with UnresolvedDomain::AccountScoped (read path) selecting DOMAIN_NOT_FOUND_FOR_ACCOUNT_MESSAGE. The handler keeps the modelled 404 only for the window the layer cannot cover (a job that does not resolve under a domain that does, and a domain that stops resolving between the door and the handler).

  Traces: connecthealth-medical-coding-job-scoped-to-owning-domain#task#9.

Cause 3 of 3: StartMedicalCodingJob addressed at a well-formed domainId no domain of this service was ever allocated under is refused with the modelled 404 ResourceNotFoundException naming the id, instead of the 403 refusal "Domain is not valid.". Fixture connecthealth-medical-coding-job-start-rejects-invalid-context, step task#4.

  AWS: recorded behavior only. Smithy: StartMedicalCodingJob -> POST /domain/{domainId}/medical-coding-job, success 200, endpoint.hostPrefix "runtime."; input domainId -> DomainId (@required, @httpLabel, @length 20..25, pattern ^(hai-|dom-)[a-z0-9]+$), text @required @sensitive, outputDataConfig @required, clientToken @idempotencyToken; errors [AccessDeniedException(401), ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400)]. The recording shows the START path asking one question MORE than the read path, because a job is WRITTEN under a domain rather than read from one: an id this service never allocated a domain under is no domain to start a job in and takes the FIRST sentence, "Domain is not valid." (fixed text, no variable parts), at HTTP 403 — only an id this service DID allocate and cannot reach now takes "Domain cannot be found for this account.".

  Emulator: HTTP 404, x-amzn-errortype: ResourceNotFoundException, $.Message = "Domain not found: <domainId>" (replayed: "Domain not found: dom-f2d13e6228a27ea9423f"). The start handler's domain-resolution arm answers before any authorization question is asked.

  Why: a caller cannot tell "this id is not a domain of this service, fix the id" from "a domain of mine is gone", and a 404 instead of a 403 again routes an authorization failure into resource-lifecycle handling. Job-submission code that retries on 404 after re-creating a domain will loop against a fabricated id that AWS refuses outright.

  Fix: the same wrapper in front of src/ops/start_medical_coding_job.rs, with UnresolvedDomain::AllocationScoped, whose sentence(allocated) already encodes exactly this split (authorizer_refusal.rs lines 198-221) against crate::state::...::has_allocated_domain. Note the interaction with open issue 20261130T123332Z-connecthealth-deletedomain-a-never-allocated-domainid-is-refused.md, which requires the same allocation ledger for DeleteDomain's refusal arms: it carries neither of these fixture steps, so it does not cover these causes, but a fix here must leave its direction and the already-green DeleteDomain/GetDomain fixture steps intact rather than widening any refusal arm to every unresolvable id.

  Traces: connecthealth-medical-coding-job-start-rejects-invalid-context#task#4.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 18 fixtures replayed, 168 steps, 163 passed, 5 mismatched, 0 errored, 0 blocked, score 97.0%, bootstrap_signal false, emulator_up true (/__admin/health answered 200 and the data listener accepts). 4 divergence clusters, all on service connecthealth; none carries a stub_path and none is owned_by an open issue. Three of those clusters are bundled here.

Cluster 1 — service connecthealth, operation GetMedicalCodingJob, verdict mismatch, divergence_key service=connecthealth|GetMedicalCodingJob|status=403->400|keys=$.Message,$headers.x-amzn-errortype,status; fixture connecthealth-medical-coding-job-read-validation-bounds, step task#3 (affected also task#4):
  status: expected 403, got 400
  $.Message: value_mismatch (expected 'Domain is not valid.', got 'DOM-UPPERCASEID000000 is not a valid domain id. (Service: HealthAgent, Status Code: 400, Request ID: 636065c7-be48-4516-b165-b4633c14343c) (SDK Attempt Count: 1)')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')

Cluster 2 — service connecthealth, operation GetMedicalCodingJob, verdict mismatch, divergence_key service=connecthealth|GetMedicalCodingJob|status=403->404|keys=$.Message,$headers.x-amzn-errortype,status; fixture connecthealth-medical-coding-job-scoped-to-owning-domain, step task#9:
  status: expected 403, got 404
  $.Message: value_mismatch (expected 'Domain cannot be found for this account.', got 'Domain not found: dom-b36160d64b074179')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')

Cluster 3 — service connecthealth, operation StartMedicalCodingJob, verdict mismatch, divergence_key service=connecthealth|StartMedicalCodingJob|status=403->404|keys=$.Message,$headers.x-amzn-errortype,status; fixture connecthealth-medical-coding-job-start-rejects-invalid-context, step task#4:
  status: expected 403, got 404
  $.Message: value_mismatch (expected 'Domain is not valid.', got 'Domain not found: dom-f2d13e6228a27ea9423f')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')

Requirement vs per-run values: the requirements are HTTP 403, the refusal travelling under the body key "Message" with the discriminator the layer names, and the two FIXED sentences "Domain is not valid." and "Domain cannot be found for this account.", each of which has no variable part at all. The domain ids in the quoted actual messages ('DOM-UPPERCASEID000000', 'dom-b36160d64b074179', 'dom-f2d13e6228a27ea9423f'), the request id and the SDK attempt-count suffix are per-run values of those recordings, not part of the contract — the emulator's defect is that it interpolates them into a sentence AWS states without them, and at the wrong status.

Model citations (smithy_query, model_path services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json):
  - GetMedicalCodingJob -> http {GET, /domain/{domainId}/medical-coding-job/{jobId}, code 200}, readonly, endpoint.hostPrefix "runtime."; errors [AccessDeniedException 401, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400].
  - StartMedicalCodingJob -> http {POST, /domain/{domainId}/medical-coding-job, code 200}, endpoint.hostPrefix "runtime."; errors [AccessDeniedException 401, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400].
  - DomainId: @length(20,25), pattern ^(hai-|dom-)[a-z0-9]+$. ResourceNotFoundException/ValidationException/AccessDeniedException each { message: String }, httpError 404/400/401. NO shape in this model carries @httpError 403, which is why the 403 is the front layer's answer and not one of the service's modelled errors.

Code in this checkout:
  - services/service-com-amazonaws-connecthealth-connecthealth/src/service/authorizer_refusal.rs: AUTHORIZER_REFUSAL_STATUS = 403 (line 96), AUTHORIZER_REFUSAL_CODE = "AccessDeniedException" (line 101), AUTHORIZER_DETAIL_KEY = "Message" (line 109), DOMAIN_NOT_VALID_MESSAGE = "Domain is not valid." (line 121), DOMAIN_NOT_FOUND_FOR_ACCOUNT_MESSAGE = "Domain cannot be found for this account." (line 136), UnresolvedDomain::sentence (lines 209-221), DomainAuthorized::refusal (lines 322-335). Module doc lines 62-69 explicitly EXCLUDE GetMedicalCodingJob and StartMedicalCodingJob from this layer on the grounds that nothing recorded shows the question being asked ahead of them; these three clusters are that recording.
  - services/service-com-amazonaws-connecthealth-connecthealth/src/ops/get_medical_coding_job.rs lines 223-237: the unconditional not_found arm on store.live_domain(...) returning ResourceNotFoundException { message: domain_not_found_message(&input.domain_id) }.

Bootstrap gate: get_bootstrap_status() reports service-com-amazonaws-connecthealth-connecthealth under "bootstrapped" with an EMPTY "pending" list, so this fidelity finding is filed rather than deferred.

## Steps to Reproduce
Boot the emulator from this checkout and point a connecthealth (health-agent, sigv4Name health-agent) client at its data listener; the medical-coding operations are served on the "runtime." host prefix.

1. Cause 1 — replay fixture connecthealth-medical-coding-job-read-validation-bounds, steps task#3 and task#4. Equivalently: GET /domain/DOM-UPPERCASEID000000/medical-coding-job/<any jobId> (a domainId outside DomainId's pattern). Expect HTTP 403 with body member "Message" = "Domain is not valid." exactly, naming neither the value nor the member. Observe HTTP 400, x-amzn-errortype ValidationException, Message "DOM-UPPERCASEID000000 is not a valid domain id.".

2. Cause 2 — replay fixture connecthealth-medical-coding-job-scoped-to-owning-domain, step task#9. Equivalently: CreateDomain twice, start a medical coding job in domain A, then GET /domain/<B-or-a-purged-id>/medical-coding-job/<that jobId> so the addressed domainId is well formed but resolves to no live domain the caller can reach. Expect HTTP 403 with Message = "Domain cannot be found for this account." exactly. Observe HTTP 404, ResourceNotFoundException, Message "Domain not found: <domainId>".

3. Cause 3 — replay fixture connecthealth-medical-coding-job-start-rejects-invalid-context, step task#4. Equivalently: POST /domain/dom-f2d13e6228a27ea9423f/medical-coding-job with a valid body, using any id matching @length(20,25) / ^(hai-|dom-)[a-z0-9]+$ that this service never allocated a domain under. Expect HTTP 403 with Message = "Domain is not valid." exactly. Observe HTTP 404, ResourceNotFoundException, Message "Domain not found: dom-f2d13e6228a27ea9423f".

4. Distinguishing control for Cause 3 (must hold after the fix): start the same call against an id this service DID allocate a domain under but can no longer reach (deleted, deleting, or in another Region) — that one takes HTTP 403 with "Domain cannot be found for this account.", not "Domain is not valid.".

5. Positive controls (must stay green): StartMedicalCodingJob in a live domain still answers 200 with jobArn/jobId/creationTime, and GetMedicalCodingJob polls that job to a terminal jobStatus under the SAME domain; a jobId that does not resolve under a domain that DOES resolve still answers the modelled 404 ResourceNotFoundException from the handler.

6. Re-replay the whole wire corpus: all 168 steps of simparity-wire-aws-v1 must pass, including the DeleteDomain/GetDomain steps of connecthealth-domain-lifecycle that are already green.
