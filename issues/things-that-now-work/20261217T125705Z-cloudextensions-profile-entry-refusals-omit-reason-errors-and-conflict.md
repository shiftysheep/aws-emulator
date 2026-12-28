Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-entry-execution-role-grammar
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-entry-execution-role-grammar cloudextensions-profile-entry-grammar-and-tag-limits cloudextensions-profile-entry-lifecycle cloudextensions-profile-entry-tags-and-settings-update cloudextensions-profile-update-and-pinned-extension-release
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|UpdateProfileEntry|4xx->4xx|$.errors
Issue-Key: cloudextensions|UpdateProfileEntry|4xx->4xx|$.message
Issue-Key: cloudextensions|UpdateProfileEntry|4xx->4xx|$.reason
Issue-Key: cloudextensions|CreateProfileEntry|4xx->4xx|$.message
Issue-Key: cloudextensions|CreateProfileEntry|4xx->4xx|$.conflict.dependencyState
Issue-Key: cloudextensions|GetProfileEntry|4xx->4xx|$.message
Issue-Key: cloudextensions|GetProfileEntry|4xx->4xx|$.resourceType
Issue-Related: 20261216T193856Z-cloudextensions-error-bodies-diverge-wrong-summary-text-missing-reason.md
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Profile entry refusals omit reason, errors and conflict detail and misword not-found

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProfileEntry

## Description
Refusals raised on the profile-entry operations carry the wrong body: field-level ValidationExceptions lose the @required reason and the errors detail and substitute a generic constraint sentence for AWS's summary, ConflictException loses its conflict detail, and ResourceNotFoundException uses the shape's documentation sentence as its message and names the wrong resourceType. Five causes, all on cloudextensions. Related open issue, which covers DIFFERENT operations and does NOT carry these replay keys: 20261216T193856Z-cloudextensions-error-bodies-diverge-wrong-summary-text-missing-reason.md.

