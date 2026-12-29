Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 09ca33021a1596f7b5622d68a55bfeba2c3cc21e

# SCEP enrolment seals its CertRep to the FIRST enclosed certificate by position, although the same message's signer certificate is resolved by issuer and serial

_Filed: 2026-12-26T09:31:20Z_
_Operation: CreateChallenge | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `09ca33021a1596f7b5622d68a55bfeba2c3cc21e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The SCEP enrolment a challenge password authenticates reads the device's own certificate — the public key the answer is key-transported to — as `message.certificates.first()`, i.e. by POSITION inside the request's CMS certificate SET. The same `pkiMessage` has its SIGNER certificate resolved properly, by issuer and serial number, through `pki_message::signer_certificate`, and the enrolment's own comment three lines later states the governing principle in as many words: a `SignedData` carries its certificates as a SET, so a party finds its own by its subject rather than by its position.

So one half of the same message is read position-independently and the other by position, although the crate already owns the helper that answers "which enclosed certificate is this device's". For a `PKCSReq` that encloses more than one certificate (a device sending its own plus an old or an issuing certificate) with a `SignerIdentifier::IssuerAndSerialNumber` signer, the consequences are:

* the signature verifies — `signer_certificate` finds the signer's certificate wherever it sits in the SET;
* the challenge password authenticates, and Private CA issues and records the certificate;
* but the 200 `CertRep` is sealed under the public key of whichever certificate the DER SET ordering happened to put first, and its `RecipientIdentifier` names that certificate, so the device holding only its own private key cannot open the envelope and never receives the certificate the CA already issued for it.

The enrolment therefore reports SUCCESS for a result the device cannot read, which is the one interaction a challenge password exists for. (The `SubjectKeyIdentifier` signer case cannot reach this line: `signer_certificate` answers `None` for a multi-certificate message, so the signature is refused first.) The crate has everything needed to fix it — resolve the recipient through the same `signer_certificate` reading — and no existing test changes, because every test request encloses exactly one certificate, where `first()` and the signer certificate are the same value.

## Evidence

The device's certificate picked by POSITION — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/enrolment.rs:229-232:
```
    // The device's own certificate, which the answer is encrypted back to.
    let Some(recipient) = message.certificates.first().cloned() else {
        return Ok(Outcome::Rejected(FailInfo::UnpermittedTransaction));
    };
```

The principle the same function states a few lines below — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/enrolment.rs:273-276:
```
    // The certificate the CA signed, with the chain it chains up through, as that service
    // answered them: a device is handed what the CA issued and nothing assembled here. A
    // `SignedData` carries its certificates as a SET, so a device finds its own by its
    // subject rather than by its position.
```

The helper the crate already has for exactly this question, used by the signature check — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/pki_message.rs:274-293:
```
/// The certificate a `SignerInfo` names: the enclosed certificate whose issuer and serial
/// number the signer states, or — for a signer that names a key identifier instead — the one
/// certificate the message enclosed, when it enclosed exactly one.
fn signer_certificate<'a>(
    signer: &SignerInfo,
    certificates: &'a [Certificate],
) -> Option<&'a Certificate> {
    match &signer.sid {
        SignerIdentifier::IssuerAndSerialNumber(named) => {
            certificates.iter().find(|certificate| {
                certificate.tbs_certificate.issuer == named.issuer
                    && certificate.tbs_certificate.serial_number == named.serial_number
            })
        }
```
and its caller, pki_message.rs:257-258: `let certificate = signer_certificate(signer, certificates).ok_or(FailInfo::FailedMessageCheck)?;`

That the list is simply the SET's own order — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/pki_message.rs:334-336:
```
/// The X.509 certificates a `SignedData` carries, in the order it carries them. A
/// `CertificateChoices` naming anything but a certificate is not one.
pub(super) fn enclosed_certificates(signed: &SignedData) -> Vec<Certificate> {
```
while the field's own doc assumes there is exactly one — pki_message.rs:201-203:
```
    /// The certificates the device enclosed — for a `PKCSReq` its own self-signed one, which
    /// is the public key the answer is encrypted back to.
    pub(super) certificates: Vec<Certificate>,
```

What that choice decides — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/pki_message.rs:509-516 and :529:
```
/// A `pkcsPKIEnvelope` carrying `content`, addressed to `recipient` — the device's own
/// certificate, whose public key the content-encryption key is transported to.
pub(super) fn sealed_envelope(recipient: &Certificate, content: &[u8]) -> Option<Vec<u8>> {
...
                rid: RecipientIdentifier::IssuerAndSerialNumber(issuer_and_serial(recipient)),
```
reached through cert_rep.rs:63-67 (`Outcome::Issued(issuance) => Some(pki_message::sealed_envelope(&issuance.recipient, ...))`) and cert_rep.rs:46-47 (`/// The device's certificate, whose public key the answer is encrypted to.`).

Test coverage: every enrolment case in tests/all/connector_scep_enrolment.rs encloses exactly ONE certificate — tests/all/connector_scep_enrolment.rs:504-509:
```
        certificates: Some(CertificateSet(
            SetOfVec::try_from(vec![CertificateChoices::Certificate(
                device.certificate.clone(),
            )])
            .expect("the device's certificate"),
        )),
```
with the signer named by issuer and serial at :514-516. So no test pins the position-based pick, and resolving the recipient through `signer_certificate` leaves every current assertion unchanged.

## Steps to Reproduce

1. Create a connector and wait for it to report ACTIVE, then call CreateChallenge to mint a challenge password for it.
2. Build a SCEP `PKCSReq` pkiMessage for that connector's published Endpoint exactly as tests/all/connector_scep_enrolment.rs does, but put TWO certificates in the `SignedData` certificates SET: the device's own self-signed certificate and one other certificate (e.g. an old device certificate), with `SignerIdentifier::IssuerAndSerialNumber` naming the device's own.
3. Arrange (or simply observe) that DER SET ordering puts the other certificate first — the SET is sorted by encoding, not by role.
4. POST the message to `<Endpoint>?operation=PKIOperation`.
5. Observe the answer: HTTP 200 with a `CertRep` of pkiStatus SUCCESS — the signature verified via src/service/scep/pki_message.rs:257-258 and the password authenticated — but the enclosed `pkcsPKIEnvelope` names the OTHER certificate as its `RecipientIdentifier` (src/service/scep/pki_message.rs:529) and transported the content-encryption key to that certificate's public key, so the device cannot decrypt the certificate Private CA already issued for it.
6. Read src/service/scep/enrolment.rs:230 beside src/service/scep/enrolment.rs:273-276 and src/service/scep/pki_message.rs:277-293: the recipient is chosen by position while the signer is chosen by issuer and serial, in the same message.
