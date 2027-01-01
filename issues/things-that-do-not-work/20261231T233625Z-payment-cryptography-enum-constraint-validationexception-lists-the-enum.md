Issue-Source: trace-sweep-divergence
Issue-Trace: create-key-algorithm-outside-enum-refused
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-key-algorithm-outside-enum-refused create-key-derive-key-usage-outside-enum-refused
Issue-Shape-Id: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Key: payment-cryptography|CreateKey|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Trace-Services: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Commit: ce71630a42863ef7fb35c0ab3c10948aa446eb00

# payment-cryptography: enum-constraint ValidationException lists the enum value set in model declaration order instead of AWS's reported order

> _Note: this issue was identified against the code base at commit `ce71630a42863ef7fb35c0ab3c10948aa446eb00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKey

## Description
One cause, observed on two enum members of CreateKey.

--- Cause 1 of 1: the `Member must satisfy enum value set: [...]` clause enumerates the allowed values in the order the Smithy model declares them, which is not the order AWS's ValidationException states ---
AWS: Smithy (services/service-com-amazonaws-paymentcryptography-paymentcryptographycontrolplane/smithy-model/com-amazonaws-paymentcryptography-paymentcryptographycontrolplane.json) — CreateKey.KeyAttributes.KeyAlgorithm targets the enum KeyAlgorithm and CreateKey.DeriveKeyUsage targets the enum DeriveKeyUsage; CreateKey models ValidationException (httpError 400). The model declares KeyAlgorithm's values in the order TDES_2KEY, TDES_3KEY, AES_128, AES_192, AES_256, HMAC_SHA256, HMAC_SHA384, HMAC_SHA512, HMAC_SHA224, RSA_2048, RSA_3072, RSA_4096, ECC_NIST_P256, ECC_NIST_P384, ECC_NIST_P521. Recorded behavior only (the model fixes the SET, not the order the message prints it in): AWS refuses a value outside the enum with HTTP 400, `__type` `com.amazonaws.paymentcryptography.exception#ValidationException`, and the message `1 validation error detected: Value '<submitted>' at '<memberPath>' failed to satisfy constraint: Member must satisfy enum value set: [<allowed values in AWS's own order>]`, where for keyAttributes.keyAlgorithm that order is recorded as [HMAC_SHA224, RSA_2048, HMAC_SHA512, AES_256, AES_128, ECC_NIST_P384, ECC_NIST_P256, ECC_NIST_P521, TDES_3KEY, TDES_2KEY, RSA_3072, RSA_4096, AES_192, HMAC_SHA384, HMAC_SHA256] — i.e. a stable, service-specific permutation (AWS's validator iterates an unordered set), not the model's declaration order and not alphabetical. The same applies to the deriveKeyUsage member's own value set.
Emulator: the status (400), the error code, the envelope `1 validation error detected: `, the echoed value and the dotted member path `keyAttributes.keyAlgorithm` all match; only the bracketed list differs, because it is printed in model declaration order: got `[TDES_2KEY, TDES_3KEY, AES_128, AES_192, AES_256, HMAC_SHA256, HMAC_SHA384, HMAC_SHA512, HMAC_SHA224, RSA_2048, RSA_3072, RSA_4096, ECC_NIST_P256, ECC_NIST_P384, ECC_NIST_P521]`. The clause is rendered by `ViolationKind::EnumValue(allowed) => format!("Member must satisfy enum value set: [{}]", allowed.join(", "))` in vendor/smithy-schema-server/src/constraints.rs:154-159, which joins the allowed values in whatever order the member schema's enum trait holds them — i.e. the generated schema's declaration order.
Why: the error message is part of the API contract a client sees. A client (or a test fixture, or a log assertion) that compares the ValidationException message against AWS's text gets a mismatch on every out-of-enum value for this service, even though the status, the code and every other part of the sentence are right; a client that parses the bracketed list to offer the caller the valid choices gets the right set in the wrong order, which is harmless, so this is LOW rather than a functional break.
Fix: the enum value-set ordering of the refusal wording, not the check itself (what is ENFORCED stays the model's set). The per-service wording seam is services/service-com-amazonaws-paymentcryptography-paymentcryptographycontrolplane/src/service/validation.rs, which routes both refusal paths through `service_common::validation_message::aws_validation_refusal_over_elements_quoting`; the order ultimately comes from the enum trait attached to the member schema by codegen and is printed at vendor/smithy-schema-server/src/constraints.rs:154-159. Either the generated enum trait for this service's enums must carry AWS's reported order, or the shared renderer must take a per-enum order override that the service supplies, so that the clause prints the set in the order AWS states it.
Traces: create-key-algorithm-outside-enum-refused#task#1 (keyAttributes.keyAlgorithm), create-key-derive-key-usage-outside-enum-refused#task#1 (deriveKeyUsage).

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator (emulator_up=true, 88 steps, 82 passed, 6 mismatched, score 93.2%).

[mismatch] fixture create-key-algorithm-outside-enum-refused step task#1, operation CreateKey, service payment-cryptography (cluster also covers create-key-derive-key-usage-outside-enum-refused#task#1):
  expected HTTP 400, $.Message = "1 validation error detected: Value 'AES_512' at 'keyAttributes.keyAlgorithm' failed to satisfy constraint: Member must satisfy enum value set: [HMAC_SHA224, RSA_2048, HMAC_SHA512, AES_256, AES_128, ECC_NIST_P384, ECC_NIST_P256, ECC_NIST_P521, TDES_3KEY, TDES_2KEY, RSA_3072, RSA_4096, AES_192, HMAC_SHA384, HMAC_SHA256]"
  got      HTTP 400, $.Message = "1 validation error detected: Value 'AES_512' at 'keyAttributes.keyAlgorithm' failed to satisfy constraint: Member must satisfy enum value set: [TDES_2KEY, TDES_3KEY, AES_128, AES_192, AES_256, HMAC_SHA256, HMAC_SHA384, HMAC_SHA512, HMAC_SHA224, RSA_2048, RSA_3072, RSA_4096, ECC_NIST_P256, ECC_NIST_P384, ECC_NIST_P521]"
  $.__type matched ('com.amazonaws.paymentcryptography.exception#ValidationException'), only $.Message diverged.

Fixed text of this message class: `<N> validation error(s) detected: Value '` + submitted value + `' at '` + dotted lowerCamel member path + `' failed to satisfy constraint: Member must satisfy enum value set: [` + the allowed values + `]`. The submitted value (`AES_512`) and the member path come from the request; the allowed values and THEIR ORDER come from the service and are the part that diverges. The order is a property of the service, not of one recording — the same permutation is what AWS answers for every out-of-enum KeyAlgorithm.

Model evidence: smithy_query(query="shape", shape="KeyAlgorithm,DeriveKeyUsage") returns KeyAlgorithm values in declaration order [TDES_2KEY, TDES_3KEY, AES_128, AES_192, AES_256, HMAC_SHA256, HMAC_SHA384, HMAC_SHA512, HMAC_SHA224, RSA_2048, RSA_3072, RSA_4096, ECC_NIST_P256, ECC_NIST_P384, ECC_NIST_P521] — byte-for-byte the order the emulator prints, confirming the list is emitted straight from the generated schema's enum trait.

## Steps to Reproduce
Against the emulator's payment-cryptography control-plane endpoint:
1. `aws payment-cryptography create-key --exportable --key-attributes '{"KeyAlgorithm":"AES_512","KeyClass":"SYMMETRIC_KEY","KeyUsage":"TR31_P0_PIN_ENCRYPTION_KEY","KeyModesOfUse":{"Encrypt":true,"Decrypt":true}}'`
   Both: 400 `com.amazonaws.paymentcryptography.exception#ValidationException`.
   Emulator Message lists the enum set in model declaration order (TDES_2KEY first).
   AWS Message lists it as [HMAC_SHA224, RSA_2048, HMAC_SHA512, AES_256, AES_128, ECC_NIST_P384, ECC_NIST_P256, ECC_NIST_P521, TDES_3KEY, TDES_2KEY, RSA_3072, RSA_4096, AES_192, HMAC_SHA384, HMAC_SHA256].
2. Repeat with a DeriveKeyUsage outside its enum (e.g. `--derive-key-usage TR31_Z9_NOT_A_USAGE` alongside valid key attributes) -> the same divergence on the deriveKeyUsage member's value set.
3. Diff only the bracketed list: the envelope, the echoed value, the member path, the status and the error code already match and must stay unchanged.
