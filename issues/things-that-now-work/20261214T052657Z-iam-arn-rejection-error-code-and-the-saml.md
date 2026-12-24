Issue-Source: trace-sweep-divergence
Issue-Trace: iam-detach-group-policy-non-policy-arn-rejected
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-detach-group-policy-non-policy-arn-rejected iam-untag-policy-invalid-input iam-identity-providers-saml-and-oidc-batch6
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|DetachGroupPolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|UntagPolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|GetSAMLProvider|2xx->2xx|$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: a7c027b099843adbff3873b1cd1968f9323e9a13

# iam: ARN-rejection error code and the SAML provider UUID diverge from the modeled IAM vocabulary

> _Note: this issue was identified against the code base at commit `a7c027b099843adbff3873b1cd1968f9323e9a13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetachGroupPolicy

## Description
3 causes, one fault family: an IAM response carries a value outside the vocabulary the service models for it — twice the error CODE of an ARN-shape refusal, once a minted identifier. All three are net-new: no open issue carries their replay keys.

Related (does NOT cover these): 20261211T194948Z-iam-tag-key-and-arn-shape-rejections-are-skipped.md files the OPPOSITE direction (emulator emits InvalidInput where AWS emits ValidationError) on AttachGroupPolicy#task#3 and ListPolicyTags#task#5, and the UntagPolicy step it names is task#4, not the task#2 below. The classifier is therefore wrong in both directions and a fix must satisfy both sets of steps.

Cause 1 of 3 — DetachGroupPolicy classifies an ARN-shape refusal as ValidationError instead of InvalidInput.
AWS: Smithy DetachGroupPolicy models InvalidInputException (errorKind client, httpError 400, awsQueryError code `InvalidInput`, httpResponseCode 400) alongside NoSuchEntity/LimitExceeded/ServiceFailure; `ValidationError` is not among the error codes bound to this operation. PolicyArn targets arnType with @length 20-2048. A PolicyArn the service refuses on its shape is answered HTTP 400 with Error.Code `InvalidInput`; the message is the ARN-shape text the emulator ALREADY reproduces byte-for-byte (the replay flags only Error.Code), so only the code class is wrong. Hypothesis: AWS splits the two classes by how far the ARN parses — an ARN that does not parse as an ARN at all is InvalidInput, while an ARN that parses but names a non-policy resource is ValidationError — and the emulator applies the second rule to both.
Emulator: HTTP 400 (status matches) with Error.Code `ValidationError`.
Why: the code is the contract a client branches on, not the message. An SDK caller catching InvalidInputException for this operation sees an unmodeled error shape instead, so the error falls through to a generic service-exception handler and a negative test that asserts InvalidInputException fails against the emulator.
Fix: the error classification in DetachGroupPolicy's input validation for ARN-shape failures — it must select the modeled InvalidInputException for this class while leaving the parseable-non-policy-ARN class as ValidationError (see the related issue's causes 4-5).
Traces: iam-detach-group-policy-non-policy-arn-rejected#task#4.

Cause 2 of 3 — UntagPolicy classifies the same refusal class as ValidationError instead of InvalidInput.
AWS: Smithy UntagPolicy models InvalidInputException (client, httpError 400, awsQueryError code `InvalidInput`), ConcurrentModification, NoSuchEntity and ServiceFailure; PolicyArn targets arnType @length 20-2048 and TagKeys targets tagKeyListType @length 0-50, both required. The recorded refusal is HTTP 400 with Error.Code `InvalidInput`, and again the emulator's message already matches, so the fixed text and its variable parts (the offending ARN/tag key taken from the request) are correct — only the code diverges.
Emulator: HTTP 400 with Error.Code `ValidationError`.
Why: same as cause 1 — the caller cannot tell a malformed-input refusal from an unmodeled validation fault, and tag-governance tests that branch on InvalidInputException do not reproduce.
Fix: the same shared error classification, reached from UntagPolicy's input validation.
Traces: iam-untag-policy-invalid-input#task#2.

Cause 3 of 3 — GetSAMLProvider returns a SAMLProviderUUID that does not satisfy the shape the recording asserts.
AWS: Smithy GetSAMLProviderResponse.SAMLProviderUUID targets privateKeyIdType with @length min 22 max 64 and @pattern ^[A-Z0-9]+$ (doc: "The unique identifier assigned to the SAML provider."). Beyond that the corpus records behavior only: the recorded value is redacted to `<shaped-not-asserted>`, i.e. the corpus asserts the identifier's SHAPE, never its literal value, and the replay reports the emulator's value failing that shape assertion.
Emulator: HTTP 200 (status matches) with SAMLProviderUUID `7XIKBXLQ2N2ILRIT6ZQA3VGTXAE627ZI` — a 32-character base32-style token minted by the emulator's own id generator, which does not match the shape the recording expects for this member.
Why: a client that stores or correlates the provider's unique identifier, or that validates it before echoing it back, is handed an identifier in a form AWS never emits for this member, so round-trip and format checks on the SAML provider identity diverge.
Fix: the SAML-provider identifier minting in the GetSAMLProvider read path / the SAML provider's state record — it must mint SAMLProviderUUID in the form AWS uses for privateKeyIdType, not from the generic emulator id generator. The literal recorded value is a per-run value and is NOT a requirement; the shape is.
Traces: iam-identity-providers-saml-and-oidc-batch6#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, bootstrap_signal false, 2637 steps, 61 mismatched). The three clusters below carry empty stub_path and empty owned_by — nothing already filed covers them.

Cause 1 — fixture iam-detach-group-policy-non-policy-arn-rejected, step task#4, operation DetachGroupPolicy, verdict mismatch:
  expected_status 400 -> actual_status 400
  $.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidInput', got 'ValidationError')
  divergence_key: service=iam|DetachGroupPolicy|status=400->400|keys=$.ErrorResponse.Error.Code
  (Error.Message is NOT reported as diverging, so the emulator's refusal text is already AWS's.)
  Smithy: DetachGroupPolicy errors = InvalidInputException (400, awsQueryError 'InvalidInput'), LimitExceededException (409), NoSuchEntityException (404), ServiceFailureException (500). No 'ValidationError' is bound to the operation.

Cause 2 — fixture iam-untag-policy-invalid-input, step task#2, operation UntagPolicy, verdict mismatch:
  expected_status 400 -> actual_status 400
  $.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidInput', got 'ValidationError')
  divergence_key: service=iam|UntagPolicy|status=400->400|keys=$.ErrorResponse.Error.Code
  Smithy: UntagPolicy errors = ConcurrentModificationException (409), InvalidInputException (400, awsQueryError 'InvalidInput'), NoSuchEntityException (404), ServiceFailureException (500).

Cause 3 — fixture iam-identity-providers-saml-and-oidc-batch6, step task#3, operation GetSAMLProvider, verdict mismatch:
  expected_status 200 -> actual_status 200
  $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID: value_mismatch (expected '<shaped-not-asserted>', got '7XIKBXLQ2N2ILRIT6ZQA3VGTXAE627ZI')
  divergence_key: service=iam|GetSAMLProvider|status=200->200|keys=$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID
  Smithy: GetSAMLProviderResponse.SAMLProviderUUID -> privateKeyIdType, @length 22-64, @pattern ^[A-Z0-9]+$.

## Steps to Reproduce
1. Clone the repo and call replay_wire_corpus() against the emulator built from it.
2. Cause 1: replay fixture iam-detach-group-policy-non-policy-arn-rejected, step task#4 — DetachGroupPolicy with the recorded ARN-shape-invalid PolicyArn. Observe HTTP 400 with $.ErrorResponse.Error.Code = 'ValidationError'; AWS answers the same 400 and the same Error.Message with Error.Code = 'InvalidInput'.
3. Cause 2: replay fixture iam-untag-policy-invalid-input, step task#2 — UntagPolicy with the recorded invalid input. Observe Error.Code 'ValidationError' where AWS returns 'InvalidInput' at the same 400 status and same message.
4. Cause 3: replay fixture iam-identity-providers-saml-and-oidc-batch6, step task#3 — GetSAMLProvider on the provider created earlier in the fixture. Compare GetSAMLProviderResult.SAMLProviderUUID against the shape the corpus asserts (privateKeyIdType: 22-64 chars, ^[A-Z0-9]+$, AWS's provider-UUID form); the emulator serves a generic 32-character emulator-minted token. Do not compare the literal recorded value — it is redacted as '<shaped-not-asserted>' precisely because it is per-run.
5. Re-replay all three steps after the fix; causes 1 and 2 must also leave the opposite-direction steps in 20261211T194948Z-iam-tag-key-and-arn-shape-rejections-are-skipped.md (AttachGroupPolicy#task#3, ListPolicyTags#task#5) answering 'ValidationError'.
