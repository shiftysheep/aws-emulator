Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ivschat__s3.s3-logging-configuration-adds-delivery-grant-to-bucket-policy
Issue-Key: ivschat__s3.s3-logging-configuration-adds-delivery-grant-to-bucket-policy|run#24|AssertionError|assert len(grants) == 1, f"expected one PutObject grant to the log delivery service, got {after!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.ivschat#AmazonInteractiveVideoServiceChat com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# IVS Chat S3 logging configuration does not add the delivery grant to the destination bucket policy

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoggingConfiguration

## Description
Cause 1 of 1: creating an S3 logging configuration leaves the destination bucket's policy untouched.
AWS: when a chat logging configuration names an S3 destination, IVS Chat adds an s3:PutObject grant for the log-delivery service principal to that bucket's policy, so the delivery principal can write chat logs. Smithy: CreateLoggingConfiguration carries DestinationConfiguration.s3{bucketName}; the policy mutation is recorded behavior only.
Emulator: after the configuration is created the bucket policy still holds only the caller's pre-existing statement, with no PutObject grant to the delivery service.
Why: a client that inspects the grants (or relies on them for delivery) sees none; chat logs can never be authorized into the bucket.
Fix: the CreateLoggingConfiguration handler — write the delivery PutObject statement into the destination bucket's policy in S3 state.
Traces: ivschat__s3.s3-logging-configuration-adds-delivery-grant-to-bucket-policy.

## Evidence
AssertionError: expected one PutObject grant to the log delivery service, got [{'Sid': 'OwnerReadsLogs', 'Effect': 'Allow', 'Principal': {'AWS': 'arn:aws:iam::<account>:root'}, 'Action': 's3:GetObject', 'Resource': 'arn:aws:s3:::<bucket>/*'}].

## Steps to Reproduce
1. Create an S3 bucket with any owner-only policy.
2. Call ivschat CreateLoggingConfiguration with DestinationConfiguration.s3.bucketName set to it.
3. GetBucketPolicy — no s3:PutObject statement for the log-delivery service principal was added.
