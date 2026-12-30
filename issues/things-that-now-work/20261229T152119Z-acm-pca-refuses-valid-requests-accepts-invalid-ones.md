Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm-pca.create-ca-crl-cname-and-bucket-pattern-rejected acm-pca.create-ca-crl-custom-path-grammar-rejected acm-pca.create-ca-crl-expiration-range-and-enums-rejected acm-pca.create-ca-crl-name-and-path-length-bounds-rejected acm-pca.create-ca-reserved-tag-outranks-algorithm-mismatch-rejected acm-pca.tag-ca-reserved-key-outranks-absent-ca-rejected acm-pca.custom-extension-repeating-passthrough-key-usage-rejected acm-pca.repeated-custom-extension-oid-in-passthrough-rejected acm-pca.ocsp-custom-cname-with-a-protocol-prefix-rejected acm-pca.root-ca-subject-of-custom-object-identifiers-signs-as-requested acm-pca.rpcv2-cbor-blob-member-sent-as-text-rejected
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca.create-ca-crl-cname-and-bucket-pattern-rejected|run#9|AssertionError|assert code == "InvalidTagException", (
Issue-Key: acm-pca.create-ca-crl-custom-path-grammar-rejected|run#6|AssertionError|assert code == "InvalidTagException", (
Issue-Key: acm-pca.create-ca-crl-expiration-range-and-enums-rejected|run#8|AssertionError|assert code == "InvalidTagException", (
Issue-Key: acm-pca.create-ca-crl-name-and-path-length-bounds-rejected|run#8|AssertionError|assert code == "InvalidTagException", (
Issue-Key: acm-pca.create-ca-reserved-tag-outranks-algorithm-mismatch-rejected|run#9|AssertionError|assert both == ("InvalidTagException", _RESERVED_TAG), (
Issue-Key: acm-pca.tag-ca-reserved-key-outranks-absent-ca-rejected|run#4|AssertionError|assert both == _RESERVED, f"a reserved key on an absent CA drew {both!r}, expected {_RESERVED!r}"
Issue-Key: acm-pca.custom-extension-repeating-passthrough-key-usage-rejected|_refusal#27|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {out!r}")
Issue-Key: acm-pca.repeated-custom-extension-oid-in-passthrough-rejected|_refused#22|AssertionError|raise AssertionError(f"expected a refusal, the call returned {response!r}")
Issue-Key: acm-pca.ocsp-custom-cname-with-a-protocol-prefix-rejected|_refusal#12|AssertionError|raise AssertionError(f"expected the request to be refused, it succeeded: {result!r}")
Issue-Key: acm-pca.root-ca-subject-of-custom-object-identifiers-signs-as-requested|run#11|AssertionError|assert mixed == (
Issue-Key: acm-pca.rpcv2-cbor-blob-member-sent-as-text-rejected|run#9|AssertionError|assert got == (400, "SerializationException", None), (
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: 5aa5ea49edfc9e48d094ce8b1508d4cea5f51325

# acm-pca refuses valid requests, accepts invalid ones and crashes on a mixed Subject: 7 validation and rejection-order causes

> _Note: this issue was identified against the code base at commit `5aa5ea49edfc9e48d094ce8b1508d4cea5f51325`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateAuthority

## Description
Seven net-new root causes in acm-pca request validation: an invented refusal, two rejection-order defects, two missing refusals, one 500, and one wrong serialization error code. Each cause is independent and must be closed separately. (The already-open issues 20261229T132054Z-acm-pca-iam-sts-... and 20261229T145018Z-acm-pca-s3-... cover authorization and CRL-bucket policy; none of the causes below is covered by them.)

