Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__acm-pca.acm-renewal-listed-in-ca-audit-report-as-requested-by-acm acm__acm-pca.revoke-certificate-on-an-exported-private-certificate-rejected
Issue-Key: acm__acm-pca.acm-renewal-listed-in-ca-audit-report-as-requested-by-acm|run#30|AssertionError|assert renewal_row.get("requestedByServicePrincipal") == _ACM, (
Issue-Key: acm__acm-pca.revoke-certificate-on-an-exported-private-certificate-rejected|_refusal_of#14|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# acm__acm-pca: ACM-requested renewals carry no requestedByServicePrincipal in the CA audit report, and RevokeCertificate accepts a PRIVATE certificate (2 causes)

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RevokeCertificate

## Description
Two independent root causes across the ACM / ACM Private CA pair. Both must be closed before this issue is submitted.

Cause 1 of 2: the private CA audit report does not attribute an ACM renewal to acm.amazonaws.com.
AWS: recorded behavior only (documented at privateca/PcaAuditReport). After ACM renews a private certificate (RenewCertificate on an exported certificate, RenewalSummary.RenewalStatus SUCCESS, new serial), CreateCertificateAuthorityAuditReport's JSON rows carry, for the reissued serial, requestedByServicePrincipal = "acm.amazonaws.com" and a certificateArn under "<caArn>/certificate/"; the CA's own certificate row and the row for the first issuance carry no requestedByServicePrincipal at all.
Emulator: the renewal row exists but requestedByServicePrincipal is absent (reads None), so the ACM-attributed and owner-issued rows are indistinguishable.
Why: the audit report is the only record of who asked the CA to issue; a client auditing which certificates ACM reissued on the account's behalf sees none.
Fix: the audit-report row projection in the acm-pca crate, fed by the requester recorded when ACM issues through the CA.
Traces: acm__acm-pca.acm-renewal-listed-in-ca-audit-report-as-requested-by-acm.

Cause 2 of 2: ACM RevokeCertificate on a PRIVATE certificate is accepted.
AWS: Smithy models RevokeCertificate with ValidationException (httpError 400) among its errors. The recording shows that a PRIVATE (ACM Private CA-issued, already exported) certificate is refused HTTP 400 ValidationException "Certificate <certificate-arn> is not a public certificate." — fixed text "Certificate " ... " is not a public certificate." with the ARN from the request. The certificate stays ISSUED with no RevokedAt/RevocationReason and exports again byte for byte.
Emulator: the call returns HTTP 200 with the CertificateArn.
Why: a client believes a private certificate was revoked when nothing was revoked anywhere (the CA's CRL is untouched), and it never learns that revocation for private certificates goes through acm-pca RevokeCertificate instead.
Fix: the certificate-type gate in the ACM RevokeCertificate handler.
Traces: acm__acm-pca.revoke-certificate-on-an-exported-private-certificate-rejected.

## Evidence
Cause 1 — audit report row for the renewed serial: requestedByServicePrincipal is None; expected 'acm.amazonaws.com' ('the renewal row names requester None').
Cause 2 — expected ('ValidationException', 'Certificate <certificate-arn> is not a public certificate.'); got HTTP 200 {'CertificateArn': 'arn:aws:acm:<region>:<account>:certificate/<id>'} ('expected a refusal, the call returned ...').

## Steps to Reproduce
1. Create a self-signed root private CA, RequestCertificate against it, wait for ISSUED, ExportCertificate, wait for RenewalEligibility ELIGIBLE, RenewCertificate, wait for RenewalStatus SUCCESS. Then CreateCertificateAuthorityAuditReport(AuditReportResponseFormat=JSON), read the S3 object and inspect the row whose serial is the renewed one (cause 1).
2. With that same exported PRIVATE certificate, call acm RevokeCertificate(CertificateArn=<arn>, RevocationReason=KEY_COMPROMISE) and observe HTTP 200 instead of ValidationException (cause 2).
