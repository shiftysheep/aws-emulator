Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm-pca.blank-subordinate-pathlen0-passthrough-template-signs-ca-certificate acm-pca.code-signing-template-sets-critical-code-signing-usage acm-pca.subordinate-template-basic-constraints-override-passthrough-custom-extension acm-pca.root-ca-template-certificate-carries-critical-ca-constraints acm-pca.ocsp-configuration-given-at-creation-is-described-and-names-the-issued-responder
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca.blank-subordinate-pathlen0-passthrough-template-signs-ca-certificate|run#23|ExtensionNotFound|bc = sub.extensions.get_extension_for_oid(ExtensionOID.BASIC_CONSTRAINTS)
Issue-Key: acm-pca.code-signing-template-sets-critical-code-signing-usage|run#14|AssertionError|assert eku_critical is True, "the code-signing certificate's extended key usage is not critical"
Issue-Key: acm-pca.subordinate-template-basic-constraints-override-passthrough-custom-extension|run#27|AssertionError|assert (bc.critical, bc.value.ca, bc.value.path_length) == (True, True, 0), (
Issue-Key: acm-pca.root-ca-template-certificate-carries-critical-ca-constraints|run#35|AssertionError|assert ski.digest == want_ski, (
Issue-Key: acm-pca.ocsp-configuration-given-at-creation-is-described-and-names-the-issued-responder|run#14|AssertionError|assert _responders(ca_cert) == [], (
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: 5aa5ea49edfc9e48d094ce8b1508d4cea5f51325

# acm-pca issues certificates whose extensions diverge from the requested template (5 causes)

> _Note: this issue was identified against the code base at commit `5aa5ea49edfc9e48d094ce8b1508d4cea5f51325`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
IssueCertificate

## Description
Five net-new root causes in how the acm-pca emulator builds the X.509 certificate it signs. All five are about the extension set written into the signed certificate, not about the API envelope. Each cause is independent and must be closed separately.

Cause 1 of 5: BlankSubordinateCACertificate_PathLen0_APIPassthrough/V1 emits no basicConstraints at all.
AWS: IssueCertificate with TemplateArn arn:aws:acm-pca:::template/BlankSubordinateCACertificate_PathLen0_APIPassthrough/V1 signs a CA certificate carrying a critical basicConstraints of CA=TRUE, pathLenConstraint=0 (the template definition fixes those three values; subject and keyUsage come from ApiPassthrough). Smithy: IssueCertificate.TemplateArn (Arn, pattern ^arn:[\w+=/,.@-]+:acm-pca:...), ApiPassthrough — the template semantics themselves are documented behavior, not modelled, so: documented/recorded behavior only.
Emulator: the signed subordinate certificate carries NO basicConstraints extension; parsing it raises cryptography.x509.extensions.ExtensionNotFound: No <ObjectIdentifier(oid=2.5.29.19, name=basicConstraints)> extension was found.
Why: a client cannot use the certificate as a CA — path validation per RFC 5280 rejects an issuer without CA=TRUE, so an intermediate minted through this template cannot sign anything, and the pathlen-0 restriction the template exists to impose is not expressed at all.
Fix: the template-to-extension expansion used by the IssueCertificate handler — the blank-subordinate templates must contribute the fixed critical basicConstraints even when every other extension comes from ApiPassthrough.
Traces: acm-pca.blank-subordinate-pathlen0-passthrough-template-signs-ca-certificate.

Cause 2 of 5: the code-signing template does not mark extendedKeyUsage critical.
AWS: a certificate issued under the CodeSigningCertificate template carries extendedKeyUsage marked CRITICAL with the single OID 1.3.6.1.5.5.7.3.3 (id-kp-codeSigning), and a critical keyUsage of digitalSignature only. Documented template definition; recorded behavior only as far as the model goes.
Emulator: the extendedKeyUsage extension is present but its critical flag is false — the check fails at `assert eku_critical is True` with 'the code-signing certificate's extended key usage is not critical'.
Why: a relying party that enforces critical EKU (code-signing verifiers) treats a non-critical EKU as advisory, so a certificate the service promised is constrained to code signing is accepted for other uses.
Fix: the template-to-extension expansion in the IssueCertificate handler — the criticality bit per template extension, not just the OID list.
Traces: acm-pca.code-signing-template-sets-critical-code-signing-usage.

Cause 3 of 5: an ApiPassthrough CustomExtension overrides a template-defined basicConstraints.
AWS: where a template defines an extension, the template's value wins over an ApiPassthrough CustomExtension carrying the same OID; a subordinate CA template that defines critical basicConstraints CA=TRUE pathlen=0 therefore signs with pathlen 0 even when the passthrough supplies a basicConstraints DER with a different pathLenConstraint. Documented precedence (template definitions outrank API passthrough); recorded behavior only in the model.
Emulator: the signed certificate reads basicConstraints (critical, CA, pathlen) = (True, True, 3) — the passthrough's pathlen 3 was written instead of the template's 0.
Why: a caller can widen a CA's path length past the constraint the chosen template is supposed to pin, so issued intermediates chain deeper than the account's policy allows.
Fix: the extension-merge step of the IssueCertificate handler — template extensions must be applied last/with precedence over ApiPassthrough.Extensions.CustomExtensions on OID collision.
Traces: acm-pca.subordinate-template-basic-constraints-override-passthrough-custom-extension.

