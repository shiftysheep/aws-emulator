Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-agent-context-free-text-pattern
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-agent-context-free-text-pattern wellarchitected-agent-context-architecture-overview-length wellarchitected-agent-context-profile-arn-form wellarchitected-agent-generation-scope-pillar-values wellarchitected-lens-share-delete-unmatched-id wellarchitected-profile-share-arn-length-bound
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|CreateAgentContext|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|CreateAgentContext|4xx->4xx|status
Issue-Key: wellarchitected|CreateAgentContext|4xx->4xx|$.ResourceType
Issue-Key: wellarchitected|StartAgentRecommendationGeneration|4xx->4xx|$.ResourceId
Issue-Key: wellarchitected|StartAgentRecommendationGeneration|4xx->4xx|$.ResourceType
Issue-Key: wellarchitected|StartAgentRecommendationGeneration|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|StartAgentRecommendationGeneration|4xx->4xx|status
Issue-Key: wellarchitected|DeleteLensShare|4xx->4xx|$.Message
Issue-Key: wellarchitected|DeleteLensShare|4xx->4xx|$.ResourceId
Issue-Key: wellarchitected|DeleteLensShare|4xx->4xx|$.ResourceType
Issue-Key: wellarchitected|DeleteLensShare|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|DeleteLensShare|4xx->4xx|status
Issue-Key: wellarchitected|CreateProfileShare|4xx->4xx|$.Message
Issue-Key: wellarchitected|CreateProfileShare|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|CreateProfileShare|4xx->4xx|status
Issue-Related: 20261229T140128Z-wellarchitected-validationexception-responses-omit-reason-and-fields-and-reword.md
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 94dbd04fac4549311ed1db249de9cd50eeecff6c

# Missing and malformed resources answer with the wrong status class and error text

