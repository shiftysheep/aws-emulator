Issue-Source: trace-sweep-divergence
Issue-Trace: acm-pca-create-ca-sia-directory-name-country-grammar
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-pca-create-ca-sia-directory-name-country-grammar acm-pca-create-ca-sia-edi-name-assigner-length-bound
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca|CreateCertificateAuthority|4xx->4xx|$.__type
Issue-Key: acm-pca|CreateCertificateAuthority|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: 1c72b240802100d5985fd99620a9773c82100aeb

# acm-pca CreateCertificateAuthority skips SubjectInformationAccess extension validation and refuses with ValidationException about the S3 bucket

> _Note: this issue was identified against the code base at commit `1c72b240802100d5985fd99620a9773c82100aeb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateAuthority

## Description
Cause 1 of 1: CreateCertificateAuthority does not validate the CSR SubjectInformationAccess (SIA) extension carried in CertificateAuthorityConfiguration.CsrExtensions.SubjectInformationAccess, and instead answers the request with an unrelated revocation/S3-bucket refusal.

AWS: CreateCertificateAuthority models InvalidArgsException (client error, HTTP 400) for an invalid argument combination, and the SIA-bearing shapes are explicitly documented to fail that way: AccessMethod is documented "Only one of CustomObjectIdentifier or AccessMethodType may be provided. Providing both results in InvalidArgsException", and GeneralName is documented "Only one of the following naming options should be provided. Providing more than one option results in an InvalidArgsException error" (Smithy: CreateCertificateAuthority errors InvalidArgsException/InvalidPolicyException/InvalidTagException/LimitExceededException, all httpError 400; shapes AccessDescription{AccessMethod required, AccessLocation: GeneralName required}, AccessMethod{CustomObjectIdentifier, AccessMethodType}, AccessMethodType values CA_REPOSITORY|RESOURCE_PKI_MANIFEST|RESOURCE_PKI_NOTIFY, GeneralName{OtherName, Rfc822Name, DnsName, DirectoryName, EdiPartyName, UniformResourceIdentifier, IpAddress, RegisteredId}, EdiPartyName{PartyName required, NameAssigner}). The specific requirement that an RPKI-flavoured SIA set must also carry an AccessDescription whose AccessMethod.AccessMethodType is RESOURCE_PKI_MANIFEST is recorded behavior only: the recorded AWS response is HTTP 400 with __type "InvalidArgsException" and message "SubjectInformationAccess extension is missing required element with access method RESOURCE_PKI_MANIFEST". In that message the fixed text is "SubjectInformationAccess extension is missing required element with access method " and the trailing token is a value taken from the request's modelled AccessMethodType vocabulary (here RESOURCE_PKI_MANIFEST) — no part of it comes from a per-run id, host or timestamp. The decisive point is that AWS reaches SIA validation of the submitted CertificateAuthorityConfiguration at all, before it has anything to say about revocation storage.

Emulator: the replayed step answers HTTP 400 but with __type "ValidationException" and message "The S3 bucket you provided does not exist." — a different error shape (ValidationException is not even a modelled error of CreateCertificateAuthority) and a message about revocation-configuration storage rather than about the SIA extension that is actually malformed. The same wrong answer is produced for two structurally different SIA inputs: one exercising the DirectoryName/ASN1Subject country grammar and one exercising the EdiPartyName NameAssigner length bound, which shows the SIA content is never inspected and the request falls through to the CRL-bucket check.

Why: a client that submits a CA configuration with a malformed or incomplete SubjectInformationAccess extension is told its S3 bucket is missing. The SDK surfaces an unmodelled ValidationException instead of InvalidArgsException, so `catch InvalidArgsException` branches never fire and error-code-driven retry/telemetry logic misclassifies the failure; the operator then goes looking for a bucket problem that does not exist while the real defect — the SIA extension — is never reported. Any caller probing which GeneralName/AccessMethod combinations ACM Private CA accepts gets no usable signal at all.

Fix: CreateCertificateAuthority's request validation — the validator for CertificateAuthorityConfiguration.CsrExtensions.SubjectInformationAccess (AccessDescription/AccessMethod/GeneralName/EdiPartyName checking, including the required RESOURCE_PKI_MANIFEST access-method element) must run, and must run before the revocation-configuration/CRL-bucket check, and must raise the operation's modelled InvalidArgsException (HTTP 400, __type InvalidArgsException) with AWS's wording rather than a ValidationException from the storage check.

Related but not covering: the open issue "ACM Private CA ignores the CRL bucket's S3 policy: CreateCertificateAuthority accepted where AWS refuses, and the refusal names the wrong permission" (20261229T145018Z-acm-pca-s3-acm-private-ca-ignores-the-crl-bucket-s.md) concerns the CRL bucket policy check itself; this issue is that SIA extension validation is absent and the bucket check answers in its place.

Traces: acm-pca-create-ca-sia-directory-name-country-grammar#task#2 (representative), acm-pca-create-ca-sia-edi-name-assigner-length-bound#task#2.

## Evidence
Replay cluster service=acm-pca|CreateCertificateAuthority|status=400->400|keys=$.__type,$.message (affected_count 2).
Expected (recorded AWS): HTTP 400, $.__type = "InvalidArgsException", $.message = "SubjectInformationAccess extension is missing required element with access method RESOURCE_PKI_MANIFEST".
Actual (emulator): HTTP 400, $.__type = "ValidationException", $.message = "The S3 bucket you provided does not exist."
Divergent fields: $.__type value_mismatch, $.message value_mismatch. Status matches (400 vs 400); the error code, error shape and message text all diverge.
Affected steps: acm-pca-create-ca-sia-directory-name-country-grammar#task#2, acm-pca-create-ca-sia-edi-name-assigner-length-bound#task#2.
Smithy (services/service-com-amazonaws-acmpca-acmprivateca/smithy-model/com-amazonaws-acmpca-acmprivateca.json): CreateCertificateAuthority declares InvalidArgsException (client, httpError 400); ValidationException is not a declared error of this operation.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay wire fixture acm-pca-create-ca-sia-directory-name-country-grammar, step task#2 (and acm-pca-create-ca-sia-edi-name-assigner-length-bound, step task#2) from trace set simparity-wire-aws-v1.
3. Each step issues acm-pca CreateCertificateAuthority with a CertificateAuthorityConfiguration whose CsrExtensions.SubjectInformationAccess list lacks an AccessDescription with AccessMethod.AccessMethodType = RESOURCE_PKI_MANIFEST (one fixture varying the DirectoryName/ASN1Subject country grammar, the other the EdiPartyName NameAssigner length bound).
4. Observe the response body: the emulator returns __type "ValidationException" with message "The S3 bucket you provided does not exist." instead of __type "InvalidArgsException" with message "SubjectInformationAccess extension is missing required element with access method RESOURCE_PKI_MANIFEST".
