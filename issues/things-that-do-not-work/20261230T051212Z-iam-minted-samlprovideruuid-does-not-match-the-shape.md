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
Issue-Commit: 61de967c7b88c2d30e51073e9b393f2be8fdeecf

# IAM minted SAMLProviderUUID does not match the shape AWS returns

> _Note: this issue was identified against the code base at commit `61de967c7b88c2d30e51073e9b393f2be8fdeecf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSAMLProvider

## Description
One cause: the SAMLProviderUUID the emulator mints for a SAML provider is not of the form AWS returns, so the replay's shape assertion on that member fails even though the literal value is correctly not compared.
AWS: Smithy: GetSAMLProvider output member SAMLProviderUUID targets privateKeyIdType with @length min 22 / max 64 and @pattern "^[A-Z0-9]+$"; the operation returns 200 with GetSAMLProviderResult. The recorded value is redacted to a shape assertion ('<shaped-not-asserted>'), so the requirement is the SHAPE, never a particular literal: AWS mints a stable, opaque uppercase base32 identifier for the provider and returns the same value on every subsequent read of that provider. Hypothesis: AWS's identifier is a 26-character base32 encoding of a 128-bit value, which is the length AWS's resource UUIDs of this family use; the emulator's is 22 characters, at the very bottom of the modeled @length range.
Emulator: returns 200 with SAMLProviderUUID '3FALFN9DGORQ2XGV76JOHA' (22 characters). It satisfies the model's @pattern and bare minimum @length but not the shape class the recording asserts, so the comparator reports value_mismatch against the shaped placeholder.
Why: a client that stores or validates the provider UUID against AWS's documented identifier form - for example a reconciler that round-trips the value through a field sized or regex-checked for AWS's identifier length - rejects or truncates an id the emulator considers valid, and the divergence surfaces only against the emulator.
Fix: the SAML provider state's identifier minting - generate SAMLProviderUUID in AWS's form (uppercase base32 of a full 128-bit value, length matching AWS's identifier family) and keep it stable for the provider's lifetime.
Traces: iam-identity-providers-saml-and-oidc-batch6#task#3.

## Evidence
GetSAMLProvider, status 200 vs 200: $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID value_mismatch - expected '<shaped-not-asserted>' (the recorded value is redacted, so only its shape is asserted), got '3FALFN9DGORQ2XGV76JOHA'. The emulator's value is 22 uppercase-alphanumeric characters; it satisfies the model's @pattern ^[A-Z0-9]+$ and the @length minimum of 22, which is why the divergence is in the shape class and not in the pattern. No other member of the response diverges.

## Steps to Reproduce
1. Replay fixture iam-identity-providers-saml-and-oidc-batch6, step task#3: it creates a SAML provider and then calls GetSAMLProvider, comparing $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID against the recorded shape.
2. Equivalently: CreateSAMLProvider followed by GetSAMLProvider on the returned ARN, and inspect the returned SAMLProviderUUID's length and encoding.
