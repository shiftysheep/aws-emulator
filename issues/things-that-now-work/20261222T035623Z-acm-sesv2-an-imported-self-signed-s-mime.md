Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__sesv2.imported-smime-certificate-activates-on-verified-identity acm__sesv2.acm-delete-attached-smime-certificate-rejected
Issue-Key: acm__sesv2.imported-smime-certificate-activates-on-verified-identity|_poll#19|AssertionError|raise AssertionError(f"{what} within {budget_s:.0f}s; last read {value!r}")
Issue-Key: acm__sesv2.acm-delete-attached-smime-certificate-rejected|_poll#19|AssertionError|raise AssertionError(f"{what} within {budget_s:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: cd3dc1f5f961e6733e973c6001fb74b51b160273

# acm__sesv2: an imported self-signed S/MIME certificate never activates — AssociateEmailIdentityCertificate creates the association in FAILED instead of PROVISIONING→ACTIVE

> _Note: this issue was identified against the code base at commit `cd3dc1f5f961e6733e973c6001fb74b51b160273`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateEmailIdentityCertificate

## Description
Cause 1 of 1: SESv2's "can this certificate be prepared for signing?" gate additionally requires that the ACM certificate was issued by an authority other than its own subject, so an imported SELF-SIGNED S/MIME certificate is judged unusable and the association is created directly in the terminal status FAILED. The association therefore never reaches ACTIVE and the whole S/MIME identity-certificate surface reaches no verdict. Failing check ids: acm__sesv2.imported-smime-certificate-activates-on-verified-identity, acm__sesv2.acm-delete-attached-smime-certificate-rejected.

AWS: Smithy (services/service-com-amazonaws-sesv2-simpleemailservice-v2/smithy-model/com-amazonaws-sesv2-simpleemailservice-v2.json) — AssociateEmailIdentityCertificate takes only EmailIdentity (required), CertificateArn (required, pattern ^arn:...:certificate/...$) and an optional FromAddress; it models AlreadyExistsException/BadRequestException/NotFoundException/TooManyRequestsException and NOTHING about the issuer of the certificate. The operation's own documentation states the lifecycle: "When the association is created, the certificate begins provisioning and its status is PROVISIONING. The status changes to ACTIVE when the certificate is ready to use for signing." IdentityCertificateStatus documents FAILED as "the certificate couldn't be prepared for use, or the certificate has expired", and ACTIVE as "the certificate is ready to use for signing". Whether a self-issued certificate can be prepared is recorded behavior only: both recorded checks import a self-signed RSA-2048 certificate into ACM (Type IMPORTED, SAN = rfc822Name of the identity's address, extendedKeyUsage = emailProtection, notAfter = now + 30 days, subject == issuer CN="S/MIME sender"), associate it with a verified address identity, and AWS settles the single association at Status ACTIVE, with FromAddress equal to the identity's address, CertificateArn equal to the imported ARN and CertificateExpiryTime equal to the certificate's own notAfter. AWS accepts a self-issued imported certificate for S/MIME signing; it does not fail the association over the issuer.

Emulator: ListEmailIdentityCertificates reports exactly one association for the identity, but with Status 'FAILED' from the instant the association is made, e.g. [{'FromAddress': '<local>@<baseline-domain>', 'Status': 'FAILED', 'CertificateArn': 'arn:aws:acm:<region>:<account-id>:certificate/<uuid>'}]. FAILED is terminal, so no amount of polling reaches ACTIVE and both checks stop at `AssertionError: the association did not become ACTIVE within <budget>s; last read [...]`. The ARN form, FromAddress and the single-entry count are all correct — only the status diverges. Because the status never settles, everything downstream of it is unreachable too: CertificateExpiryTime is never asserted, ACM DescribeCertificate.InUseBy is never read, and the ResourceInUseException refusal of DeleteCertificate while the identity holds the certificate is never exercised.

Why: a client that follows AWS's documented lifecycle — associate, then poll ListEmailIdentityCertificates until Status is ACTIVE before enabling S/MIME signing on a configuration set — waits forever and then reads a terminal FAILED for a certificate AWS would have activated. Any S/MIME onboarding flow, and any cleanup flow that keys off ACM's InUseBy to decide when a certificate may be deleted, is unusable against the emulator. Self-signed certificates are exactly what test and staging automation imports, so the divergence hits the common path rather than a corner.

Fix: belongs in the SESv2 certificate-preparation gate, not in ACM. services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/state/identity_certificates.rs::certificate_can_sign requires `!certificate.is_self_issued()` in addition to ISSUED status, unexpired validity and emailProtection key usage; that fourth conjunct has no basis in the model or the recording and must go, so a self-issued ISSUED certificate with the emailProtection purpose is prepared normally and the association created by services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/ops/associate_email_identity_certificate.rs starts PROVISIONING and settles to ACTIVE.

