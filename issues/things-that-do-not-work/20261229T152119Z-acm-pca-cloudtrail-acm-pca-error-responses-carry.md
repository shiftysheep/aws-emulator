Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm-pca__cloudtrail.issue-certificate-denied-by-identity-policy-audited-under-the-caller acm-pca__cloudtrail.issue-certificate-on-a-missing-ca-rejected-and-trail-records-the-error
Issue-Key: acm-pca|IssueCertificate|ResourceNotFoundException
Issue-Key: acm-pca__cloudtrail.issue-certificate-on-a-missing-ca-rejected-and-trail-records-the-error|_await_history#14|AssertionError|raise AssertionError(f"after {cap:.0f}s event history held {counts!r} records")
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 5aa5ea49edfc9e48d094ce8b1508d4cea5f51325

# acm-pca__cloudtrail: acm-pca error responses carry no request id and no acm-pca call is ever recorded in CloudTrail event history (2 causes)

> _Note: this issue was identified against the code base at commit `5aa5ea49edfc9e48d094ce8b1508d4cea5f51325`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
IssueCertificate

## Description
Two net-new root causes make every acm-pca audit path unverifiable. Each is independent and must be closed separately. (Sibling issues exist for other services — e.g. 20261229T121439Z-cloudtrail-network-firewall-... for a missing request id and 20261229T125622Z-cloudtrail-mediaconvert-... for missing event history — but none of them covers acm-pca.)

Cause 1 of 2: acm-pca error responses carry no x-amzn-RequestId, so ResponseMetadata has no RequestId.
AWS: every acm-pca response, success or refusal, carries the request id header (x-amzn-RequestId) that botocore surfaces as ResponseMetadata['RequestId']; it is the only key that joins a call to its CloudTrail record (record.requestID). The refusal itself is correct here: IssueCertificate on a certificate-authority ARN that does not exist answers ResourceNotFoundException 'Could not find specified CA' (Smithy: IssueCertificate errors include ResourceNotFoundException, httpError 400) — what is missing is the header, not the body.
Emulator: the ClientError's exc.response['ResponseMetadata'] has no 'RequestId' key at all, so reading it raises KeyError: 'RequestId'. The defect is the absence of the header, not the value it would carry (the value is per-run and is not itself a requirement).
Why: no client can correlate a call with its audit record, report a request id to support, or deduplicate retries; SDK logging and any audit tooling that keys on the request id breaks on every acm-pca call.
Fix: the service's HTTP response serializer / error path for acm-pca — emit x-amzn-RequestId on error responses as well as successes.
Traces: acm-pca__cloudtrail.issue-certificate-denied-by-identity-policy-audited-under-the-caller.

Cause 2 of 2: acm-pca management events never reach CloudTrail event history.
AWS: acm-pca control- and data-plane management calls — accepted or refused — are delivered to CloudTrail event history, where LookupEvents with LookupAttributes EventName=IssueCertificate (likewise DescribeCertificateAuthority, ListCertificateAuthorities) returns a record whose CloudTrailEvent has eventSource 'acm-pca.amazonaws.com', the eventName, readOnly, awsRegion, requestID, and for a refusal errorCode/errorMessage matching the API refusal. Recorded behavior only (CloudTrail delivery is not in the acm-pca model).
Emulator: after polling LookupEvents the event history holds zero records for all three event names — {'ListCertificateAuthorities': 0, 'DescribeCertificateAuthority': 0, 'IssueCertificate': 0}.
Why: an auditing client sees no evidence that any private-CA operation happened; detective controls, compliance reporting and error-attribution built on LookupEvents return nothing, and a refused IssueCertificate leaves no trace of who attempted it.
Fix: the acm-pca handlers' audit emission (the hook that records a management event into the CloudTrail event store), plus the error-code/message carried into the record for refused calls.
Traces: acm-pca__cloudtrail.issue-certificate-on-a-missing-ca-rejected-and-trail-records-the-error (the other check in this issue never reaches its lookup because of Cause 1).

## Evidence
Cause 1 — expected: exc.response['ResponseMetadata']['RequestId'] present on the ResourceNotFoundException refusal of IssueCertificate. Actual: KeyError: 'RequestId' raised at `return err["Code"], err["Message"], exc.response["ResponseMetadata"]["RequestId"]` — the key is absent from ResponseMetadata.
Cause 2 — expected: at least one LookupEvents record per event name within the polling window, with eventSource 'acm-pca.amazonaws.com' and errorCode/errorMessage mirroring the refusal. Actual: AssertionError: after 30s event history held {'ListCertificateAuthorities': 0, 'DescribeCertificateAuthority': 0, 'IssueCertificate': 0} records.

## Steps to Reproduce
1. Call acm-pca IssueCertificate with a syntactically valid CertificateAuthorityArn for a CA that does not exist; catch the ClientError and read exc.response['ResponseMetadata']['RequestId'] — the key does not exist (also check a successful call's ResponseMetadata).
2. With a trail logging, make ListCertificateAuthorities / DescribeCertificateAuthority / IssueCertificate calls, then poll cloudtrail LookupEvents with LookupAttributes=[{'AttributeKey':'EventName','AttributeValue':'IssueCertificate'}] and StartTime before the calls — no events are ever returned.
Replay: acm-pca__cloudtrail.issue-certificate-denied-by-identity-policy-audited-under-the-caller, acm-pca__cloudtrail.issue-certificate-on-a-missing-ca-rejected-and-trail-records-the-error.
