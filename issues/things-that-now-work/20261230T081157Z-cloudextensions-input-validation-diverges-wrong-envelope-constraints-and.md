Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-entry-approve-path-grammar
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-entry-approve-path-grammar cloudextensions-extension-versions-next-token-length-bound cloudextensions-list-profiles-name-filter-length cloudextensions-profile-authentication-reset cloudextensions-tag-resource-arn-grammar
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|CreateProfileEntry|4xx->4xx|$.errors
Issue-Key: cloudextensions|CreateProfileEntry|4xx->4xx|$.message
Issue-Key: cloudextensions|CreateProfileEntry|4xx->4xx|$.reason
Issue-Key: cloudextensions|ListExtensionVersions|4xx->4xx|$.errors[*].semanticError
Issue-Key: cloudextensions|ListExtensionVersions|4xx->4xx|$.errors[*].fieldConstraint.constraint
Issue-Key: cloudextensions|ListProfiles|4xx->4xx|$.errors[*].fieldConstraint.constraint
Issue-Key: cloudextensions|ListProfiles|4xx->2xx|$.errors
Issue-Key: cloudextensions|ListProfiles|4xx->2xx|$.message
Issue-Key: cloudextensions|ListProfiles|4xx->2xx|$.reason
Issue-Key: cloudextensions|ListProfiles|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cloudextensions|ListProfiles|4xx->2xx|status
Issue-Key: cloudextensions|UpdateProfile|4xx->4xx|$.errors
Issue-Key: cloudextensions|UpdateProfile|4xx->4xx|$.message
Issue-Key: cloudextensions|UpdateProfile|4xx->4xx|$.reason
Issue-Key: cloudextensions|TagResource|4xx->4xx|$.message
Issue-Key: cloudextensions|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cloudextensions|TagResource|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: f2502854c61fc3ecd4d2f9ea3c0d4f3b4a005e6e

# CloudExtensions input validation diverges: wrong envelope, constraints and status