Cause 1 of 5: UpdateProfileEntry executionRole pattern refusal loses message, reason and errors.
AWS: HTTP 400 ValidationException whose message is the fixed summary 'Invalid request' (Smithy: "A short summary that is the same for every ValidationException. Read reason and errors for the details."), whose reason is 'FIELD_VALIDATION_FAILED' (@required, ValidationExceptionReason) and whose errors carries one entry [{fieldConstraint: {field: 'executionRole', constraint: 'regexp(<the member's pattern>)', value: <the ARN from the request>}}] - field is the dotted path of the offending member, constraint names the modelled pattern and value echoes the request's value.
Emulator: 400 with a body consisting only of a generic message of the form "1 validation error detected: Value '<value>' at 'executionRole' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>", with NO reason and NO errors.
Why: reason is @required on the shape, so a strict client fails to deserialize the refusal, and the machine-readable classification the shape's own documentation tells the caller to read is unavailable.
Fix: the UpdateProfileEntry validation path must raise the modelled ValidationException (summary message + reason FIELD_VALIDATION_FAILED + one fieldConstraint) rather than a bare generic message.
Traces: cloudextensions-profile-entry-execution-role-grammar#task#4.

Cause 2 of 5: the same loss on CreateProfileEntry's executionRole pattern.
AWS: 400, message 'Invalid request', reason 'FIELD_VALIDATION_FAILED', errors [{fieldConstraint: {field: 'executionRole', constraint: 'regexp(^arn:[a-z0-9-]+:iam:[a-z0-9-]*:[0-9]{0,12}:role/[a-zA-Z0-9/_+=,.@-]+$)', value: <the ARN from the request>}}].
Emulator: the same generic single-message body, no reason, no errors.
Why: as cause 1.
Fix: as cause 1, on the create path.
Traces: cloudextensions-profile-entry-grammar-and-tag-limits#task#8.

Cause 3 of 5: ConflictException on a duplicate entry loses conflict.dependencyState.
AWS: HTTP 409 ConflictException {message @required, conflict}; conflict is a union with exactly one member set, and for an extension already present in the profile that member is dependencyState: DependencyStateConflict {dependency, identifier, state, problem} - dependency names the dependent resource type ('ProfileEntry'), identifier the id of the entry that already holds it, and problem the machine-readable cause ('EXTENSION_ALREADY_IN_PROFILE').
Emulator: answers 409 but the body has no conflict member at all, so nothing identifies what the request collided with.
Why: a caller that reconciles profile entries cannot tell an "already exists" conflict from any other 409 and cannot find the existing entry's id to adopt it, so the idempotent-create pattern breaks.
Fix: the CreateProfileEntry conflict path must populate Conflict::dependencyState with the dependency, the conflicting entry's identifier and the problem token.
Traces: cloudextensions-profile-entry-lifecycle#task#3.

Cause 4 of 5: GetProfileEntry not-found uses the doc sentence and the wrong resourceType.
AWS: HTTP 404 ResourceNotFoundException with the fixed summary message 'Resource cannot be found' (Smithy: "A short summary that is the same for every ResourceNotFoundException. Read resourceType and identifier for the details."), resourceType 'Entry' for a profile entry (recorded behavior; the model documents resourceType only as "The type of resource that was not found") and identifier echoing the looked-up id from the request.
Emulator: 404 whose message is the shape's @documentation sentence 'The specified resource does not exist or the caller does not have permission to access it.' and whose resourceType is 'ProfileEntry'.
Why: the message and resourceType are requirements of the error class, so a client or test that recognises a not-found entry by either sees an unknown refusal.
Fix: the refusal constructors in the service's state module - the not-found summary constant and the resource-type token the entry lookup passes.
Traces: cloudextensions-profile-entry-lifecycle#task#7 (cluster also covers cloudextensions-profile-entry-tags-and-settings-update#task#17).

Cause 5 of 5: the same not-found summary after an entry is deleted.
AWS: as cause 4 - 404 with message 'Resource cannot be found'.
Emulator: the documentation sentence again.
Why: as cause 4; the delete-then-read probe that confirms removal gets an unrecognised message.
Fix: as cause 4 (summary constant).
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#18.

## Evidence
Replay of trace set simparity-wire-aws-v1, 5 divergence clusters, verdict=mismatch, status matched in all five:
- cloudextensions-profile-entry-execution-role-grammar#task#4 UpdateProfileEntry 400/400: $.reason missing (expected 'FIELD_VALIDATION_FAILED'); $.errors missing (expected [{fieldConstraint: {constraint: 'regexp(^arn:[a-z0-9-]+:iam:[a-z0-9-]*:[0-9]{0,12}:role/[a-zA-Z0-9/_+=,.@-]+$)', field: 'executionRole', value: <request ARN>}}]); $.message expected 'Invalid request', got "1 validation error detected: Value '<arn>' at 'executionRole' failed to satisfy constraint: Member must satisfy regular expression pattern: ...".
- cloudextensions-profile-entry-grammar-and-tag-limits#task#8 CreateProfileEntry 400/400: identical loss of $.message, $.reason and $.errors.
- cloudextensions-profile-entry-lifecycle#task#3 CreateProfileEntry 409/409: $.conflict.dependencyState missing (expected {'dependency': 'ProfileEntry', 'identifier': <existing entry id>, 'problem': 'EXTENSION_ALREADY_IN_PROFILE'}).
- cloudextensions-profile-entry-lifecycle#task#7 GetProfileEntry 404/404: $.message expected 'Resource cannot be found', got 'The specified resource does not exist or the caller does not have permission to access it.'; $.resourceType expected 'Entry', got 'ProfileEntry' (affected_count 2, also cloudextensions-profile-entry-tags-and-settings-update#task#17).
- cloudextensions-profile-update-and-pinned-extension-release#task#18 GetProfileEntry 404/404: $.message expected 'Resource cannot be found', got the documentation sentence.
Smithy (services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json): ValidationException {message @required, reason @required, errors}; ConflictException httpError 409 {message @required, conflict: Conflict union with dependencyState -> DependencyStateConflict{dependency, identifier, state, problem}}; ResourceNotFoundException httpError 404 {message @required, resourceType, identifier}; UpdateProfileEntryInput.executionRole targets ClearableRoleArn, CreateProfileEntryInput.executionRole targets RoleArn.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. POST /profiles/{profileIdentifier}/entries with an executionRole that is a well-formed IAM user ARN rather than a role ARN, and PATCH an existing entry with the same value - both 400 bodies carry only a generic constraint message, with no reason and no errors.
3. POST the same extensionIdentifier into a profile that already has an entry for it - the 409 body has no conflict member.
4. GET /profiles/{profileIdentifier}/entries/{unknown-identifier}, and GET an entry after deleting it - the 404 message is the shape's documentation sentence instead of 'Resource cannot be found', and resourceType is 'ProfileEntry' instead of 'Entry'.
