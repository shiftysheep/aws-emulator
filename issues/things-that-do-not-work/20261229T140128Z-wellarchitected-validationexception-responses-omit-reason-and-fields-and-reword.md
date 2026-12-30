Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-agent-context-architecture-overview-length
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-agent-context-architecture-overview-length wellarchitected-agent-context-profile-arn-form wellarchitected-agent-generation-scope-pillar-values wellarchitected-agent-recommendation-items-page-size-bounds wellarchitected-answer-question-id-length-bound wellarchitected-lens-listing-status-values wellarchitected-lens-share-status-filter-values wellarchitected-notification-listing-bounds wellarchitected-profile-association-arn-form
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|CreateAgentContext|4xx->4xx|$.Fields
Issue-Key: wellarchitected|CreateAgentContext|4xx->4xx|$.Message
Issue-Key: wellarchitected|CreateAgentContext|4xx->4xx|$.Reason
Issue-Key: wellarchitected|StartAgentRecommendationGeneration|4xx->4xx|$.Fields
Issue-Key: wellarchitected|StartAgentRecommendationGeneration|4xx->4xx|$.Message
Issue-Key: wellarchitected|StartAgentRecommendationGeneration|4xx->4xx|$.Reason
Issue-Key: wellarchitected|ListAgentRecommendationItems|4xx->4xx|$.Fields[*].Message
Issue-Key: wellarchitected|ListAgentRecommendationItems|4xx->4xx|$.Message
Issue-Key: wellarchitected|GetAnswer|4xx->4xx|$.Fields
Issue-Key: wellarchitected|GetAnswer|4xx->4xx|$.Message
Issue-Key: wellarchitected|GetAnswer|4xx->4xx|$.Reason
Issue-Key: wellarchitected|ListLenses|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListLenses|4xx->4xx|$.Reason
Issue-Key: wellarchitected|ListLensShares|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListLensShares|4xx->4xx|$.Reason
Issue-Key: wellarchitected|ListNotifications|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListNotifications|4xx->4xx|$.Reason
Issue-Key: wellarchitected|AssociateProfiles|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 94dbd04fac4549311ed1db249de9cd50eeecff6c

# ValidationException responses omit Reason and Fields and reword the message