> _Note: this issue was identified against the code base at commit `f2502854c61fc3ecd4d2f9ea3c0d4f3b4a005e6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfileEntry

## Description
The emulator's request-validation layer for CloudExtensions diverges from AWS on every axis the wire fixtures exercise: it serves a different error envelope, names constraints with a different vocabulary, misses one class of rejection entirely, and answers one invalid input with the wrong status and error type. Seven distinct causes, all in service `cloudextensions`.

Cause 1 of 7: CreateProfileEntry rejects an invalid `approve` capability path with a foreign error envelope.
AWS: Smithy ValidationException (httpError 400) has required members `message` and `reason` (ValidationExceptionReason) plus `errors` (ValidationErrors -> ValidationError union of `fieldConstraint`/`semanticError`). ValidationException.message is documented as "A short summary that is the same for every ValidationException. Read reason and errors for the details." The recorded response is status 400 with `message` = "Invalid request" (fixed text, identical for every ValidationException), `reason` = "FIELD_VALIDATION_FAILED", and `errors` = one entry whose `fieldConstraint` carries `field` = the dotted path of the offending member including its list index (here the first element of `approve`, i.e. "approve.0"), `value` = the rejected element's own value taken from the request, and `constraint` = "regexp(<the member's pattern>)" — the pattern as modelled for a capability path. Fixed text: "Invalid request", "FIELD_VALIDATION_FAILED", and the `regexp(...)` wrapper; variable parts: the field path, the value from the request, and the pattern.
Emulator: status 400 but a different body — `message` = "1 validation error detected: Value '[<value>]' at 'approve' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: ...]" (the generic Smithy/other-service sentence, not this service's wording), with `reason` and `errors` absent entirely.
Why: a client that reads `reason` to classify the failure or walks `errors[].fieldConstraint.field` to point the user at the bad member gets null/absent and cannot tell which member of `approve` was wrong; a client matching on the documented "Invalid request" summary sees an unrecognised sentence.
Fix: the shared ValidationException serializer for cloudextensions (it must emit message/reason/errors) plus CreateProfileEntry's input validation, which must report the per-element field path rather than the whole list.
Traces: cloudextensions-profile-entry-approve-path-grammar#task#2 (cluster also covers task#3).

Cause 2 of 7: ListExtensionVersions does not classify a corrupted nextToken as a semantic error.
AWS: SemanticError is documented for "a problem that a single field constraint doesn't describe, such as ... an expired nextToken", with required `problem` ("An uppercase code naming the problem") and `item` ("The field or item the problem applies to, such as `approve` or `nextToken`"). The recorded response for a nextToken that is not decodable is status 400 whose `errors[0].semanticError` is `{item: "nextToken", problem: "CORRUPTED"}` — fixed text: the member names and the uppercase code "CORRUPTED"; the item is the input member's name.
Emulator: status 400, but `errors[0].semanticError` is absent — the undecodable token is reported (if at all) as a field constraint rather than a semantic problem, so no `problem` code is served.
Why: a paginating client cannot distinguish "your token is corrupt/expired, start over" from "your token is the wrong length", which are different recovery paths.
Fix: ListExtensionVersions' nextToken decoding path, which must raise a semanticError(problem=CORRUPTED, item=nextToken) instead of a constraint violation.
Traces: cloudextensions-extension-versions-next-token-length-bound#task#2 (cluster also covers task#4).

Cause 3 of 7: ListExtensionVersions names the wrong constraint for a nextToken whose characters are invalid.
AWS: NextToken is length 1..1024 with pattern ^[A-Za-z0-9_-]+$ (the base64url alphabet). For a token inside the length bound but containing characters outside that alphabet, the recorded response is status 400 with `errors[0].fieldConstraint.constraint` = "base64Character" — a named character-class constraint, not a length constraint.
Emulator: serves `constraint` = "len(1,1024)" for the same input, i.e. it reports the length bound the value actually satisfies.
Why: the reported constraint is the only machine-readable statement of what is wrong; a client told the length is wrong will pad or truncate a token whose real defect is an illegal character, and will never converge.
Fix: ListExtensionVersions' nextToken validation — order and name the checks so a character violation reports the character constraint.
Traces: cloudextensions-extension-versions-next-token-length-bound#task#3.

Cause 4 of 7: ListProfiles reports the wrong length bound for the `name` filter.
AWS: the recorded response for a too-short `name` filter is status 400 with `errors[0].fieldConstraint.constraint` = "len(2,32)" — AWS validates the filter against the profile-name length rule (Smithy: Name @length min 2 max 32, the shape the filter selects on), not against the filter member's own wider bound. Fixed text: the "len(min,max)" form; variable parts: the two bounds.
Emulator: serves "len(1,32)", the bound of the raw query member (Smithy: ListProfiles.name -> String_1_32 @length min 1 max 32).
Why: a client that surfaces the constraint tells the user a one-character profile name filter is acceptable when AWS rejects it, so the next request fails the same way.
Fix: ListProfiles' input validation — validate `name` against the profile Name rule and report that bound.
Traces: cloudextensions-list-profiles-name-filter-length#task#3.

Cause 5 of 7: ListProfiles accepts a `name` filter AWS rejects, returning 200 instead of 400.
AWS: when the `name` filter carries values that violate the profile-name rules, the recorded response is status 400 with `message` = "Invalid request", `reason` = "FIELD_VALIDATION_FAILED", an `x-amzn-errortype` header, and ONE `errors[]` entry per violating value — in the recording one `fieldConstraint` with constraint "len(2,32)" for a value too short, and one with constraint "regexp(^[a-z][a-z0-9]+([_-][a-z0-9]+)*$)" for a value that breaks the name grammar; each entry's `field` is "name" and `value` is that value from the request. AWS reports all violations, not just the first.
Emulator: status 200 with a normal profile listing and no error body at all — the filter is not validated.
Why: this is the most damaging class here: an invalid request silently succeeds, so a client receives a (possibly empty) list instead of a validation failure and treats a malformed query as a legitimate "no profiles match".
Fix: ListProfiles' input validation — validate every supplied `name` filter value and accumulate one ValidationError per violation.
Traces: cloudextensions-list-profiles-name-filter-length#task#4.

Cause 6 of 7: UpdateProfile rejects a multi-member Authentication union with a hand-written message and no envelope.
AWS: Authentication is a union (Smithy: members `none`, `runtimeCredentials`, `extensionKey`) and ValidationError.semanticError exists for exactly this shape of problem. The recorded response is status 400 with `message` = "Invalid request", `reason` = "FIELD_VALIDATION_FAILED", and `errors[0].semanticError` = `{item: <dotted path of the union member, i.e. extensionDefaults.interfaceDefaults.http.authentication>, problem: "REQUIRES_EXACTLY_ONE_MEMBER", value: "[<the member names that were set, comma-separated>]"}`. Fixed text: "Invalid request", "FIELD_VALIDATION_FAILED", "REQUIRES_EXACTLY_ONE_MEMBER" and the bracketed list form; variable parts: the dotted path and the set member names from the request.
Emulator: status 400 with `message` = "union 'Authentication' had more than one member set" and no `reason` and no `errors`.
Why: the client gets neither the machine-readable problem code nor the path of the offending union, so it cannot point at the field, and the summary string it matches on is not AWS's.
Fix: the UpdateProfile input deserializer/validation, which must raise this through the ValidationException envelope as a semanticError rather than a bespoke union-decoding message.
Traces: cloudextensions-profile-authentication-reset#task#2.

Cause 7 of 7: TagResource answers a malformed resource ARN with 404 NotFoundException instead of a 400 validation failure.
AWS: Smithy TagResource.resourceArn is an @httpLabel targeting Arn with @length 20..1011 and pattern ^arn:[a-z0-9-]+:cloudextensions:[a-z0-9-]*:([0-9]{0,12}|aws):[a-z]+/[a-zA-Z0-9/_:-]+$; a value that does not satisfy that grammar is an input defect, and the recorded response is status 400 with `message` = "Invalid input resource arn" — fixed text, no variable part — carried under the service's 400 error type. The modelled 404 shape for this operation is ResourceNotFoundException and applies only to a well-formed ARN naming a resource that does not exist.
Emulator: status 404 with `message` = "Resource was not found" and header `x-amzn-errortype: NotFoundException` — which is not even a shape this model defines.
Why: a client distinguishing "I built the ARN wrong" (non-retryable, fix the code) from "the resource is gone" (retry/recreate) is told the wrong one, and an SDK cannot deserialize the unmodelled `NotFoundException` into a typed error.
Fix: TagResource's handler — validate the resourceArn label against the Arn pattern before resource lookup, and emit the modelled error shape.
Traces: cloudextensions-tag-resource-arn-grammar#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 (21 fixtures, 211 steps, 32 mismatched). Per cause, expected (recorded AWS) vs actual (emulator):

1. cloudextensions-profile-entry-approve-path-grammar#task#2 CreateProfileEntry 400->400: $.errors missing (expected [{fieldConstraint:{constraint:'regexp(^[a-z](?:[a-zA-Z0-9]{2,31})(?:\\.(?:[a-z](?:[a-zA-Z0-9]{2,31})|0|[1-9][0-9]?))*$)', field:'approve.0', value:'ParameterStoreRead'}}]); $.reason missing (expected 'FIELD_VALIDATION_FAILED'); $.message expected 'Invalid request', got "1 validation error detected: Value '[ParameterStoreRead]' at 'approve' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: ^[a-z][a-zA-Z0-9]{2,31}(\\.([a-z][a-zA-Z0-9]{2,31}|0|[1-9][0-9]?))*$]". Also affects task#3.
2. cloudextensions-extension-versions-next-token-length-bound#task#2 ListExtensionVersions 400->400: $.errors[0].semanticError missing (expected {item:'nextToken', problem:'CORRUPTED'}, got None). Also affects task#4.
3. cloudextensions-extension-versions-next-token-length-bound#task#3 ListExtensionVersions 400->400: $.errors[0].fieldConstraint.constraint expected 'base64Character', got 'len(1,1024)'.
4. cloudextensions-list-profiles-name-filter-length#task#3 ListProfiles 400->400: $.errors[0].fieldConstraint.constraint expected 'len(2,32)', got 'len(1,32)'.
5. cloudextensions-list-profiles-name-filter-length#task#4 ListProfiles: status expected 400, got 200; $.errors missing (expected [{fieldConstraint:{constraint:'len(2,32)', field:'name', value:'1'}}, {fieldConstraint:{constraint:'regexp(^[a-z][a-z0-9]+([_-][a-z0-9]+)*$)', field:'name', value:'q'}}]); $.message missing (expected 'Invalid request'); $.reason missing (expected 'FIELD_VALIDATION_FAILED'); header x-amzn-errortype missing.
6. cloudextensions-profile-authentication-reset#task#2 UpdateProfile 400->400: $.errors missing (expected [{semanticError:{item:'extensionDefaults.interfaceDefaults.http.authentication', problem:'REQUIRES_EXACTLY_ONE_MEMBER', value:'[none, runtimeCredentials]'}}]); $.reason missing (expected 'FIELD_VALIDATION_FAILED'); $.message expected 'Invalid request', got "union 'Authentication' had more than one member set".
7. cloudextensions-tag-resource-arn-grammar#task#2 TagResource: status expected 400, got 404; $.message expected 'Invalid input resource arn', got 'Resource was not found'; header x-amzn-errortype got 'NotFoundException' (not a shape in this model).

Model consulted: services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json — ValidationException{message,reason,errors} httpError 400; ValidationExceptionReason values FIELD_VALIDATION_FAILED/UNKNOWN_OPERATION/CANNOT_PARSE; ValidationError union {fieldConstraint, semanticError}; FieldConstraint{field,value,constraint}; SemanticError{problem,item,value}; ListProfiles.name -> String_1_32 len(1,32) vs Name len(2,32) pattern ^[a-z][a-z0-9]+([_-][a-z0-9]+)*$; NextToken len(1,1024) pattern ^[A-Za-z0-9_-]+$; TagResource.resourceArn -> Arn len(20,1011) with the cloudextensions ARN pattern, errors ResourceNotFoundException(404)/ValidationException(400). The constraint-token vocabulary itself ('len(a,b)', 'regexp(...)', 'base64Character') is recorded behavior only — the model documents FieldConstraint.constraint merely as "The reason why the field's value is invalid".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: fixture cloudextensions-profile-entry-approve-path-grammar, step task#2 — CreateProfileEntry with an `approve` element that breaks the capability-path grammar; compare the 400 body's message/reason/errors.
3. Cause 2/3: fixture cloudextensions-extension-versions-next-token-length-bound, steps task#2 and task#3 — ListExtensionVersions with a corrupted nextToken (expect errors[0].semanticError problem=CORRUPTED) and with a nextToken inside the length bound but outside ^[A-Za-z0-9_-]+$ (expect constraint 'base64Character').
4. Cause 4/5: fixture cloudextensions-list-profiles-name-filter-length, steps task#3 and task#4 — ListProfiles with a too-short `name` filter (expect constraint 'len(2,32)'), then with values violating both the length and the name grammar (expect 400 with one errors[] entry per value; emulator returns 200).
5. Cause 6: fixture cloudextensions-profile-authentication-reset, step task#2 — UpdateProfile with two members set on extensionDefaults.interfaceDefaults.http.authentication; expect 400 with errors[0].semanticError REQUIRES_EXACTLY_ONE_MEMBER.
6. Cause 7: fixture cloudextensions-tag-resource-arn-grammar, step task#2 — TagResource with a resourceArn that does not match the Arn pattern; expect 400 'Invalid input resource arn', emulator returns 404 NotFoundException.
