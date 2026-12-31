Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: payment-cryptography-data.decrypt-data-ecdh-shared-information-non-hex-rejected
Issue-Shape-Id: com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Key: payment-cryptography-data.decrypt-data-ecdh-shared-information-non-hex-rejected|run#19|AssertionError|assert neighbour == ("ValidationException", "ECDH is not supported for this operation."), (
Issue-Finder-Service: com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Trace-Services: com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Commit: c5a51e436b08847e8c507a08801b18ad5e305c29

# DecryptData with an ECDH wrapped key answers NotImplemented instead of ValidationException "ECDH is not supported for this operation."

> _Note: this issue was identified against the code base at commit `c5a51e436b08847e8c507a08801b18ad5e305c29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DecryptData

## Description
Cause 1 of 1: DecryptData refuses a request carrying WrappedKey/WrappedKeyMaterial/DiffieHellmanSymmetricKey with the scaffold error NotImplemented rather than the operation's modeled refusal of ECDH keys. Failing check id: payment-cryptography-data.decrypt-data-ecdh-shared-information-non-hex-rejected.

AWS: Smithy (com-amazonaws-paymentcryptographydata-paymentcryptographydataplane) models DecryptData with an optional WrappedKey member and the errors AccessDeniedException(403), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429) and ValidationException(400); NotImplemented is not a modeled or common error. Validation runs in two stages, and the recording shows both: the constraint stage first checks SharedInformation against the member's pattern ^(?:[0-9a-fA-F][0-9a-fA-F])+$ — a value containing 'G' is refused HTTP 400 ValidationException with "1 validation error detected. Value at '/WrappedKey/WrappedKeyMaterial/DiffieHellmanSymmetricKey/SharedInformation' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(?:[0-9a-fA-F][0-9a-fA-F])+$" (fixed text apart from the JSON pointer of the offending member and the pattern, both taken from the request path and the model). Once the pattern passes, DecryptData refuses the ECDH key itself with HTTP 400 ValidationException and the message "ECDH is not supported for this operation." — wholly fixed text, no request values. The emulator already produces the first refusal correctly; only the second diverges.

Emulator: an all-hex SharedInformation yields error code NotImplemented with message "operation DecryptData with a WrappedKey is scaffolded but not implemented in this emulator" instead of ValidationException 400 "ECDH is not supported for this operation."

Why: a client that supplies an ECDH wrapped key to DecryptData gets an unmodeled error code its SDK cannot classify, and loses the signal that DecryptData does not accept ECDH-derived keys at all (which should steer it to the ECDH-capable operations). Worse, the pattern check and the semantic refusal become indistinguishable in kind, so a client cannot tell a malformed SharedInformation from an unsupported key establishment.

Fix: the DecryptData handler's WrappedKey validation in the payment-cryptography-data service crate — after the SharedInformation pattern check, a DiffieHellmanSymmetricKey must be rejected as ValidationException (400) with the fixed message "ECDH is not supported for this operation." instead of falling into the scaffold's NotImplemented branch.

Traces: payment-cryptography-data.decrypt-data-ecdh-shared-information-non-hex-rejected.

## Evidence
Expected (AWS): DecryptData(KeyIdentifier=<K3 agreement key ARN>, CipherText=<hex>, DecryptionAttributes={Symmetric:{Mode:CBC, InitializationVector:<hex>}}, WrappedKey={WrappedKeyMaterial:{DiffieHellmanSymmetricKey:{... SharedInformation: '7465726D696E616C2D3432'}}}) -> HTTP 400, Error.Code "ValidationException", Error.Message "ECDH is not supported for this operation."

Actual (emulator): ('NotImplemented', 'operation DecryptData with a WrappedKey is scaffolded but not implemented in this emulator'). The sibling case in the same check — the same request with a non-hex SharedInformation — is refused correctly with the ValidationException pattern message, confirming the divergence is specific to the post-constraint ECDH refusal.

## Steps to Reproduce
1. payment-cryptography: CreateKey an AES_128 TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY and EncryptData one hex block with Symmetric CBC + InitializationVector to obtain a ciphertext.
2. payment-cryptography: CreateKey two ECC_NIST_P256 ASYMMETRIC_KEY_PAIR / TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT keys; GetPublicKeyCertificate on the first and ImportKey its KeyCertificateChain as a RootCertificatePublicKey.
3. payment-cryptography-data: DecryptData with KeyIdentifier = the second agreement key, the ciphertext and CBC attributes from step 1, and WrappedKey={WrappedKeyMaterial:{DiffieHellmanSymmetricKey:{CertificateAuthorityPublicKeyIdentifier: imported root ARN, PublicKeyCertificate: sender KeyCertificate, KeyAlgorithm: AES_128, KeyDerivationFunction: NIST_SP800, KeyDerivationHashAlgorithm: SHA_256, SharedInformation: '7465726D696E616C2D3432'}}}.
4. Observe NotImplemented instead of HTTP 400 ValidationException "ECDH is not supported for this operation."
