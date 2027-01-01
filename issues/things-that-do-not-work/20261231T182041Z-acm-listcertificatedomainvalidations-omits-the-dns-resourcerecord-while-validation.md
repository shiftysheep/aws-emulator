Issue-Source: trace-sweep-divergence
Issue-Trace: acm-certificate-export-renew-eligibility-edge-cases
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-certificate-export-renew-eligibility-edge-cases
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|ListCertificateDomainValidations|2xx->2xx|$.DomainValidationSummaryList[*]
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 7fe4f7b99f555d0c2fe0f12caef587bb8dff057a

# ACM ListCertificateDomainValidations omits the DNS ResourceRecord while validation is PENDING_VALIDATION

> _Note: this issue was identified against the code base at commit `7fe4f7b99f555d0c2fe0f12caef587bb8dff057a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCertificateDomainValidations

## Description
One cause.

Cause 1 of 1: `ListCertificateDomainValidations` reports an EMPTY `DnsValidationChallenge` for a DNS-validated name whose validation is still `PENDING_VALIDATION`, so the CNAME the caller must publish is absent from the very operation that exists to hand it out. Fixture `acm-certificate-export-renew-eligibility-edge-cases`, step `task#3`.

AWS: Smithy `com.amazonaws.acm#ListCertificateDomainValidations` -> `DomainValidationSummaryList[*]` of `DomainValidationSummary{DomainName, ActiveValidationConfiguration, RequestedValidationConfiguration}`, each a `ValidationConfiguration{ValidationMethod, ValidationChallenge, ValidationStatus}`; `ValidationChallenge` is a union whose `DnsValidationChallenge` member carries `ResourceRecord`, and `com.amazonaws.acm#ResourceRecord` declares `Name`, `Type` (enum, sole value `CNAME`) and `Value` all **required**. The operation's own documentation states the results are used "to retrieve the CNAME records required for DNS validation". The model does not state at which point in a validation's life the arm is populated, so for the timing this is recorded behavior: the recording shows that for a certificate requested with `ValidationMethod=DNS` and still at `ValidationStatus=PENDING_VALIDATION`, AWS answers HTTP 200 with `RequestedValidationConfiguration.ValidationChallenge.DnsValidationChallenge.ResourceRecord` fully populated — `Name` the validation label under the covered domain (`_<32 hex>.<domain>.` for the name this summary is about), `Type` `CNAME`, and `Value` the ACM validation target (shape asserted only, the per-run token is not a requirement). The populated record is what makes the name provable: the record is published BEFORE validation succeeds, so a record that appears only after validation is in effect is a record that arrives after it was needed.

Emulator: HTTP 200 (the status matches) with the summary's `RequestedValidationConfiguration` present and correct in `DomainName`, `ValidationMethod` (`DNS`) and `ValidationStatus` (`PENDING_VALIDATION`), but `ValidationChallenge.DnsValidationChallenge` serialized as an empty structure — `ResourceRecord` absent entirely, so all three of its required members are missing. The step diverges on `$.DomainValidationSummaryList[0]` as both `missing` and `extra` for that one subtree.

Why: a client that follows ACM's documented workflow — list the domain validations of a pending certificate, read the CNAME, publish it in its DNS zone, then wait for `SUCCESS` — gets a challenge object with no record in it and no way to proceed. The record only appears once the configuration is already in effect, which is after the point at which publishing it could have mattered, so DNS validation driven through this operation can never be completed. Any caller reading `ResourceRecord.Name`/`.Type`/`.Value` as the model declares them (required) also faces absent members where its SDK models them as present.

Fix: the operation's response projection — `validation_challenge` in the `ListCertificateDomainValidations` handler gates the stored record behind the configuration being in effect (`record.resource_record.clone().filter(|_| in_effect)`), and its module documentation argues the requested configuration's DNS arm is deliberately empty until then. That reading is contradicted by the recording: the requested configuration must report the minted record from the instant the validation exists, the same record the certificate detail's `DomainValidationOptions[*].ResourceRecord` already publishes, so the record is read off the one stored validation for both the requested and the active configuration. The in-crate unit tests that assert the opposite rule encode the same wrong reading and must move with it. This is NOT the open issue `20261208T000000Z-acm-the-dns-validation-cname-target-names-no-host-this.md`: that one is about the VALUE of an emitted CNAME target naming no host this environment answers for, and this step does not assert that value (`<shaped-not-asserted>`) — here the record is not emitted at all.

Traces: `acm-certificate-export-renew-eligibility-edge-cases#task#3`.

## Evidence
Replay of fixture `acm-certificate-export-renew-eligibility-edge-cases`, step `task#3`, operation `ListCertificateDomainValidations`, verdict `mismatch`, expected HTTP 200 / actual HTTP 200, diverging at `$.DomainValidationSummaryList[0]`:

  expected: {'DomainName': '<covered domain>', 'RequestedValidationConfiguration': {'ValidationChallenge': {'DnsValidationChallenge': {'ResourceRecord': {'Name': '_<32 hex>.<covered domain>.', 'Type': 'CNAME', 'Value': '<shaped-not-asserted>'}}}, 'ValidationMethod': 'DNS', 'ValidationStatus': 'PENDING_VALIDATION'}}
  actual:   {'DomainName': '<covered domain>', 'RequestedValidationConfiguration': {'ValidationMethod': 'DNS', 'ValidationChallenge': {'DnsValidationChallenge': {}}, 'ValidationStatus': 'PENDING_VALIDATION'}}

The divergence is reported twice over the same key (`missing` and `extra` for `$.DomainValidationSummaryList[0]`) because the subtree differs rather than the list length. The recorded domain name and the 32-hex validation token are per-run values and are NOT the requirement; the requirement is that `ResourceRecord` is PRESENT with its three required members — `Name` the validation label under the name this summary covers, `Type` `CNAME`, `Value` the ACM validation target — on the `RequestedValidationConfiguration` of a `PENDING_VALIDATION` DNS name. `ValidationMethod`, `ValidationStatus`, `DomainName` and the HTTP status all match; only the challenge's record is missing.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture `acm-certificate-export-renew-eligibility-edge-cases`, step `task#3`.
3. Equivalently: `acm.request_certificate(DomainName=<a delegated name>, ValidationMethod='DNS')`, then immediately `acm.list_certificate_domain_validations(CertificateArn=<arn>)` while the certificate is still `PENDING_VALIDATION`, and read `$.DomainValidationSummaryList[0].RequestedValidationConfiguration.ValidationChallenge.DnsValidationChallenge.ResourceRecord`. Observe an empty `DnsValidationChallenge` where AWS returns `{Name, Type: CNAME, Value}`.
4. Cross-check `acm.describe_certificate(CertificateArn=<arn>)`: `$.Certificate.DomainValidationOptions[0].ResourceRecord` IS populated for the same name at the same instant, so the two surfaces disagree about a record read from one stored validation.
5. Re-replay `acm-certificate-export-renew-eligibility-edge-cases#task#3` to confirm a fix.
