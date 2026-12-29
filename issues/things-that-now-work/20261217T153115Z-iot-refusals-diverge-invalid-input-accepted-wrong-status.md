Issue-Source: trace-sweep-divergence
Issue-Trace: iot-certificate-provider-length-edges
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-certificate-provider-length-edges update-audit-suppression-description-charset-edge iot-delete-command-execution-id-and-target-length-edges iot-describe-managed-job-template-version-pattern-edge iot-dynamic-group-update-on-static-group-refused policy-version-delete-name-length-edge
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|CreateCertificateProvider|4xx->2xx|$.message
Issue-Key: iot|CreateCertificateProvider|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iot|CreateCertificateProvider|4xx->2xx|status
Issue-Key: iot|UpdateAuditSuppression|4xx->2xx|$
Issue-Key: iot|UpdateAuditSuppression|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iot|UpdateAuditSuppression|4xx->2xx|status
Issue-Key: iot|DescribeAuditSuppression|2xx->2xx|$.description
Issue-Key: iot|DeleteCommandExecution|2xx->4xx|$
Issue-Key: iot|DeleteCommandExecution|2xx->4xx|status
Issue-Key: iot|DeleteCommandExecution|4xx->4xx|$.message
Issue-Key: iot|DeleteCommandExecution|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iot|DeleteCommandExecution|4xx->4xx|status
Issue-Key: iot|DescribeManagedJobTemplate|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iot|DescribeManagedJobTemplate|4xx->4xx|status
Issue-Key: iot|DeleteDynamicThingGroup|4xx->4xx|$.message
Issue-Key: iot|DeletePolicyVersion|4xx->4xx|$.message
Issue-Related: 20261217T153115Z-iot-validation-messages-drop-the-offending-value-for.md
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: d20d75a97716a8fdab75f33e5fa7bb1db3da4582

# iot refusals diverge: invalid input accepted, wrong status and error class

> _Note: this issue was identified against the code base at commit `d20d75a97716a8fdab75f33e5fa7bb1db3da4582`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateProvider

## Description
EIGHT distinct net-new causes in the iot refusal path, found by replaying the wire corpus (simparity-wire-aws-v1) against the emulator built from this checkout. Unlike the two message-wording bundles filed alongside this one, these causes change the OUTCOME: input AWS refuses is accepted and persisted, a successful call is answered 403 with an unmodeled error, and two refusals carry the wrong HTTP status/error class. ALL EIGHT must be closed before this issue is submitted. Service identity: Smithy services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json, AWSIotService, protocol restJson1.

=== Cause 1 of 8: CreateCertificateProvider accepts a certificateProviderName past its @length maximum ===
AWS: Smithy CreateCertificateProvider (POST /certificate-providers/{certificateProviderName}) input certificateProviderName -> CertificateProviderName, @length min 1 max 128, @pattern ^[\w=,@-]+$, required; InvalidRequestException is modeled at httpError 400. A name one character past 128 is refused with HTTP 400, an x-amzn-errortype naming the modeled error shape, and the constraint-violation message naming the submitted value at 'certificateProviderName' and the 128 limit.
Emulator: answers HTTP 200 and creates the certificate provider. No message, no x-amzn-errortype — the length bound on this member is not enforced at all.
Why: the provider is created under a name no AWS account can hold, so a client that validates against AWS and then migrates gets a resource that cannot be reproduced, and the 400 branch of its error handling is never exercised. Over-long names also flow into the returned certificateProviderArn.
Fix: CreateCertificateProvider's input validation must enforce CertificateProviderName's @length (and @pattern) before the handler mutates state, raising the modeled 400.
Traces: iot-certificate-provider-length-edges#task#4 (representative).

