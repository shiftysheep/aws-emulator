Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: payment-cryptography.alias-names-are-case-sensitive payment-cryptography.create-alias-name-above-256-characters-rejected payment-cryptography.create-alias-naming-absent-key-refused-leaves-name-unused payment-cryptography.data-plane-calls-through-keyless-alias-rejected payment-cryptography.deleted-alias-unusable-on-data-plane payment-cryptography.list-aliases-small-pages-show-each-alias-once-and-drop-deleted payment-cryptography.update-alias-to-absent-key-refused-alias-stays-keyless payment-cryptography.ecdh-party-certificate-from-other-ca-rejected payment-cryptography.ecdh-pin-derivation-key-pair-import-rejected payment-cryptography.ecdh-pin-translation-matches-counterparty-derived-keys payment-cryptography.export-key-cryptogram-certificate-not-chained-to-imported-root-rejected payment-cryptography.export-key-cryptogram-unwraps-to-source-check-value payment-cryptography.import-key-cryptogram-reports-kcv-of-unwrapped-material payment-cryptography.import-key-cryptogram-tdes-sha512-kcv-matches-local-x9-24 payment-cryptography.import-key-cryptogram-unissued-token-rejected payment-cryptography.import-key-cryptogram-wrapped-under-foreign-rsa-key-rejected payment-cryptography.import-key-cryptogram-wrapping-spec-mismatch-rejected payment-cryptography.create-key-agreement-pairs-echo-request-and-read-back-by-arn payment-cryptography.get-parameters-for-export-tr34-rsa-4096-signing-rejected payment-cryptography.get-parameters-for-import-symmetric-wrapping-algorithm-rejected payment-cryptography.get-parameters-for-import-tr34-symmetric-wrapping-rejected payment-cryptography.export-signing-certificate-verifies-under-its-ca
Issue-Key: payment-cryptography|CreateAlias|ValidationException
Issue-Key: payment-cryptography|ImportKey|NotImplemented
Issue-Key: payment-cryptography.import-key-cryptogram-unissued-token-rejected|run#10|AssertionError|assert (code, message) == ("ValidationException", "KeyBlock data in the imported payload is invalid."), (
Issue-Key: payment-cryptography.import-key-cryptogram-wrapped-under-foreign-rsa-key-rejected|run#10|AssertionError|assert refusal == (
Issue-Key: payment-cryptography.import-key-cryptogram-wrapping-spec-mismatch-rejected|run#12|AssertionError|assert got == want, f"the mismatched wrapping spec was refused with {got!r}, expected {want!r}"
Issue-Key: payment-cryptography.create-key-agreement-pairs-echo-request-and-read-back-by-arn|run#7|AssertionError|assert re.fullmatch(r"[0-9A-F]{8}", key["KeyCheckValue"]) and key["KeyCheckValueAlgorithm"] == "SHA_1", (
Issue-Key: payment-cryptography.get-parameters-for-export-tr34-rsa-4096-signing-rejected|run#5|AssertionError|assert (error.get("Code"), error.get("Message")) == ("ValidationException", expected), (
Issue-Key: payment-cryptography.get-parameters-for-import-symmetric-wrapping-algorithm-rejected|run#7|AssertionError|assert got == ("ValidationException", "WrappingKeyAlgorithm AES_256 is not valid for GetParametersForImport."), (
Issue-Key: payment-cryptography|GetParametersForImport|ValidationException
Issue-Key: payment-cryptography.export-signing-certificate-verifies-under-its-ca|run#11|ExtensionNotFound|usage = cert.extensions.get_extension_for_class(x509.KeyUsage).value
Issue-Finder-Service: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Trace-Services: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# payment-cryptography: eight control-plane divergences — CreateAlias refuses keyless aliases, ImportKey trusted-certificate and key-cryptogram material unimplemented, wrong KCV width, wrong GetParametersFor* validation

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAlias

## Description
Eight distinct root causes in the Payment Cryptography control plane, grounded in 22 failing behavioral checks. Each cause is numbered and carries its own failing check ids; all eight must be closed before this issue is submitted.

