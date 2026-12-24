Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm-pca.get-certificate-arn-length-edge
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca.get-certificate-arn-length-edge|run#12|AssertionError|assert code == "ResourceNotFoundException", (
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: 7d1769b81f6eced636def09b5d8e1c5fad158818

# acm-pca GetCertificate refuses a within-length CA/certificate ARN with InvalidArnException instead of resolving it and reporting ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `7d1769b81f6eced636def09b5d8e1c5fad158818`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCertificate

## Description
REOPENS 20261217T045355Z-acm-pca-aws-private-ca-malformed-certificateauthorityarn-resourcearn-returns-resourcenotfoundexception.md: its fix left the call refused. That issue asked acm-pca's ARN members to be refused with InvalidArnException when they fall OUTSIDE the modeled Arn constraints; the shared ARN guard that fix leans on now also refuses ARNs that satisfy those constraints, so GetCertificate answers InvalidArnException where AWS resolves the ARN and reports the authority absent. This is one cause.

Cause 1 of 1: GetCertificate, CertificateAuthorityArn (and, on the same guard, CertificateArn) that satisfies the modeled Arn @length/@pattern but carries a resource id of a width this emulator never mints.

AWS: Smithy (com.amazonaws.acmpca#GetCertificate): CertificateAuthorityArn and CertificateArn both target Arn, @required, @length min 5 max 200, @pattern ^arn:[\w+=/,.@-]+:acm-pca:[\w+=/,.@-]*:[0-9]*:[\w+=,.@-]+(/[\w+=,.@-]+)*$; the operation models InvalidArnException, InvalidStateException, RequestFailedException, RequestInProgressException and ResourceNotFoundException (all HTTP 400). The modeled constraints are the ONLY syntactic bound AWS applies: a value longer than 200 characters is refused by request validation (HTTP 400 ValidationException, message "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must have length less than or equal to 200" — fixed text apart from the count, the member name and the modeled limit, which the emulator already gets right for the 201-character case in this same check). A value of exactly 200 characters is INSIDE the modeled bound, so AWS does not reject it on shape at all: it resolves it against the CA store and, finding no authority, refuses with HTTP 400, error code ResourceNotFoundException, message "Could not find specified CA" — that message is fixed text in its entirety, interpolating nothing from the request. Recorded behavior for the sibling operations is the same rule and is already written into this crate: state.rs documents that an id of another SHAPE is resolved against the CA store and answered as an absent authority, and the fixed issue 20261209T131505Z-acm-pca-answers-invalidarnexception-for-a-ca-arn.md established exactly this precedence for DescribeCertificateAuthorityAuditReport and TagCertificateAuthority.

Emulator: GetCertificate runs an extra ARN-SHAPE pre-check of its own before any lookup and refuses the request with HTTP 400, error code InvalidArnException, message "Not a valid arn." for an ARN that is within the modeled 200-character maximum and matches the modeled pattern. The pre-check is not the modeled pattern: it caps the resource id at 36 characters (the width of the UUID form this service mints), so any well-formed acm-pca ARN whose certificate-authority id is wider than 36 characters — while the whole ARN is still <= 200 characters — never reaches the CA store. The same guard sits in front of CertificateArn, so the certificate-ARN leg of the same rule diverges identically.

Why: a client cannot tell "the ARN I sent is garbage, fix the caller" from "no such CA, go create it or fall through to a create-or-get path". SDK error-type handlers and waiters keyed on ResourceNotFoundException — the idiomatic existence probe for a private CA — never fire, and a caller matching on the message sees "Not a valid arn.", text AWS never emits for this condition. The ARN in question is one a client can legitimately hold (ARNs from another partition/account/naming scheme, or one shared with the caller), so the misdiagnosis is reachable without any client bug.

Fix: GetCertificate's input validation plus the shared ARN parser it calls — stop the id-WIDTH pre-check from pre-empting the CA lookup. Validation of these members must be exactly the modeled @length (5..200) and @pattern; anything that passes them must fall through to the handler's existing not_found(CA_NOT_FOUND_MESSAGE) path (and, for a certificate ARN under a CA that is absent, the same CA-absent answer), not to invalid_arn(INVALID_ARN_MESSAGE). InvalidArnException stays a real modeled error for values that fail the modeled constraints.

No open acm-pca issue covers this: 20261216T212447Z-acm-pca-aws-private-ca-ca-state-gates-and-importcertificateauthoritycertificate.md concerns CA-state gates and certificate import, and 20261217T045355Z-acm-pca-aws-private-ca-constraint-violation-messages-render-null.md concerns the validation-message template, not which error class a within-length ARN earns.

Traces: behavioral check acm-pca.get-certificate-arn-length-edge. Code under this cause: services/service-com-amazonaws-acmpca-acmprivateca/src/ops/get_certificate.rs lines 184-192 (the two pre-checks) vs line 206 (the correct CA-absent answer); services/service-com-amazonaws-acmpca-acmprivateca/src/state.rs lines 2889-2910 (CERTIFICATE_AUTHORITY_ID_CHARACTERS / names_a_certificate_authority_id) and the INVALID_ARN_MESSAGE / CA_NOT_FOUND_MESSAGE constants.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, check acm-pca.get-certificate-arn-length-edge [mismatch]:

  AssertionError: a 200-character CA ARN naming no CA was refused with 'InvalidArnException', not as a missing CA

The check walks four legs of GetCertificate's ARN handling; the first leg PASSES and the second fails:
  leg 1 (201-character CertificateAuthorityArn): expected HTTP 400 ValidationException with message "1 validation error detected: Value at 'certificateAuthorityArn' failed to satisfy constraint: Member must have length less than or equal to 200" — emulator matches.
  leg 2 (CertificateAuthorityArn of exactly 200 characters, well-formed acm-pca ARN prefix, naming no CA):
      expected: HTTP 400, error code 'ResourceNotFoundException', message 'Could not find specified CA'
      actual:   HTTP 400, error code 'InvalidArnException', message 'Not a valid arn.'
  legs 3 and 4 (the same pair on CertificateArn, 201 and 200 characters) are unreached because the run stops at leg 2; leg 4 asserts the same expected ResourceNotFoundException / 'Could not find specified CA' and goes through the same guard, so it is expected to diverge the same way.

Message anatomy: 'Could not find specified CA' and 'Not a valid arn.' are both entirely FIXED text for their error classes — neither interpolates a request or state value. For the too-long case the fixed frame is "<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>", with the count, the member name (certificateAuthorityArn / certificateArn) and the modeled maximum (200) as its only variable parts. The specific 200-character ARN the check builds is padding, not a requirement: any acm-pca ARN within the modeled length whose certificate-authority id is wider than 36 characters reproduces it.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Call GetCertificate with CertificateAuthorityArn set to a well-formed acm-pca ARN of exactly 200 characters — 'arn:aws:acm-pca:<region>:<account>:certificate-authority/' followed by lowercase-hex padding up to 200 characters, so it satisfies the modeled @length (5..200) and @pattern but names no CA — and any well-formed CertificateArn.
3. Observe HTTP 400 with error code 'InvalidArnException' and message 'Not a valid arn.'.
4. Expected: HTTP 400 with error code 'ResourceNotFoundException' and message 'Could not find specified CA' — the ARN passes the modeled constraints, so it must be resolved against the CA store and reported absent.
5. Repeat with a well-formed CertificateAuthorityArn (36-character id) and a CertificateArn of exactly 200 characters under it: expected the same ResourceNotFoundException / 'Could not find specified CA', not InvalidArnException.
6. Confirm the modeled bound is still enforced: the same two members at 201 characters must still be refused with ValidationException and the 'Member must have length less than or equal to 200' message (this already works and must not regress).
7. Re-replay behavioral check acm-pca.get-certificate-arn-length-edge.