Note on a neighbouring open issue: 20261220T221525Z-acm-sesv2-acm-describecertificate-inuseby-names-an-ses.md is grounded in these same two checks but at a LATER assertion (the InUseBy resource-ARN form, reached only once the association is ACTIVE). It does not cover this status divergence, and it is now blocked behind it — these checks no longer reach its assertion at all.

Traces: acm__sesv2.imported-smime-certificate-activates-on-verified-identity (fails at the ACTIVE poll before asserting FromAddress/CertificateExpiryTime), acm__sesv2.acm-delete-attached-smime-certificate-rejected (fails at the same ACTIVE poll before the in-use delete refusal).

## Evidence
Both checks poll after AssociateEmailIdentityCertificate:

    final = _poll(
        lambda: _associations(ses, identity),
        lambda v: len(v) == 1 and v[0]["Status"] == "ACTIVE",
        "the association did not become ACTIVE", _budget(ctx, 300.0),
    )

Expected (AWS, per the operation's documented lifecycle and both recordings): ListEmailIdentityCertificates reports exactly one IdentityCertificate whose Status is PROVISIONING immediately after the associate and ACTIVE once prepared, with FromAddress = the identity's address, CertificateArn = the imported ACM ARN, and CertificateExpiryTime = the certificate's notAfter.

Actual (emulator): the single entry reads Status 'FAILED' and stays there.
  - acm__sesv2.imported-smime-certificate-activates-on-verified-identity:
    AssertionError: the association did not become ACTIVE within 5s; last read [{'FromAddress': 'sim2real-xsvc-smime-f31d8b615bfb@sim2real-baseline-b3ec30f50eb1.example.net', 'Status': 'FAILED', 'CertificateArn': 'arn:aws:acm:us-west-2:000000000000:certificate/e70511c3-a293-40b5-a9fd-a4e12f73c85a'}]
  - acm__sesv2.acm-delete-attached-smime-certificate-rejected:
    AssertionError: the association did not become ACTIVE within 5s; last read [{'FromAddress': 'sim2real-xsvc-smime-adf3a4b51945@sim2real-baseline-7f1a1dc8962b.example.net', 'Status': 'FAILED', 'CertificateArn': 'arn:aws:acm:us-west-2:000000000000:certificate/1908195a-350d-46ae-b7b7-7c50d7085b7c'}]
  (the addresses, ARNs and the poll budget are per-run values; the diverging requirement is the Status.)

FAILED is a terminal IdentityCertificateStatus, so the failure is not a timing artefact of the poll budget — the emulator decides it at association time.

Source of the diverging value in the checkout:
- services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/ops/associate_email_identity_certificate.rs:276-286 computes `certificate_is_usable = crate::state::certificate_can_sign(&*self.engine, &input.certificate_arn, now)` and stores the association with that flag, creating it FAILED when the flag is false.
- services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/state/identity_certificates.rs:88-97 requires `certificate.status == STATUS_ISSUED && not_after is in the future && certificate_permits_email_protection(..) && !certificate.is_self_issued()`.
- services/service-com-amazonaws-acm-certificatemanager/src/state.rs:1364-1372 `is_self_issued()` returns true whenever the stored issuer distinguished name equals the subject — true for every self-signed import, including the emailProtection S/MIME certificate these checks import.

## Steps to Reproduce
1. Boot the emulator and pick the account's verified sending domain (the public hosted zone tagged sim2real-infra-dns-baseline whose apex GetEmailIdentity reports VerificationStatus SUCCESS).
2. sesv2 CreateEmailIdentity for an address under that domain; confirm GetEmailIdentity reports VerifiedForSendingStatus true.
3. Build a self-signed RSA-2048 certificate: subject == issuer (CN="S/MIME sender"), SAN rfc822Name = that address, basicConstraints CA:false, keyUsage digitalSignature/contentCommitment/keyEncipherment, extendedKeyUsage emailProtection, notAfter = now + 30 days.
4. acm ImportCertificate with that certificate and its private key; keep the returned CertificateArn (DescribeCertificate reports Type IMPORTED).
5. sesv2 AssociateEmailIdentityCertificate(EmailIdentity=<address>, CertificateArn=<arn>).
6. sesv2 ListEmailIdentityCertificates(EmailIdentity=<address>) repeatedly.
7. Observe the single association reads Status 'FAILED' immediately and never PROVISIONING or ACTIVE; AWS settles it at ACTIVE with CertificateExpiryTime equal to the certificate's notAfter.

Replay: behavioral checks acm__sesv2.imported-smime-certificate-activates-on-verified-identity and acm__sesv2.acm-delete-attached-smime-certificate-rejected.
