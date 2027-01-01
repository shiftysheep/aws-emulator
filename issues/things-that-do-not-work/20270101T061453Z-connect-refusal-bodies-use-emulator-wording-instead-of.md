Issue-Source: trace-sweep-divergence
Issue-Trace: connect-task-template-lifecycle
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-task-template-lifecycle connect-user-sign-out-all-sessions connect-view-saved-lifecycle-on-own-instance
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|CreateTaskTemplate|4xx->4xx|$.Message
Issue-Key: connect|CreateTaskTemplate|4xx->4xx|$.PropertyList[*].Message
Issue-Key: connect|CreateTaskTemplate|4xx->4xx|$.PropertyList[*].PropertyPath
Issue-Key: connect|DeleteAllEntitySessions|4xx->4xx|$.message
Issue-Key: connect|DeleteAllEntitySessions|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connect|CreateView|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: c8296fb3c5a333fcafe1babb3d621cc3b6b9d44d

# connect refusal bodies use emulator wording instead of the service's own validation and duplicate-name text

> _Note: this issue was identified against the code base at commit `c8296fb3c5a333fcafe1babb3d621cc3b6b9d44d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTaskTemplate

## Description
Three causes in the connect crate, all refusals whose status is right but whose body is the emulator's generic validation/conflict wording rather than the text (and, on one, the error type) the service returns. A fixer must close all THREE before submitting.

Cause 1 of 3 - CreateTaskTemplate's PropertyValidationException carries the generic constraint sentence in both Message and PropertyList, and its PropertyPath omits the '$.' root prefix.
AWS: Smithy (services/service-com-amazonaws-connect-amazonconnectservice): CreateTaskTemplate -> PUT /instance/{InstanceId}/task/template; modeled client errors InvalidParameterException(400), PropertyValidationException(@httpError 400), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429). PropertyValidationException carries a required Message plus PropertyList of PropertyValidationExceptionProperty{PropertyPath (required, documented as 'The full property path'), Reason (required), Message (required, 'A message describing why the property is not valid')}. Constraints.RequiredFields (TaskTemplateConstraints) lists the fields agents must fill, and a field whose Type is NAME must be required, so a template whose NAME field is absent from RequiredFields is refused 400 PropertyValidationException with the envelope Message 'Invalid task template property found' - fixed text, naming no member - and one PropertyList entry whose Message is 'Field with Type NAME must be a required field.' and whose PropertyPath is the FULL JSONPath '$.Constraints.RequiredFields', i.e. rooted at '$.'. The only variable part is the field type named in the entry message, taken from the offending field in the request.
Emulator: answers 400 (correct status) but puts its own one-line sentence 'The field of type NAME must be included in RequiredFields' in BOTH the envelope Message and the PropertyList entry Message, and emits the PropertyPath as 'Constraints.RequiredFields' with no '$.' root. Replay reports three value mismatches on one step.
Why: the envelope Message is the only place a caller learns that a PROPERTY-level report follows; collapsing it into the per-property sentence makes the two indistinguishable, and a client that de-duplicates by comparing envelope and entry text drops the entry. The unrooted PropertyPath is not a resolvable JSONPath: form renderers and IaC providers that map PropertyPath back to the submitted document to highlight the bad field fail to match 'Constraints.RequiredFields' against a document addressed from '$', so the error is reported against the whole request instead of the field.
Fix: the connect crate's CreateTaskTemplate validation and its PropertyValidationException serializer - emit the fixed envelope Message 'Invalid task template property found', keep the per-property explanation in the PropertyList entry using the service's wording, and build PropertyPath as a '$.'-rooted full path.
Traces: connect-task-template-lifecycle#task#6.

Cause 2 of 3 - DeleteAllEntitySessions refuses a bad EntityType with a ValidationException enum constraint report instead of the service's 'Invalid request body'.
AWS: Smithy (same model): DeleteAllEntitySessions -> POST /auth/sessions/delete-all-entity-sessions; required body members InstanceId (@length 1..100), EntityId (@length 1..256) and EntityType (enum SessionEntityType, whose only value is USER). Its modeled client errors are AccessDeniedException(403), InvalidParameterException(400), InvalidRequestException(@httpError 400), ResourceNotFoundException(404) and ThrottlingException(429) - ValidationException is NOT among them. A body whose EntityType is not USER is refused HTTP 400 with message 'Invalid request body' (entirely fixed text - it names no member and echoes no submitted value) under one of the operation's own modeled error types; the recording asserts the x-amzn-errortype header is present and shaped, and replay flags the emulator's value as a shape mismatch, so the type the emulator emits is not the one recorded.
Emulator: answers 400 with x-amzn-errortype: ValidationException and the framework's generic constraint report "1 validation error detected: Value at 'entityType' failed to satisfy constraint: Member must satisfy enum value set: [USER]".
Why: ValidationException is not in this operation's error set, so SDK clients deserialize it as an unmodeled/unknown error - error-handling code that catches InvalidRequestException/InvalidParameterException misses it entirely and the failure escapes as a generic service exception. The echoed lower-camel member name 'entityType' also does not match the modeled member 'EntityType', so callers that parse the member out of the message to re-key their retry look up a field that does not exist.
Fix: the connect crate's DeleteAllEntitySessions handler/validation - refuse a non-USER EntityType (and other malformed bodies) with the operation's own modeled 400 error carrying the fixed text 'Invalid request body', rather than letting the shared enum-constraint validator author the response.
Traces: connect-user-sign-out-all-sessions#task#10.

Cause 3 of 3 - CreateView's duplicate-name 409 carries the generic DuplicateResourceException doc sentence instead of the view-specific message.
AWS: Smithy (same model): CreateView -> PUT /views/{InstanceId}; modeled client errors include DuplicateResourceException(@httpError 409) and ResourceInUseException(409). When a view with the requested Name already exists in the instance, AWS refuses HTTP 409 with message 'View name already exists for the instance' - entirely fixed text, naming neither the view nor the instance.
Emulator: answers 409 (correct status) with message 'A resource with the specified name already exists.', which is verbatim the DuplicateResourceException shape's DOC string - i.e. the serializer falls back to the modeled documentation instead of the operation's refusal text.
Why: the message is the only part of the 409 telling a caller WHICH namespace the collision is in; the generic sentence reads as a collision on any resource type, so a client reconciling views cannot distinguish a view-name clash (resolve by renaming or reading the existing view) from an unrelated conflict, and operators debugging from logs get no indication the conflict was a view at all.
Fix: the connect crate's CreateView handler and the connect error serializer - give the view-name collision its own refusal text instead of defaulting DuplicateResourceException to the shape documentation.
Traces: connect-view-saved-lifecycle-on-own-instance#task#8.

Related but NOT covering these: open issue 20261229T022323Z-connect-getmetricdatav2-and-stopcontactmediaprocessing-refusals-carry-wrong-status.md reports the same class of defect on GetMetricDataV2/StopContactMediaProcessing but owns only those replay keys and does not touch these operations.

## Evidence
Replay of trace set simparity-wire-aws-v1, service=connect, emulator_up=true. Three net-new divergence clusters, 3 recorded steps:

1) divergence key service=connect|CreateTaskTemplate|status=400->400|keys=$.Message,$.PropertyList[0].Message,$.PropertyList[0].PropertyPath - connect-task-template-lifecycle#task#6, expected 400, actual 400:
     $.Message: value_mismatch
       expected 'Invalid task template property found'
       got      'The field of type NAME must be included in RequiredFields'
     $.PropertyList[0].Message: value_mismatch
       expected 'Field with Type NAME must be a required field.'
       got      'The field of type NAME must be included in RequiredFields'
     $.PropertyList[0].PropertyPath: value_mismatch
       expected '$.Constraints.RequiredFields'
       got      'Constraints.RequiredFields'
   Anatomy: the envelope Message is wholly fixed text; the entry Message's variable part is the field type ('NAME') taken from the offending request field; PropertyPath is a '$.'-rooted full path into the submitted document.

2) divergence key service=connect|DeleteAllEntitySessions|status=400->400|keys=$.message,$headers.x-amzn-errortype - connect-user-sign-out-all-sessions#task#10, expected 400, actual 400:
     $.message: value_mismatch
       expected 'Invalid request body'
       got      "1 validation error detected: Value at 'entityType' failed to satisfy constraint: Member must satisfy enum value set: [USER]"
     $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')
   Anatomy: 'Invalid request body' is entirely fixed text, with no request-derived part.

3) divergence key service=connect|CreateView|status=409->409|keys=$.message - connect-view-saved-lifecycle-on-own-instance#task#8, expected 409, actual 409:
     $.message: value_mismatch
       expected 'View name already exists for the instance'
       got      'A resource with the specified name already exists.'
   Anatomy: entirely fixed text; 'A resource with the specified name already exists.' is the DuplicateResourceException shape's documentation string.

No cluster in this bundle carries a stub_path or an owned_by.

## Steps to Reproduce
Cause 1 (connect-task-template-lifecycle#task#6):
1. Boot the emulator; bring up connect.
2. PUT /instance/{InstanceId}/task/template (CreateTaskTemplate) with a Fields entry of Type NAME and a Constraints.RequiredFields list that does NOT include that field.
3. Expect 400 PropertyValidationException with Message 'Invalid task template property found' and PropertyList[0] = {PropertyPath '$.Constraints.RequiredFields', Message 'Field with Type NAME must be a required field.'}.
4. Observe Message and PropertyList[0].Message both set to 'The field of type NAME must be included in RequiredFields' and PropertyPath 'Constraints.RequiredFields'.

Cause 2 (connect-user-sign-out-all-sessions#task#10):
1. POST /auth/sessions/delete-all-entity-sessions with a valid InstanceId and EntityId and an EntityType other than USER.
2. Expect 400 with message 'Invalid request body' under one of the operation's modeled error types.
3. Observe 400 with x-amzn-errortype ValidationException and "1 validation error detected: Value at 'entityType' failed to satisfy constraint: Member must satisfy enum value set: [USER]".

Cause 3 (connect-view-saved-lifecycle-on-own-instance#task#8):
1. PUT /views/{InstanceId} (CreateView) with Status SAVED, a valid Content and a Name.
2. Repeat the identical CreateView with the same Name.
3. Expect 409 with message 'View name already exists for the instance'.
4. Observe 409 with 'A resource with the specified name already exists.'
