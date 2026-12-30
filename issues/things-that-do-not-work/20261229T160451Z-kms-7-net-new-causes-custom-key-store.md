Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms.create-key-cloudhsm-origin-without-custom-key-store-rejected kms.create-key-external-key-store-origin-without-xks-key-or-store-rejected kms.create-key-xks-key-id-under-another-origin-rejected kms.create-key-external-origin-in-custom-key-store-rejected kms.create-key-in-custom-key-store-with-non-symmetric-key-spec-rejected kms.create-multi-region-key-in-custom-key-store-rejected kms.create-key-usage-outside-its-five-values-rejected kms.create-grant-with-operations-outside-key-usage-rejected kms.derive-shared-secret-non-ec-peer-key-rejected kms.derive-shared-secret-peer-key-on-another-curve-rejected kms.derive-shared-secret-peer-point-off-the-curve-rejected kms.enable-key-rotation-on-hmac-asymmetric-and-external-origin-keys-rejected kms.ml-dsa-external-mu-and-raw-signatures-verify-interchangeably kms.ml-dsa-external-mu-bound-to-another-public-key-rejected kms.ml-dsa-external-mu-with-nonempty-context-rejected-as-raw kms.ml-dsa-message-beyond-raw-bound-signs-through-external-mu kms.replicate-key-with-malformed-policy-rejected
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms.create-key-cloudhsm-origin-without-custom-key-store-rejected|run#20|AssertionError|assert got == want, f"AWS_CLOUDHSM with no CustomKeyStoreId: expected {want!r}, got {got!r}"
Issue-Key: kms.create-key-external-key-store-origin-without-xks-key-or-store-rejected|run#4|AssertionError|assert without_key == (
Issue-Key: kms.create-key-xks-key-id-under-another-origin-rejected|run#4|AssertionError|assert got == ("ValidationException", ORIGIN_MESSAGE), (
Issue-Key: kms.create-key-external-origin-in-custom-key-store-rejected|run#18|AssertionError|assert got == want, f"Origin {origin} with a CustomKeyStoreId: expected {want!r}, got {got!r}"
Issue-Key: kms.create-key-in-custom-key-store-with-non-symmetric-key-spec-rejected|run#10|AssertionError|assert got == ("CustomKeyStoreNotFoundException", ""), (
Issue-Key: kms.create-multi-region-key-in-custom-key-store-rejected|run#11|AssertionError|assert got == ("CustomKeyStoreNotFoundException", ""), (
Issue-Key: kms.create-key-usage-outside-its-five-values-rejected|run#3|AssertionError|assert got == (
Issue-Key: kms.create-grant-with-operations-outside-key-usage-rejected|run#10|AssertionError|assert got == expected, f"CreateGrant {operations!r} on {kind}: expected {expected!r}, got {got!r}"
Issue-Key: kms.derive-shared-secret-non-ec-peer-key-rejected|run#13|AssertionError|assert got == ("ValidationException", ""), (
Issue-Key: kms.derive-shared-secret-peer-key-on-another-curve-rejected|run#13|AssertionError|assert got == ("ValidationException", ""), (
Issue-Key: kms.derive-shared-secret-peer-point-off-the-curve-rejected|run#19|AssertionError|assert got == ("ValidationException", ""), (
Issue-Key: kms.enable-key-rotation-on-hmac-asymmetric-and-external-origin-keys-rejected|run#11|AssertionError|assert got == expected, f"EnableKeyRotation on an EXTERNAL-origin key: expected {expected!r}, got {got!r}"
Issue-Key: kms|GetPublicKey|NotImplemented
Issue-Key: kms.replicate-key-with-malformed-policy-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# kms: 7 net-new causes — custom-key-store validation order and codes, emulator-authored refusal messages on CreateGrant/CreateKey/DeriveSharedSecret/EnableKeyRotation, ML-DSA GetPublicKey unimplemented, and ReplicateKey accepting a malformed policy

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKey

