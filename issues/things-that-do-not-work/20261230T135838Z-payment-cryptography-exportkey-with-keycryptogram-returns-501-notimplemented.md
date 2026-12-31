Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: payment-cryptography.export-key-cryptogram-unwraps-to-source-check-value payment-cryptography.export-key-cryptogram-certificate-not-chained-to-imported-root-rejected
Issue-Shape-Id: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Key: payment-cryptography|ExportKey|NotImplemented
Issue-Key: payment-cryptography.export-key-cryptogram-certificate-not-chained-to-imported-root-rejected|run#17|AssertionError|assert refusal == (
Issue-Finder-Service: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Trace-Services: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Commit: c5a51e436b08847e8c507a08801b18ad5e305c29

# payment-cryptography: ExportKey with KeyCryptogram returns 501 NotImplemented and never validates the wrapping certificate's chain (2 causes)

> _Note: this issue was identified against the code base at commit `c5a51e436b08847e8c507a08801b18ad5e305c29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportKey

## Description
Two root causes in the RSA-wrap-and-unwrap export path of `ExportKey`. Both must be closed before this issue is submitted.

Cause 1 of 2: ExportKey with `KeyMaterial.KeyCryptogram` answers HTTP 501 `NotImplemented` instead of wrapping the key under the supplied RSA certificate.
AWS: `ExportKeyMaterial` is a union whose `KeyCryptogram` member targets `ExportKeyCryptogram` — "Parameter information for key material export using asymmetric RSA wrap and unwrap key exchange method" — with required `CertificateAuthorityPublicKeyIdentifier` and `WrappingKeyCertificate` and optional `WrappingSpec`. A successful export is HTTP 200 carrying `WrappedKey` (`KeyMaterial`, `WrappedKeyMaterialFormat`, `WrappingKeyArn`, `KeyCheckValue`), where `KeyMaterial` is the key under export wrapped to the public key in `WrappingKeyCertificate` (RSA-OAEP, SHA-256 per the default WrappingSpec) so the holder of that certificate's private key can unwrap it and recompute the exported key's own `KeyCheckValue`. The operation's modelled error set is AccessDeniedException(403), ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ServiceUnavailableException(503), ThrottlingException(429), ValidationException(400); `NotImplemented`/501 is not among them.
Emulator: after checking only that `CertificateAuthorityPublicKeyIdentifier` names an existing exportable key, the handler returns HTTP 501, code `NotImplemented`, message `operation ExportKey for an RSA key cryptogram is scaffolded but not implemented in this emulator`. No cryptogram is ever built.
Why: the documented RSA wrap-and-unwrap key-exchange flow (keys-export) cannot be exercised at all; a client cannot move a working key out of the service to a counterparty, and it receives a status and error code the operation does not model, so its modelled-error handling does not apply.
Failing checks: payment-cryptography.export-key-cryptogram-unwraps-to-source-check-value, payment-cryptography.export-key-cryptogram-certificate-not-chained-to-imported-root-rejected.

Cause 2 of 2: ExportKey with `KeyMaterial.KeyCryptogram` does not verify that `WrappingKeyCertificate` chains to the root named by `CertificateAuthorityPublicKeyIdentifier`.
AWS: the operation's own documentation requires the wrapping key certificate's chain to be signed by the root certificate imported as `CertificateAuthorityPublicKeyIdentifier`. A `WrappingKeyCertificate` carrying the right subject and issuer names but signed by a DIFFERENT (impostor) CA key is refused with `ValidationException` (HTTP 400) and the message `PublicKey certificate verification failed: CertificateValidationFailedError`; the key under export is untouched — a following GetKey still reads `KeyState` CREATE_COMPLETE and `Exportable` true — and the SAME certificate re-signed by the genuine anchor then exports successfully. In that message, `PublicKey certificate verification failed: ` and the failure name `CertificateValidationFailedError` are fixed text; no ARN, certificate subject or other request value is interpolated into it.
Emulator: the chain is never checked. The handler's pre-check for the asymmetric mechanisms only resolves `CertificateAuthorityPublicKeyIdentifier` as a key identifier; `WrappingKeyCertificate` is not verified against it, so the forged, unchained certificate reaches the 501 of Cause 1 and is refused with `('NotImplemented', 'operation ExportKey for an RSA key cryptogram is scaffolded but not implemented in this emulator')` instead of the chain-validation `ValidationException`. The handler's own comment asserts this branch is "unreachable until that import exists", but `ImportKey` for a `RootCertificatePublicKey` now succeeds, so the branch IS reachable and the missing chain check is live.
Why: the trust boundary of the export is not enforced. Once Cause 1 is fixed without Cause 2, the emulator would hand the wrapped key material to ANY certificate a caller supplies, regardless of who signed it — a client verifying that an unchained wrapping certificate is rejected cannot distinguish a trust refusal from an unimplemented feature today, and would get a silent key disclosure tomorrow.
Failing check: payment-cryptography.export-key-cryptogram-certificate-not-chained-to-imported-root-rejected.

Fix: the ExportKey handler's `KeyCryptogram` branch and the control-plane state's asymmetric-export validation — the chain verification of `WrappingKeyCertificate` against the imported root belongs in that validation (ahead of any wrapping), and the RSA-OAEP cryptogram and the `WrappedKey` it populates belong in the state's export path beside the TR-31 one.

Traces: services/service-com-amazonaws-paymentcryptography-paymentcryptographycontrolplane/src/ops/export_key.rs lines 269-281 (the KeyCryptogram branch: `check_asymmetric_export` on the CA identifier only, then the unconditional 501) and the comment at lines 246-255 that records the assumption the branch is unreachable.

## Evidence
Cause 1 — expected (AWS): HTTP 200 with `WrappedKey.KeyMaterial` = the exported AES_128 key wrapped RSA-OAEP(SHA-256) to the public key in `WrappingKeyCertificate`, such that the certificate's private key unwraps it to material whose AES-CMAC-over-a-zero-block check value equals the exported key's own `KeyCheckValue`.
Actual: `botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ExportKey operation: operation ExportKey for an RSA key cryptogram is scaffolded but not implemented in this emulator` (HTTP 501). Check payment-cryptography.export-key-cryptogram-unwraps-to-source-check-value.

Cause 2 — expected (AWS): the forged, unchained wrapping certificate draws exactly `('ValidationException', 'PublicKey certificate verification failed: CertificateValidationFailedError')` (HTTP 400), the key under export still reads (KeyState, Exportable) == ('CREATE_COMPLETE', True), and the genuine certificate then exports.
Actual: `AssertionError: the unchained certificate drew ('NotImplemented', 'operation ExportKey for an RSA key cryptogram is scaffolded but not implemented in this emulator')` — the chain is never examined. Check payment-cryptography.export-key-cryptogram-certificate-not-chained-to-imported-root-rejected (mismatch at check line 142).

Message anatomy for Cause 2: `PublicKey certificate verification failed: CertificateValidationFailedError` is wholly fixed text; it carries no value from the request or from state.

## Steps to Reproduce
1. Generate an RSA-4096 anchor key and a self-signed CA certificate for it (BasicConstraints ca=true, keyCertSign), plus an independent RSA-4096 "impostor" CA key and an RSA-4096 "transport" key.
2. ImportKey with KeyMaterial.RootCertificatePublicKey = {KeyAttributes:{KeyUsage: TR31_S0_ASYMMETRIC_KEY_FOR_DIGITAL_SIGNATURE, KeyClass: PUBLIC_KEY, KeyAlgorithm: RSA_4096, KeyModesOfUse:{Verify:true}}, PublicKeyCertificate: base64(PEM of the anchor cert)}; keep its KeyArn as ANCHOR.
3. CreateKey with KeyAttributes {KeyUsage: TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY, KeyClass: SYMMETRIC_KEY, KeyAlgorithm: AES_128, KeyModesOfUse:{Encrypt,Decrypt,Wrap,Unwrap}}, Exportable true; keep its KeyArn as WORKING and note its KeyCheckValue.
4. Cause 2: issue a leaf certificate for the transport public key with the anchor's issuer name but SIGNED BY THE IMPOSTOR key, and call ExportKey(ExportKeyIdentifier=WORKING, KeyMaterial={KeyCryptogram:{CertificateAuthorityPublicKeyIdentifier: ANCHOR, WrappingKeyCertificate: base64(PEM of that leaf)}}). Observe ('NotImplemented', HTTP 501) instead of ('ValidationException', 'PublicKey certificate verification failed: CertificateValidationFailedError', HTTP 400).
5. Cause 1: re-issue the same leaf SIGNED BY THE ANCHOR and repeat the ExportKey call. Observe HTTP 501 NotImplemented instead of a 200 whose WrappedKey.KeyMaterial, decrypted with the transport private key under RSA-OAEP(SHA-256), has an AES-CMAC check value equal to WORKING's KeyCheckValue.
