Issue-Source: trace-sweep-divergence
Issue-Trace: connect-contact-lens-max-results-range-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-contact-lens-max-results-range-bounds connect-contact-lens-or-conditions-count-not-capped-at-25 connect-contact-lens-segment-list-filter-validation connect-contact-lens-tag-condition-comparison-type-values
Issue-Shape-Id: com.amazonaws.connectcontactlens#AmazonConnectContactLens
Issue-Key: connect-contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|$.resourceId
Issue-Key: connect-contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|$.statusCode
Issue-Key: connect-contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|$.type
Issue-Key: connect-contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|$.Message
Issue-Key: connect-contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect-contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|status
Issue-Key: connect-contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.connectcontactlens#AmazonConnectContactLens
Issue-Trace-Services: com.amazonaws.connectcontactlens#AmazonConnectContactLens
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# Connect Contact Lens error responses diverge: envelope fields missing and OrConditions cap over-enforced

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRealtimeContactAnalysisSegments

## Description
Three distinct causes on connect-contact-lens ListRealtimeContactAnalysisSegments (restJson1, POST /realtime-contact-analysis/analysis-segments). All three concern the error path: the error envelope it serializes, and a modeled list cap it enforces that AWS does not. Each must be closed before submitting.

Cause 1 of 3: ResourceNotFoundException body omits statusCode, type and resourceId.
AWS: recorded behavior only. The Smithy model (ResourceNotFoundException, com.amazonaws.connectcontactlens, errorKind client, httpError 404) declares only the member `Message`, but every recorded 404 for this operation carries a four-member JSON body: `Message` (fixed text 'Real-time contact analysis not found.'), `statusCode` (the numeric HTTP status, 404), `type` (the fixed error-shape name 'ResourceNotFoundException') and `resourceId`, whose fixed text is 'InstanceId: <InstanceId> and ContactId: <ContactId>' with both ids taken verbatim from the request's InstanceId and ContactId members. The ids themselves are per-recording values, not requirements; the template around them is.
Emulator: returns the correct status 404 and the correct `Message`, but the body contains only `Message` - `statusCode`, `type` and `resourceId` are all absent (replay reports '$.statusCode: missing (expected 404, got None)', '$.type: missing (expected ResourceNotFoundException, got None)', '$.resourceId: missing (expected "InstanceId: ... and ContactId: ...", got None)'). 9 replayed steps across 5 fixtures diverge this way.
Why: a client that reads `type` to classify the failure, or `resourceId` to report which instance/contact was not found, sees undefined. Code that branches on the envelope's `type` rather than on the x-amzn-errortype header silently falls through to its unknown-error path, and diagnostics lose the identifiers entirely.
Fix: the error serializer for this service - the component that renders a modeled Connect Contact Lens exception into the restJson1 error body must emit statusCode/type/resourceId alongside Message, with resourceId composed from the request's InstanceId and ContactId.
Traces: connect-contact-lens-max-results-range-bounds#task#1 (representative); also connect-contact-lens-or-conditions-count-not-capped-at-25#task#1, connect-contact-lens-segment-list-filter-validation#task#1, #task#4, #task#6, #task#8, connect-contact-lens-tag-condition-comparison-type-values#task#1, #task#2.

Cause 2 of 3: the 25-item cap on CategoriesAttributeFilter.OrConditions is enforced server-side, which AWS does not do.
AWS: recorded behavior only, and it contradicts the model. The model does carry CategoriesAttributeOrConditionList with @length min 0 max 25, but the recording shows AWS does NOT reject an over-length list: a request carrying 26 OrConditions is accepted into the lookup and fails with HTTP 404, error code ResourceNotFoundException, Message 'Real-time contact analysis not found.' (fixed text) plus the statusCode/type/resourceId members described in Cause 1. In other words the 25-item cap is a client-side/model-only constraint here, not a server-side validation.
Emulator: rejects the request up front with HTTP 400, x-amzn-errortype InvalidRequestException and body message 'Invalid request body: [string "26 items" is too long (length: 8, maximum allowed: 25)]'. Both the status and the error code are wrong, and the message belongs to a validation AWS never performs.
Why: a client that legitimately sends more than 25 OrConditions - which AWS accepts - gets a hard 400 InvalidRequestException instead of reaching the contact lookup. Retry and error-classification logic keyed on ResourceNotFoundException versus InvalidRequestException takes the opposite branch, and the caller is told its request was malformed when it was not.
Fix: the operation's request validation - drop server-side enforcement of the OrConditions list length and let the request reach the handler's contact lookup.
Traces: connect-contact-lens-or-conditions-count-not-capped-at-25#task#2 (representative); also connect-contact-lens-segment-list-filter-validation#task#7, #task#10.

