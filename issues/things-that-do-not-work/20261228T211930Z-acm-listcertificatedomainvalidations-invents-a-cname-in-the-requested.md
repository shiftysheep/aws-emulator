Issue-Source: trace-sweep-divergence
Issue-Trace: acm-certificate-domain-validations-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-certificate-domain-validations-lifecycle acm-certificate-request-and-domain-validations acm-request-dns-certificate-lifecycle
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|ListCertificateDomainValidations|2xx->2xx|$.DomainValidationSummaryList[*]
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: acba0f87d43958acfccd5b9322721f3605c3ce59

# acm ListCertificateDomainValidations invents a CNAME in the requested validation challenge

> _Note: this issue was identified against the code base at commit `acba0f87d43958acfccd5b9322721f3605c3ce59`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCertificateDomainValidations

## Description
ListCertificateDomainValidations reports a DNS challenge record for a domain whose requested validation configuration is still PENDING_VALIDATION, where ACM reports that challenge arm EMPTY.

Cause 1 of 1: RequestedValidationConfiguration.ValidationChallenge.DnsValidationChallenge carries a ResourceRecord that ACM does not populate.

AWS: Smithy com.amazonaws.acm#ListCertificateDomainValidations -> DomainValidationSummaryList of com.amazonaws.acm#DomainValidationSummary{DomainName (required), ActiveValidationConfiguration, RequestedValidationConfiguration}; RequestedValidationConfiguration targets com.amazonaws.acm#ValidationConfiguration, whose ValidationChallenge is the union com.amazonaws.acm#ValidationChallenge{EmailValidationChallenge | DnsValidationChallenge}, and com.amazonaws.acm#DnsValidationChallenge has one OPTIONAL member, ResourceRecord. The model therefore permits the arm to be present with no record, and does not state that the requested configuration carries one. Recorded behavior: for a DNS-method certificate whose per-domain validation stands at ValidationStatus PENDING_VALIDATION, ACM answers HTTP 200 with the summary {DomainName: <the requested name>, RequestedValidationConfiguration: {ValidationMethod: "DNS", ValidationStatus: "PENDING_VALIDATION", ValidationChallenge: {DnsValidationChallenge: {}}}} — the DNS arm is present and EMPTY, no ActiveValidationConfiguration is reported, and the CNAME to publish is served on the certificate's own detail (DescribeCertificate -> CertificateDetail.DomainValidationOptions[*].ResourceRecord) rather than here. (The recorded domain name is a per-run probe name and is not part of the requirement; the empty DNS arm is.)

Emulator: HTTP 200 (the status matches) with the same summary plus a fully populated record inside the requested arm: ValidationChallenge.DnsValidationChallenge.ResourceRecord {Name: "_<32 hex>.<the requested name>.", Type: "CNAME", Value: "_<32 hex>.<10-char label>.acm-validations.aws."}. The generated hex token and label are per-run values; the defect is that the member is emitted at all. The replay reports the whole element as diverging: "$.DomainValidationSummaryList[0]: missing" with the expected and actual summaries differing only by that ResourceRecord.

Why: a client watching an email-to-DNS migration through this operation sees a CNAME challenge on the configuration that has only been REQUESTED, not the one in effect, so it publishes (or reconciles against) a record ACM has not yet told it to publish, and it cannot use the presence of the record to tell a requested configuration from an active one. Any client diffing this response against ACM's sees an unmodelled extra member and may key migration progress off it.

Fix: the ListCertificateDomainValidations handler's summary projection in services/service-com-amazonaws-acm-certificatemanager/src/ops/list_certificate_domain_validations.rs — validation_challenge() fills DnsValidationChallenge.resource_record from the stored validation record for BOTH configurations (see the file's own module doc, which argues the requested arm must carry the CNAME), and domain_validation_summary() always emits requested_validation_configuration with that same challenge. The requested configuration's DNS arm must be reported with no ResourceRecord while the requested validation has not come into effect; the CNAME stays on DescribeCertificate. The in-crate unit tests that assert the requested arm carries a record must be updated with it.

Traces: acm-certificate-domain-validations-lifecycle#task#2 (representative), plus the cluster members acm-certificate-request-and-domain-validations#task#2 and acm-request-dns-certificate-lifecycle#task#2. Related but NOT the same defect: open issue 20261208T000000Z-acm-the-dns-validation-cname-target-names-no-host-this.md, which owns the DescribeCertificate ResourceRecord.Value host-ownership divergence; that issue is about the VALUE of a record ACM does publish, while this one is about a record ACM does not publish here at all, so no value of it would make this step pass.

## Evidence
Replay of simparity-wire-aws-v1, cluster service=acm|ListCertificateDomainValidations|status=200->200|keys=$.DomainValidationSummaryList[0] (3 steps affected):

    ListCertificateDomainValidations (acm-certificate-domain-validations-lifecycle#task#2)
    expected HTTP 200; actual HTTP 200
    $.DomainValidationSummaryList[0]: missing
      expected: {'DomainName': '<requested name>', 'RequestedValidationConfiguration': {'ValidationChallenge': {'DnsValidationChallenge': {}}, 'ValidationMethod': 'DNS', 'ValidationStatus': 'PENDING_VALIDATION'}}
      actual:   {'DomainName': '<requested name>', 'RequestedValidationConfiguration': {'ValidationMethod': 'DNS', 'ValidationChallenge': {'DnsValidationChallenge': {'ResourceRecord': {'Name': '_<32 hex>.<requested name>.', 'Type': 'CNAME', 'Value': '_<32 hex>.<label>.acm-validations.aws.'}}}, 'ValidationStatus': 'PENDING_VALIDATION'}}

The two structures agree on DomainName, ValidationMethod and ValidationStatus and on the presence of the DnsValidationChallenge arm; they differ only in that the emulator populates ResourceRecord inside it. Member order inside the object is not significant. The 32-hex token, the short zone label and the probe domain name are per-run values and are not the requirement.

Same cluster: acm-certificate-request-and-domain-validations#task#2, acm-request-dns-certificate-lifecycle#task#2.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture acm-certificate-domain-validations-lifecycle, step task#2 (cluster also covers acm-certificate-request-and-domain-validations#task#2 and acm-request-dns-certificate-lifecycle#task#2).
3. Equivalently: acm.request_certificate(DomainName=<a name>, ValidationMethod='DNS'), then acm.list_certificate_domain_validations(CertificateArn=<arn>) while the domain's validation is still PENDING_VALIDATION, and read $.DomainValidationSummaryList[0].RequestedValidationConfiguration.ValidationChallenge.DnsValidationChallenge: the emulator returns a ResourceRecord there, ACM returns the arm empty.
4. Re-replay the three steps above to confirm a fix.