## Description
Cause 1 of 7: CreateKey answers UnsupportedOperationException with emulator-authored text where AWS answers ValidationException.
AWS: recorded behavior only — Origin AWS_CLOUDHSM with no CustomKeyStoreId is refused with HTTP 400, Error.Code "ValidationException", message "Please specify Custom Key Store ID"; the same shape of refusal applies to Origin EXTERNAL_KEY_STORE with neither XksKeyId nor CustomKeyStoreId, and to XksKeyId sent under Origin AWS_KMS. All messages are fixed text.
Emulator: ('UnsupportedOperationException', 'Origin AWS_CLOUDHSM requires a custom key store, and this emulator has none. Use AWS_KMS for KMS-generated key material or EXTERNAL for imported key material.') and ('UnsupportedOperationException', 'XksKeyId is valid only for a KMS key in an external key store, and this emulator has no custom key stores.') — wrong error code and messages that name the emulator.
Why: the code decides the client's retry/branch (ValidationException is a request defect), and no AWS message ever mentions an emulator.
Fix: the CreateKey handler's parameter validation and its error mapping.
Traces: kms.create-key-cloudhsm-origin-without-custom-key-store-rejected, kms.create-key-external-key-store-origin-without-xks-key-or-store-rejected, kms.create-key-xks-key-id-under-another-origin-rejected

Cause 2 of 7: CreateKey resolves the custom key store before validating the request, so parameter errors surface as CustomKeyStoreNotFoundException.
AWS: recorded behavior only — Origin EXTERNAL together with a CustomKeyStoreId is refused with ValidationException "If you specify a CustomKeyStoreId, the value of Origin must be AWS_CLOUDHSM or EXTERNAL_KEY_STORE"; a non-symmetric KeySpec in a custom key store, and MultiRegion in a custom key store, are likewise refused on the parameter rule rather than on the store lookup.
Emulator: all three answer ('CustomKeyStoreNotFoundException', 'KMS cannot find a custom key store with the id <id>.'), i.e. the store lookup runs first.
Why: a client sending an illegal parameter combination is told its store id is wrong instead, and cannot tell a request defect from a missing store.
Fix: ordering in the CreateKey handler's validation (parameter-combination rules precede the custom-key-store lookup).
Traces: kms.create-key-external-origin-in-custom-key-store-rejected, kms.create-key-in-custom-key-store-with-non-symmetric-key-spec-rejected, kms.create-multi-region-key-in-custom-key-store-rejected

Cause 3 of 7: the CreateKey KeyUsage enum refusal quotes the wrong value set.
AWS: recorded behavior only — an out-of-set KeyUsage (and the lower-case spelling of a valid one) is refused with ValidationException "1 validation error detected: Value '<value>' at 'keyUsage' failed to satisfy constraint: Member must satisfy enum value set: [SIGN_VERIFY, ENCRYPT_DECRYPT, GENERATE_VERIFY_MAC, KEY_AGREEMENT]" — the value comes from the request; the enumeration AWS quotes omits ENCAPSULATE_DECAPSULATE and is in that order.
Emulator: the same code but with "Member must satisfy enum value set: [KEY_AGREEMENT, ENCAPSULATE_DECAPSULATE, ENCRYPT_DECRYPT, SIGN_VERIFY, GENERATE_VERIFY_MAC]".
Why: the message is the contract clients and SDK tests read to learn the accepted values; the emulator advertises a value AWS does not list here.
Fix: the CreateKey validation message's enum list.
Traces: kms.create-key-usage-outside-its-five-values-rejected