Cause 3 of 3: the same spurious OrConditions cap contaminates an otherwise-correct 400 body.
AWS: recorded behavior only. When the filter carries a genuinely invalid value (a tag key that is the empty string, violating TagKey @length min 1) together with more than 25 OrConditions, AWS reports ONLY the genuine violation: HTTP 400 with body member `message` = 'Invalid request body: [string "" is too short (length: 0, required minimum: 1)]'. The bracketed list is the set of real violations; the over-length OrConditions list is not one of them, consistent with Cause 2.
Emulator: returns the right status 400 but appends a second clause for the cap it should not be enforcing: 'Invalid request body: [string "" is too short (length: 0, required minimum: 1), string "26 items" is too long (length: 8, maximum allowed: 25)]'.
Why: a client that parses or surfaces the violation list sees a fabricated second violation and may report a field as invalid that AWS accepts; tests that assert on the message text fail against the emulator.
Fix: same component as Cause 2 - the operation's request validation; once the OrConditions length check is removed the violation list matches.
Traces: connect-contact-lens-or-conditions-count-not-capped-at-25#task#3 (representative); also connect-contact-lens-segment-list-filter-validation#task#2, connect-contact-lens-tag-condition-comparison-type-values#task#3, #task#4.

## Evidence
Cause 1 - fixture connect-contact-lens-max-results-range-bounds, step task#1, verdict mismatch. Status expected 404, actual 404 (correct). Body diff: $.statusCode missing (expected 404, got None); $.type missing (expected 'ResourceNotFoundException', got None); $.resourceId missing (expected 'InstanceId: <InstanceId> and ContactId: <ContactId>', got None). Cluster of 9 steps, divergence_key service=connect-contact-lens|ListRealtimeContactAnalysisSegments|status=404->404|keys=$.resourceId,$.statusCode,$.type.

Cause 2 - fixture connect-contact-lens-or-conditions-count-not-capped-at-25, step task#2. Expected: status 404, $.Message 'Real-time contact analysis not found.', $.type 'ResourceNotFoundException', $.statusCode 404, $.resourceId 'InstanceId: ... and ContactId: ...'. Actual: status 400, header x-amzn-errortype 'InvalidRequestException', $.Message 'Invalid request body: [string "26 items" is too long (length: 8, maximum allowed: 25)]', no statusCode/type/resourceId. Cluster of 4 steps.

Cause 3 - fixture connect-contact-lens-or-conditions-count-not-capped-at-25, step task#3. Status 400 both sides. Expected $.message 'Invalid request body: [string "" is too short (length: 0, required minimum: 1)]'; actual 'Invalid request body: [string "" is too short (length: 0, required minimum: 1), string "26 items" is too long (length: 8, maximum allowed: 25)]'. Cluster of 5 steps.

Model references used: smithy_query operation=ListRealtimeContactAnalysisSegments and closure on services/service-com-amazonaws-connectcontactlens-amazonconnectcontactlens/smithy-model/com-amazonaws-connectcontactlens-amazonconnectcontactlens.json - errors AccessDeniedException(403)/InternalServiceException(500)/InvalidRequestException(400)/ResourceNotFoundException(404)/ThrottlingException(429); ResourceNotFoundException members = {Message}; CategoriesAttributeOrConditionList @length min 0 max 25; TagKey @length min 1 max 128.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus against the built emulator (trace set simparity-wire-aws-v1).
2. Cause 1: replay connect-contact-lens-max-results-range-bounds step task#1 - POST /realtime-contact-analysis/analysis-segments for an InstanceId/ContactId that does not exist. Observe status 404 with a body containing only Message; expected additionally statusCode=404, type='ResourceNotFoundException', resourceId='InstanceId: <InstanceId> and ContactId: <ContactId>'.
3. Cause 2: replay connect-contact-lens-or-conditions-count-not-capped-at-25 step task#2 - same operation with ListFilter.CategoriesAttributeFilter.OrConditions carrying 26 entries and an unknown contact. Observe 400 InvalidRequestException about the 25-item maximum; expected 404 ResourceNotFoundException 'Real-time contact analysis not found.'.
4. Cause 3: replay connect-contact-lens-or-conditions-count-not-capped-at-25 step task#3 - 26 OrConditions plus an empty TagKey. Observe the 400 body listing both violations; expected only the empty-string-too-short violation.
