Issue-Source: trace-sweep-divergence
Issue-Trace: transfer-certificate-blob-preserved
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transfer-certificate-blob-preserved
Issue-Shape-Id: com.amazonaws.transfer#TransferService
Issue-Key: transfer|DescribeCertificate|2xx->2xx|$.Certificate.Status
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.transfer#TransferService
Issue-Commit: 92e118de463211c2581633fcf064f68592af057c

# transfer DescribeCertificate reports an in-window imported certificate as INACTIVE instead of ACTIVE

> _Note: this issue was identified against the code base at commit `92e118de463211c2581633fcf064f68592af057c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCertificate

## Description
Cause 1 of 1: DescribeCertificate derives the wrong Certificate.Status for an imported certificate whose validity window currently includes 'now'.

AWS: Smithy (services/service-com-amazonaws-transfer-transferservice) models DescribedCertificate.Status as CertificateStatusType with values ACTIVE | PENDING_ROTATION | INACTIVE. The member documentation states the rule exactly: "A certificate's status can be either ACTIVE or INACTIVE. You can set ActiveDate and InactiveDate in the UpdateCertificate call. If you set values for these parameters, those values are used to determine whether the certificate has a status of ACTIVE or INACTIVE. If you don't set values for ActiveDate and InactiveDate, we use the NotBefore and NotAfter date as specified on the X509 certificate to determine when a certificate is active and when it is inactive." DescribedCertificate.ActiveDate/InactiveDate likewise default to NotBeforeDate/NotAfterDate when the caller omits them (ImportCertificate.ActiveDate and .InactiveDate are both optional). So the status is a pure function of the effective window: the certificate is ACTIVE while ActiveDate <= now < InactiveDate, and INACTIVE outside it. The recorded response for this step confirms it: the same imported certificate, described immediately after ImportCertificate, comes back with Status ACTIVE and HTTP 200.

Emulator: the same DescribeCertificate answers HTTP 200 (status is correct) but with $.Certificate.Status = 'INACTIVE'. Replay reports `$.Certificate.Status: value_mismatch (expected 'ACTIVE', got 'INACTIVE')` for transfer-certificate-blob-preserved#task#2. Every other member of the DescribedCertificate payload matches, so the certificate body, chain, serial and dates round-trip correctly and only the derived Status is wrong. Hypothesis: the status is stored as a constant default (INACTIVE) at import time rather than evaluated against the effective ActiveDate/InactiveDate window, or the window comparison is inverted / compares against the wrong endpoint.

Why: a client that imports an AS2 signing/encryption/TLS certificate and then polls DescribeCertificate for it to become usable never sees ACTIVE, so it either blocks forever or treats a perfectly valid certificate as expired/not-yet-valid. Code that gates AS2 connector and partner-profile wiring on Status == 'ACTIVE' (the documented way to tell a usable certificate from an unusable one) refuses to proceed, and code that surfaces certificate health reports a healthy certificate as INACTIVE. Because PENDING_ROTATION/INACTIVE are also legitimate values, the client cannot distinguish this emulator bug from a genuinely out-of-window certificate.

Fix: belongs in the transfer service's certificate state / DescribeCertificate handler — the place that derives DescribedCertificate.Status. Status must not be a stored constant: compute it per response from the effective window, where ActiveDate defaults to the certificate's NotBeforeDate and InactiveDate defaults to its NotAfterDate when the importer supplied neither, and return ACTIVE when the current time falls inside [ActiveDate, InactiveDate) and INACTIVE otherwise. The same derivation must be shared by ListCertificates and by UpdateCertificate's ActiveDate/InactiveDate overrides so the three agree.

Traces: transfer-certificate-blob-preserved#task#2 (ImportCertificate then DescribeCertificate; expected Status ACTIVE, got INACTIVE).

## Evidence
Fixture transfer-certificate-blob-preserved, step task#2, operation DescribeCertificate.
Expected status 200, actual status 200 — the divergence is in the body only.
Replay detail: `$.Certificate.Status: value_mismatch (expected 'ACTIVE', got 'INACTIVE')`.
Expected: $.Certificate.Status == "ACTIVE" (certificate imported in this same fixture, effective window ActiveDate/InactiveDate defaulting to the X509 NotBefore/NotAfter, which contains the replay instant).
Actual:   $.Certificate.Status == "INACTIVE".
Model evidence: Smithy CertificateStatusType values = [ACTIVE, PENDING_ROTATION, INACTIVE]; DescribedCertificate.Status doc states ActiveDate/InactiveDate (defaulting to NotBefore/NotAfter) determine ACTIVE vs INACTIVE; ImportCertificate.ActiveDate and .InactiveDate are optional; DescribeCertificateRequest.CertificateId is required with pattern ^cert-([0-9a-f]{17})$.
No open issue covers this: the other 14 transfer divergences in this replay are all DescribeSecurityPolicy SSH-algorithm-list mismatches owned by 20261217T080556Z-transfer-describesecuritypolicy-ssh-algorithm-lists-diverge-from-the-aws.md, which concerns SshCiphers/SshKexs/SshMacs/SshHostKeyAlgorithms and not certificate status.

## Steps to Reproduce
1. Clone the repo and boot the emulator, then replay the wire corpus (replay_wire_corpus) — fixture transfer-certificate-blob-preserved, step task#2 mismatches.
2. Manually: call transfer ImportCertificate with Usage=SIGNING, a PEM Certificate body and PrivateKey, and NO ActiveDate/InactiveDate, so the effective window defaults to the X509 NotBefore/NotAfter (a currently-valid certificate).
3. Take the returned CertificateId (cert-<17 hex>) and call DescribeCertificate with it.
4. Observe HTTP 200 with $.Certificate.Status == "INACTIVE".
5. Expected: $.Certificate.Status == "ACTIVE", because the current time lies inside the effective [ActiveDate, InactiveDate) window.
