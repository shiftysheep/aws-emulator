Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__signer.freertos-signing-job-signature-verifies-against-imported-certificate
Issue-Key: acm__signer.freertos-signing-job-signature-verifies-against-imported-certificate|_until#18|AssertionError|raise AssertionError(f"{what}: last value {value!r}")
Issue-Finder-Service: com.amazonaws.signer#WallabyService
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.signer#WallabyService
Issue-Commit: 05aaaa0122cf385abf4ffa6548c83633477a5e21

# acm__signer: a signing profile built on an imported ACM certificate is never registered as a user of it — DescribeCertificate's InUseBy stays empty forever

> _Note: this issue was identified against the code base at commit `05aaaa0122cf385abf4ffa6548c83633477a5e21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCertificate

## Description
Cause 1 of 1: PutSigningProfile with signingMaterial.certificateArn does not record the profile as a consumer of the ACM certificate, so ACM's DescribeCertificate reports no InUseBy entry for it.
  AWS:      Smithy (com.amazonaws.acm#CertificateDetail$InUseBy) documents InUseBy as "A list of ARNs for the Amazon Web Services resources that are using the certificate. A certificate can be used by multiple Amazon Web Services resources." A FreeRTOS signing profile created with signingMaterial={certificateArn:<cert>} is such a resource: shortly after PutSigningProfile, DescribeCertificate(CertificateArn=<cert>) lists the profile's ARN (arn:aws:signer:<region>:<account>:/signing-profiles/<profileName>) in Certificate.InUseBy, and it is the only entry while that profile is the certificate's only consumer. The entry is released once the profile is canceled, which is what makes DeleteCertificate possible afterwards.
  Emulator: DescribeCertificate returns a certificate whose InUseBy stays [] for the whole 120-second poll after a successful PutSigningProfile that named the certificate's ARN as its signingMaterial.
  Why:      InUseBy is the documented guard a client uses before deleting or replacing a certificate — with it permanently empty, a client concludes the imported code-signing certificate is unused and deletes it while a signing profile still depends on it, and the cancel-then-release ordering the certificate lifecycle depends on cannot be observed at all. It also hides the ACM->Signer dependency from any inventory or compliance reader.
  Fix:      the cross-service link between Signer's PutSigningProfile and ACM's certificate state — PutSigningProfile must register the new profile's ARN against the referenced certificate (and drop it on CancelSigningProfile), and ACM's DescribeCertificate serializer must report those consumers in Certificate.InUseBy.
  Traces:   acm__signer.freertos-signing-job-signature-verifies-against-imported-certificate.

## Evidence
acm__signer.freertos-signing-job-signature-verifies-against-imported-certificate:

  AssertionError: ACM never listed the signing profile as a user: last value []

Sequence: ImportCertificate (self-signed P-256 cert with the codeSigning extended key usage) -> PutSigningProfile(profileName=<p>, platformId=AmazonFreeRTOS-Default, signingMaterial={certificateArn:<cert_arn>}, signingParameters={certname:/device/publisher.pem}) succeeded and returned arn=arn:aws:signer:<region>:<account>:/signing-profiles/<p> -> DescribeCertificate(CertificateArn=<cert_arn>) polled for 120s.

expected: Certificate.InUseBy == [<the profile ARN>]
actual:   Certificate.InUseBy == [] on every poll (the member is absent/empty).

The check never reaches the signature verification that follows, so the FreeRTOS signing leg is unexercised behind this.

## Steps to Reproduce
1. ImportCertificate with a PEM certificate+key pair whose extended key usage is codeSigning; keep <cert_arn>.
2. PutSigningProfile profileName=<p> platformId=AmazonFreeRTOS-Default signingMaterial={certificateArn:<cert_arn>} signingParameters={certname:/device/publisher.pem}; note the returned profile arn.
3. Poll DescribeCertificate(CertificateArn=<cert_arn>) and read Certificate.InUseBy.
4. Observe it stays empty; AWS lists the signing profile ARN there until CancelSigningProfile releases it.