=== Cause 2 of 8: UpdateAuditSuppression accepts a description that violates AuditDescription's @pattern ===
AWS: Smithy UpdateAuditSuppression (PATCH /audit/suppressions/update) input description -> AuditDescription, @length 0..1000 and @pattern ^[\p{Graph}\x20]*$ — printable graphemes and the ASCII space only, so a TAB (U+0009) is not permitted. InvalidRequestException is modeled at httpError 400; the refusal message is "1 validation error detected: Value '<submitted description>' at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{Graph}\x20]*" (fixed text plus the submitted description; the pattern comes from the model).
Emulator: answers HTTP 200 with an empty body, no message and no x-amzn-errortype — the charset half of this member's validation is absent (the length half exists but is mis-worded; see the sibling bundle 'iot Commands package and enum validation messages use the wrong template').
Why: a control character is written into an audit suppression's description, which downstream audit reports and consoles render; a client relying on AWS to reject it never learns the value was bad.
Fix: UpdateAuditSuppression's input validation must apply AuditDescription's @pattern as well as its @length. The same member is shared with CreateAuditSuppression, so the check belongs in the audit-suppression family's shared input validation.
Traces: update-audit-suppression-description-charset-edge#task#2.

=== Cause 3 of 8: the description rejected by AWS is persisted and served back by DescribeAuditSuppression ===
AWS: because the update in Cause 2 is refused, the suppression keeps its previous description, so DescribeAuditSuppression returns the description the suppression was created with.
Emulator: DescribeAuditSuppression returns the tab-bearing description the refused update wrote, i.e. the illegal value is now durable state, not just an accepted request.
Why: this is the state consequence of Cause 2 and is the half a client actually observes — it must be re-replayed separately, because fixing only the response status of the update without rolling back the write would leave the store dirty.
Fix: the UpdateAuditSuppression handler must validate before mutating the suppression record in state; no partial write on a refused update.
Traces: update-audit-suppression-description-charset-edge#task#3.

=== Cause 4 of 8: DeleteCommandExecution answers 403 AccessDeniedException for a request AWS accepts ===
AWS: Smithy DeleteCommandExecution (DELETE /command-executions/{executionId}?targetArn=...) models exactly four errors — ConflictException 409, InternalServerException 500, ThrottlingException 400, ValidationException 400 — and returns HTTP 200 with an empty body on success. AccessDeniedException is NOT a modeled error of this operation and 403 is not a status it produces.
Emulator: answers HTTP 403 with body {"__type": "AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/", "Message": "targetArn not found in account"} where AWS answers 200 {} — an unmodeled error shape, an unmodeled status, a Coral-namespaced __type on a restJson1 service, and a capitalised "Message" key where this service's errors use lowercase "message".
Why: 403 is terminal for every SDK retry and credential-refresh policy, so a caller deleting a command execution concludes its credentials or resource policy are wrong when nothing is. The targetArn-resolution failure is also not an authorization fact at all.
Fix: the DeleteCommandExecution handler must stop raising AccessDeniedException for an unresolved targetArn and return the modeled success (200, empty body) for the accepted request; any genuine refusal on this operation must come from its four modeled errors.
Traces: iot-delete-command-execution-id-and-target-length-edges#task#1.

=== Cause 5 of 8: the same 403 masks DeleteCommandExecution's executionId validation ===
AWS: executionId is @length min 1 max 64 with @pattern ^[a-zA-Z0-9_-]+$; an over-long id is refused with HTTP 400 ValidationException and the message "1 validation error detected: Value '<submitted executionId>' at 'executionId' failed to satisfy constraint: Member must have length less than or equal to 64".
Emulator: answers HTTP 403 with the same AccessDeniedException/"targetArn not found in account" body as Cause 4, i.e. the targetArn check runs BEFORE input validation and shadows it entirely; x-amzn-errortype is "AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/".
Why: the caller is told it lacks access when its request is simply malformed; the validation error it should retry on is unreachable. Filed separately from Cause 4 because it also pins the ORDER of the checks — validation must precede resource resolution.
Fix: run DeleteCommandExecution's input validation before any targetArn lookup, and raise the modeled ValidationException 400.
Traces: iot-delete-command-execution-id-and-target-length-edges#task#2.

