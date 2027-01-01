Issue-Source: trace-sweep-divergence
Issue-Trace: iam-saml-provider-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-saml-provider-lifecycle iam-saml-provider-update iam-identity-providers-saml-and-oidc-batch6
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetSAMLProvider|2xx->2xx|$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLKeyHash
Issue-Related: 20261230T051212Z-iam-minted-samlprovideruuid-does-not-match-the-shape.md
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 0292265cc2e9294f6c5beac027099d5c90ca8aa7

# iam: GetSAMLProvider never returns the SAMLKeyHash list AWS publishes

> _Note: this issue was identified against the code base at commit `0292265cc2e9294f6c5beac027099d5c90ca8aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSAMLProvider

## Description
GetSAMLProvider answers 200 but never carries the provider's key-hash list, on both the create path and the update path.

Cause 1 of 2: GetSAMLProvider after CreateSAMLProvider/UpdateSAMLProvider omits the key-hash list.
AWS: Smithy: GetSAMLProviderResponse.SAMLKeyHashes -> SAMLKeyHashListType, a list of SAMLKeyHashEntry, documented as 'The key hashes associated with the SAML provider, grouped by identity provider issuer' / 'each of which pairs a SAML identity provider issuer with its key hashes'. On the query wire (recorded behavior) the list is serialized under GetSAMLProviderResult as the element SAMLKeyHash, each member carrying IssuerURL (the issuer from the provider's SAMLMetadataDocument) and KeyHashes.member (one hex digest per signing certificate in that metadata). AWS derives the entries from the metadata document, so every provider created or updated with metadata has at least one entry.
Emulator: status 200, but $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLKeyHash is missing (got None) — no key-hash element is emitted at all, for a provider just created from a metadata document and for one just updated with new metadata.
Why: a client that rotates a SAML signing certificate verifies the rotation by reading back the key hashes for the issuer; with the member absent it can never confirm which key the provider trusts, and federation-config auditing sees a provider with no keys.
Fix: the SAML-provider state plus the GetSAMLProvider handler/serializer — compute and store the per-issuer key hashes when CreateSAMLProvider/UpdateSAMLProvider ingest a metadata document, and serialize the list under the SAMLKeyHash element.

Cause 2 of 2: same omission on the identity-provider batch path, where the response also fails the SAMLProviderUUID shape assertion.
AWS: as Cause 1 for the key hashes. For the id, Smithy: GetSAMLProviderResponse.SAMLProviderUUID -> privateKeyIdType, length 22..64, pattern ^[A-Z0-9]+$ — the recording asserts the shape, not a literal value.
Emulator: SAMLKeyHash missing again (got None) on the read-back of a provider created in this fixture; the SAMLProviderUUID returned ('3FALFN9DGORQ2XGV76JOHA' in the replay) also fails the recording's shape assertion. The SAMLProviderUUID half is already owned by the open issue 20261230T051212Z-iam-minted-samlprovideruuid-does-not-match-the-shape.md and is named here only to explain the rest of this step's detail; the key-hash omission is this issue's cause and is not covered there.
Why: as Cause 1 — the provider's trusted keys are invisible to every reader.
Fix: as Cause 1.

Traces: iam-saml-provider-lifecycle#task#2 (also covers iam-saml-provider-update#task#3 in the same cluster); iam-identity-providers-saml-and-oidc-batch6#task#3.

## Evidence
Cause 1 — fixture iam-saml-provider-lifecycle step task#2, GetSAMLProvider, expected 200 / actual 200 (cluster also contains iam-saml-provider-update#task#3):
  $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLKeyHash: missing — expected {'member': {'IssuerURL': 'https://sim2real-probe.example.com/saml/metadata', 'KeyHashes': {'member': 'ab074c1a09e4a3c9fe5fe1c5d08a74f5ab7d8407c6795d47570dceed1404433d1ba330558584394ff4f953f0ffb5e623'}}}, got None

Cause 2 — fixture iam-identity-providers-saml-and-oidc-batch6 step task#3, GetSAMLProvider, expected 200 / actual 200:
  $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLKeyHash: missing — expected {'member': {'IssuerURL': 'https://www.example.com/saml/idp', 'KeyHashes': {'member': '3cba5db9e9e8ce9426debd64d007fa933a92b5f42f4e7274a053aef3d7fe8ca0464d31d13459b0863fbcfb21fafbee7c'}}}, got None
  $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID: value_mismatch (expected '<shaped-not-asserted>', got '3FALFN9DGORQ2XGV76JOHA') — already owned by 20261230T051212Z-iam-minted-samlprovideruuid-does-not-match-the-shape.md

(The issuer URLs and digests above are the fixtures' own values; the requirement is that one entry per issuer, with that issuer's certificate digests, is present.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture iam-saml-provider-lifecycle step task#2: CreateSAMLProvider with a metadata document, then GetSAMLProvider — the result carries no SAMLKeyHash element.
3. Replay fixture iam-saml-provider-update step task#3 (same cluster) and iam-identity-providers-saml-and-oidc-batch6 step task#3 for the update and batch paths; the element is absent in both.
