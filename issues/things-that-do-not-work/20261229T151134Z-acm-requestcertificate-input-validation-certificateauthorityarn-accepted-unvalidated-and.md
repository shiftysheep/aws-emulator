Issue-Source: trace-sweep-divergence
Issue-Trace: acm-request-certificate-authority-arn-length
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-request-certificate-authority-arn-length acm-request-certificate-options-validation-method-enum request-certificate-usage-enum
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|RequestCertificate|4xx->2xx|$.__type
Issue-Key: acm|RequestCertificate|4xx->2xx|$.message
Issue-Key: acm|RequestCertificate|4xx->2xx|status
Issue-Key: acm|RequestCertificate|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 5aa5ea49edfc9e48d094ce8b1508d4cea5f51325

# acm RequestCertificate input validation: CertificateAuthorityArn accepted unvalidated and enum-set order wrong in ValidationException (2 causes)

> _Note: this issue was identified against the code base at commit `5aa5ea49edfc9e48d094ce8b1508d4cea5f51325`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RequestCertificate

## Description
Two net-new causes in ACM RequestCertificate's request-validation path; both are in the input-validation stage of the RequestCertificate handler, before any certificate is created. THIS ISSUE CARRIES 2 CAUSES — both must be fixed before it is closed.

Cause 1 of 2: RequestCertificate accepts a syntactically-well-formed but non-resolvable CertificateAuthorityArn and creates a certificate instead of refusing it with InvalidArnException.
Fixture acm-request-certificate-authority-arn-length, step task#2 (cluster also covers task#3).
AWS: Smithy: RequestCertificate.CertificateAuthorityArn targets PcaArn, @length min 20 / max 2048, pattern ^arn:[\w+=/,.@-]+:acm-pca:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$; modeled error InvalidArnException (client, HTTP 400), documented as "The requested Amazon Resource Name (ARN) does not refer to an existing resource." A value that satisfies the member's length and pattern constraints is still refused by the service when it does not name a private CA: the recorded response is HTTP 400 with __type "InvalidArnException" and message "<arn> is not a valid ARN" — the fixed text is " is not a valid ARN" and the variable part is the CertificateAuthorityArn value taken verbatim from the request (in the recording, "arn:a:acm-pca::0:xyz", a 20-character ARN that passes the member pattern but names no CA).
Emulator: HTTP 200 with a CertificateArn; $.__type missing (expected "InvalidArnException") and $.message missing (expected "arn:a:acm-pca::0:xyz is not a valid ARN"). The emulator applies only the modeled length/pattern constraints and performs no semantic ARN check at all.
Why: a client that issues a private-CA certificate request with a bad or cross-account CA ARN gets back a successful certificate ARN and a certificate in state PENDING_VALIDATION/ISSUED that could never exist on AWS. Error handling for a mistyped or unavailable CA ARN is untestable, and subsequent reads of the bogus certificate succeed, so the emulator's state diverges permanently from what AWS would hold.
Fix: the RequestCertificate handler's input validation — after the modeled constraints pass, resolve CertificateAuthorityArn against known acm-pca authorities (and reject a structurally valid ARN naming no CA) and raise InvalidArnException with the message template above.
Traces: acm-request-certificate-authority-arn-length#task#2 (representative), acm-request-certificate-authority-arn-length#task#3.

Cause 2 of 2: the enum value set in RequestCertificate's ValidationException message is rendered in the wrong order.
Fixture acm-request-certificate-options-validation-method-enum, step task#1 (cluster also covers that fixture's task#2 and request-certificate-usage-enum#task#1, #task#2).
AWS: Smithy: RequestCertificate.Options.ValidationMethod targets the enum ValidationMethod, whose members are declared EMAIL, DNS, HTTP. Recorded behavior only for the message rendering: AWS rejects an out-of-set value with HTTP 400 and the message "1 validation error detected: Value of the input at 'options.validationMethod' failed to satisfy constraint: Member must satisfy enum value set: [HTTP, DNS, EMAIL]". The fixed text is "<N> validation error(s) detected: Value of the input at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [...]"; the variable parts are the member path taken from the request and the bracketed value set, which AWS emits as [HTTP, DNS, EMAIL] — i.e. NOT the model's declaration order.
Emulator: same status (400) and same message skeleton, but the value set is emitted as "[EMAIL, DNS, HTTP]" — the emulator prints the enum in Smithy declaration order rather than the order AWS serializes for this enum.
Why: a client or test that asserts on the refusal message (exact-match assertions on AWS validation text are common in SDK test suites and in user-facing error surfacing) sees a message that never comes off AWS, so the refusal is not byte-equivalent and comparisons against recorded AWS traffic fail even though the status and constraint are right.
Fix: the shared constraint-validation message serializer used by the ACM request validator — the enum value-set rendering must follow AWS's emitted order for the enum, not the model's member declaration order.
Traces: acm-request-certificate-options-validation-method-enum#task#1 (representative), acm-request-certificate-options-validation-method-enum#task#2, request-certificate-usage-enum#task#1, request-certificate-usage-enum#task#2.

