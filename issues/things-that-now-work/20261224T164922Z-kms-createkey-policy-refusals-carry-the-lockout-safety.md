Issue-Source: trace-sweep-divergence
Issue-Trace: kms-create-key-malformed-policy-documents-refused
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kms-create-key-malformed-policy-documents-refused kms-create-key-policy-counted-size-limit kms-create-key-spec-origin-and-usage-refusals
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|CreateKey|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: 433b5970e2188f7e1dfda4306b23a4fcace33c9a

# kms CreateKey policy refusals carry the lockout safety-check message AWS omits

> _Note: this issue was identified against the code base at commit `433b5970e2188f7e1dfda4306b23a4fcace33c9a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKey

## Description
Cause 1 of 1: CreateKey answers a key-policy refusal with the key-policy LOCKOUT safety-check message, where AWS answers the same refusal with no `message` member at all.

AWS: CreateKey refuses a Policy document it will not accept with HTTP 400 and a modeled client error. Smithy (services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): CreateKey errors include MalformedPolicyDocumentException (errorKind client, httpError 400, awsQueryError MalformedPolicyDocument), whose only member is `message` (ErrorMessageType) and whose doc is "The request was rejected because the specified policy is not syntactically or semantically correct."; CreateKey also models UnsupportedOperationException and LimitExceededException at httpError 400. For the policy classes these steps submit, the recorded AWS response carries the error `__type` and NO `message` member whatsoever - KMS refuses without explaining the defect (recorded behavior only). That absence is itself the contract and is how a caller tells these refusals apart from the ones KMS does explain: a sibling recorded step of the same fixture returns MalformedPolicyDocumentException WITH `message` = 'Missing required field Resource'.

The text the emulator emits, 'The new key policy will not allow you to update the key policy in the future.', is the message of a DIFFERENT refusal entirely: the key-policy lockout safety check, which fires when the submitted document leaves the calling principal no path to kms:PutKeyPolicy and BypassPolicyLockoutSafetyCheck is false. Smithy: CreateKeyRequest.BypassPolicyLockoutSafetyCheck is a BooleanType with default=false, documented as 'Skips ("bypasses") the key policy lockout safety check. The default value is false.' and 'Use this parameter only when you intend to prevent the principal that is making the request from making a subsequent PutKeyPolicy request on the KMS key.' The lockout message is entirely fixed text - it has no variable part taken from the request or from state - so it is only ever correct for the lockout condition. (The same fixed sentence is the expected lockout message named by the open behavioral issue 20261030T064057Z-kms-5-net-new-root-causes-decrypt-s.md, Cause 2, for PutKeyPolicy; that issue is about PutKeyPolicy ACCEPTING a locked-out policy and does not cover CreateKey mislabelling other refusals with that sentence. The open issue 20261218T221715Z-kms-accepts-eight-request-classes-aws-refuses-and.md owns the neighbouring CreateKey clusters where the emulator returns 200/400 for the wrong request classes; it does not carry this cluster's replay key.)

Emulator: the HTTP status (400) and the error `__type` match the recording, but the body additionally carries `"message": "The new key policy will not allow you to update the key policy in the future."`. Replay reports, for every step in the cluster: `$.message: unexpected_present (expected None, got 'The new key policy will not allow you to update the key policy in the future.')`. The same message appears on policy-size-limit and key-spec/origin/usage refusals too, which is the shape of a catch-all: the handler reaches the lockout verdict for any policy it declines, instead of evaluating lockout only for the lockout condition and serializing the structural/semantic refusal with no text.

Why: the message is the only part of a KMS refusal that names the reason, so a client that reads it is told its policy locks the principal out of kms:PutKeyPolicy when the real defect is a malformed or oversized document (or a key-spec/origin/usage combination that has nothing to do with the policy). The documented remedy for the reported reason - re-send with BypassPolicyLockoutSafetyCheck=true - cannot work, so provisioning code and tooling that branch on this sentence loop or abort on a misdiagnosis, and a test asserting the textless refusal AWS sends fails here.

Fix: CreateKey's key-policy validation and its error serializer in the kms service crate - gate the lockout message on the lockout condition alone (principal has no path to kms:PutKeyPolicy and BypassPolicyLockoutSafetyCheck is false), and emit the structural/semantic policy refusals with the recorded error type and no `message` member.

Traces: kms-create-key-malformed-policy-documents-refused#task#5 (representative); also kms-create-key-policy-counted-size-limit#task#3, kms-create-key-policy-counted-size-limit#task#4, kms-create-key-spec-origin-and-usage-refusals#task#3.

## Evidence
Replay of simparity-wire-aws-v1, divergence key `service=kms|CreateKey|status=400->400|keys=$.message` (4 steps):

Expected (recorded AWS): HTTP 400, error body with its `__type` and NO `message` member.
Actual (emulator): HTTP 400, same `__type`, plus `message` = 'The new key policy will not allow you to update the key policy in the future.'

Replay detail, verbatim: `$.message: unexpected_present (expected None, got 'The new key policy will not allow you to update the key policy in the future.')`

Affected steps: kms-create-key-malformed-policy-documents-refused#task#5, kms-create-key-policy-counted-size-limit#task#3, kms-create-key-policy-counted-size-limit#task#4, kms-create-key-spec-origin-and-usage-refusals#task#3.

Message anatomy: 'The new key policy will not allow you to update the key policy in the future.' is 100% fixed text with no request- or state-derived part, and belongs to the lockout safety check only; for the refusals recorded here the requirement is that no `message` member is serialized at all.

Contrast inside the same fixture: a CreateKey step whose policy omits Resource is recorded as MalformedPolicyDocumentException with `message` = 'Missing required field Resource', so KMS does carry text when it has a reason to report - it is the lockout sentence, not text in general, that is wrong here.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay fixture kms-create-key-malformed-policy-documents-refused, step task#5: CreateKey with a Policy document KMS refuses for a structural/semantic defect it does not explain. Observe HTTP 400 with the expected error `__type` but an added `message` of 'The new key policy will not allow you to update the key policy in the future.'; the recording has no `message` member.
3. Repeat with kms-create-key-policy-counted-size-limit#task#3 and #task#4 (a Policy at/over the counted size limit) and kms-create-key-spec-origin-and-usage-refusals#task#3 (a refused KeySpec/Origin/KeyUsage combination) - all four come back with the same lockout sentence.
4. For the contrast, replay kms-create-key-malformed-policy-documents-refused#task#3/#task#4, where AWS records MalformedPolicyDocumentException with `message` 'Missing required field Resource'.
5. Confirm the fix by re-replaying the four steps in Traces: each must return the recorded status and `__type` with no `message` member, while a genuine lockout request (a policy giving the caller no kms:PutKeyPolicy path, BypassPolicyLockoutSafetyCheck unset) still returns the lockout sentence.
