Issue-Source: trace-sweep-divergence
Issue-Trace: payment-cryptography-data-emv2000-pan-length-limit
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: payment-cryptography-data-emv2000-pan-length-limit payment-cryptography-data-verify-mac-algorithm-enum
Issue-Shape-Id: com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Key: payment-cryptography-data|GenerateAuthRequestCryptogram|4xx->2xx|$.message
Issue-Key: payment-cryptography-data|GenerateAuthRequestCryptogram|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: payment-cryptography-data|GenerateAuthRequestCryptogram|4xx->2xx|status
Issue-Key: payment-cryptography-data|VerifyMac|4xx->2xx|$.message
Issue-Key: payment-cryptography-data|VerifyMac|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: payment-cryptography-data|VerifyMac|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Trace-Services: com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# payment-cryptography-data accepts cryptographically invalid requests with 200 instead of ValidationException 400 (2 causes)

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GenerateAuthRequestCryptogram

## Description
This issue bundles 2 causes of one defect class: the emulator performs only shape-level (@length/@pattern/@enum) validation and never applies the service's cross-field cryptographic preconditions, so requests AWS refuses with ValidationException 400 are accepted and answered 200 with a fabricated success body.

Cause 1 of 2: GenerateAuthRequestCryptogram does not enforce the PAN-length rule implied by the major key derivation mode. AWS: Smithy GenerateAuthRequestCryptogram takes a @required MajorKeyDerivationMode (enum MajorKeyDerivationMode, values EMV_OPTION_A | EMV_OPTION_B) and a @required SessionKeyDerivationAttributes; the model states the mode selects how the major encryption key is derived but does not state the PAN-length rule, so this is recorded behavior only for the rule itself. The recorded response refuses the request with ValidationException, HTTP 400, x-amzn-errortype present, and $.message exactly "PAN length is invalid for EMV major key derivation mode <mode>." Fixed text: "PAN length is invalid for EMV major key derivation mode " and the terminating "."; the only variable part is the mode token taken from the request's MajorKeyDerivationMode (EMV_OPTION_A in the recording). Hypothesis: EMV_OPTION_A derives the major key from the PAN and so admits a narrower PAN length than the member's 12..19 @length range, which is why the shape check passes and the service-level check still fails. Emulator: HTTP 200 with a GenerateAuthRequestCryptogramOutput body - no $.message and no x-amzn-errortype header at all. Why: a caller is handed a KeyArn, KeyCheckValue and a 16-hex AuthRequestCryptogram derived under a mode/PAN combination the real service rejects. The cryptogram cannot verify against a real issuer host, and a client's negative-path handling for this refusal never runs, so an integration test that asserts the refusal passes against the emulator and fails in production. Fix: the GenerateAuthRequestCryptogram handler's request validation, after shape validation and before session-key derivation - gate the PAN length on MajorKeyDerivationMode and raise ValidationException 400 with the message above. Traces: payment-cryptography-data-emv2000-pan-length-limit#task#6 (also #task#7).

Cause 2 of 2: VerifyMac does not enforce the MacAlgorithm / key-algorithm compatibility rule. AWS: Smithy MacAttributes.Algorithm (enum MacAlgorithm: ISO9797_ALGORITHM1, ISO9797_ALGORITHM3, CMAC, HMAC, HMAC_SHA224, HMAC_SHA256, HMAC_SHA384, HMAC_SHA512, AS2805_4_1) documents the rule explicitly: "For HMAC, the algorithm you choose depends on the key algorithm of the TR31_M7_HMAC_KEY key: HMAC: the key algorithm must be HMAC_SHA224, HMAC_SHA256, HMAC_SHA384, or HMAC_SHA512 ... HMAC_SHA224, HMAC_SHA256, HMAC_SHA384, and HMAC_SHA512: the key algorithm must be TDES_2KEY, TDES_3KEY, AES_128, AES_192, or AES_256. You cannot use these values with an HMAC_SHA* key; use HMAC instead." VerifyMac models ValidationException (httpError 400). So naming an HMAC_SHA* MacAlgorithm against a key whose KeyAlgorithm is HMAC_SHA* is refused with ValidationException 400 and $.message "Invalid MacAlgorithm <macAlgorithm> used with KeyAlgorithm <keyAlgorithm>. Please use HMAC Key with 'HMAC' MacAlgorithm." Fixed text: "Invalid MacAlgorithm ", " used with KeyAlgorithm ", ". Please use HMAC Key with 'HMAC' MacAlgorithm."; variable parts: the MacAlgorithm from the request's VerificationAttributes.Algorithm and the KeyAlgorithm read from the referenced key in the emulator's state (both HMAC_SHA256 in the recording). Emulator: HTTP 200 with a VerifyMacOutput body - no $.message, no x-amzn-errortype. Why: an incompatible MAC verification is reported as having SUCCEEDED, which is worse than a wrong message - a caller treats an unverifiable MAC as verified, and the documented remediation ("use HMAC instead") is never surfaced. Fix: the VerifyMac handler's validation (and the same rule belongs beside GenerateMac's) - cross-check VerificationAttributes.Algorithm against the stored key's KeyAlgorithm before computing the MAC and raise ValidationException 400 with the message above. Traces: payment-cryptography-data-verify-mac-algorithm-enum#task#5.

