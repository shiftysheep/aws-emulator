Issue-Source: trace-sweep-divergence
Issue-Trace: contact-lens-and-condition-tag-value-length-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: contact-lens-and-condition-tag-value-length-bounds contact-lens-contact-id-length-bounds contact-lens-tag-condition-value-required
Issue-Shape-Id: com.amazonaws.connectcontactlens#AmazonConnectContactLens
Issue-Key: contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|$.resourceId
Issue-Key: contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|$.statusCode
Issue-Key: contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|$.type
Issue-Key: contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|$.message
Issue-Key: contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|status
Issue-Key: contact-lens|ListRealtimeContactAnalysisSegments|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.connectcontactlens#AmazonConnectContactLens
Issue-Trace-Services: com.amazonaws.connectcontactlens#AmazonConnectContactLens
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# contact-lens ListRealtimeContactAnalysisSegments diverges on error envelope, validation order and missing TagCondition value check

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRealtimeContactAnalysisSegments

## Description
Three distinct causes on the contact-lens endpoint (endpointPrefix 'contact-lens' of Connect Contact Lens, restJson1, POST /realtime-contact-analysis/analysis-segments). Each must be closed before submitting.

Cause 1 of 3: ResourceNotFoundException body omits statusCode, type and resourceId.
AWS: recorded behavior only. The Smithy model's ResourceNotFoundException (errorKind client, httpError 404) declares only `Message`, yet every recorded 404 on this endpoint carries four members: `Message` (fixed text 'Real-time contact analysis not found.'), `statusCode` (the numeric HTTP status, 404), `type` (the fixed error-shape name 'ResourceNotFoundException') and `resourceId`, whose fixed text is 'InstanceId: <InstanceId> and ContactId: <ContactId>' with both ids taken from the request. The ids in any one recording are per-run values filling that template, not requirements.
Emulator: status 404 and `Message` are correct, but statusCode, type and resourceId are all absent ('$.statusCode: missing (expected 404, got None)', '$.type: missing (expected ResourceNotFoundException, got None)', '$.resourceId: missing'). 6 replayed steps across 3 fixtures diverge this way.
Why: clients classifying the failure from the envelope's `type`, or reporting which instance/contact was missing from `resourceId`, read undefined and fall through to an unknown-error path.
Fix: the error serializer for this service - rendering a modeled exception into the restJson1 error body must emit statusCode/type/resourceId alongside Message, resourceId composed from the request's InstanceId and ContactId.
Traces: contact-lens-and-condition-tag-value-length-bounds#task#1 (representative); also contact-lens-and-condition-tag-value-length-bounds#task#2, contact-lens-contact-id-length-bounds#task#1, #task#3, contact-lens-tag-condition-value-required#task#1.

Cause 2 of 3: request authorization is evaluated after body validation, so an auth rejection is reported as a body-constraint 400.
AWS: recorded behavior only. For a request whose ContactId exceeds the modeled ContactId @length max 256 (257 characters) AWS answers HTTP 401 with body message 'Unauthorized' - fixed text, no variable part. AWS settles the request's authorization before it ever reports member-level length violations, so the length violation is never surfaced for this request.
Emulator: answers HTTP 400 with header x-amzn-errortype 'InvalidRequestException' and body message 'Invalid request body: [string "<the 257-character ContactId>" is too long (length: 257, maximum allowed: 256)]' - i.e. it runs body validation first and never reaches the authorization decision. The 257-character value is this recording's filler for the template; the divergence is the status/code, not that value.
Why: a client receives 400 InvalidRequestException where AWS returns 401, so credential-refresh and re-sign logic keyed on 401 never fires and the caller is told to fix its request body instead of its credentials. It also leaks a validation verdict on a request AWS refuses to inspect.
Fix: the operation's handler - evaluate authorization before member-constraint validation, so an unauthorized request yields 401 'Unauthorized' regardless of body contents.
Traces: contact-lens-contact-id-length-bounds#task#2 (representative, single-step cluster).

