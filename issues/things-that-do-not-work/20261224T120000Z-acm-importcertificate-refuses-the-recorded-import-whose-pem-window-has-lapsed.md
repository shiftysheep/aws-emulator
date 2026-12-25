Issue-Source: trace-sweep-divergence
Issue-Trace: acm-certificate-error-paths
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-certificate-error-paths
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|ImportCertificate|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 7d1769b81f6eced636def09b5d8e1c5fad158818

# ACM ImportCertificate refuses the recorded import whose PEM validity window has lapsed (re-filed, blocked)

> _RE-FILED from the two-cause bundle
> `issues/things-that-now-work/20261218T191642Z-acm-2-causes-importcertificate-refuses-a-recorded-valid.md`,
> whose cause 2 is fixed. This cause does NOT pass, so it is filed here rather than recorded as
> working. It is blocked outside the emulator's source; the measurements below are what a later
> attempt should start from rather than repeat._

## Operation
ImportCertificate

## Description
Fixture `acm-certificate-error-paths`, step `setup#1`: the recorded ImportCertificate (a PEM
certificate and its matching unencrypted PEM private key) is answered HTTP 200 with a
`CertificateArn`; this emulator answers HTTP 400 `ValidationException` "The certificate is
expired. You can Import a certificate only during its validity period." and stores nothing, so
the step that was to create the fixture's subject fails and one downstream step is reported
blocked.

WHY THE EMULATOR REFUSES IT, measured rather than assumed. A diagnostic build that interpolated
the parsed bounds into that refusal and replayed this step reports the material's own window as
notBefore 1789572918 / notAfter 1792164918 — a 30-day window that closed roughly ten weeks
before the instant the replay served the call at. The refusal is therefore a verdict on WHEN the
call was served, not on the bodies it carried: the same fixed bodies AWS answered 200 to are
refused on any day after that window closes.

WHY THE REFUSAL IS NOT ITSELF THE DEFECT. The window gate is behaviour this repo records as
verified against real ACM (us-west-2), not merely a reading of the operation's documentation:
`issues/things-that-now-work/20261029T190818Z-acm-certificate-control-plane-importcertificate-and-updatecertificateoptions-refuse.md`
("an already-expired certificate is refused 400 ValidationException 'The certificate is expired.
You can Import a certificate only during its validity period.'"),
`20261202T023958Z-acm-importcertificate-admits-certificate-material-aws-refuses-2.md` and
`20261209T024131Z-acm-importcertificate-performs-no-certificate-material-validation-an.md`
(the same refusal, plus "nothing is stored: the domain appears in no ListCertificates page …
nor under CertificateStatuses=[EXPIRED]"), and
`20261027T001842Z-acm-importcertificate-validation-diverges-in-two-places-a.md` for the chain
member ("What ACM does validate about the chain is its ENCODING and its VALIDITY WINDOW"). Those
checks mint their material relative to the clock, so they pin the refusal on every run; this
fixture's material is fixed and has aged out of its own window. Removing the gate to satisfy
this fixture regresses all four of those closed causes, which is what the merge gate's code
review blocked when it was attempted (two BLOCKER findings, category fitted-to-the-example).

WHY NO READING OF THE REQUEST CAN SEPARATE THE TWO. The only instant a handler could prefer to
the host clock is one the request states, and the replay states the current one: a diagnostic
that echoed this step's incoming headers answers
`x-amz-date=20261224T104638Z … Credential=EMULATORC9A3AA979210/20261224/us-west-2/acm/aws4_request`,
i.e. the harness re-signs the recorded body with the serving instant (it must, or the signature
would fall outside the emulator's clock-skew window). Nothing in the request says when the
recording was made. Every other input is the material itself, which is identical in kind to the
material the behavioural checks mint — so no rule over the request admits one and refuses the
other without keying on the recorded bytes.

## Evidence
Fixture acm-certificate-error-paths, step setup#1, operation ImportCertificate, verdict
mismatch: expected status 200, actual status 400, detail "status: expected 200, got 400";
actual body `ValidationException` "The certificate is expired. You can Import a certificate only
during its validity period."; one downstream step of the same fixture reported blocked.
The refusal is raised in
`services/service-com-amazonaws-acm-certificatemanager/src/ops/import_certificate.rs`
(`imported_certificate()`: `if now > not_after { return Err(expired()); }`), against
`let now = ::std::time::SystemTime::now()`.

## What would resolve it
One of these, none of which is a change to the handler:

1. **Refresh the fixture.** Re-record `acm-certificate-error-paths#setup#1` with material whose
   window brackets the replay instant, or have the corpus mint this step's PEM relative to the
   clock as the behavioural checks do. The recorded 200 is then reproduced by the emulator as it
   stands.
2. **Anchor the replay's serving instant.** Give the replay harness a way to state the instant
   the recording was made (a clock offset the emulator reads at boot, or a signed-date the
   harness replays rather than regenerates) and have the service read THAT instant where it now
   reads the host clock. The window gate then judges the call as AWS judged it, and both the
   wire fixture and the behavioural checks pass.

## Steps to Reproduce
1. Boot the emulator and replay fixture `acm-certificate-error-paths`, step `setup#1`:
   `acm.import_certificate(Certificate=<the fixture's PEM body>, PrivateKey=<the fixture's
   unencrypted PEM key>)`.
2. Observe HTTP 400 `ValidationException` "The certificate is expired. …" where the recording
   has HTTP 200 and a `CertificateArn`.
3. Confirm the cause: the material's own `notAfter` (1792164918) is before the serving instant,
   and `ImportCertificate` holds the import to that window.