=== Cause 6 of 8: DescribeManagedJobTemplate answers 400 InvalidRequestException where AWS answers 404 ResourceNotFoundException for an unknown template version ===
AWS: Smithy DescribeManagedJobTemplate input templateVersion -> ManagedTemplateVersion with @pattern ^[1-9]+.[0-9]+$, so a version such as 9.9 is WELL-FORMED and the request is not a validation failure; the operation models ResourceNotFoundException at httpError 404. Recorded behavior: a syntactically valid version that does not exist is refused with HTTP 404 and the message "Template <templateName> version <templateVersion> not found" — fixed text "Template ", " version ", " not found", with the request's template name and version as the variable parts.
Emulator: answers HTTP 400 / InvalidRequestException with "Invalid ManagedJobTemplate version: <version>" — it misclassifies a missing resource as a malformed request: wrong status, wrong error shape, and wording that says the version is invalid when it satisfies the modeled pattern.
Why: 404 and 400 drive different client behavior (fall back to another version vs. fix the request), and an SDK typing on ResourceNotFoundException never sees it.
Fix: the DescribeManagedJobTemplate handler must distinguish pattern validation from version lookup — validate against ManagedTemplateVersion's pattern, then raise ResourceNotFoundException 404 with AWS's sentence when the version is absent.
Traces: iot-describe-managed-job-template-version-pattern-edge#task#1.

=== Cause 7 of 8: DeleteDynamicThingGroup's static-group refusal is emulator-authored and names the group instead of its ARN ===
AWS: Smithy DeleteDynamicThingGroup (DELETE /dynamic-thing-groups/{thingGroupName}) models InvalidRequestException at httpError 400. Recorded behavior: calling it on a STATIC thing group is refused with HTTP 400 and the message "This operation does not support static thing groups. Thing group arn: <thing group ARN>" — fixed text "This operation does not support static thing groups. Thing group arn: " with the group's ARN, taken from the emulator's state for that group, as the only variable part (its region and account segments are environment values, not requirements).
Emulator: answers 400 / InvalidRequestException (status and code correct) with "Thing group <thingGroupName> is not a dynamic thing group" — different fixed text, and the bare name where AWS prints the full ARN.
Why: a client that matches AWS's sentence, or parses the ARN out of it to locate the offending group, does not recognise the refusal.
Fix: the static-group guard in the DeleteDynamicThingGroup handler must emit AWS's sentence and render the group's ARN from state.
Traces: iot-dynamic-group-update-on-static-group-refused#task#4.

=== Cause 8 of 8: DeletePolicyVersion's not-found message is reworded and leaks the requested policy name ===
AWS: Smithy DeletePolicyVersion (DELETE /policies/{policyName}/version/{policyVersionId}) models ResourceNotFoundException at httpError 404. Recorded behavior: a policy that does not exist is refused with HTTP 404 and the WHOLLY FIXED message "Policy not found" — AWS deliberately echoes nothing from the request.
Emulator: answers 404 / ResourceNotFoundException (status and code correct) with "Policy <submitted policyName> does not exist" — different fixed text, plus the submitted name appended.
Why: clients branching on AWS's sentence do not recognise the refusal, and the emulator reflects caller-supplied text back into an error body AWS keeps constant.
Fix: the policy lookup failure in the DeletePolicyVersion handler must raise ResourceNotFoundException with the fixed sentence "Policy not found".
Traces: policy-version-delete-name-length-edge#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 252 fixtures, 1558 steps, 1412 passed, 146 mismatched, 44 divergence clusters, score 90.6%. All eight clusters are verdict=mismatch with empty stub_path and empty owned_by.

Cause 1 — iot-certificate-provider-length-edges#task#4, CreateCertificateProvider, expected 400 / actual 200, keys $.message,$headers.x-amzn-errortype,status:
  status: expected 400, got 200
  $.message: missing — expected the constraint-violation sentence naming the submitted certificateProviderName ('sim2real-probe-iot-nofn-583d598c' followed by padding past 128 characters) at 'certificateProviderName'; got no message at all
  $headers.x-amzn-errortype: expected the modeled error shape name; got none

