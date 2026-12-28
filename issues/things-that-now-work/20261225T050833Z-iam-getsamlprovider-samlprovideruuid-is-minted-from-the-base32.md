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
Issue-Commit: 6f8fc9309ccd3e3714c91de8cee20645006dcd75

# iam GetSAMLProvider SAMLProviderUUID is minted from the base32 alphabet instead of the UUID AWS assigns

> _Note: this issue was identified against the code base at commit `6f8fc9309ccd3e3714c91de8cee20645006dcd75`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSAMLProvider

## Description
One cause.

Cause 1 of 1: GetSAMLProvider reports a SAMLProviderUUID whose character set is not the one the provider identifier AWS assigns is drawn from, so the value does not conform to the shape the recorded response carries for that member (fixture iam-identity-providers-saml-and-oidc-batch6, step task#3).

AWS: Smithy: GetSAMLProvider$SAMLProviderUUID targets privateKeyIdType, @length min 22 max 64, @pattern ^[A-Z0-9]+$; documented as "The unique identifier assigned to the SAML provider." The model publishes only that length and that alphabet, so beyond it this is recorded behavior only: the fixture records a real SAMLProviderUUID and asserts it by SHAPE rather than by literal value (the recorded value is carried as '<shaped-not-asserted>'), and the replay judges the emulator's value against that recorded shape. Hypothesis: the member is named a UUID, and a UUID written without its four '-' separators is 32 characters drawn from the HEX alphabet (0-9 plus A-F) — the only 32-character spelling that both matches the member's name and fits ^[A-Z0-9]+$ — which is the shape the recorded response's value has and which the emulator's value violates by using characters outside it. The status (200) and the rest of the response body are not in dispute; only this member's value shape is.

Emulator: for the same provider the emulator answers 200 with SAMLProviderUUID = '7XIKBXLQ2N2ILRIT6ZQA3VGTXAE627ZI' — 32 characters, but drawn from the RFC 4648 base32 alphabet (A-Z plus the digits 2-7). Characters such as X, K, L, Q, N, I, R, T, Z, V, G and the digits 2/3/6/7 cannot occur in a hex-spelled UUID, so although the value satisfies the modeled length and ^[A-Z0-9]+$ it is not a value of the family AWS mints. The replay reports: $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID: value_mismatch (expected '<shaped-not-asserted>', got '7XIKBXLQ2N2ILRIT6ZQA3VGTXAE627ZI'). This is a deliberate choice in the emulator, not an accident: the id is minted as 32 characters of the base32 alphabet, and the code comment beside it explicitly declines to narrow the alphabet to "the sixteen a digest is written in".

Why: a client that stores or validates the provider identifier as a UUID — parsing it back into a 128-bit value, re-inserting the separators, or matching it against a hex pattern — rejects or mangles every provider this emulator creates, even though the same code works against AWS. The identifier is opaque but its alphabet is observable, so any round-trip through a UUID type fails here and only here.

Fix: the SAML provider identifier minting in the IAM crate's state (the SAMLProviderUUID id family and its character width/alphabet), which CreateSAMLProvider calls once when the provider record is written and GetSAMLProvider only reports back unchanged. The read path is correct — it hands back the stored value verbatim — so the alphabet the value is minted from is the single place to change; the stored width (32) already matches.

Traces: iam-identity-providers-saml-and-oidc-batch6#task#3 (the whole cluster, affected_count 1).

Not covered by an existing issue: the open IAM identifier issues name other families — '20261125T143516Z-iam-minted-access-key-ids-carry-an-emulator.md' covers access key ids carrying an EMULATOR marker, and the workload-identity-provider issues ('20261221T045001Z-...', '20261221T052246Z-...') cover AWPA-prefixed provider ids and their OutboundSigners/Tags. None of them mentions SAMLProviderUUID or privateKeyIdType, and the replay reports this cluster with an empty owned_by.

## Evidence
Replay cluster (verdict mismatch, divergence_key service=iam|GetSAMLProvider|status=200->200|keys=$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID):
  fixture_id: iam-identity-providers-saml-and-oidc-batch6
  step_key:   task#3
  expected_status 200, actual_status 200
  detail: $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID: value_mismatch (expected '<shaped-not-asserted>', got '7XIKBXLQ2N2ILRIT6ZQA3VGTXAE627ZI')
  affected: ["iam-identity-providers-saml-and-oidc-batch6#task#3"], affected_count 1
  stub_path: "" (not blocked by an unimplemented operation), owned_by: [] (no open issue carries this replay key)

Expected (AWS): SAMLProviderUUID is the provider identifier AWS assigns, recorded shape-asserted; a 32-character UUID spelling uses only 0-9 and A-F. Modeled bound: privateKeyIdType, length 22..64, pattern ^[A-Z0-9]+$.
Actual (emulator): a 32-character RFC 4648 base32 string containing characters no hex UUID can contain.

Emulator source backing the alphabet/width choice:
  services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/create_saml_provider.rs:354 — `let provider_uuid = store.next_saml_provider_uuid();` (minted once at create, stored on SamlProviderRecord.provider_uuid)
  services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/state.rs:588-602 — `SAML_PROVIDER_UUID_CHARACTERS: usize = 32` and `SAML_PROVIDER_UUID_FAMILY_KEY`; the doc comment takes the WIDTH from the uuid spelling but keeps the characters "drawn from the type's own alphabet"
  services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/state.rs:572-585 — the comment that explicitly declines to narrow the alphabet to the sixteen hex characters
  services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/state.rs:884-886 — `BASE32_ALPHABET = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"`, the alphabet actually used
  services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/get_saml_provider.rs:230 — the read reports the stored value unchanged

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture iam-identity-providers-saml-and-oidc-batch6, step task#3: the fixture creates a SAML provider (CreateSAMLProvider with a SAML 2.0 metadata document) and then calls GetSAMLProvider on the resulting SAMLProviderArn.
3. Read $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID in the 200 answer.
4. Observe a 32-character value drawn from the base32 alphabet (contains letters outside A-F and the digits 2-7), e.g. '7XIKBXLQ2N2ILRIT6ZQA3VGTXAE627ZI', where the recorded AWS answer carries a provider identifier of the UUID shape. The replay reports this as value_mismatch against the recorded shape assertion '<shaped-not-asserted>'.
5. Equivalently, without the corpus: CreateSAMLProvider followed by GetSAMLProvider against the emulator reproduces the same alphabet on every provider.
