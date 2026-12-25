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
Issue-Commit: 8a9fbfeb628b8b23323d3d9db437fa1b6afe4aad

# ACM ListCertificateDomainValidations omits the DNS challenge ResourceRecord

> _Note: this issue was identified against the code base at commit `8a9fbfeb628b8b23323d3d9db437fa1b6afe4aad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCertificateDomainValidations

## Description
ListCertificateDomainValidations answers HTTP 200 but serves each per-domain validation summary with an EMPTY DnsValidationChallenge, so the CNAME a client must publish to complete DNS validation is never on the wire.

Cause 1 of 1: DnsValidationChallenge serialized with no ResourceRecord (fixture acm-certificate-export-renew-eligibility-edge-cases, step task#3).

AWS: For a DNS-validated certificate, ListCertificateDomainValidations returns DomainValidationSummaryList entries whose ValidationConfiguration carries a ValidationChallenge. Smithy (com.amazonaws.acm): DomainValidationSummary.RequestedValidationConfiguration/ActiveValidationConfiguration -> ValidationConfiguration; ValidationChallenge is a union of EmailValidationChallenge | DnsValidationChallenge; DnsValidationChallenge.ResourceRecord -> ResourceRecord, documented as "The CNAME record that ACM creates for DNS validation"; ResourceRecord has Name, Type and Value ALL @required, with Type the RecordType enum whose only current value is CNAME. So whenever the challenge union selects DnsValidationChallenge, that member must be present and fully populated: Name is the ACM-generated validation label for the request's domain (a leading-underscore token followed by the certificate's domain name, trailing dot), Type is CNAME, and Value is the ACM validation target for that certificate. These are template parts derived from the request and the emulator's certificate state, not fixed text; only Type's literal 'CNAME' is fixed.

Emulator: for the same ISSUED/PENDING_VALIDATION certificate the emulator returns DomainValidationSummaryList[0].RequestedValidationConfiguration.ValidationChallenge = {"DnsValidationChallenge": {}} -- the union arm is selected but its required ResourceRecord structure is absent entirely, while ValidationMethod (DNS), ValidationStatus (PENDING_VALIDATION) and DomainName are correct. Replay reported the summary element as both 'missing' and 'extra' because the expected element carries ResourceRecord {Name, Type: CNAME, Value} and the served one carries none of it.

Why: a client that drives DNS validation from this operation (rather than from DescribeCertificate) has nothing to publish: it reads an empty challenge, cannot create the CNAME, and the certificate can never be validated. A typed SDK deserializing ResourceRecord's three @required members from an absent structure either throws or yields an all-empty record, so the failure surfaces as a client-side error rather than as a service response.

Fix: the ListCertificateDomainValidations handler/serializer in the acm service crate -- populate DnsValidationChallenge.ResourceRecord from the same per-domain validation state that DescribeCertificate already projects into Certificate.DomainValidationOptions[].ResourceRecord, instead of emitting the union arm as an empty object. Note this is distinct from the already-open issue 20261208T000000Z-acm-the-dns-validation-cname-target-names-no-host-this.md, which is about the CONTENT of the DescribeCertificate validation target's Value; here the record is not emitted at all on a different operation.

Traces: acm-certificate-export-renew-eligibility-edge-cases#task#3 (ListCertificateDomainValidations, expected 200 / got 200 with $.DomainValidationSummaryList[0] diverging).

## Evidence
Replay divergence (trace set simparity-wire-aws-v1), service=acm, operation=ListCertificateDomainValidations, verdict=mismatch, expected_status=200, actual_status=200.

detail: $.DomainValidationSummaryList[0]: missing (expected {'DomainName': '<cert domain>', 'RequestedValidationConfiguration': {'ValidationChallenge': {'DnsValidationChallenge': {'ResourceRecord': {'Name': '_<acm-generated-label>.<cert domain>.', 'Type': 'CNAME', 'Value': '<shaped-not-asserted>'}}}, 'ValidationMethod': 'DNS', 'ValidationStatus': 'PENDING_VALIDATION'}}, got {'DomainName': '<cert domain>', 'RequestedValidationConfiguration': {'ValidationMethod': 'DNS', 'ValidationChallenge': {'DnsValidationChallenge': {}}, 'ValidationStatus': 'PENDING_VALIDATION'}})

Expected: ValidationChallenge.DnsValidationChallenge.ResourceRecord present with all three @required members (Name = ACM validation label for the certificate's domain, Type = CNAME, Value = the ACM validation target).
Actual: ValidationChallenge.DnsValidationChallenge = {} (no ResourceRecord).

Smithy citations: ListCertificateDomainValidations output DomainValidationSummaryList; DomainValidationSummary.RequestedValidationConfiguration -> ValidationConfiguration; ValidationChallenge (union: EmailValidationChallenge | DnsValidationChallenge); DnsValidationChallenge.ResourceRecord -> ResourceRecord; ResourceRecord.Name/@required, .Type/@required (enum RecordType = CNAME), .Value/@required.

## Steps to Reproduce
1. Clone the repo and boot the emulator from it.
2. Replay fixture acm-certificate-export-renew-eligibility-edge-cases, step task#3 (the fixture requests a DNS-validated certificate for a probe domain, then calls ListCertificateDomainValidations with that certificate's ARN).
3. Inspect the 200 response body: $.DomainValidationSummaryList[0].RequestedValidationConfiguration.ValidationChallenge.DnsValidationChallenge is an empty object.
4. Expected: that member contains ResourceRecord with Name (the ACM-generated validation label for the certificate's domain, trailing dot), Type 'CNAME' and Value (the ACM validation target), matching what DescribeCertificate reports in Certificate.DomainValidationOptions[0].ResourceRecord for the same certificate.
