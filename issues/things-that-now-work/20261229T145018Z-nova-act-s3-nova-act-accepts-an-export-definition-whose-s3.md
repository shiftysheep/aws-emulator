Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected
Issue-Key: nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.novaact#AmazonNovaAgentsDataPlane com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# nova-act accepts an export definition whose S3 bucket policy denies the configured prefix

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateActDefinition

## Description
Cause 1 of 1: the definition/export path does not evaluate the destination bucket's policy before accepting the configuration.
AWS: the service pre-flights the export S3 location with the caller/service principal and refuses with a 4xx AccessDenied-class error naming the location when the bucket policy carries a Deny for the configured prefix, instead of storing the definition. Smithy: the definition carries an S3 export location; the pre-flight is recorded behavior only.
Emulator: the call answers HTTP 201 with {'status': 'ACTIVE'}, so a definition whose exports can never be written is marked active.
Why: a client relying on the pre-flight believes its export destination is usable; the Deny is only discovered when an export silently produces nothing.
Fix: the definition-update handler's export-location pre-flight — read the destination bucket's policy from S3 state and evaluate the write for the configured prefix.
Traces: nova-act__s3.export-bucket-policy-deny-on-prefix-refuses-definition-rejected.

## Evidence
AssertionError: expected a refusal, the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'status': 'ACTIVE'}.

## Steps to Reproduce
1. Create an S3 bucket whose policy explicitly denies writes under prefix P for the export principal.
2. Create/update a nova-act definition whose export location is that bucket and prefix P.
3. Observe HTTP 201 with status ACTIVE instead of an AccessDenied-class refusal.
