Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-cfns3cnt-bucket-side-reverse-lookup
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-cfns3cnt-bucket-side-reverse-lookup
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: s3vectors|ListVectorBuckets|2xx->2xx|$.vectorBuckets[*]
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e3d9ba165e983690bbb5ad1dea3690973f5802a9

# s3vectors: a vector bucket created by a CloudFormation stack is absent from ListVectorBuckets

> _Note: this issue was identified against the code base at commit `e3d9ba165e983690bbb5ad1dea3690973f5802a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListVectorBuckets

## Description
1 cause.

Cause 1 of 1: ListVectorBuckets returns no vectorBuckets entry for a vector bucket that an AWS::S3Vectors::VectorBucket stack resource provisioned.
AWS: recorded behavior only — after the stack resource is created, ListVectorBuckets returns the bucket as a vectorBuckets member carrying vectorBucketName (the provisioned name), vectorBucketArn (arn:aws:s3vectors:<region>:<account>:bucket/<vectorBucketName>) and creationTime. A vector bucket that exists is always enumerable.
Emulator: the vectorBuckets list has no element at index 0 — the bucket is not registered in s3vectors state at all, so the enumeration is empty.
Why: a client that discovers vector buckets by listing (rather than by name) cannot see buckets created through CloudFormation, so index/bucket wiring built on top of the enumeration finds nothing to attach to.
Fix: the s3vectors bucket state store and the AWS::S3Vectors::VectorBucket resource handler that should populate it on create; ListVectorBuckets then reads it.
Traces: cloudformation-cfns3cnt-bucket-side-reverse-lookup#task#3.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator. ListVectorBuckets, status 200 both sides; $.vectorBuckets[0] missing — expected {'vectorBucketName': <provisioned name>, 'vectorBucketArn': 'arn:aws:s3vectors:<region>:<account>:bucket/<provisioned name>', 'creationTime': <timestamp>}, got None.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3Vectors::VectorBucket resource and wait for the resource to be created.
2. Call ListVectorBuckets — observe an empty vectorBuckets list instead of a member naming the provisioned bucket and its ARN.
3. Replay fixture cloudformation-cfns3cnt-bucket-side-reverse-lookup step task#3.