> _Note: this issue was identified against the code base at commit `94dbd04fac4549311ed1db249de9cd50eeecff6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAgentContext

## Description
This bundle has 6 causes. Each is a request naming a resource that does not exist (or an identifier the emulator judges malformed) where the emulator answers with a different HTTP status class, a different modelled error, or a differently worded ResourceNotFoundException body than AWS. Smithy: ResourceNotFoundException (httpError 404) requires Message, ResourceId and ResourceType; ValidationException is httpError 400.

Cause 1 of 6 — CreateAgentContext validates the body only AFTER resolving the profile (fixture wellarchitected-agent-context-free-text-pattern, step task#1).
AWS: when a request carries both an unresolvable profileArn and a body field that violates its pattern, AWS answers 400 ValidationException for the FIELD — Message 'One or more fields failed validation', Reason 'FIELD_VALIDATION_FAILED', Fields [{Name: 'content.applicationOverview', Message: 'Value does not match the required format'}]. Field validation precedes resource resolution.
Emulator: answers 404 ResourceNotFoundException ('[ResourceNotFound] No agent profile with ARN <arn> was found in account <account>.', x-amzn-errortype ResourceNotFoundException) and never reports the bad field.
Why: a client gets a not-found error for a request whose real defect is its own payload; retrying against an existing profile then fails again, and the field is never named.
Fix: ordering in the CreateAgentContext handler — run input/content validation before the agent-profile lookup.
Traces: wellarchitected-agent-context-free-text-pattern#task#1 (also #task#3, #task#5, #task#6).

Cause 2 of 6 — CreateAgentContext's profile-not-found body is wrong (fixture wellarchitected-agent-context-architecture-overview-length, step task#1).
AWS: 404 ResourceNotFoundException with Message exactly 'Profile not found' (entirely fixed text, no interpolated values) and ResourceType 'Profile'.
Emulator: same 404 but Message '[ResourceNotFound] No agent profile with ARN <arn> was found in account <account>.' and ResourceType 'AGENT_PROFILE'.
Why: ResourceType is a modelled discriminator clients switch on; 'AGENT_PROFILE' is not a value AWS ever returns here, and the message does not match.
Fix: the ResourceNotFoundException constructed by the CreateAgentContext handler's profile lookup.
Traces: wellarchitected-agent-context-architecture-overview-length#task#1 (also wellarchitected-agent-context-free-text-pattern#task#2/#task#4/#task#7, wellarchitected-agent-context-profile-arn-form#task#2).

Cause 3 of 6 — StartAgentRecommendationGeneration returns 400 instead of 404 for an absent profile (fixture wellarchitected-agent-generation-scope-pillar-values, step task#1).
AWS (recorded behavior only — this operation's modelled error list does not include ResourceNotFoundException, yet the recording shows it): 404 ResourceNotFoundException with Message 'Profile for the generation is missing' (fixed text), ResourceType 'PROFILE', and ResourceId built from the request ARN as '<region>:<accountId>:<profileName>'.
Emulator: 400 ValidationException, x-amzn-errortype ValidationException, Message '[Validation] Value at profileArn failed to satisfy constraint: Member must name an agent profile of account <account>, got <arn>', with ResourceId/ResourceType absent.
Why: the error class is wrong (a client's catch of ResourceNotFoundException never fires) and the 4xx is reported as a malformed request rather than a missing resource.
Fix: StartAgentRecommendationGeneration's profile resolution must raise ResourceNotFoundException with the region:account:name ResourceId instead of folding the lookup into input validation.
Traces: wellarchitected-agent-generation-scope-pillar-values#task#1.

Cause 4 of 6 — DeleteLensShare rejects an upper-case share id instead of reporting it missing (fixture wellarchitected-lens-share-delete-unmatched-id, step task#3).
AWS (recorded behavior only — AWS does not enforce the modelled ShareId pattern at the edge): 404 ResourceNotFoundException with Message '[ResourceNotFound] SHARE with id <shareId> not found' (fixed text '[ResourceNotFound] SHARE with id ' + the id from the request path + ' not found'), ResourceId = the share id as supplied, ResourceType 'SHARE'. Smithy: DeleteLensShare.ShareId @pattern '^[0-9a-f]{32}$'.
Emulator: 400 ValidationException "[Validation] 1 validation error detected: Value '<id>' at 'shareId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9a-f]{32}$", with no ResourceId/ResourceType.
Why: wrong status class and wrong error type for an id AWS simply fails to find.
Fix: DeleteLensShare input handling — do not pattern-gate ShareId ahead of the share lookup; report the miss as ResourceNotFoundException.
Traces: wellarchitected-lens-share-delete-unmatched-id#task#3 (also #task#4).

Cause 5 of 6 — DeleteLensShare's not-found body uses the wrong ResourceType and message (fixture wellarchitected-lens-share-delete-unmatched-id, step task#5).
AWS: 404 with ResourceType 'SHARE' and Message '[ResourceNotFound] SHARE with id <shareId> not found'.
Emulator: ResourceType 'LENS_SHARE' and Message '[ResourceNotFound] No share with ID <shareId> of a lens with alias <lensArn> was found in account <account>.'
Why: ResourceType is a modelled discriminator and the message shape differs, so error-matching clients and recordings diverge.
Fix: the ResourceNotFoundException emitted by DeleteLensShare's share lookup.
Traces: wellarchitected-lens-share-delete-unmatched-id#task#5.

Cause 6 of 6 — an over-long request URI is answered 404 instead of 414 (fixture wellarchitected-profile-share-arn-length-bound, step task#1).
AWS: CreateProfileShare binds ProfileArn into the path (/profiles/{ProfileArn}/shares, @length max 2084). A request whose URI exceeds the service front door's limit is refused before routing with HTTP 414 and the body message 'Request URI too long' (fixed text).
Emulator: routes the request, fails to find the profile and answers 404 ResourceNotFoundException with a message echoing the whole oversized ARN.
Why: 414 is a transport-level refusal a client must not retry or interpret as 'profile absent'; the emulator instead reports a missing resource and reflects a multi-kilobyte identifier back.
Fix: a URI-length limit in the HTTP front door / router, applied before operation dispatch.
Traces: wellarchitected-profile-share-arn-length-bound#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1. Expected vs actual per cause:
1. CreateAgentContext (wellarchitected-agent-context-free-text-pattern#task#1): status expected 400, got 404; $.Message expected 'One or more fields failed validation', got '[ResourceNotFound] No agent profile with ARN arn:aws:wellarchitected:<region>:<acct>:agent-profile/<name> was found in account <acct>.'; $.Fields expected [{'Name':'content.applicationOverview','Message':'Value does not match the required format'}], got None; $.Reason expected 'FIELD_VALIDATION_FAILED', got None; x-amzn-errortype got 'ResourceNotFoundException'.
2. CreateAgentContext (wellarchitected-agent-context-architecture-overview-length#task#1): 404->404; $.Message expected 'Profile not found', got '[ResourceNotFound] No agent profile with ARN ... was found in account ...'; $.ResourceType expected 'Profile', got 'AGENT_PROFILE'.
3. StartAgentRecommendationGeneration (wellarchitected-agent-generation-scope-pillar-values#task#1): status expected 404, got 400; $.Message expected 'Profile for the generation is missing', got '[Validation] Value at profileArn failed to satisfy constraint: Member must name an agent profile of account ...'; $.ResourceId expected '<region>:<acct>:<profileName>', got None; $.ResourceType expected 'PROFILE', got None; x-amzn-errortype got 'ValidationException'.
4. DeleteLensShare (wellarchitected-lens-share-delete-unmatched-id#task#3): status expected 404, got 400; $.Message expected '[ResourceNotFound] SHARE with id <ID> not found', got "[Validation] 1 validation error detected: Value '<ID>' at 'shareId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9a-f]{32}$"; $.ResourceId expected the share id, got None; $.ResourceType expected 'SHARE', got None.
5. DeleteLensShare (wellarchitected-lens-share-delete-unmatched-id#task#5): 404->404; $.ResourceType expected 'SHARE', got 'LENS_SHARE'; $.Message expected '[ResourceNotFound] SHARE with id <id> not found', got '[ResourceNotFound] No share with ID <id> of a lens with alias <lensArn> was found in account <acct>.'
6. CreateProfileShare (wellarchitected-profile-share-arn-length-bound#task#1): status expected 414, got 404; $.Message expected 'Request URI too long', got '[ResourceNotFound] PROFILE with id <2000+ character ARN>'.

## Steps to Reproduce
1. git clone the repo and boot the emulator.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Compare the responses of wellarchitected-agent-context-free-text-pattern#task#1, wellarchitected-agent-context-architecture-overview-length#task#1, wellarchitected-agent-generation-scope-pillar-values#task#1, wellarchitected-lens-share-delete-unmatched-id#task#3 and #task#5, and wellarchitected-profile-share-arn-length-bound#task#1 with the recorded AWS responses.
4. Each diverges in status class, modelled error type, or the ResourceNotFoundException Message/ResourceId/ResourceType as listed in Evidence.