--- Cause 1 of 8: CreateAlias refuses a request that carries no KeyArn ---
AWS: Smithy model CreateAliasInput — `AliasName` (AliasName, len 7..256, pattern ^alias/[a-zA-Z0-9/_-]+$) is @required; `KeyArn` (KeyArn, len 70..150) is OPTIONAL. AWS accepts CreateAlias with only AliasName and returns `Alias` holding just `AliasName` (no `KeyArn`), creating an unbound alias that UpdateAlias can later point at a key. Modeled errors are AccessDeniedException(403), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), ValidationException(400).
Emulator: returns HTTP 400 `ValidationException` with message `KeyArn is required: an alias cannot be created without a key` for every CreateAlias that omits KeyArn. The handler comment at services/service-com-amazonaws-paymentcryptography-paymentcryptographycontrolplane/src/ops/create_alias.rs:209-220 reads the doc sentence "You can't create an alias without a key" as a required-member rule; the sentence describes the console relationship, not an input constraint, and the model marks KeyArn optional.
Why: a client cannot create an alias and bind it later — the whole keyless-alias lifecycle (create keyless, GetAlias with no KeyArn, UpdateAlias to bind, DeleteAlias) is unreachable, and the refusal arrives as a ValidationException on a request AWS accepts with 200. It is also the first call of most alias checks, so it hides every downstream alias behavior.
Fix: the CreateAlias handler's validation (src/ops/create_alias.rs) — drop the KeyArn-required guard and store `aliases[name] = None` when no KeyArn is present, keeping the existing ConflictException-on-duplicate and ResourceNotFoundException-on-absent-key paths for the bound case. The ResourceNotFoundException for an absent KeyArn must carry `ResourceId` set to the KeyArn from the request and an empty message, as it already does.
Traces: payment-cryptography.alias-names-are-case-sensitive, payment-cryptography.create-alias-name-above-256-characters-rejected, payment-cryptography.create-alias-naming-absent-key-refused-leaves-name-unused, payment-cryptography.data-plane-calls-through-keyless-alias-rejected, payment-cryptography.deleted-alias-unusable-on-data-plane, payment-cryptography.list-aliases-small-pages-show-each-alias-once-and-drop-deleted, payment-cryptography.update-alias-to-absent-key-refused-alias-stays-keyless. The same root cause blocks the checks filed under services `cloudtrail__payment-cryptography` and `iam__payment-cryptography`.

--- Cause 2 of 8: ImportKey for a root/trusted certificate public key is a scaffold stub ---
AWS: Smithy ImportKey — `KeyMaterial` (ImportKeyMaterial union) is @required and includes the root-certificate / trusted-certificate public-key variants; ImportKey returns `Key` and refuses bad input with ValidationException(400) or ResourceNotFoundException(404). `NotImplemented` is not a modeled error of this operation and the service has no such error shape.
Emulator: every ImportKey naming root-certificate public-key material answers `NotImplemented` with message `operation ImportKey for a root certificate public key is scaffolded but not implemented in this emulator`.
Why: a client cannot establish a trust anchor, so no ECDH/TR-34/cryptogram key exchange that depends on an imported root can be performed, and the error code it receives is not one botocore can model for this operation.
Fix: implement the root/trusted-certificate public-key branch of the ImportKey handler and its state (src/ops/import_key.rs plus the key store in src/state.rs) in place of the scaffold stub in src/scaffolded.
Traces: payment-cryptography.ecdh-party-certificate-from-other-ca-rejected, payment-cryptography.ecdh-pin-derivation-key-pair-import-rejected, payment-cryptography.ecdh-pin-translation-matches-counterparty-derived-keys, payment-cryptography.export-key-cryptogram-certificate-not-chained-to-imported-root-rejected, payment-cryptography.export-key-cryptogram-unwraps-to-source-check-value.

--- Cause 3 of 8: ImportKey for an RSA key cryptogram is a scaffold stub ---
AWS: Smithy ImportKey — the `KeyCryptogram` variant of ImportKeyMaterial carries the import token, the wrapped key cryptogram and the wrapping spec; AWS either returns `Key` (with `KeyCheckValue` computed over the UNWRAPPED material) or refuses with ValidationException(400) — for a payload that does not unwrap under the token's private key, with message `KeyBlock data in the imported payload is invalid.` `NotImplemented` is not a modeled error of this operation.
Emulator: answers `NotImplemented` / `operation ImportKey for an RSA key cryptogram is scaffolded but not implemented in this emulator` for every key-cryptogram import, both for valid payloads and for the payloads AWS refuses with the ValidationException above.
Why: key-cryptogram import is unusable, and negative cases (unissued token, cryptogram wrapped under a foreign RSA key, wrapping spec mismatch) that AWS distinguishes with ValidationException all collapse into one unmodeled code, so a client's error handling cannot tell a rejected payload from an outage.
Fix: implement the KeyCryptogram branch of the ImportKey handler (src/ops/import_key.rs), its unwrap/validation and the resulting key's KCV in state, replacing the scaffold stub in src/scaffolded.
Traces: payment-cryptography.import-key-cryptogram-reports-kcv-of-unwrapped-material, payment-cryptography.import-key-cryptogram-tdes-sha512-kcv-matches-local-x9-24, payment-cryptography.import-key-cryptogram-unissued-token-rejected, payment-cryptography.import-key-cryptogram-wrapped-under-foreign-rsa-key-rejected, payment-cryptography.import-key-cryptogram-wrapping-spec-mismatch-rejected.

