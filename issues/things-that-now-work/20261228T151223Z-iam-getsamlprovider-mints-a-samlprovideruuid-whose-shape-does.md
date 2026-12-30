Issue-Source: trace-sweep-divergence
Issue-Trace: iam-identity-providers-saml-and-oidc-batch6
Issue-Step: task#3
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-identity-providers-saml-and-oidc-batch6
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetSAMLProvider|2xx->2xx|$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 35be591d944e563f8ce5d646632c9e6aa71d1d0f

# IAM GetSAMLProvider mints a SAMLProviderUUID whose shape does not match the id AWS returns

> _Note: this issue was identified against the code base at commit `35be591d944e563f8ce5d646632c9e6aa71d1d0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSAMLProvider

## Description
One cause.

Cause 1 of 1: the SAMLProviderUUID GetSAMLProvider returns is a 32-character hex digest rather than an id of the form AWS issues.
AWS: Smithy iam#GetSAMLProvider -> output member SAMLProviderUUID targets privateKeyIdType with @length min 1000-free constraints min 22 / max 64 and @pattern ^[A-Z0-9]+$; AWS issues this id when the SAML provider is created and returns the same id on every read. The fixture asserts the member's SHAPE only — the recorded value is redacted to '<shaped-not-asserted>' because the id is account-specific — and the emulator's value fails that shape assertion, so the recording tells us the served id is not drawn from the same alphabet/width AWS uses. Beyond the modelled length/pattern bounds the model says nothing more: recorded behavior only.
Emulator: returns 200 with SAMLProviderUUID 'B469BA82EE1522FFB2E6ADE332E5B2AC' — a fixed-width 32-character uppercase HEX digest, i.e. drawn only from [0-9A-F] rather than the full [A-Z0-9] id space, which is what the shape check rejects. The literal value is this run's instance; the defect is the generator's form.
Why: a client that stores the provider UUID and asserts it against the id form AWS documents (or that treats it as an opaque AWS-issued identifier of AWS's width/alphabet) rejects or mis-parses the emulator's value, and a test suite pinned to AWS's id shape fails against the emulator even though the provider exists.
Fix: the IAM SAML-provider state/handler that mints SAMLProviderUUID — it should generate the id in the form AWS issues (full [A-Z0-9] alphabet within the modelled 22-64 length) and persist it with the provider so every GetSAMLProvider read returns the same value.
Traces: iam-identity-providers-saml-and-oidc-batch6#task#3.

No open issue covers this; the closest, 20261225T144019Z-iam-createopenidconnectprovider-the-duplicate-url-entityalreadyexists-message-is.md, is about an OIDC-provider error message, and 20261125T143516Z-iam-minted-access-key-ids-carry-an-emulator.md covers minted access-key ids, not the SAML provider UUID.

## Evidence
Replay of trace set simparity-wire-aws-v1, divergence cluster (1 affected step):
fixture iam-identity-providers-saml-and-oidc-batch6, step task#3, operation GetSAMLProvider, expected status 200 / actual status 200, verdict mismatch:
  $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID: value_mismatch (expected '<shaped-not-asserted>', got 'B469BA82EE1522FFB2E6ADE332E5B2AC')

Model citation: Smithy iam#GetSAMLProvider output SAMLProviderUUID -> privateKeyIdType, @length {min: 22, max: 64}, @pattern ^[A-Z0-9]+$.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Fixture iam-identity-providers-saml-and-oidc-batch6, step task#3: create a SAML provider, then call GetSAMLProvider on its ARN.
4. Inspect GetSAMLProviderResult.SAMLProviderUUID: the emulator serves a 32-character uppercase hex digest, which fails the fixture's shape assertion for that member.
