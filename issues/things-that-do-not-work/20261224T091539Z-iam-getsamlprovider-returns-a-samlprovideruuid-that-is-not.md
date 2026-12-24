Issue-Source: trace-sweep-divergence
Issue-Trace: iam-identity-providers-saml-and-oidc-batch6
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-identity-providers-saml-and-oidc-batch6
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetSAMLProvider|2xx->2xx|$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 44f720dc8be8fae9c7357802e72601c287db4536

# iam GetSAMLProvider returns a SAMLProviderUUID that is not an AWS-shaped IAM unique id

> _Note: this issue was identified against the code base at commit `44f720dc8be8fae9c7357802e72601c287db4536`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSAMLProvider

## Description
One cause.

Cause 1 of 1: GetSAMLProvider answers 200 but the SAMLProviderUUID member carries an identifier whose shape is not the one AWS mints for a SAML provider (fixture iam-identity-providers-saml-and-oidc-batch6, step task#3).

AWS: Smithy: GetSAMLProvider output member SAMLProviderUUID targets privateKeyIdType with @length min 22 / max 64 and @pattern ^[A-Z0-9]+$; its documentation is "The unique identifier assigned to the SAML provider." The operation is modeled with errors InvalidInputException (InvalidInput, 400), NoSuchEntityException (NoSuchEntity, 404) and ServiceFailureException (ServiceFailure, 500). The recorded AWS response for this step is a 200 whose SAMLProviderUUID value is shape-asserted rather than literal (the replay reports the expectation as '<shaped-not-asserted>'), i.e. the requirement is the FORM of the identifier AWS assigns, not the particular characters of one recording. Beyond the member being present on a 200 GetSAMLProvider read and matching the modeled identifier form, the model states nothing further about how the value is composed — recorded behavior only.

Emulator: for the same GetSAMLProvider read the emulator answers 200 but emits a SAMLProviderUUID whose shape does not match the recorded AWS identifier, so the step's shape assertion fails: the replay reports "$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID: value_mismatch (expected '<shaped-not-asserted>', got '7XIKBXLQ2N2ILRIT6ZQA3VGTXAE627ZI')". The emulator's value is a flat 32-character random uppercase-alphanumeric token with none of the structure AWS's assigned SAML-provider identifier carries; the particular characters above are this run's generated id and are NOT part of the requirement, only the form is. Hypothesis: the emulator mints this member from a generic opaque-token generator shared with other IAM identifiers rather than from an IAM unique-id minter that produces the identifier form AWS assigns to a SAML provider.

Why: a client that reads SAMLProviderUUID to key, correlate or validate a SAML provider — including SDK/console code and customer tooling that asserts the IAM identifier form before storing or echoing it back — receives a value that no AWS account would ever return. Validation of the identifier fails, or the value is persisted and later cannot be matched against a real AWS identifier, so a workflow verified against the emulator breaks against AWS even though the status code and every other member of the response agree.

Fix: belongs in the IAM SAML-provider identifier minting used by the GetSAMLProvider/CreateSAMLProvider handlers and the provider state that stores the id — the generator must produce the identifier form AWS assigns (and must satisfy privateKeyIdType: 22-64 characters, ^[A-Z0-9]+$), and GetSAMLProvider must serialize the stored id rather than a generic opaque token. The same id must be stable across reads of the same provider.

Traces: iam-identity-providers-saml-and-oidc-batch6#task#3 (the only affected step in the cluster; affected_count 1). No open issue covers this member — the nearest open IAM identifier issues, 20261125T143516Z-iam-minted-access-key-ids-carry-an-emulator.md (access-key ids) and 20261029T191504Z-sts-vended-credentials-and-policy-size-members-diverge.md (STS vended credentials), own different members on different operations and own the replay keys of their own steps, not this one.

## Evidence
Replay of fixture iam-identity-providers-saml-and-oidc-batch6, step task#3, operation GetSAMLProvider (service iam), verdict mismatch.

Expected (recorded AWS): HTTP 200; $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID present with an AWS-assigned SAML-provider identifier (recorded as shape-asserted: '<shaped-not-asserted>').
Actual (emulator): HTTP 200; $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID = '7XIKBXLQ2N2ILRIT6ZQA3VGTXAE627ZI'.

divergence_key: service=iam|GetSAMLProvider|status=200->200|keys=$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID

Status codes agree (200 vs 200); the divergence is purely the shape of the identifier in the SAMLProviderUUID member. Model reference: privateKeyIdType, @length 22-64, @pattern ^[A-Z0-9]+$. The 32-character token quoted above is this run's generated value and is an example, not a required value.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from that checkout.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Replay fixture iam-identity-providers-saml-and-oidc-batch6 up to step task#3: the fixture creates/registers a SAML provider and then calls GetSAMLProvider on its ARN.
4. Compare the GetSAMLProvider 200 response's $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID against the recorded AWS response's shape assertion for that member.
5. Observe the emulator returns a flat 32-character uppercase-alphanumeric token instead of an AWS-form IAM SAML-provider identifier, and the step is reported as a value_mismatch on that JSON path.
