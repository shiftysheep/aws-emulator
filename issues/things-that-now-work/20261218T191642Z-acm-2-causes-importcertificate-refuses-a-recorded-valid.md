Issue-Source: trace-sweep-divergence
Issue-Trace: acm-certificate-error-paths
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-certificate-error-paths acm-certificate-domain-validations-lifecycle acm-certificate-request-and-domain-validations acm-request-dns-certificate-lifecycle
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|ImportCertificate|2xx->4xx|status
Issue-Key: acm|ListCertificateDomainValidations|2xx->2xx|$.DomainValidationSummaryList[*]
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 7d1769b81f6eced636def09b5d8e1c5fad158818

# acm: 2 causes — ImportCertificate refuses a recorded-valid import, and ListCertificateDomainValidations publishes a DNS CNAME AWS withholds

> _SPLIT. This report was filed as a two-cause bundle. Cause 2 — the DNS challenge
> `ListCertificateDomainValidations` published in the REQUESTED validation configuration, the
> replay key `acm|ListCertificateDomainValidations|2xx->2xx|$.DomainValidationSummaryList[*]` —
> is FIXED and is what this report now covers: `acm-certificate-domain-validations-lifecycle`,
> `acm-certificate-request-and-domain-validations` and `acm-request-dns-certificate-lifecycle`
> replay clean. Cause 1 — the `ImportCertificate` refusal of this fixture's material, the replay
> key `acm|ImportCertificate|2xx->4xx|status` — does NOT pass and is re-filed, with the blocker
> and what would have to change outside the emulator, as
> `issues/things-that-do-not-work/20261224T120000Z-acm-importcertificate-refuses-the-recorded-import-whose-pem-window-has-lapsed.md`,
> so it is not recorded as working._

> _Note: this issue was identified against the code base at commit `7d1769b81f6eced636def09b5d8e1c5fad158818`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportCertificate

## Description
Two independent root causes in the ACM emulator, both grounded in wire-fixture steps of this replay that no open issue owns (the replay report carries no `owned_by` for either). BOTH must be closed before this issue is submitted.

