Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__iam__s3.iceberg-create-table-by-a-caller-without-s3-put-object-rejected-until-granted
Issue-Key: glue__iam__s3.iceberg-create-table-by-a-caller-without-s3-put-object-rejected-until-granted|_refusal#27|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# Glue CreateTable for an Iceberg table succeeds for a caller without s3:PutObject on the table location

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
Cause 1 of 1 — AWS: creating an Iceberg table through Glue CreateTable (OpenTableFormatInput/IcebergInput) writes the first metadata file under the table's S3 location using the CALLER's credentials, so a caller whose identity policy lacks s3:PutObject on that prefix is refused (AccessDenied surfaced from the write) and no table is registered; granting s3:PutObject makes the same request succeed. Emulator: the request answers HTTP 200 with an empty body and the table is registered, whatever the caller may do in S3 — the metadata write is either not performed or not performed as the caller. Why: a client validating the least-privilege policy its Iceberg writers need sees the create succeed, ships a policy that is missing s3:PutObject, and the first real create fails in AWS; it also never learns that a refused create leaves no table behind. Fix: perform the Iceberg metadata write under the caller's identity in the CreateTable handler's open-table-format path, and propagate the S3 refusal. Traces: glue__iam__s3.iceberg-create-table-by-a-caller-without-s3-put-object-rejected-until-granted.

## Evidence
glue__iam__s3.iceberg-create-table-by-a-caller-without-s3-put-object-rejected-until-granted — "expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}}".

## Steps to Reproduce
Create a role with Glue permissions but no s3:PutObject on the target bucket prefix, assume it, and call glue.create_table(..., OpenTableFormatInput={'IcebergInput': {...}}) with a Location in that prefix. AWS refuses and registers no table; the emulator answers 200 and registers the table.