Both causes are missing service-level precondition checks in handlers that already pass shape validation, and both must be closed before this bundle is resolved. No existing open issue covers the payment-cryptography-data plane; 20261109T223435Z-cloudformation-payment-cryptography-... concerns CloudFormation resource-type registration only.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, 2 mismatch clusters (3 affected steps), both expected 400 -> actual 200:

1) payment-cryptography-data-emv2000-pan-length-limit#task#6 (GenerateAuthRequestCryptogram)
   status: expected 400, got 200
   $.message: missing - expected "PAN length is invalid for EMV major key derivation mode EMV_OPTION_A.", got None
   $headers.x-amzn-errortype: missing (expected a shaped error type, got None)
   affected: #task#6, #task#7

2) payment-cryptography-data-verify-mac-algorithm-enum#task#5 (VerifyMac)
   status: expected 400, got 200
   $.message: missing - expected "Invalid MacAlgorithm HMAC_SHA256 used with KeyAlgorithm HMAC_SHA256. Please use HMAC Key with 'HMAC' MacAlgorithm.", got None
   $headers.x-amzn-errortype: missing (expected a shaped error type, got None)

Model references: GenerateAuthRequestCryptogram input MajorKeyDerivationMode @required, enum MajorKeyDerivationMode = [EMV_OPTION_A, EMV_OPTION_B]; SessionKeyMastercard.PrimaryAccountNumber @length 12..19; both operations model ValidationException with httpError 400. MacAttributes.Algorithm documentation states the HMAC key-algorithm compatibility rule verbatim ("You cannot use these values with an HMAC_SHA* key; use HMAC instead"). Enum MacAlgorithm includes both HMAC and HMAC_SHA256, so the HMAC_SHA256 value passes the @enum check and only the cross-field rule can reject it - which is why the emulator lets it through.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: create/import a key, then POST /cryptogram/generate (GenerateAuthRequestCryptogram) with MajorKeyDerivationMode=EMV_OPTION_A and a SessionKeyDerivationAttributes PAN whose length satisfies the member's 12..19 @length but is invalid for EMV_OPTION_A. Observe HTTP 200 with a full GenerateAuthRequestCryptogramOutput (KeyArn, KeyCheckValue, AuthRequestCryptogram) and no x-amzn-errortype; AWS answers 400 ValidationException with $.message "PAN length is invalid for EMV major key derivation mode EMV_OPTION_A.". Fixture payment-cryptography-data-emv2000-pan-length-limit, step task#6 (task#7 repeats it).
4. Cause 2: create an HMAC key whose KeyAlgorithm is HMAC_SHA256, generate a MAC, then POST /mac/verify (VerifyMac) with VerificationAttributes.Algorithm=HMAC_SHA256 against that key. Observe HTTP 200 with a VerifyMacOutput (KeyArn, KeyCheckValue) and no x-amzn-errortype; AWS answers 400 ValidationException with $.message "Invalid MacAlgorithm HMAC_SHA256 used with KeyAlgorithm HMAC_SHA256. Please use HMAC Key with 'HMAC' MacAlgorithm.". Fixture payment-cryptography-data-verify-mac-algorithm-enum, step task#5.
5. Compare status, the x-amzn-errortype header and $.message against the recorded responses.