> _Note: this issue was identified against the code base at commit `94dbd04fac4549311ed1db249de9cd50eeecff6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAgentContext

## Description
This bundle has 8 causes. All of them are 400 ValidationException responses whose HTTP status is right but whose BODY is wrong: wellarchitected renders a field-validation failure in one of two documented envelopes, and the emulator renders neither. On the newer agent/REST operations AWS fills the modelled ValidationException members Message/Reason/Fields; on the older operations AWS leaves Reason empty and embeds a JSON object in Message. The emulator instead emits its own generic constraint prose with Reason always set to FIELD_VALIDATION_FAILED and Fields absent. Smithy: ValidationException (httpError 400) members Message (required), Reason (enum ValidationExceptionReason), Fields (ValidationExceptionFieldList). The open issue '20261120T200450Z-wellarchitected-listanswers-refuses-an-undefined-pillarid-with-a-constant.md' describes the same family for ListAnswers.PillarId but does not cover any of the eight operations below.

Cause 1 of 8 — CreateAgentContext, over-long content.architectureOverview (fixture wellarchitected-agent-context-architecture-overview-length, step task#2).
AWS: 400 ValidationException with Message exactly 'One or more fields failed validation' (entirely fixed text), Reason 'FIELD_VALIDATION_FAILED', and Fields holding one entry whose Name is the dotted path of the offending member (here 'content.architectureOverview', taken from the request) and whose Message is the violation class 'Value is too long'. Smithy: CreateAgentContext.content -> ContextContent, errors include ValidationException httpError 400.
Emulator: 400 with Message "[Validation] 1 validation error detected: Value at 'content.architectureOverview' failed to satisfy constraint: Member must have length less than or equal to 10000"; Reason and Fields absent.
Why: a client that reads ValidationException.Reason or walks Fields to point the user at the bad member gets null and cannot tell which field failed, and the message text does not match AWS's.
Fix: the ValidationException serializer used by the CreateAgentContext handler's input validation — it must populate Reason and Fields and emit the fixed summary message.
Traces: wellarchitected-agent-context-architecture-overview-length#task#2 (also wellarchitected-agent-context-profile-arn-form#task#1).

Cause 2 of 8 — StartAgentRecommendationGeneration, unsupported scope.pillars value (fixture wellarchitected-agent-generation-scope-pillar-values, step task#2).
AWS: 400 ValidationException, Message 'One or more fields failed validation' (fixed), Reason 'FIELD_VALIDATION_FAILED', Fields [{Name: 'scope.pillars', Message: 'Value is invalid'}] where Name is the request member path.
Emulator: 400 with Message '[Validation] [instance value ("SUSTAINABILITY") not found in enum (possible values: ["COST_OPTIMIZATION","SECURITY","RESILIENCE","PERFORMANCE","OPERATIONAL_EXCELLENCE"])]' and no Reason/Fields.
Why: same as cause 1 — the per-field diagnostic the SDK exposes is empty and the summary message differs.
Fix: StartAgentRecommendationGeneration input validation / its ValidationException serializer.
Traces: wellarchitected-agent-generation-scope-pillar-values#task#2.

Cause 3 of 8 — ListAgentRecommendationItems, maxResults below the minimum (fixture wellarchitected-agent-recommendation-items-page-size-bounds, step task#3).
AWS: 400 ValidationException, Message 'One or more fields failed validation', Fields[0].Message 'Value is below the minimum' (fixed text for a range-low violation; Fields[0].Name is the member). Smithy: ListAgentRecommendationItems.maxResults @range min 1 max 1000, default 100.
Emulator: puts its own sentence 'maxResults must be between 1 and 1000.' in BOTH Message (prefixed '[Validation] ') and Fields[0].Message.
Why: clients that classify the violation from Fields[].Message see an unrecognised string instead of AWS's fixed violation class.
Fix: ListAgentRecommendationItems paging-bound validation + the Fields renderer.
Traces: wellarchitected-agent-recommendation-items-page-size-bounds#task#3 (also #task#4).

Cause 4 of 8 — GetAnswer, QuestionId longer than the modelled maximum (fixture wellarchitected-answer-question-id-length-bound, step task#4).
AWS (recorded behavior only — the model's @length is not what AWS enforces here): 400 ValidationException whose Message is '[Validation] No question with ID <questionId> was found in the lens with alias <lensAlias>.' — fixed text '[Validation] No question with ID ', ' was found in the lens with alias ', '.', with questionId and lensAlias taken from the request path — plus Reason 'FIELD_VALIDATION_FAILED' and Fields [{Name: 'QuestionId', Message: <the same sentence without the '[Validation] ' prefix>}]. Smithy: GetAnswer.QuestionId @length min 1 max 128.
Emulator: reports a length-constraint violation instead: "[Validation] 1 validation error detected: Value '<id>' at 'questionId' failed to satisfy constraint: Member must have length less than or equal to 128", with no Reason/Fields.
Why: AWS answers an unknown question id uniformly whether or not it is over 128 characters, so a client that keys off the message/Fields to say 'no such question' misreads this as a client-side length bug.
Fix: GetAnswer's question lookup must run ahead of (and in place of) the generic QuestionId length check, and emit the not-found-question validation envelope.
Traces: wellarchitected-answer-question-id-length-bound#task#4.

Cause 5 of 8 — ListLenses, invalid LensStatus (fixture wellarchitected-lens-listing-status-values, step task#2).
AWS: 400 ValidationException where Reason is EMPTY and the whole diagnostic is embedded in Message as '[Validation] {"message":"[Validation] Invalid LensStatus (allowed values are: ALL, PUBLISHED, DRAFT)","fields":"[{\"Name\":\"LensStatus\",\"Message\":\"Invalid LensStatus (allowed values are: ALL, PUBLISHED, DRAFT)\"}]","reason":"FIELD_VALIDATION_FAILED"}'. Fixed text: the JSON envelope and the sentence 'Invalid LensStatus (allowed values are: ALL, PUBLISHED, DRAFT)'; Smithy LensStatusType values = ALL, DRAFT, PUBLISHED.
Emulator: Message '[Validation] The LensStatusType that was passed in is invalid.' and Reason 'FIELD_VALIDATION_FAILED'.
Why: the message names the shape ('LensStatusType') rather than the request parameter, never lists the accepted values, and sets Reason where AWS leaves it empty, so callers parsing the embedded JSON get nothing.
Fix: ListLenses query-parameter validation / its ValidationException serializer.
Traces: wellarchitected-lens-listing-status-values#task#2 (also #task#3).

Cause 6 of 8 — ListLensShares, invalid Status filter (fixture wellarchitected-lens-share-status-filter-values, step task#3).
AWS: 400 ValidationException with Reason empty and Message '[Validation] {"message":"[Validation] The validation of one or more fields has failed.","fields":"[{\"Name\":\"LensStatus\",\"Message\":\"Invalid Status (allowed values are: PENDING, EXPIRED, ACCEPTED, REJECTED, ASSOCIATING, ASSOCIATED, FAILED)\"}]","reason":"FIELD_VALIDATION_FAILED"}' — note AWS's accepted list for this filter omits REVOKED even though Smithy ShareStatus models it.
Emulator: Message '[Validation] The ShareStatus that was passed in is invalid.', Reason 'FIELD_VALIDATION_FAILED'.
Why: same envelope divergence as cause 5, and the accepted-value list a caller needs is missing.
Fix: ListLensShares Status validation / its ValidationException serializer.
Traces: wellarchitected-lens-share-status-filter-values#task#3.

Cause 7 of 8 — ListNotifications, WorkloadId and ResourceArn both supplied (fixture wellarchitected-notification-listing-bounds, step task#7).
AWS: 400 ValidationException, Reason empty, Message '[Validation] Request can include only one of the following: [WorkloadId, ResourceArn].' (entirely fixed text).
Emulator: Message '[Validation] Only one of WorkloadId or ResourceArn should be specified.' and Reason 'FIELD_VALIDATION_FAILED'.
Why: wording and Reason both diverge; tests and tooling that match the documented sentence fail.
Fix: ListNotifications mutual-exclusion check in its input validation.
Traces: wellarchitected-notification-listing-bounds#task#7.

Cause 8 of 8 — AssociateProfiles, profile ARN failing the ARN pattern (fixture wellarchitected-profile-association-arn-form, step task#4).
AWS: 400 ValidationException whose message quotes the pattern WITHOUT the anchors: '[Validation] [ECMA 262 regex "arn:aws[-a-z]*:wellarchitected:[a-z]{2}(-gov)?-[a-z]+-\\d:\\d{12}:profile/[a-z0-9]+" does not match input string "<arn>"]' — fixed text is the '[ECMA 262 regex ... does not match input string ...]' frame plus the pattern, and the input string is the offending ARN from the request. Smithy: ProfileArn @pattern '^arn:aws[-a-z]*:wellarchitected:[a-z]{2}(-gov)?-[a-z]+-\\d:\\d{12}:profile/[a-z0-9]+$'.
Emulator: emits the same frame but keeps the '^' and '$' anchors in the quoted regex.
Why: the message is byte-compared by clients and recordings; AWS strips the anchors when rendering the pattern.
Fix: the pattern-violation message renderer shared by the ARN validators (strip leading '^' / trailing '$' before interpolating).
Traces: wellarchitected-profile-association-arn-form#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 89.7%, 27 divergence clusters). Per cause, expected vs actual:
1. CreateAgentContext (wellarchitected-agent-context-architecture-overview-length#task#2): 400->400; $.Message expected 'One or more fields failed validation', got "[Validation] 1 validation error detected: Value at 'content.architectureOverview' failed to satisfy constraint: Member must have length less than or equal to 10000"; $.Reason expected 'FIELD_VALIDATION_FAILED', got None; $.Fields expected [{'Name':'content.architectureOverview','Message':'Value is too long'}], got None.
2. StartAgentRecommendationGeneration (wellarchitected-agent-generation-scope-pillar-values#task#2): 400->400; $.Message expected 'One or more fields failed validation', got '[Validation] [instance value ("SUSTAINABILITY") not found in enum ...]'; $.Fields expected [{'Name':'scope.pillars','Message':'Value is invalid'}], got None; $.Reason expected 'FIELD_VALIDATION_FAILED', got None.
3. ListAgentRecommendationItems (wellarchitected-agent-recommendation-items-page-size-bounds#task#3): 400->400; $.Fields[0].Message expected 'Value is below the minimum', got 'maxResults must be between 1 and 1000.'; $.Message expected 'One or more fields failed validation', got '[Validation] maxResults must be between 1 and 1000.'
4. GetAnswer (wellarchitected-answer-question-id-length-bound#task#4): 400->400; $.Message expected '[Validation] No question with ID <id> was found in the lens with alias wellarchitected.', got "[Validation] 1 validation error detected: Value '<id>' at 'questionId' failed to satisfy constraint: Member must have length less than or equal to 128"; $.Fields and $.Reason expected present, got None.
5. ListLenses (wellarchitected-lens-listing-status-values#task#2): 400->400; $.Message expected the embedded-JSON envelope naming 'Invalid LensStatus (allowed values are: ALL, PUBLISHED, DRAFT)', got '[Validation] The LensStatusType that was passed in is invalid.'; $.Reason expected '', got 'FIELD_VALIDATION_FAILED'.
6. ListLensShares (wellarchitected-lens-share-status-filter-values#task#3): 400->400; $.Message expected the embedded-JSON envelope naming 'Invalid Status (allowed values are: PENDING, EXPIRED, ACCEPTED, REJECTED, ASSOCIATING, ASSOCIATED, FAILED)', got '[Validation] The ShareStatus that was passed in is invalid.'; $.Reason expected '', got 'FIELD_VALIDATION_FAILED'.
7. ListNotifications (wellarchitected-notification-listing-bounds#task#7): 400->400; $.Message expected '[Validation] Request can include only one of the following: [WorkloadId, ResourceArn].', got '[Validation] Only one of WorkloadId or ResourceArn should be specified.'; $.Reason expected '', got 'FIELD_VALIDATION_FAILED'.
8. AssociateProfiles (wellarchitected-profile-association-arn-form#task#4): 400->400; $.Message expected the ECMA-262 frame with the UNANCHORED pattern, got the same frame with '^...$'.

## Steps to Reproduce
1. git clone the repo and boot the emulator.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Inspect the responses of: wellarchitected-agent-context-architecture-overview-length#task#2, wellarchitected-agent-generation-scope-pillar-values#task#2, wellarchitected-agent-recommendation-items-page-size-bounds#task#3, wellarchitected-answer-question-id-length-bound#task#4, wellarchitected-lens-listing-status-values#task#2, wellarchitected-lens-share-status-filter-values#task#3, wellarchitected-notification-listing-bounds#task#7, wellarchitected-profile-association-arn-form#task#4.
4. Each returns HTTP 400 with a ValidationException body whose Message text, Reason and Fields differ from the recorded AWS response as listed in Evidence.