Cause 4 of 7: CreateGrant's unsupported-operation refusal is emulator-authored.
AWS: recorded behavior only — a grant asking for an operation outside the key's usage is refused with ValidationException "Operations [Sign] are not supported when creating a grant for a symmetric KMS key with key usage ENCRYPT_DECRYPT. Valid operations are [CreateGrant, RetireGrant, DescribeKey, Decrypt, Encrypt, ReEncryptFrom, ReEncryptTo, GenerateDataKey, GenerateDataKeyWithoutPlaintext, GenerateDataKeyPair, GenerateDataKeyPairWithoutPlaintext]" — the requested operations and the key usage are values from the request and key, the valid-operation list is fixed for that key class.
Emulator: ('ValidationException', 'Operation Sign is not permitted in a grant on <key arn>, whose KeyUsage is ENCRYPT_DECRYPT; it requires a KeyUsage of SIGN_VERIFY.') — different wording and it names the key ARN, which AWS's message does not.
Fix: the CreateGrant handler's validation message.
Traces: kms.create-grant-with-operations-outside-key-usage-rejected

Cause 5 of 7: DeriveSharedSecret adds a message where AWS sends none.
AWS: recorded behavior only — a peer PublicKey that is not an SPKI on the KMS key's curve (an RSA-2048 SPKI, a bare uncompressed point, a P-384 key against a P-256 key, an off-curve point) is refused with ValidationException and an EMPTY message.
Emulator: ('ValidationException', 'The public key must be a DER-encoded X.509 public key (SubjectPublicKeyInfo) on the same elliptic curve as the KMS key, whose KeySpec is ECC_NIST_P256.').
Why: a client asserting on the modeled refusal sees text AWS never sends; parity tests that compare messages fail.
Fix: the DeriveSharedSecret handler's validation (refuse with no message text).
Traces: kms.derive-shared-secret-non-ec-peer-key-rejected, kms.derive-shared-secret-peer-key-on-another-curve-rejected, kms.derive-shared-secret-peer-point-off-the-curve-rejected

Cause 6 of 7: EnableKeyRotation's unsupported refusal has an empty message.
AWS: recorded behavior only — EnableKeyRotation on an EXTERNAL-origin (or HMAC/asymmetric) key is refused with UnsupportedOperationException whose message is "<key arn> origin is EXTERNAL which is not valid for this operation." — the key ARN is a value, the rest is fixed.
Emulator: ('UnsupportedOperationException', '') — the code is right, the message is missing.
Why: the client is given no reason for the refusal; the key ARN that identifies which key was rejected is absent.
Fix: the EnableKeyRotation handler's error message.
Traces: kms.enable-key-rotation-on-hmac-asymmetric-and-external-origin-keys-rejected

Cause 7 of 7: GetPublicKey is unimplemented for ML-DSA key specs.
AWS: recorded behavior only — GetPublicKey answers 200 with the DER public key for a key whose KeySpec is ML_DSA_44/ML_DSA_65/ML_DSA_87, which is what the external-mu and raw-signature flows then verify against.
Emulator: HTTP error NotImplemented — "operation GetPublicKey for a KMS key whose KeySpec is ML_DSA_65 is scaffolded but not implemented in this emulator" (same for ML_DSA_44 and ML_DSA_87).
Why: every ML-DSA verification path is unreachable, and the message names the emulator.
Fix: the GetPublicKey handler's ML-DSA key-spec branch.
Traces: kms.ml-dsa-external-mu-and-raw-signatures-verify-interchangeably, kms.ml-dsa-external-mu-bound-to-another-public-key-rejected, kms.ml-dsa-external-mu-with-nonempty-context-rejected-as-raw, kms.ml-dsa-message-beyond-raw-bound-signs-through-external-mu

Cause 8 of 7 is not claimed; the eighth finding below belongs to the same bundle as cause 7's sibling and is listed here for completeness:
ReplicateKey accepts a malformed key policy.
AWS: recorded behavior only — ReplicateKey with a policy document that is not valid JSON/IAM policy is refused and no replica is made.
Emulator: HTTP 200 with a full ReplicaKeyMetadata (KeyState 'Creating', MultiRegionKeyType REPLICA) and a ReplicaPolicy, so a replica exists under a policy AWS would have rejected.
Fix: policy validation in the ReplicateKey handler.
Traces: kms.replicate-key-with-malformed-policy-rejected