Cause 2 — update-audit-suppression-description-charset-edge#task#2, UpdateAuditSuppression, expected 400 / actual 200:
  status: expected 400, got 200
  $: empty_body — expected {"message": "1 validation error detected: Value 're-key due\tafter batch 7 (owner: field ops)' at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\p{Graph}\\x20]*"}, got {}
  $headers.x-amzn-errortype: expected the modeled error shape name; got None
  (the tab inside the description is the rule-breaking input; the surrounding sentence is this member's fixed template.)

Cause 3 — update-audit-suppression-description-charset-edge#task#3, DescribeAuditSuppression, 200 vs 200:
  $.description: expected 'weak key finding under review' (the suppression's pre-update description, unchanged because AWS refused the update), got 're-key due\tafter batch 7 (owner: field ops)' — the refused value persisted.

Cause 4 — iot-delete-command-execution-id-and-target-length-edges#task#1, DeleteCommandExecution, expected 200 / actual 403:
  status: expected 200, got 403
  $: expected {} (empty success body), got {"__type": "AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/", "Message": "targetArn not found in account"}

Cause 5 — iot-delete-command-execution-id-and-target-length-edges#task#2, DeleteCommandExecution, expected 400 / actual 403:
  status: expected 400, got 403
  $.message: expected "1 validation error detected: Value 'sim2real-probe-iot-ded5d79373b7a88cd791753e2d0105c651450818b760a1' at 'executionId' failed to satisfy constraint: Member must have length less than or equal to 64", got 'targetArn not found in account'
  $headers.x-amzn-errortype: got 'AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/' (shape_mismatch)

Cause 6 — iot-describe-managed-job-template-version-pattern-edge#task#1, DescribeManagedJobTemplate, expected 404 / actual 400:
  status: expected 404, got 400
  $.message: expected 'Template AWS-Reboot version 9.9 not found', got 'Invalid ManagedJobTemplate version: 9.9'
  $headers.x-amzn-errortype: got 'InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/' (shape_mismatch)
  ('AWS-Reboot' and '9.9' are this recording's request values filling the template.)

Cause 7 — iot-dynamic-group-update-on-static-group-refused#task#4, DeleteDynamicThingGroup, 400 vs 400:
  expected 'This operation does not support static thing groups. Thing group arn: arn:aws:iot:us-west-2:000000000000:thinggroup/sim2real-probe-statgrp-98b79ec4'
  got      'Thing group sim2real-probe-statgrp-98b79ec4 is not a dynamic thing group'
  (the region/account in the ARN are environment values; the requirement is the sentence plus a full ARN rather than a bare name.)

Cause 8 — policy-version-delete-name-length-edge#task#2, DeletePolicyVersion, 404 vs 404:
  expected 'Policy not found'
  got      'Policy edgenamennnn...n does not exist'

## Steps to Reproduce
All against the emulator's data listener with any sigv4 credentials; replay the named fixture/step to confirm.

Cause 1: iot.create_certificate_provider(certificateProviderName=<a 129+ character name>, lambdaFunctionArn=<any>, accountDefaultForOperations=['CreateCertificateFromCsr']) -> observe 200 and a created provider; AWS answers 400.
Cause 2: create an audit suppression, then iot.update_audit_suppression(checkName=<that check>, resourceIdentifier=<that identifier>, description='re-key due\tafter batch 7 (owner: field ops)') -> observe 200; AWS answers 400 because the TAB violates AuditDescription's pattern.
Cause 3: follow Cause 2 with iot.describe_audit_suppression(checkName=..., resourceIdentifier=...) -> the tab-bearing description is returned, proving the refused value was written to state.
Cause 4: iot.delete_command_execution(executionId=<any valid id>, targetArn=<a thing arn>) -> observe 403 AccessDeniedException 'targetArn not found in account'; AWS answers 200 with an empty body.
Cause 5: iot.delete_command_execution(executionId=<a 65+ character id>, targetArn=<a thing arn>) -> observe the same 403; AWS answers 400 ValidationException naming 'executionId'.
Cause 6: iot.describe_managed_job_template(templateName='AWS-Reboot', templateVersion='9.9') -> observe 400 InvalidRequestException; AWS answers 404 ResourceNotFoundException 'Template AWS-Reboot version 9.9 not found'.
Cause 7: create a STATIC thing group, then iot.delete_dynamic_thing_group(thingGroupName=<that group>) -> 400; compare the message to AWS's static-group sentence with the group ARN.
Cause 8: iot.delete_policy_version(policyName=<a name no policy exists for>, policyVersionId='1') -> 404; message echoes the name instead of the fixed 'Policy not found'.