Cause 1 of 7: an invented 'CrlConfiguration must contain only Enabled=false' refusal.
AWS: CreateCertificateAuthority accepts RevocationConfiguration.CrlConfiguration with Enabled=false alongside CustomCname, S3BucketName, CustomPath, ExpirationInDays or S3ObjectAcl, as long as each member satisfies its own constraint; such a request is NOT refused for the combination. Smithy: CreateCertificateAuthority.RevocationConfiguration -> CrlConfiguration{Enabled(required), ExpirationInDays, CustomCname, S3BucketName, S3ObjectAcl, CrlDistributionPointExtensionConfiguration, CrlType, CustomPath}; errors InvalidArgsException, InvalidTagException, InvalidPolicyException, LimitExceededException. The model states no 'only Enabled=false' rule — recorded behavior only: with a reserved 'aws:'-prefixed tag key also present, the recording shows the request reaching tag validation and being refused InvalidTagException with 'Tags starting with 'aws' are categorized as AWS internal tags and cannot be used for tagging in ACM Private CA service.'
Emulator: the create is refused 400 InvalidArgsException with 'RevocationConfiguration.CrlConfiguration must contain only Enabled=false when CRLs are disabled, but <Member> was included' (fixed text apart from the member name, which is taken from the request: CustomCname, CustomPath, ExpirationInDays...). That error code and message exist nowhere in AWS.
Why: every caller that submits a disabled CRL configuration while retaining its bucket/CNAME/expiry settings — the normal shape of a config template that toggles CRLs — is refused outright, and the caller sees an error class AWS never returns for it.
Fix: the CreateCertificateAuthority input validation for RevocationConfiguration — drop the cross-member guard.
Traces: acm-pca.create-ca-crl-cname-and-bucket-pattern-rejected, acm-pca.create-ca-crl-custom-path-grammar-rejected, acm-pca.create-ca-crl-expiration-range-and-enums-rejected, acm-pca.create-ca-crl-name-and-path-length-bounds-rejected.

Cause 2 of 7: a reserved tag key does not outrank an argument conflict on CreateCertificateAuthority.
AWS: when a create carries BOTH a reserved tag key ('aws'-prefixed) and a signing-algorithm/key-type mismatch, the refusal is the tag refusal: InvalidTagException with "Tags starting with 'aws' are categorized as AWS internal tags and cannot be used for tagging in ACM Private CA service." Each flaw alone is refused as expected (InvalidTagException for the tag; InvalidArgsException with 'Signing algorithm <ALG> cannot be used with key type <KEY>. Valid signing algorithms are: ...' for the mismatch) — the recording shows tag validation ordered first.
Emulator: with both flaws present it answers InvalidArgsException 'Signing algorithm SHA256WITHECDSA cannot be used with key type RSA_4096. Valid signing algorithms are: ...' (the algorithm, key type and list are request/state values; the fixed text is the sentence template) — the argument check runs before the tag check.
Why: a caller fixing errors one at a time is led to the wrong flaw first and, worse, error-class-driven retry logic branches on InvalidArgsException where AWS reports an InvalidTagException.
Fix: the validation ordering in the CreateCertificateAuthority handler — validate Tags before the CertificateAuthorityConfiguration key/algorithm pairing.
Traces: acm-pca.create-ca-reserved-tag-outranks-algorithm-mismatch-rejected.

Cause 3 of 7: TagCertificateAuthority checks the CA exists before it checks the tag keys.
AWS: TagCertificateAuthority with a reserved 'aws'-prefixed tag key on a CA ARN that does not exist is refused InvalidTagException "Tags starting with 'aws' are categorized as AWS internal tags and cannot be used for tagging in ACM Private CA service." — tag validation outranks the resource lookup (the same ARN with a legal tag key is refused ResourceNotFoundException 'Could not find specified CA'). Smithy: TagCertificateAuthority errors include both InvalidTagException and ResourceNotFoundException; the ordering is recorded behavior only.
Emulator: answers ResourceNotFoundException 'Could not find specified CA'.
Why: callers cannot distinguish a bad tag from a missing resource, and a tagging client that treats ResourceNotFoundException as retryable/creatable loops on a request that can never succeed.
Fix: the TagCertificateAuthority handler — run tag-key validation before resolving the CertificateAuthorityArn in state.
Traces: acm-pca.tag-ca-reserved-key-outranks-absent-ca-rejected.