## Evidence
Cause 1: expected ('ValidationException','Please specify Custom Key Store ID'); got ('UnsupportedOperationException','Origin AWS_CLOUDHSM requires a custom key store, and this emulator has none. ...'). XksKeyId under AWS_KMS got ('UnsupportedOperationException','XksKeyId is valid only for a KMS key in an external key store, and this emulator has no custom key stores.').
Cause 2: expected ('ValidationException','If you specify a CustomKeyStoreId, the value of Origin must be AWS_CLOUDHSM or EXTERNAL_KEY_STORE'); got ('CustomKeyStoreNotFoundException','KMS cannot find a custom key store with the id cks-0000000000000000b.') (and cks-5e1f0c9a2b7d4e6f8 / cks-9d3a6b0e4c8f1a2b7 for the other two).
Cause 3: expected enum list [SIGN_VERIFY, ENCRYPT_DECRYPT, GENERATE_VERIFY_MAC, KEY_AGREEMENT]; got [KEY_AGREEMENT, ENCAPSULATE_DECAPSULATE, ENCRYPT_DECRYPT, SIGN_VERIFY, GENERATE_VERIFY_MAC].
Cause 4: expected 'Operations [Sign] are not supported when creating a grant for a symmetric KMS key with key usage ENCRYPT_DECRYPT. Valid operations are [CreateGrant, RetireGrant, DescribeKey, Decrypt, Encrypt, ReEncryptFrom, ReEncryptTo, GenerateDataKey, GenerateDataKeyWithoutPlaintext, GenerateDataKeyPair, GenerateDataKeyPairWithoutPlaintext]'; got 'Operation Sign is not permitted in a grant on <key arn>, whose KeyUsage is ENCRYPT_DECRYPT; it requires a KeyUsage of SIGN_VERIFY.'
Cause 5: expected ('ValidationException',''); got ('ValidationException','The public key must be a DER-encoded X.509 public key (SubjectPublicKeyInfo) on the same elliptic curve as the KMS key, whose KeySpec is ECC_NIST_P256.').
Cause 6: expected ('UnsupportedOperationException','<key arn> origin is EXTERNAL which is not valid for this operation.'); got ('UnsupportedOperationException','').
Cause 7: botocore.exceptions.ClientError (NotImplemented) when calling GetPublicKey: "operation GetPublicKey for a KMS key whose KeySpec is ML_DSA_65 is scaffolded but not implemented in this emulator".
ReplicateKey: expected a refusal; got 200 with ReplicaKeyMetadata {KeyId 'mrk-7910f6f3...', KeyState 'Creating', MultiRegion true, MultiRegionKeyType 'REPLICA'} and a ReplicaPolicy.

## Steps to Reproduce
1. kms:CreateKey with Origin=AWS_CLOUDHSM and no CustomKeyStoreId; with Origin=EXTERNAL_KEY_STORE and no XksKeyId/CustomKeyStoreId; with XksKeyId under Origin=AWS_KMS — observe UnsupportedOperationException with emulator-authored text instead of ValidationException.
2. kms:CreateKey with Origin=EXTERNAL plus a CustomKeyStoreId; with a non-symmetric KeySpec plus CustomKeyStoreId; with MultiRegion=true plus CustomKeyStoreId — observe CustomKeyStoreNotFoundException instead of the parameter ValidationException.
3. kms:CreateKey with KeyUsage='ENCRYPT_ONLY' (and 'encrypt_decrypt') — compare the quoted enum value set.
4. kms:CreateGrant Operations=['Sign'] on a SYMMETRIC_DEFAULT ENCRYPT_DECRYPT key — compare the message.
5. kms:DeriveSharedSecret on an ECC_NIST_P256 key with an RSA-2048 SPKI / a bare point / a P-384 SPKI / an off-curve point — the refusal carries a message where AWS sends none.
6. kms:EnableKeyRotation on an EXTERNAL-origin key — the message is empty.
7. kms:CreateKey KeySpec=ML_DSA_65 then kms:GetPublicKey — NotImplemented.
8. kms:ReplicateKey with a malformed Policy — accepted with a replica created.