--- Cause 4 of 8: CreateKey returns a 6-hex-digit KeyCheckValue for an asymmetric key-agreement pair ---
AWS: Smithy CreateKey returns `Key`, whose `KeyCheckValue` is the key check value and `KeyCheckValueAlgorithm` the algorithm used. For a key reported under `SHA_1`, AWS returns a KCV of 8 uppercase hex digits (4 bytes) — the leading bytes of the SHA-1 digest of the public key material — for an ASYMMETRIC_KEY_PAIR created with KeyAlgorithm ECC_NIST_P256 and KeyUsage TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT.
Emulator: returns a 6-hex-digit value (3 bytes) while still reporting `KeyCheckValueAlgorithm: SHA_1` — observed `'D66BBF'` by `'SHA_1'`. The width, not the particular digits, is the defect: the digits are per-key and are not a requirement.
Why: a client that parses or compares KCVs (fixed-width 4-byte SHA-1 KCV, or a KCV it recomputes locally from the exported public key) mismatches every key-agreement pair the emulator creates, and GetKey/ListKeys echo the same short value.
Fix: the KCV computation in the CreateKey handler / key state for ASYMMETRIC_KEY_PAIR keys (src/ops/create_key.rs and the KCV helper in src/state.rs) — truncate the SHA-1 digest to 4 bytes, not 3, whenever KeyCheckValueAlgorithm is SHA_1.
Traces: payment-cryptography.create-key-agreement-pairs-echo-request-and-read-back-by-arn.

--- Cause 5 of 8: GetParametersForExport uses its own wording for an unsupported SigningKeyAlgorithm ---
AWS: Smithy GetParametersForExport takes @required `KeyMaterialType` and @required `SigningKeyAlgorithm` (KeyAlgorithm enum) and refuses an algorithm it does not support with ValidationException(400). The message is `SigningKeyAlgorithm <value> is not valid for GetParametersForExport.` — fixed text `SigningKeyAlgorithm `, ` is not valid for GetParametersForExport.`, with `<value>` the SigningKeyAlgorithm from the request (RSA_4096 in the recording).
Emulator: returns ValidationException with message `RSA_2048 is the only signing key algorithm allowed` — different fixed text, and it names the accepted algorithm instead of echoing the rejected one from the request.
Why: a client matching on the documented message text (or extracting the offending member name from it) does not recognise the refusal, and the message names no request value, so it cannot report which input was wrong.
Fix: the SigningKeyAlgorithm validation in the GetParametersForExport handler (src/ops/get_parameters_for_export.rs).
Traces: payment-cryptography.get-parameters-for-export-tr34-rsa-4096-signing-rejected.

--- Cause 6 of 8: GetParametersForImport uses its own wording for an unsupported WrappingKeyAlgorithm ---
AWS: Smithy GetParametersForImport takes @required `KeyMaterialType` and @required `WrappingKeyAlgorithm` and refuses an unsupported algorithm with ValidationException(400), message `WrappingKeyAlgorithm <value> is not valid for GetParametersForImport.` — fixed text `WrappingKeyAlgorithm `, ` is not valid for GetParametersForImport.`, with `<value>` the WrappingKeyAlgorithm from the request (AES_256 for KEY_CRYPTOGRAM, AES_128 for TR34_KEY_BLOCK in the recordings). The message does NOT name the KeyMaterialType.
Emulator: returns ValidationException `WrappingKeyAlgorithm AES_256 is not valid for the KeyMaterialType KEY_CRYPTOGRAM.` — the trailing fixed text is replaced with a per-material-type clause.
Why: the refusal is correct in code and status but not in text, so clients that assert on or parse the documented sentence diverge.
Fix: the WrappingKeyAlgorithm validation message in the GetParametersForImport handler (src/ops/get_parameters_for_import.rs).
Traces: payment-cryptography.get-parameters-for-import-symmetric-wrapping-algorithm-rejected.

