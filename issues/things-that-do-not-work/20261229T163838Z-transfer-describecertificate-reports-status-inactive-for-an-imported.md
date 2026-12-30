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
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# transfer DescribeCertificate reports Status INACTIVE for an imported certificate the recording reports ACTIVE

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCertificate

## Description
One cause (Cause 1 of 1).

Cause 1 of 1: DescribeCertificate's $.Certificate.Status is served as INACTIVE where the recorded AWS response for the same imported certificate is ACTIVE, even though every date member of the same response body (ActiveDate, InactiveDate, NotBeforeDate, NotAfterDate) matches the recording exactly. Fixture transfer-certificate-blob-preserved, step task#2.

AWS: Smithy (services/service-com-amazonaws-transfer-transferservice/smithy-model/com-amazonaws-transfer-transferservice.json) — DescribeCertificate -> DescribedCertificate.Status, target enum CertificateStatusType with values [ACTIVE, PENDING_ROTATION, INACTIVE]; its documentation states "A certificate's status can be either ACTIVE or INACTIVE. You can set ActiveDate and InactiveDate in the UpdateCertificate call. If you set values for these parameters, those values are used to determine whether the certificate has a status of ACTIVE or INACTIVE. If you don't set values for ActiveDate and InactiveDate, we use the NotBefore and NotAfter date as specified on the X509 certificate to determine when a certificate is active and when it is inactive." ImportCertificate.ActiveDate/InactiveDate carry the same resolution rule (default to NotBeforeDate/NotAfterDate). The recorded response for this fixture's certificate — the one imported by the fixture's own earlier step, with exactly the ActiveDate/InactiveDate/NotBeforeDate/NotAfterDate the emulator also serves — is HTTP 200 with Status = "ACTIVE".

Emulator: HTTP 200, same status code, but $.Certificate.Status = "INACTIVE" (replay detail: "$.Certificate.Status: value_mismatch (expected 'ACTIVE', got 'INACTIVE')"). The emulator derives Status at read time from the stored window and the host clock: Certificate::status(now) answers PENDING_ROTATION while now < active_date, INACTIVE once now >= inactive_date, and ACTIVE otherwise, and DescribeCertificate passes SystemTime::now() into it. Because the stored inactive_date is the recorded InactiveDate (or, absent one, the imported PEM's own NotAfterDate) and that instant now lies in the past of the serving clock, the read falls into the INACTIVE branch for a certificate the recording reports ACTIVE. Hypothesis: the divergence is the window of the fixture's fixed certificate material/dates having closed before the instant the replay serves the call at — nothing in the request states the instant the recording was made, so the handler's host-clock read cannot place the call inside the window AWS judged it in. The same clock-vs-fixed-material interaction is recorded for another service in the open issue issues/things-that-do-not-work/20261224T120000Z-acm-importcertificate-refuses-the-recorded-import-whose-pem-window-has-lapsed.md, which does NOT cover this one: that issue is acm ImportCertificate refusing an import with HTTP 400, this one is transfer DescribeCertificate answering 200 with the wrong Status enum value.

Why: a client that imports an AS2 signing/encryption/TLS certificate and then reads it back to decide whether it may be attached to a profile, or that polls DescribeCertificate/ListCertificates to gate an AS2 transfer on the certificate being usable, is told the certificate is already out of service. Status is the one member of DescribedCertificate that says whether the certificate can be used, so an INACTIVE answer for a certificate AWS reports ACTIVE makes the whole imported-certificate plane look unusable to an unmodified SDK client, while the dates in the very same body say the opposite — the body is internally inconsistent with its own ActiveDate/InactiveDate.

Fix: the status derivation that DescribeCertificate (and ListCertificates, which takes one instant per page) reads — Certificate::status in the transfer service's state, and the instant DescribeCertificate's handler hands it — must place the call at the instant the call is judged against the stored window, so a certificate whose stored window is the one AWS reported ACTIVE for is reported ACTIVE. Either the service must read a replay-anchored instant where it now reads the host clock, or the corpus step's certificate material/dates must be minted relative to the clock the way the behavioural checks mint theirs; the window rule itself (half-open [ActiveDate, InactiveDate), defaults from NotBeforeDate/NotAfterDate) is correct as documented and must not be removed to satisfy the fixture.

Traces: transfer-certificate-blob-preserved#task#2 (DescribeCertificate). Code: services/service-com-amazonaws-transfer-transferservice/src/ops/describe_certificate.rs lines 165 and 188 (SystemTime::now() -> stored.status(now)); services/service-com-amazonaws-transfer-transferservice/src/state.rs lines 4550-4574 (Certificate::status and Certificate::apply_window); services/service-com-amazonaws-transfer-transferservice/src/ops/import_certificate.rs lines 227-309 (window resolution at import).

## Evidence
Fixture transfer-certificate-blob-preserved, step task#2, service transfer, operation DescribeCertificate, verdict mismatch. Expected status 200, actual status 200. Detail: "$.Certificate.Status: value_mismatch (expected 'ACTIVE', got 'INACTIVE')". No other member of the response diverges — ActiveDate, InactiveDate, NotBeforeDate, NotAfterDate, Serial, Type, Certificate and CertificateChain all match the recording, so the emulator stores exactly the validity window AWS reported and still classifies it as closed. Divergence key: service=transfer|DescribeCertificate|status=200->200|keys=$.Certificate.Status. affected_count 1. The failing branch is state.rs Certificate::status: `else if self.inactive_date.is_some_and(|inactive_from| now >= inactive_from) { CERTIFICATE_STATUS_INACTIVE }`, with `now = SystemTime::now()` taken in describe_certificate.rs line 165.

## Steps to Reproduce
1. Boot the emulator and replay fixture `transfer-certificate-blob-preserved`.
2. Step task#1 imports the fixture's certificate: `transfer.import_certificate(Usage=..., Certificate=<the fixture's PEM body>, ...)` -> HTTP 200 with a `cert-` id.
3. Step task#2 reads it back: `transfer.describe_certificate(CertificateId=<that id>)`.
4. Observe HTTP 200 whose `$.Certificate.Status` is `INACTIVE` where the recording has `ACTIVE`, while `$.Certificate.ActiveDate`, `InactiveDate`, `NotBeforeDate` and `NotAfterDate` in the same body match the recording.
