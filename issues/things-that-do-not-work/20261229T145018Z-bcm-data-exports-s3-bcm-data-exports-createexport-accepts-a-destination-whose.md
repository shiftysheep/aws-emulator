Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bcm-data-exports__s3.create-export-policy-scoped-to-prefix-only-rejected
Issue-Key: bcm-data-exports__s3.create-export-policy-scoped-to-prefix-only-rejected|run#11|AssertionError|raise AssertionError(f"CreateExport accepted a prefix-only grant: {accepted!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.bcmdataexports#AWSBillingAndCostManagementDataExports com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# bcm-data-exports CreateExport accepts a destination whose bucket policy grants only a prefix

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExport

## Description
Cause 1 of 1: CreateExport does not validate that the destination bucket's policy authorizes the data-exports service for the configured S3 destination.
AWS: CreateExport pre-flights the DestinationConfiguration.S3Destination bucket as the billing data-exports delivery principal and refuses the export with a 400 ValidationException when the bucket policy does not grant the delivery principal s3:PutObject for the configured S3Prefix (a grant scoped to a different prefix does not authorize the export). Smithy: CreateExport declares ValidationException; the permission rule itself is recorded behavior only.
Emulator: the call returns HTTP 200 with an ExportArn for a bucket whose policy grants the service only a different prefix, so the export is created and reports healthy while no delivery could ever succeed.
Why: a client that relies on CreateExport rejecting an unwritable destination believes its export is wired up; the misconfiguration is never surfaced, and a negative test of the destination pre-flight passes vacuously.
Fix: the CreateExport handler's destination validation — read the destination bucket's policy from S3 state and evaluate s3:PutObject for the delivery service principal against the configured bucket and prefix before the export is stored.
Traces: bcm-data-exports__s3.create-export-policy-scoped-to-prefix-only-rejected.

## Evidence
AssertionError: CreateExport accepted a prefix-only grant: {'ExportArn': 'arn:aws:bcm-data-exports:us-east-1:<account>:export/<name>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}. AWS refuses with a 400 ValidationException naming the destination bucket permission.

## Steps to Reproduce
1. Create an S3 bucket and attach a policy granting the data-exports delivery principal s3:PutObject only under prefix A.
2. Call bcm-data-exports CreateExport with DestinationConfiguration.S3Destination naming that bucket with S3Prefix set to a different prefix B.
3. Observe HTTP 200 and an ExportArn; AWS answers ValidationException.
