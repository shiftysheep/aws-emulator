Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__wafv2.put-logging-configuration-adds-log-delivery-grants-beside-the-buckets-own-policy s3__wafv2.web-acl-log-files-land-under-the-destination-key-prefix-in-the-documented-layout
Issue-Key: s3__wafv2.put-logging-configuration-adds-log-delivery-grants-beside-the-buckets-own-policy|run#18|AssertionError|assert len(statements) == 3, (
Issue-Key: s3__wafv2|PutLoggingConfiguration|WAFInvalidParameterException
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# wafv2: PutLoggingConfiguration rejects a valid S3 bucket ARN with a prefix and never adds the log-delivery grants

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLoggingConfiguration

## Description
Two independent defects in WAFv2 S3 logging.

Cause 1 of 2: PutLoggingConfiguration adds no log-delivery statements to the destination bucket's policy.
AWS: recorded behavior only — when a web ACL's logging destination is an `aws-waf-logs-*` bucket, PutLoggingConfiguration adds the log-delivery service's two grants to that bucket's policy, BESIDE whatever statements the bucket already carries, so the policy then holds the caller's own statement plus the two delivery grants.
Emulator: the bucket policy still holds only the pre-existing own statement (`[{'Sid': 'OwnAccountReadsOverTls', ...}]`) after the call; no delivery grants were added.
Why: the destination bucket is never actually authorized for log delivery, so WAF logs cannot land, and an operator inspecting the policy sees no evidence logging was configured.
Fix: PutLoggingConfiguration's handler — the bucket-policy grant it is supposed to attach to the S3 destination.
Traces: s3__wafv2.put-logging-configuration-adds-log-delivery-grants-beside-the-buckets-own-policy.

Cause 2 of 2: PutLoggingConfiguration refuses a bucket ARN that carries a key prefix.
AWS: recorded behavior only — a `LogDestinationConfigs` entry of the form `arn:aws:s3:::aws-waf-logs-<name>/<key prefix>` is accepted, and the delivered log files land under that key prefix in the documented `AWSLogs/<account>/WAFLogs/<region>/<web-acl>/<y>/<m>/<d>/<h>/<m>/` layout. The `WAFInvalidParameterException` sentence `Error reason: The ARN isn't valid. A valid ARN begins with arn: and includes other information separated by colons or slashes., field: LOG_DESTINATION, parameter: <value>` is AWS's refusal for an ARN that is genuinely malformed, not for a valid bucket ARN with a prefix.
Emulator: refuses `arn:aws:s3:::aws-waf-logs-<name>/edge-traffic` with that sentence, so prefixed destinations are unusable.
Why: the prefixed-destination form — the way multiple web ACLs share one logging bucket — cannot be configured at all, and the error misdirects the caller to the ARN syntax.
Fix: PutLoggingConfiguration's LOG_DESTINATION ARN validation — accept an S3 bucket ARN with a trailing key prefix.
Traces: s3__wafv2.web-acl-log-files-land-under-the-destination-key-prefix-in-the-documented-layout.

## Evidence
Cause 1 — `AssertionError: expected the own statement plus two delivery grants, the policy holds [{'Sid': 'OwnAccountReadsOverTls', 'Effect': 'Allow', 'Principal': {'AWS': 'arn:aws:iam::<account>:root'}, 'Action': 's3:GetObject', 'Resource': 'arn:aws:s3:::aws-waf-logs-<name>/*', 'Condition': {'Bool': {'aws:SecureTransport': 'true'}}}]`.
Cause 2 — `botocore.errorfactory.WAFInvalidParameterException: An error occurred (WAFInvalidParameterException) when calling the PutLoggingConfiguration operation: Error reason: The ARN isn't valid. A valid ARN begins with arn: and includes other information separated by colons or slashes., field: LOG_DESTINATION, parameter: arn:aws:s3:::aws-waf-logs-<name>/edge-traffic`.

## Steps to Reproduce
1. Create a bucket named `aws-waf-logs-<name>` with one own policy statement, create a web ACL, and call PutLoggingConfiguration with `LogDestinationConfigs: ['arn:aws:s3:::aws-waf-logs-<name>']`; read GetBucketPolicy — only the own statement is present (cause 1).
2. Call PutLoggingConfiguration with `LogDestinationConfigs: ['arn:aws:s3:::aws-waf-logs-<name>/edge-traffic']` — it is refused as an invalid ARN (cause 2).