Neither cause is covered by an open issue: the replay report attributes no owner to either cluster. The nearest open ACM items — 20261022T143245Z-acm-certificate-representation-dns-validation-and-error-message.md and 20261228T091341Z-acm-listinventoryusages-rejects-a-malformed-nexttoken-with-emulator-authored.md — concern certificate/DNS representation and ListInventoryUsages' NextToken text respectively, not RequestCertificate's CA-ARN check or its enum-set ordering.

## Evidence
Cause 1 — fixture acm-request-certificate-authority-arn-length, step task#2, operation RequestCertificate, verdict mismatch:
  expected status 400, actual status 200
  $.__type: missing (expected 'InvalidArnException', got None)
  $.message: missing (expected 'arn:a:acm-pca::0:xyz is not a valid ARN', got None)
  affected: acm-request-certificate-authority-arn-length#task#2, #task#3 (2 steps)
  divergence_key: service=acm|RequestCertificate|status=400->200|keys=$.__type,$.message,status

Cause 2 — fixture acm-request-certificate-options-validation-method-enum, step task#1, operation RequestCertificate, verdict mismatch:
  expected status 400, actual status 400 (status agrees)
  $.message: value_mismatch
    expected: "1 validation error detected: Value of the input at 'options.validationMethod' failed to satisfy constraint: Member must satisfy enum value set: [HTTP, DNS, EMAIL]"
    actual:   "1 validation error detected: Value of the input at 'options.validationMethod' failed to satisfy constraint: Member must satisfy enum value set: [EMAIL, DNS, HTTP]"
  affected: acm-request-certificate-options-validation-method-enum#task#1, #task#2, request-certificate-usage-enum#task#1, #task#2 (4 steps)
  divergence_key: service=acm|RequestCertificate|status=400->400|keys=$.message

Model evidence (services/service-com-amazonaws-acm-certificatemanager/smithy-model/com-amazonaws-acm-certificatemanager.json):
  RequestCertificate.CertificateAuthorityArn -> PcaArn, @length 20..2048, pattern ^arn:[\w+=/,.@-]+:acm-pca:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$
  RequestCertificate errors include InvalidArnException (client, httpError 400)
  ValidationMethod enum values, in declaration order: EMAIL, DNS, HTTP

## Steps to Reproduce
Cause 1:
1. Boot the emulator and replay fixture acm-request-certificate-authority-arn-length.
2. At step task#2, call ACM RequestCertificate with a valid DomainName and CertificateAuthorityArn set to a 20+ character ARN that satisfies the PcaArn pattern but names no private CA (recording uses "arn:a:acm-pca::0:xyz").
3. Expected: HTTP 400, __type "InvalidArnException", message "<that arn> is not a valid ARN". Observed: HTTP 200 with a CertificateArn and no error members.

Cause 2:
1. Replay fixture acm-request-certificate-options-validation-method-enum.
2. At step task#1, call RequestCertificate with Options.ValidationMethod set to a value outside the ValidationMethod enum.
3. Expected: HTTP 400 with message "... Member must satisfy enum value set: [HTTP, DNS, EMAIL]". Observed: the same message ending "[EMAIL, DNS, HTTP]".
4. The same divergence reproduces at acm-request-certificate-options-validation-method-enum#task#2 and request-certificate-usage-enum#task#1/#task#2.