--- Cause 7 of 8: GetParametersForImport refuses RSA_3072 for KeyMaterialType TR34_KEY_BLOCK ---
AWS: Smithy GetParametersForImport — for KeyMaterialType `TR34_KEY_BLOCK`, an RSA wrapping algorithm is accepted and the call returns @required `WrappingKeyCertificate`, `WrappingKeyCertificateChain`, `WrappingKeyAlgorithm` (echoing the request), `ImportToken` (pattern ^(import-token-[0-9a-zA-Z]{16,64})?$) and `ParametersValidUntilTimestamp`. A request for `RSA_3072` therefore succeeds and yields a 3072-bit RSA wrapping certificate issued by the returned chain; only a symmetric algorithm such as AES_128 is refused with ValidationException.
Emulator: refuses `RSA_3072` for TR34_KEY_BLOCK with HTTP 400 `ValidationException` and message `WrappingKeyAlgorithm RSA_3072 is not valid for the KeyMaterialType TR34_KEY_BLOCK.` (the message wording is Cause 6; the refusal itself is this cause).
Why: a client cannot obtain TR-34 import parameters at any RSA size other than the one the emulator hard-codes, so TR-34 import under a 3072-bit wrapping key is impossible.
Fix: the KeyMaterialType/WrappingKeyAlgorithm compatibility table in the GetParametersForImport handler (src/ops/get_parameters_for_import.rs) — accept the RSA algorithms for TR34_KEY_BLOCK and generate a wrapping certificate of the requested modulus size, refusing only the symmetric (AES_*) algorithms.
Traces: payment-cryptography.get-parameters-for-import-tr34-symmetric-wrapping-rejected.

--- Cause 8 of 8: the GetParametersForExport signing certificate carries no KeyUsage extension ---
AWS: Smithy GetParametersForExport returns @required `SigningKeyCertificate` (CertificateType, base64 of a PEM certificate). AWS returns a 2048-bit RSA signing certificate intended for signing the TR-34 export payload, so it carries an X.509 KeyUsage extension with digitalSignature asserted, issued by a certificate in the returned `SigningKeyCertificateChain` whose top is self-signed.
Emulator: the certificate it returns has NO KeyUsage extension at all — parsing it and asking for the KeyUsage extension raises `ExtensionNotFound: No <class 'cryptography.x509.extensions.KeyUsage'> extension was found`.
Why: a client that validates the certificate before using it to verify the export signature, or that enforces key usage (as X.509 path validation does), rejects AWS-shaped material the emulator issues; the certificate is not usable for the purpose the operation exists for.
Fix: the certificate generation behind GetParametersForExport (src/ops/get_parameters_for_export.rs and the certificate/CA helper it calls) — add the KeyUsage extension with digitalSignature set on the leaf signing certificate.
Traces: payment-cryptography.export-signing-certificate-verifies-under-its-ca.

## Evidence
Replay of suite simparity-behavioral-aws-v1: payment-cryptography 24/46 passed (52%), 22 failed.

Cause 1 — `botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateAlias operation: KeyArn is required: an alias cannot be created without a key`.
Expected (AWS): HTTP 200 and `{"Alias": {"AliasName": "alias/<name>"}}`. Smithy: CreateAliasInput.KeyArn is not @required. Emulator source: src/ops/create_alias.rs:209-220 returns ValidationException whenever `input.key_arn` is None.

Cause 2 — `botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ImportKey operation: operation ImportKey for a root certificate public key is scaffolded but not implemented in this emulator`.
Expected (AWS): HTTP 200 with the imported trust-anchor `Key`. `NotImplemented` is not among ImportKey's modeled errors (AccessDenied/Conflict/InternalServer/ResourceNotFound/ServiceQuotaExceeded/ServiceUnavailable/Throttling/Validation).

Cause 3 — `An error occurred (NotImplemented) when calling the ImportKey operation: operation ImportKey for an RSA key cryptogram is scaffolded but not implemented in this emulator`.
Expected (AWS): HTTP 200 with the imported `Key` for a well-formed cryptogram; for a payload that does not unwrap, HTTP 400 `ValidationException` / `KeyBlock data in the imported payload is invalid.` Observed instead for the negative cases: `('NotImplemented', 'operation ImportKey for an RSA key cryptogram is scaffolded but not implemented in this emulator')`.