Cause 1 of 2 — ImportCertificate refuses a well-formed import that AWS accepts, so the certificate is never created and the fixture's whole error-path suite is blocked. (Fixture acm-certificate-error-paths, step setup#1.)
AWS: recorded behavior only for the acceptance itself — the recorded ImportCertificate call (Certificate + PrivateKey, the fixture's setup material) answers HTTP 200 with an ImportCertificateResponse carrying CertificateArn, and the fixture's subsequent error-path tasks are issued against that ARN. Smithy: com.amazonaws.acm#ImportCertificate input Certificate (required, blob, @length 1..32768), PrivateKey (required, sensitive blob, @length 1..8192), CertificateChain (blob, @length 1..2097152), output CertificateArn; the only refusals it models are ConflictException / InvalidArnException / InvalidParameterException / InvalidTagException / LimitExceededException / ResourceNotFoundException / TagPolicyException / TooManyTagsException / ValidationException, all httpError 400. The operation's doc states the import guideline ("the current time must be between the Not Before and Not After certificate fields") as a guideline on the imported certificate, not on anything else the request carries.
Emulator: HTTP 400 instead of HTTP 200 for the same recorded request, and no certificate is stored, so the step that was to create the fixture's subject fails and a downstream step is reported blocked (steps_blocked=1 in this replay summary). Hypothesis: the handler holds the import to the SERVING instant falling inside a validity window on three separate guards — the imported certificate on both sides of its own window ("The certificate is not valid yet. You can Import a certificate only during its validity period." / "The certificate is expired. You can Import a certificate only during its validity period.") and EVERY certificate the CertificateChain body frames ("A certificate in the chain is expired. You can Import a certificate only during its validity period."); any of those turns material AWS admitted into a ValidationException as soon as the emulator's clock sits outside that material's window, which the recorded 200 shows AWS does not do for this request. A refusal of fixed PEM material must not depend on when the emulator happens to be run.
Why: a client cannot import a certificate at all on this path — ImportCertificate is the only way to put externally issued material into ACM, so everything downstream of an import (DescribeCertificate/GetCertificate/ListCertificates on an IMPORTED certificate, and every error path that needs an existing certificate to probe) is unreachable, and the client sees a 400 ValidationException where AWS returned an ARN.
Fix: the ImportCertificate handler's request validation — specifically the validity-window guards in services/service-com-amazonaws-acm-certificatemanager/src/ops/import_certificate.rs (the `now < not_before` / `now > not_after` checks around lines 645-650, `not_valid_yet()` line 810, `expired()` line 798 and `chain_outside_window()` line 785, plus the chain-wide window reading in `certificate_chain()` line 735) must be reconciled with what the recording shows AWS admits, so that material AWS accepts is stored and the ARN is returned. Note: open issue 20261214T034324Z-acm-importcertificate-accepts-an-already-expired-certificate-http asks for the opposite direction (refusing an expired import) and open issue 20261216T212303Z-acm-requestcertificate-n2-validation-and-importcertificate-refusals-answer covers the WORDING of import refusals; neither covers this step, and neither covers an import AWS answered 200 to being refused.
Traces: acm-certificate-error-paths#setup#1.

Cause 2 of 2 — ListCertificateDomainValidations publishes a DNS validation CNAME in the summary's RequestedValidationConfiguration where AWS reports the DNS challenge arm EMPTY, so the summary a client reads does not match AWS's shape for a freshly requested DNS certificate. (Fixtures acm-certificate-domain-validations-lifecycle / acm-certificate-request-and-domain-validations / acm-request-dns-certificate-lifecycle, each at step task#2.)
AWS: recorded behavior only — for a certificate just requested with ValidationMethod=DNS, the first ListCertificateDomainValidations answers HTTP 200 with exactly one DomainValidationSummary per covered name, carrying DomainName and RequestedValidationConfiguration{ValidationMethod: 'DNS', ValidationChallenge: {DnsValidationChallenge: {}}, ValidationStatus: 'PENDING_VALIDATION'} — the DnsValidationChallenge arm is present and EMPTY, with no ResourceRecord member, and no ActiveValidationConfiguration — while DescribeCertificate for the same certificate at the same point does publish DomainValidationOptions[*].ResourceRecord. Smithy: com.amazonaws.acm#ListCertificateDomainValidations output DomainValidationSummaryList (paginated, items=DomainValidationSummaryList); ValidationChallenge is a union whose DnsValidationChallenge member carries an optional ResourceRecord{Name, Type, Value}. The model makes ResourceRecord optional, so an empty arm is a legal and (per these three recordings) the observed state for the requested configuration on the read that follows RequestCertificate. Hypothesis: the live service reports the minted CNAME through the ACTIVE validation configuration / only once the record has fallen due, and never echoes it into RequestedValidationConfiguration on the first read.
Emulator: HTTP 200 with the same DomainName, ValidationMethod and ValidationStatus, but RequestedValidationConfiguration.ValidationChallenge.DnsValidationChallenge.ResourceRecord is populated immediately — e.g. {Name: '_<32-hex>.<covered-domain>.', Type: 'CNAME', Value: '_<32-hex>.<10-hex>.acm-validations.aws.'} — copied straight from the stored per-domain record with no due-time or active/requested distinction. The hex labels, the domain and the target host are per-run values filling that shape, not the requirement; the requirement is that the arm carries no ResourceRecord on this read.
Why: a client that diffs the requested against the active validation configuration (the whole point of the two members) sees evidence present in the requested configuration that AWS never puts there, so it concludes the challenge is already active and cannot tell "ACM has not minted the record yet" from "the record is live"; a client that keys off the arm being empty to keep polling stops immediately on a record AWS has not published through this operation.
Fix: the DomainValidationSummary / ValidationChallenge projection of the ListCertificateDomainValidations handler — services/service-com-amazonaws-acm-certificatemanager/src/ops/list_certificate_domain_validations.rs, fn validation_challenge() lines 394-415, whose VALIDATION_METHOD_DNS arm now clones record.resource_record unconditionally into the requested configuration. It must reproduce the recorded split between the requested configuration (arm empty) and wherever AWS publishes the minted record. Note: open issue 20261218T072945Z-acm-listcertificatedomainvalidations-still-never-publishes-the-dns-challenge (cause 1) drove this member from absent to always-populated and does NOT cover this step; the two must be reconciled against these recordings rather than closed independently.
Traces: acm-certificate-domain-validations-lifecycle#task#2 (representative), acm-certificate-request-and-domain-validations#task#2, acm-request-dns-certificate-lifecycle#task#2.

## Evidence
Cause 1 — fixture acm-certificate-error-paths, step setup#1, operation ImportCertificate, verdict mismatch:
  expected status 200, actual status 400
  detail: "status: expected 200, got 400"
  affected: acm-certificate-error-paths#setup#1 (and one downstream step reported blocked; replay summary steps_blocked=1)
Expected: HTTP 200 with {"CertificateArn": "arn:aws:acm:<region>:<account>:certificate/<id>"}. Actual: HTTP 400 with a ValidationException whose message is one of the handler's fixed validity-window sentences ("The certificate is not valid yet. You can Import a certificate only during its validity period.", "The certificate is expired. You can Import a certificate only during its validity period.", or "A certificate in the chain is expired. You can Import a certificate only during its validity period." — all fixed text, nothing interpolated), so no certificate is created.

Cause 2 — fixture acm-certificate-domain-validations-lifecycle, step task#2, operation ListCertificateDomainValidations, verdict mismatch (status 200 on both sides):
  detail: "$.DomainValidationSummaryList[0]: missing (expected {'DomainName': '<covered-domain>', 'RequestedValidationConfiguration': {'ValidationChallenge': {'DnsValidationChallenge': {}}, 'ValidationMethod': 'DNS', 'ValidationStatus': 'PENDING_VALIDATION'}}, got {'DomainName': '<covered-domain>', 'RequestedValidationConfiguration': {'ValidationMethod': 'DNS', 'ValidationChallenge': {'DnsValidationChallenge': {'ResourceRecord': {'Name': '_<32-hex>.<covered-domain>.', 'Type': 'CNAME', 'Value': '_<32-hex>.<10-hex>.acm-validations.aws.'}}}, 'ValidationStatus': 'PENDING_VALIDATION'}})"
  affected (3 steps, same divergence key service=acm|ListCertificateDomainValidations|status=200->200|keys=$.DomainValidationSummaryList[0]): acm-certificate-domain-validations-lifecycle#task#2, acm-certificate-request-and-domain-validations#task#2, acm-request-dns-certificate-lifecycle#task#2.
The difference is structural, not a per-run value: AWS carries NO ResourceRecord member under DnsValidationChallenge on this read; the emulator carries one.

## Steps to Reproduce
Cause 1:
1. Boot the emulator and point an acm client at it.
2. Replay fixture acm-certificate-error-paths, step setup#1: acm.import_certificate(Certificate=<the fixture's PEM body>, PrivateKey=<the fixture's unencrypted PEM key>[, CertificateChain=<the fixture's chain>]).
3. Observe HTTP 400 / ValidationException with a validity-period sentence where the recording has HTTP 200 and a CertificateArn; nothing is stored, so every later step of that fixture that needs the imported certificate cannot run.
4. Re-replay acm-certificate-error-paths#setup#1 to confirm the fix.

Cause 2:
1. arn = acm.request_certificate(DomainName='<fresh-name>.example.com', ValidationMethod='DNS')['CertificateArn'].
2. acm.list_certificate_domain_validations(CertificateArn=arn) on the read that immediately follows the request.
3. DomainValidationSummaryList[0].RequestedValidationConfiguration.ValidationChallenge.DnsValidationChallenge already contains a ResourceRecord (Name/Type='CNAME'/Value); the recording has that arm as an empty structure with no ResourceRecord member at this point, while acm.describe_certificate(CertificateArn=arn)['Certificate']['DomainValidationOptions'][0]['ResourceRecord'] is populated on both sides.
4. Re-replay acm-certificate-domain-validations-lifecycle#task#2, acm-certificate-request-and-domain-validations#task#2 and acm-request-dns-certificate-lifecycle#task#2 to confirm the fix.