Cause 3 of 3: a TagCondition missing its required value is not rejected; the request falls through to the contact lookup.
AWS: recorded behavior only (the model marks TagValue optional, @length min 0 max 256, so the requirement is not expressible there). A ListFilter whose TagCondition omits the value AWS requires is rejected before any lookup: HTTP 400, error code InvalidRequestException, body `Message` = 'Bad request.' - entirely fixed text, with statusCode=400 and type='InvalidRequestException' in the envelope per Cause 1.
Emulator: accepts the filter, proceeds to the contact lookup and returns HTTP 404 with x-amzn-errortype 'ResourceNotFoundException' and Message 'Real-time contact analysis not found.' - the wrong status and the wrong error class for a malformed filter.
Why: the caller is told the contact does not exist when in fact its filter was invalid, so it retries against other contacts or treats a permanent request defect as a transient/absent-resource condition instead of correcting the filter. Classification keyed on InvalidRequestException versus ResourceNotFoundException takes the opposite branch.
Fix: the operation's validation - reject a TagCondition lacking its required value with 400 InvalidRequestException 'Bad request.' before the handler performs the contact lookup.
Traces: contact-lens-tag-condition-value-required#task#2 (representative, single-step cluster).

Note: no open issue covers any of these - list_existing_issues returned nothing for 'contact-lens' or 'bootstrap-connect'.

## Evidence
Cause 1 - fixture contact-lens-and-condition-tag-value-length-bounds, step task#1, verdict mismatch. Status expected 404, actual 404. Body diff: $.statusCode missing (expected 404, got None); $.type missing (expected 'ResourceNotFoundException', got None); $.resourceId missing (expected 'InstanceId: <InstanceId> and ContactId: <ContactId>', got None). Cluster of 6 steps; divergence_key service=contact-lens|ListRealtimeContactAnalysisSegments|status=404->404|keys=$.resourceId,$.statusCode,$.type.

Cause 2 - fixture contact-lens-contact-id-length-bounds, step task#2. Expected status 401 with $.message 'Unauthorized'. Actual status 400, header x-amzn-errortype 'InvalidRequestException', $.message 'Invalid request body: [string "<257-char ContactId>" is too long (length: 257, maximum allowed: 256)]'. divergence_key ...|status=401->400|keys=$.message,$headers.x-amzn-errortype,status.

Cause 3 - fixture contact-lens-tag-condition-value-required, step task#2. Expected status 400, $.Message 'Bad request.', $.type 'InvalidRequestException', $.statusCode 400. Actual status 404, header x-amzn-errortype 'ResourceNotFoundException', $.Message 'Real-time contact analysis not found.', no statusCode/type. divergence_key ...|status=400->404|keys=$.Message,$.statusCode,$.type,$headers.x-amzn-errortype,status.

Model references used: smithy_query service_info + operation + closure on services/service-com-amazonaws-connectcontactlens-amazonconnectcontactlens/smithy-model/com-amazonaws-connectcontactlens-amazonconnectcontactlens.json - sdkId 'Connect Contact Lens', endpointPrefix 'contact-lens', protocol restJson1; ContactId @length min 1 max 256 pattern \S; TagValue @length min 0 max 256; ResourceNotFoundException members = {Message}, httpError 404; InvalidRequestException httpError 400.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus against the built emulator (trace set simparity-wire-aws-v1).
2. Cause 1: replay contact-lens-and-condition-tag-value-length-bounds step task#1 - POST /realtime-contact-analysis/analysis-segments for a non-existent InstanceId/ContactId. Observe a 404 body carrying only Message; expected statusCode=404, type='ResourceNotFoundException' and resourceId='InstanceId: <InstanceId> and ContactId: <ContactId>' as well.
3. Cause 2: replay contact-lens-contact-id-length-bounds step task#2 - same operation with a 257-character ContactId. Observe 400 InvalidRequestException reporting the length violation; expected 401 with message 'Unauthorized'.
4. Cause 3: replay contact-lens-tag-condition-value-required step task#2 - same operation with a ListFilter TagCondition that omits its required value. Observe 404 ResourceNotFoundException 'Real-time contact analysis not found.'; expected 400 InvalidRequestException 'Bad request.'.
