Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-cfns3cnt-bucket-side-reverse-lookup
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-cfns3cnt-bucket-side-reverse-lookup
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: s3tables|ListTableBuckets|2xx->2xx|$.tableBuckets[*]
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e3d9ba165e983690bbb5ad1dea3690973f5802a9

# s3tables: a table bucket created by a CloudFormation stack is absent from ListTableBuckets

> _Note: this issue was identified against the code base at commit `e3d9ba165e983690bbb5ad1dea3690973f5802a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTableBuckets

## Description
1 cause.

Cause 1 of 1: ListTableBuckets returns no tableBuckets entry for a table bucket that an AWS::S3Tables::TableBucket stack resource provisioned.
AWS: recorded behavior only — after the stack resource is created, ListTableBuckets returns the bucket as a tableBuckets member carrying name (the provisioned bucket name), arn (arn:aws:s3tables:<region>:<account>:bucket/<name>), ownerAccountId (the caller's account), tableBucketId, type 'customer' and createdAt. A table bucket that exists is always enumerable.
Emulator: the tableBuckets list has no element at index 0 — the bucket is not registered in s3tables state, so the enumeration is empty.
Why: a client that discovers table buckets by listing cannot see buckets created through CloudFormation, so namespace/table creation against them never starts.
Fix: the s3tables bucket state store and the AWS::S3Tables::TableBucket resource handler that should populate it on create; ListTableBuckets then reads it.
Traces: cloudformation-cfns3cnt-bucket-side-reverse-lookup#task#4.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator. ListTableBuckets, status 200 both sides; $.tableBuckets[0] missing — expected {'name': <provisioned name>, 'arn': 'arn:aws:s3tables:<region>:<account>:bucket/<provisioned name>', 'ownerAccountId': <account>, 'tableBucketId': <id>, 'type': 'customer', 'createdAt': <timestamp>}, got None.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3Tables::TableBucket resource and wait for the resource to be created.
2. Call ListTableBuckets — observe an empty tableBuckets list instead of a member naming the provisioned bucket, its ARN, ownerAccountId and type 'customer'.
3. Replay fixture cloudformation-cfns3cnt-bucket-side-reverse-lookup step task#4.
