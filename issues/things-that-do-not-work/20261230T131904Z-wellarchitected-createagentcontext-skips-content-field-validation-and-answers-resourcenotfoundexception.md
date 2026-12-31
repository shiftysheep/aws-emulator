Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-agent-context-free-text-pattern
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-agent-context-free-text-pattern
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|CreateAgentContext|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|CreateAgentContext|4xx->4xx|status
Issue-Related: 20261229T140128Z-wellarchitected-validationexception-responses-omit-reason-and-fields-and-reword.md
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: d0b1ce39c4b88ef72aa05b7a027103d235abdd31

# CreateAgentContext skips content field validation and answers ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `d0b1ce39c4b88ef72aa05b7a027103d235abdd31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAgentContext

## Description
Cause 1 of 1: CreateAgentContext does not validate the members of its `content` structure, so a request whose `content.resourceTags[*].value` violates the modelled pattern is never refused as a field-validation failure. Instead it falls through to path-resource resolution and the emulator answers 404 ResourceNotFoundException.

AWS: CreateAgentContext (POST /api/v1/agent-profiles/{profileArn}/contexts) models ValidationException (httpError 400) among its errors. Smithy: ContextResourceTag.value -> String @length(min 0, max 256) @pattern "^(?:(?!\\$\\{[a-zA-Z]+:)[\\P{C}])*$" and ContextResourceTag.key -> String @length(min 1, max 128) @pattern "^(?:(?!\\$\\{[a-zA-Z]+:)[\\P{C}])+$"; CreateAgentContextRequest.content -> ContextContent (required), whose free-text members (applicationOverview, industry, architectureOverview, additionalContext) carry the same "no control characters, no ${name:" pattern family. ValidationException carries Message (required), Reason (ValidationExceptionReason enum: UNKNOWN_OPERATION | CANNOT_PARSE | FIELD_VALIDATION_FAILED | OTHER) and Fields (list of ValidationExceptionField{Name, Message}). The recorded response for a content value that fails its pattern is HTTP 400 ValidationException with Message "One or more fields failed validation", Reason "FIELD_VALIDATION_FAILED" and one Fields entry {Name, Message}, where Message is the fixed text "Value does not match the required format" and Name is the request-derived JSON path of the offending member (here "content.resourceTags.2.member.value" — the fixed parts are the member path segments "content", "resourceTags", "member", "value" and the variable part is the zero-based list index of the element that failed). AWS evaluates input field validation before it resolves the {profileArn} resource, so a request that is both malformed and names an unresolvable resource is answered 400 ValidationException, not 404.

Emulator: the step is answered HTTP 404 with x-amzn-errortype "ResourceNotFoundException:http://internal.amazon.com/coral/com.amazonaws.wellarchitected/" and Message "Profile not found". No Reason and no Fields member is serialized at all, and the pattern violation in content.resourceTags is never reported. Hypothesis: the handler resolves the agent profile named by the {profileArn} label first and never reaches body validation; every other step of this fixture replays clean, which indicates the agent profile the step addresses was established by an earlier passing step and that the "Profile not found" verdict is itself wrong as well as out of order.

Why: a client that submits a context whose tag value contains a control character or a ${name: template sequence is told the profile does not exist. SDK retry/error handling branches on the error shape, so ResourceNotFoundException (a 404, treated as a missing or not-yet-propagated resource, commonly retried or escalated as a provisioning fault) is taken instead of ValidationException (a 400, non-retryable, pointing at the exact offending member). Callers that surface Fields[].Name to show which tag the user must correct get nothing to display, and validation-driven form or pipeline logic silently mis-attributes a bad input to a missing profile.

Fix: the CreateAgentContext handler's input validation — add constraint evaluation for the ContextContent closure (list-member length/pattern constraints on ContextResourceTag.key/value plus the free-text members) and run it before the {profileArn} resource lookup, and have the ValidationException serializer emit Reason=FIELD_VALIDATION_FAILED and a Fields entry per offending member whose Name is the dotted member path (list elements rendered as <member>.<index>.member.<field>).

Traces: wellarchitected-agent-context-free-text-pattern#task#6. Not covered by any open issue: the replay reports this cluster with an empty owned_by. The related open issues 20261229T140128Z-wellarchitected-validationexception-responses-omit-reason-and-fields-and-reword.md (Reason/Fields omitted and message reworded on operations that DO return 400) and 20261229T140128Z-wellarchitected-valid-requests-are-refused-and-invalid-inputs-are.md (valid requests refused / invalid inputs accepted on four other operations) describe neighbouring faults but neither names CreateAgentContext nor this fixture step, so neither carries this replay key.

## Evidence
Fixture wellarchitected-agent-context-free-text-pattern, step task#6, operation CreateAgentContext.

Expected (recorded AWS response): HTTP 400, ValidationException
  $.Message = "One or more fields failed validation"
  $.Reason  = "FIELD_VALIDATION_FAILED"
  $.Fields  = [{"Name": "content.resourceTags.2.member.value", "Message": "Value does not match the required format"}]
  $headers.x-amzn-errortype = ValidationException (shape asserted, value not)

Actual (emulator): HTTP 404, ResourceNotFoundException
  $.Message = "Profile not found"
  $.Reason  = absent
  $.Fields  = absent
  $headers.x-amzn-errortype = "ResourceNotFoundException:http://internal.amazon.com/coral/com.amazonaws.wellarchitected/"

Replay divergence_key: service=wellarchitected|CreateAgentContext|status=400->404|keys=$.Fields,$.Message,$.Reason,$headers.x-amzn-errortype,status (verdict: mismatch, affected_count 1).

Model citations: Smithy CreateAgentContext errors include ValidationException (httpError 400) and ResourceNotFoundException (httpError 404); ContextResourceTag.value @pattern "^(?:(?!\\$\\{[a-zA-Z]+:)[\\P{C}])*$" @length(0,256); ValidationException.Reason -> ValidationExceptionReason enum including FIELD_VALIDATION_FAILED; ValidationException.Fields -> ValidationExceptionFieldList of ValidationExceptionField{Name, Message}.

## Steps to Reproduce
1. Replay fixture wellarchitected-agent-context-free-text-pattern against the emulator and stop at step task#6.
2. Equivalently, by hand: create an agent profile as the fixture's earlier steps do, then POST /api/v1/agent-profiles/{profileArn}/contexts with a required title, contextType and a `content` object whose `resourceTags` list carries three entries, the third of which has a `value` that violates ContextResourceTag.value's pattern (e.g. a value containing a control character or the sequence "${name:").
3. Observe HTTP 404 with x-amzn-errortype ResourceNotFoundException and body {"Message":"Profile not found"}.
4. Expected: HTTP 400 ValidationException with Message "One or more fields failed validation", Reason "FIELD_VALIDATION_FAILED" and Fields naming the offending member path content.resourceTags.<index>.member.value with Message "Value does not match the required format".
5. Repeat with a resourceTags value that satisfies the pattern to confirm the step otherwise succeeds, demonstrating that the 404 is produced in place of field validation rather than by a genuinely absent profile.