Cause 4 — `AssertionError: the pair's KCV is 'D66BBF' by 'SHA_1', expected 8 hex digits by SHA_1`.
Expected (AWS): `KeyCheckValue` matching ^[0-9A-F]{8}$ when `KeyCheckValueAlgorithm` is `SHA_1`. Observed: 6 hex digits. Request: CreateKey KeyAttributes {KeyAlgorithm ECC_NIST_P256, KeyClass ASYMMETRIC_KEY_PAIR, KeyUsage TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT, KeyModesOfUse {DeriveKey: true}}.

Cause 5 — `AssertionError: an RSA_4096 TR-34 export request gave {'Message': 'RSA_2048 is the only signing key algorithm allowed', 'Code': 'ValidationException'}, expected ValidationException 'SigningKeyAlgorithm RSA_4096 is not valid for GetParametersForExport.'`

Cause 6 — `AssertionError: key-cryptogram parameters for AES_256 answered ('ValidationException', 'WrappingKeyAlgorithm AES_256 is not valid for the KeyMaterialType KEY_CRYPTOGRAM.')`, expected `('ValidationException', 'WrappingKeyAlgorithm AES_256 is not valid for GetParametersForImport.')`.

Cause 7 — `botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the GetParametersForImport operation: WrappingKeyAlgorithm RSA_3072 is not valid for the KeyMaterialType TR34_KEY_BLOCK.` on `get_parameters_for_import(KeyMaterialType="TR34_KEY_BLOCK", WrappingKeyAlgorithm="RSA_3072")`. Expected (AWS): HTTP 200 with WrappingKeyAlgorithm echoed as RSA_3072, an `import-token-…` ImportToken, and a 3072-bit RSA WrappingKeyCertificate verifying directly against WrappingKeyCertificateChain.

Cause 8 — `cryptography.x509.extensions.ExtensionNotFound: No <class 'cryptography.x509.extensions.KeyUsage'> extension was found` while reading `SigningKeyCertificate` from `get_parameters_for_export(KeyMaterialType="TR34_KEY_BLOCK", SigningKeyAlgorithm="RSA_2048")`. Expected (AWS): a KeyUsage extension present with digital_signature=True.

## Steps to Reproduce
All against the emulator's payment-cryptography control-plane endpoint.

Cause 1: `aws payment-cryptography create-alias --alias-name alias/sim2real-keyless` (no --key-arn). Emulator: 400 ValidationException 'KeyArn is required: an alias cannot be created without a key'. AWS: 200, {"Alias":{"AliasName":"alias/sim2real-keyless"}}.

Cause 2: ImportKey with RootCertificatePublicKey / trusted-certificate material. Emulator: NotImplemented.

Cause 3: GetParametersForImport(KeyMaterialType=KEY_CRYPTOGRAM, WrappingKeyAlgorithm=RSA_2048), wrap AES/TDES material under the returned certificate, then ImportKey with the KeyCryptogram variant. Emulator: NotImplemented, for both a valid cryptogram and one wrapped under a foreign RSA key.

Cause 4: CreateKey with KeyAttributes {KeyAlgorithm: ECC_NIST_P256, KeyClass: ASYMMETRIC_KEY_PAIR, KeyUsage: TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT, KeyModesOfUse: {DeriveKey: true}}, Exportable=true. Inspect Key.KeyCheckValue — 6 hex digits, must be 8.

Cause 5: `aws payment-cryptography get-parameters-for-export --key-material-type TR34_KEY_BLOCK --signing-key-algorithm RSA_4096`. Compare the ValidationException message.

Cause 6: `aws payment-cryptography get-parameters-for-import --key-material-type KEY_CRYPTOGRAM --wrapping-key-algorithm AES_256`. Compare the ValidationException message.

Cause 7: `aws payment-cryptography get-parameters-for-import --key-material-type TR34_KEY_BLOCK --wrapping-key-algorithm RSA_3072`. Emulator refuses; AWS returns parameters with a 3072-bit certificate. (AES_128 for the same material type must still be refused.)

Cause 8: `aws payment-cryptography get-parameters-for-export --key-material-type TR34_KEY_BLOCK --signing-key-algorithm RSA_2048`, base64-decode SigningKeyCertificate, parse the PEM and look for the X.509 KeyUsage extension — absent.
