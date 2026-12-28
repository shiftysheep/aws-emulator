Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-create-validation-project-family
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-create-validation-project-family
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateFormType|4xx->4xx|$.message
Issue-Key: datazone|CreateFormType|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: datazone|CreateFormType|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 33738e0e6aeb698700383e1bf4499f9055f249ae

# datazone CreateFormType answers 403 AccessDeniedException instead of 400 ValidationException for a name that fails FormTypeName's pattern

> _Note: this issue was identified against the code base at commit `33738e0e6aeb698700383e1bf4499f9055f249ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFormType

## Description
1 net-new datazone wire cause.

Cause 1 of 1: a CreateFormType whose `name` does not satisfy FormTypeName's modeled pattern is refused with an AUTHORIZATION error (HTTP 403 AccessDeniedException) instead of the request-validation error AWS answers (HTTP 400 ValidationException naming the offending member and the pattern).
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models CreateFormType as POST /v2/domains/{domainIdentifier}/form-types, success 201, with required input member `name` (FormTypeName, @length 1..128, @pattern ^(amazon.datazone.)?(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*$) and both ValidationException (httpError 400) and AccessDeniedException (httpError 403) among its errors. The recording shows a name that violates that pattern refused HTTP 400, x-amzn-errortype ValidationException, with the boundary's standard constraint message: the fixed text "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>", whose variable parts are the member path taken from the request ('name') and the pattern taken from the model — here "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (amazon.datazone.)?(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*". So the request is settled on its SHAPE before any permission on the owning project is considered.
  Emulator: the same request is refused HTTP 403 with x-amzn-errortype AccessDeniedException and the message 'User is not permitted to perform operation: CreateFormType' (fixed text plus the operation name). The malformed `name` is never reported at all: the replay records status 400 -> 403, $headers.x-amzn-errortype ValidationException -> AccessDeniedException and the whole message replaced. Either the emulator evaluates its caller-permission guard BEFORE the modeled pattern check (crate::state::is_form_type_name, which the handler's own documentation says it applies in `handle` rather than at the request boundary because of the pattern's negative lookahead), or that guard wrongly denies a caller AWS permits — in both readings the response for this request is the wrong class.
  Why: a 403 is not retryable or fixable by the client in the way a 400 is. A caller that submitted a bad form-type name is told its PRINCIPAL lacks permission, so it goes hunting for an IAM/project-membership problem that does not exist, while the actual defect (a name that cannot satisfy FormTypeName) is never surfaced; SDK error handling that branches on AccessDeniedException vs ValidationException takes the wrong branch, and any retry with fresh credentials still fails. Conversely, if the permission guard is simply over-strict, every legitimate CreateFormType by this caller is refused too — the fixture never gets to find out, because this step ends there.
  Fix: the CreateFormType handler's ordering of its caller-permission guard against the modeled-constraint checks it performs in `handle` (services/service-com-amazonaws-datazone-datazone/src/ops/create_form_type.rs) — the FormTypeName pattern check must be settled first and raised as ValidationException with the boundary's standard constraint wording, and the permission guard must only refuse callers AWS refuses.
  Traces: datazone-create-validation-project-family#task#3 (cluster of 1).

The cluster reports an EMPTY owned_by: no open issue carries its replay key. The open issue 20261224T105051Z-datazone-2-net-new-causes-createdataproduct-refuses-an.md also concerns a wrong refusal class on this service but for CreateDataProduct, not CreateFormType, and does not cover this step.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, 50 fixtures replayed, 818 steps, 708 passed, 89 mismatched, 1 errored, 20 blocked, score 86.6%, 10 divergence clusters.

CreateFormType, fixture datazone-create-validation-project-family, step task#3 (verdict mismatch, affected_count 1):
  status: expected 400, got 403
  $headers.x-amzn-errortype: value_mismatch (expected 'ValidationException', got 'AccessDeniedException')
  $.message: value_mismatch
    expected: "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (amazon.datazone.)?(?![0-9_])\\w+$|^_\\w*[a-zA-Z0-9]\\w*"
      — fixed text: "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"; variable parts: the member path 'name' (from the request) and the pattern (from FormTypeName in the model).
    actual: 'User is not permitted to perform operation: CreateFormType' — fixed text plus the operation name.
  divergence_key: service=datazone|CreateFormType|status=400->403|keys=$.message,$headers.x-amzn-errortype,status

Model evidence: smithy_query(operation="CreateFormType") — input member name: FormTypeName, required, length 1..128, pattern ^(amazon.datazone.)?(?![0-9_])\w+$|^_\w*[a-zA-Z0-9]\w*$; errors include ValidationException (400) and AccessDeniedException (403); http 201 POST /v2/domains/{domainIdentifier}/form-types. The emulator's own handler docs (services/service-com-amazonaws-datazone-datazone/src/ops/create_form_type.rs lines 18-22) state that `name` is checked against the modeled pattern inside `handle` via crate::state::is_form_type_name rather than at the request boundary — which is where the ordering against the permission guard goes wrong.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Manually: create a V2 DataZone domain (wait AVAILABLE) and a project in it. POST /v2/domains/{domainId}/form-types with owningProjectIdentifier = that project, a valid `model`, and a `name` that violates FormTypeName's pattern (for example one beginning with a digit or containing a '.', such as '9bad' or 'bad.name').
   Observed: HTTP 403, x-amzn-errortype AccessDeniedException, message 'User is not permitted to perform operation: CreateFormType'.
   Expected: HTTP 400, x-amzn-errortype ValidationException, message "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: (amazon.datazone.)?(?![0-9_])\\w+$|^_\\w*[a-zA-Z0-9]\\w*".
4. Then POST the same request with a VALID name to confirm the permission guard does not refuse a caller AWS permits (it must answer 201).
5. Re-replay datazone-create-validation-project-family#task#3 to confirm the cause is closed.