Cause 4 of 5: subjectKeyIdentifier is not derived from the CSR's public key.
AWS: the subjectKeyIdentifier of an issued certificate is the RFC 5280 method-1 digest of the subject public key taken from the CSR (the 160-bit SHA-1 of the subjectPublicKey BIT STRING value), so it equals x509.SubjectKeyIdentifier.from_public_key(csr.public_key()).digest. Recorded behavior only.
Emulator: for the root-CA-template certificate the signed SKI does not match the digest of the CSR key — 'subjectKeyIdentifier <40 hex> is not derived from the CSR key (<40 hex>)'; the two digests are both 20 bytes but unrelated, so some other input (Hypothesis: the full SubjectPublicKeyInfo DER, or an unrelated key) is being hashed.
Why: authorityKeyIdentifier of every child certificate is matched against the issuer's SKI during chain building; an SKI that is not the key's digest breaks AKI/SKI chaining and key-rollover handling for any client that uses it.
Fix: the certificate builder in the IssueCertificate handler — compute SKI from the CSR's subjectPublicKey bit string.
Traces: acm-pca.root-ca-template-certificate-carries-critical-ca-constraints.

Cause 5 of 5: a CA's own self-signed certificate carries the account's OCSP responder.
AWS: the certificate issued under arn:aws:acm-pca:::template/RootCACertificate/V1 for the authority's own CSR carries no authorityInformationAccess/OCSP responder — the configured RevocationConfiguration.OcspConfiguration.OcspCustomCname is stamped into certificates the CA ISSUES, not into the CA certificate itself. Smithy: CreateCertificateAuthority.RevocationConfiguration -> OcspConfiguration{Enabled, OcspCustomCname}; template semantics recorded behavior only.
Emulator: the self-signed CA certificate names an OCSP responder — 'the self-signed CA certificate names OCSP responders [http://<ocsp-cname>]' — i.e. the AIA/OCSP stamp is applied unconditionally to every certificate the service signs, including CA-template certificates.
Why: a client that fetches revocation status follows the AIA of the root/CA certificate to a responder that cannot answer for a self-signed certificate, and the root-template promise of a fixed extension set is broken.
Fix: the OCSP/AIA stamping step of the IssueCertificate handler — gate it on the certificate template (end-entity/subordinate templates only).
Traces: acm-pca.ocsp-configuration-given-at-creation-is-described-and-names-the-issued-responder.

## Evidence
Cause 1 — expected: critical basicConstraints CA=TRUE pathlen=0 on the subordinate CA certificate. Actual: cryptography.x509.extensions.ExtensionNotFound: No <ObjectIdentifier(oid=2.5.29.19, name=basicConstraints)> extension was found.
Cause 2 — expected: extendedKeyUsage critical=True with only 1.3.6.1.5.5.7.3.3. Actual: AssertionError: the code-signing certificate's extended key usage is not critical.
Cause 3 — expected (critical, CA, pathlen) == (True, True, 0) from the template. Actual: AssertionError: basicConstraints (critical, CA, pathlen) is (True, True, 3); the template's (True, True, 0) must win over the passthrough's pathlen 3.
Cause 4 — expected SKI == SubjectKeyIdentifier.from_public_key(csr.public_key()).digest. Actual: AssertionError: subjectKeyIdentifier 15d056f161ae0aa4f7a0ed5a3f911cc2a84bd8bd is not derived from the CSR key (314cecac64a3cb7c617597136ff3ab3ac8538a2a) — the hex pair is this run's keys, the requirement is the derivation rule, not these values.
Cause 5 — expected no OCSP responder in the self-signed CA certificate. Actual: AssertionError: the self-signed CA certificate names OCSP responders ['http://ocsp-88bc7cd7be34.example.com'] (the host is this run's generated CNAME; the requirement is that there be none).

## Steps to Reproduce
For each cause, create a private CA with CreateCertificateAuthority, drive it to ACTIVE through GetCertificateAuthorityCsr -> IssueCertificate(TemplateArn=.../RootCACertificate/V1) -> ImportCertificateAuthorityCertificate, then:
1. IssueCertificate under arn:aws:acm-pca:::template/BlankSubordinateCACertificate_PathLen0_APIPassthrough/V1 with an ApiPassthrough subject and keyUsage; GetCertificate and parse: there is no basicConstraints extension.
2. IssueCertificate under the CodeSigningCertificate template; parse the result: extendedKeyUsage.critical is False.
3. IssueCertificate under a subordinate CA template while passing a basicConstraints CustomExtension with pathLenConstraint 3; the signed certificate reports pathlen 3.
4. Compare the SKI of the root-template certificate with the SHA-1 digest of the CSR's subjectPublicKey.
5. Create the CA with RevocationConfiguration.OcspConfiguration{Enabled:true, OcspCustomCname:<host>} and inspect the CA's own self-signed certificate: it carries an AIA OCSP responder at that host.
Replay: acm-pca.blank-subordinate-pathlen0-passthrough-template-signs-ca-certificate, acm-pca.code-signing-template-sets-critical-code-signing-usage, acm-pca.subordinate-template-basic-constraints-override-passthrough-custom-extension, acm-pca.root-ca-template-certificate-carries-critical-ca-constraints, acm-pca.ocsp-configuration-given-at-creation-is-described-and-names-the-issued-responder.