Cause 4 of 7: duplicate extensions in ApiPassthrough are accepted instead of refused.
AWS: IssueCertificate refuses an ApiPassthrough that sets the same extension twice. A CustomExtension repeating an extension already given as a standard extension (e.g. KeyUsage OID 2.5.29.15 beside ApiPassthrough.Extensions.KeyUsage) is refused ValidationException 'Duplicate extension. An extension cannot be set in CustomExtensions if already set as a standard extension.' A CustomExtensions list naming one OID twice is refused ValidationException 'Duplicate custom extensions are not allowed.' Both message texts are fixed, with no variable part. Recorded behavior (the model lists only the operation's errors).
Emulator: both requests succeed — IssueCertificate returns a certificate ARN of the form <ca-arn>/certificate/<32 hex> and signs a certificate.
Why: the caller gets a certificate built from an ambiguous extension set (which of the two values landed is unspecified) where AWS guarantees a refusal, so a mis-built passthrough silently produces a mis-issued certificate instead of a validation error.
Fix: ApiPassthrough validation in the IssueCertificate handler — reject OID collisions between CustomExtensions entries and between a CustomExtension and its standard counterpart.
Traces: acm-pca.custom-extension-repeating-passthrough-key-usage-rejected, acm-pca.repeated-custom-extension-oid-in-passthrough-rejected.

Cause 5 of 7: UpdateCertificateAuthority accepts an OcspCustomCname that carries a protocol prefix.
AWS: RevocationConfiguration.OcspConfiguration.OcspCustomCname must be a bare DNS name; a value with a scheme prefix ('https://host' / 'http://host') is refused ValidationException with the fixed text 'The OCSP custom CNAME was invalid. Please do not include a protocol (e.g. "http://") in the CNAME.' and the CA's stored OcspConfiguration is left unchanged. Smithy: UpdateCertificateAuthority.RevocationConfiguration (errors InvalidArgsException, InvalidStateException, ResourceNotFoundException, ...); the CNAME rule is recorded behavior only.
Emulator: the update returns HTTP 200 with an empty body and accepts the prefixed value.
Why: the accepted CNAME is then stamped into issued certificates as an unusable OCSP URI ('http://https://host'), so revocation checking for everything that CA issues afterwards silently breaks — AWS prevents exactly this at the API.
Fix: UpdateCertificateAuthority (and CreateCertificateAuthority) input validation for OcspConfiguration.OcspCustomCname.
Traces: acm-pca.ocsp-custom-cname-with-a-protocol-prefix-rejected.

Cause 6 of 7: a Subject mixing standard and custom attributes answers InternalFailure.
AWS: CreateCertificateAuthority with CertificateAuthorityConfiguration.Subject holding both a standard attribute (CommonName) and CustomAttributes is refused 400 InvalidArgsException 'Subject can either have standard attributes or custom attributes but not both.' (fixed text, no variable part) and no authority is created.
Emulator: answers InternalFailure 'the emulator encountered an internal error while handling this request' — an unhandled server-side failure, not a modelled client error.
Why: a malformed subject is reported as a server fault, so SDK retry policy retries a request that can never succeed and the caller is never told what to fix; it also hides whether a partial authority was created.
Fix: Subject validation in the CreateCertificateAuthority handler — detect the standard/custom mix and raise InvalidArgsException instead of falling through to the panic path.
Traces: acm-pca.root-ca-subject-of-custom-object-identifiers-signs-as-requested.

Cause 7 of 7: a CBOR text string where a blob member is modelled is reported as ValidationException.
AWS: a Smithy RPC v2 CBOR request that encodes a blob member as a CBOR text string (IssueCertificate.Csr, target CsrBlob, type blob, @length 1..32768) is refused HTTP 400 with __type SerializationException and no message member — deserialization of the wire frame fails before input validation runs.
Emulator: answers HTTP 400 ValidationException with message 'invalid input: unexpected type string at position 187: expected bytes' (the byte offset is this run's framing; the divergence is the code and the presence of a message at all).
Why: a client distinguishing a malformed frame from a rejected field branches on __type; reporting SerializationException as ValidationException makes a protocol/serialization bug look like bad user input, and the leaked decoder text is not an AWS message.
Fix: the CBOR request deserializer for the service — map a shape/type mismatch during decoding to SerializationException (no message) rather than to the validation error path.
Traces: acm-pca.rpcv2-cbor-blob-member-sent-as-text-rejected.

## Evidence
Cause 1 — expected: InvalidTagException "Tags starting with 'aws' are categorized as AWS internal tags and cannot be used for tagging in ACM Private CA service." Actual (all four checks): InvalidArgsException 'RevocationConfiguration.CrlConfiguration must contain only Enabled=false when CRLs are disabled, but CustomCname/CustomPath/ExpirationInDays was included'.
Cause 2 — expected ('InvalidTagException', "Tags starting with 'aws' ... ACM Private CA service."). Actual ('InvalidArgsException', 'Signing algorithm SHA256WITHECDSA cannot be used with key type RSA_4096. Valid signing algorithms are: SHA256WITHRSA, SHA384WITHRSA, SHA512WITHRSA, SHA256WITHRSA_PSS, SHA384WITHRSA_PSS, SHA512WITHRSA_PSS.').
Cause 3 — expected ('InvalidTagException', "Tags starting with 'aws' ... ACM Private CA service."). Actual ('ResourceNotFoundException', 'Could not find specified CA').
Cause 4 — expected ('ValidationException', 'Duplicate extension. An extension cannot be set in CustomExtensions if already set as a standard extension.') and ('ValidationException', 'Duplicate custom extensions are not allowed.'). Actual: both calls succeed, returning a certificate ARN under the CA (e.g. <ca-arn>/certificate/<32 hex>).
Cause 5 — expected ('ValidationException', 'The OCSP custom CNAME was invalid. Please do not include a protocol (e.g. "http://") in the CNAME.'). Actual: HTTP 200, empty body ({'ResponseMetadata': {'HTTPStatusCode': 200, ...}}).
Cause 6 — expected ('InvalidArgsException', 'Subject can either have standard attributes or custom attributes but not both.'). Actual ('InternalFailure', 'the emulator encountered an internal error while handling this request').
Cause 7 — expected (400, 'SerializationException', None). Actual (400, 'ValidationException', 'invalid input: unexpected type string at position 187: expected bytes').

## Steps to Reproduce
1. CreateCertificateAuthority with RevocationConfiguration={'CrlConfiguration': {'Enabled': False, 'CustomCname': 'crl.example.com'}} (likewise CustomPath '/', ExpirationInDays 1, a 253-char CustomCname) and Tags including {'Key': 'aws:<anything>', 'Value': ...}: refused InvalidArgsException about CrlConfiguration instead of InvalidTagException.
2. CreateCertificateAuthority with KeyAlgorithm RSA_4096 + SigningAlgorithm SHA256WITHECDSA AND a tag key 'aws:team': refused InvalidArgsException for the mismatch instead of InvalidTagException.
3. TagCertificateAuthority on a well-formed but nonexistent certificate-authority ARN with Tags=[{'Key':'aws:x','Value':'y'}]: ResourceNotFoundException instead of InvalidTagException.
4. IssueCertificate with ApiPassthrough.Extensions.KeyUsage plus a CustomExtension for OID 2.5.29.15; and IssueCertificate with two CustomExtensions sharing one OID: both are accepted.
5. UpdateCertificateAuthority with RevocationConfiguration={'OcspConfiguration': {'Enabled': True, 'OcspCustomCname': 'https://<host>'}}: HTTP 200.
6. CreateCertificateAuthority with Subject={'CommonName': <cn>, 'CustomAttributes': [...]}: InternalFailure.
7. POST a Smithy RPC v2 CBOR IssueCertificate frame whose Csr member is a CBOR text string: ValidationException instead of SerializationException.
Replay: the eleven check ids in trace_ids.
