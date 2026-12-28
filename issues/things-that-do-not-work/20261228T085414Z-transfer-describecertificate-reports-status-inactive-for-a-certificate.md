Issue-Source: trace-sweep-divergence
Issue-Trace: transfer-certificate-blob-preserved
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transfer-certificate-blob-preserved
Issue-Shape-Id: com.amazonaws.transfer#TransferService
Issue-Key: transfer|DescribeCertificate|2xx->2xx|$.Certificate.Status
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.transfer#TransferService
Issue-Commit: 04ace6c593aefa595ffd0dbffb585eb6f96da542

# transfer DescribeCertificate reports Status INACTIVE for a certificate whose validity window is current

> _Note: this issue was identified against the code base at commit `04ace6c593aefa595ffd0dbffb585eb6f96da542`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCertificate

## Description
Cause 1 of 1: DescribeCertificate derives the wrong CertificateStatusType for an imported certificate (fixture transfer-certificate-blob-preserved, step task#2).

AWS: Smithy: Transfer DescribeCertificate -> DescribedCertificate.Status, target CertificateStatusType (enum values ACTIVE | PENDING_ROTATION | INACTIVE). The modeled documentation for DescribedCertificate.Status states the rule exactly: "You can set ActiveDate and InactiveDate in the UpdateCertificate call. If you set values for these parameters, those values are used to determine whether the certificate has a status of ACTIVE or INACTIVE. If you don't set values for ActiveDate and InactiveDate, we use the NotBefore and NotAfter date as specified on the X509 certificate to determine when a certificate is active and when it is inactive." So Status is a DERIVED value: the certificate is ACTIVE when the current time falls inside the effective window (ActiveDate/InactiveDate when supplied by ImportCertificate/UpdateCertificate, otherwise the PEM's NotBefore/NotAfter which DescribedCertificate also surfaces as NotBeforeDate/NotAfterDate), and INACTIVE only when the current time is outside that window. The recorded response for this step is HTTP 200 with $.Certificate.Status = "ACTIVE" for a certificate imported in the same fixture, i.e. one whose window encloses now.

Emulator: the same 200 response carries $.Certificate.Status = "INACTIVE". Replay reports `$.Certificate.Status: value_mismatch (expected 'ACTIVE', got 'INACTIVE')` — status, body shape and every other member of DescribedCertificate match; only the derived enum is wrong. The emulator appears to store or default Status rather than evaluating the window at read time (Hypothesis: ImportCertificate persists a constant/placeholder status, or the window comparison is inverted, so a certificate that is within its validity period is still reported INACTIVE).

Why: Status is the member a client gates on before using a certificate. An AS2 integration that imports a signing/encryption certificate and then polls DescribeCertificate until Status == ACTIVE never observes ACTIVE and either loops forever or refuses to attach the certificate to a profile/agreement, even though the certificate is valid. Conversely a client that trusts INACTIVE will treat a usable certificate as expired/not-yet-valid. Because the status is derived, no UpdateCertificate call can repair it from the client side.

Fix: the status derivation behind ImportCertificate/DescribeCertificate in the transfer service crate's certificate state - compute Status at read time from the effective window (ActiveDate/InactiveDate when set, else the certificate's NotBeforeDate/NotAfterDate) instead of storing or defaulting it, and return ACTIVE whenever the current instant is inside that window.

Traces: transfer-certificate-blob-preserved#task#2 (DescribeCertificate, 200 -> 200, $.Certificate.Status expected 'ACTIVE' got 'INACTIVE'). Handler/state under services/service-com-amazonaws-transfer-transferservice/src/.

Note: the other 14 transfer divergences in this replay are the DescribeSecurityPolicy SSH algorithm lists already owned by open issue 20261217T080556Z-transfer-describesecuritypolicy-ssh-algorithm-lists-diverge-from-the-aws.md; this certificate-status cause is not covered by it or by any other open issue.

## Evidence
Fixture transfer-certificate-blob-preserved, step task#2, operation DescribeCertificate.
Expected status 200, actual status 200.
Body divergence: $.Certificate.Status: value_mismatch (expected 'ACTIVE', got 'INACTIVE').
Divergence key: service=transfer|DescribeCertificate|status=200->200|keys=$.Certificate.Status
Model reference: com.amazonaws.transfer#CertificateStatusType = [ACTIVE, PENDING_ROTATION, INACTIVE]; com.amazonaws.transfer#DescribedCertificate$Status documents that the status is derived from ActiveDate/InactiveDate, or from the X509 NotBefore/NotAfter when those are unset.
No other member of DescribedCertificate diverged, so the certificate blob, dates, serial and type round-trip correctly and only the derived status is wrong.

## Steps to Reproduce
1. Replay fixture transfer-certificate-blob-preserved against the emulator.
2. Step task#1 imports a certificate (ImportCertificate) whose validity window encloses the current instant and which sets no ActiveDate/InactiveDate override.
3. Step task#2 calls DescribeCertificate with the returned CertificateId.
4. Observe the 200 response body: $.Certificate.Status is "INACTIVE"; AWS returns "ACTIVE" because the current time is inside the certificate's NotBeforeDate/NotAfterDate window.
