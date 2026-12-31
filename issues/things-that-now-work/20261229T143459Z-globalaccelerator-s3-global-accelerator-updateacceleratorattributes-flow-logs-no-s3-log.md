Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: globalaccelerator__s3.flow-logs-enable-adds-delivery-statements-to-bucket-policy globalaccelerator__s3.flow-logs-enable-refuses-bucket-that-does-not-exist globalaccelerator__s3.flow-logs-prefix-required-and-slash-doubles-delivery-path
Issue-Key: globalaccelerator__s3.flow-logs-enable-adds-delivery-statements-to-bucket-policy|run#21|AssertionError|assert len(writes) == 1 and len(acl_checks) == 1 and len(delivery) == 2, (
Issue-Key: globalaccelerator__s3.flow-logs-enable-refuses-bucket-that-does-not-exist|_refusal#12|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: globalaccelerator__s3.flow-logs-prefix-required-and-slash-doubles-delivery-path|run#9|AssertionError|assert refusal == ("InvalidArgumentException", "Flow logs prefix should not be empty."), (
Issue-Finder-Service: com.amazonaws.globalaccelerator#GlobalAccelerator_V20180706
Issue-Trace-Services: com.amazonaws.globalaccelerator#GlobalAccelerator_V20180706 com.amazonaws.s3#AmazonS3
Issue-Commit: 0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe

# Global Accelerator UpdateAcceleratorAttributes flow logs: no S3 log-delivery grants written, nonexistent bucket accepted, wrong empty-prefix message

> _Note: this issue was identified against the code base at commit `0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAcceleratorAttributes

## Description
Behavioral replay of the globalaccelerator__s3 flow-logs checks surfaced THREE distinct emulator defects, all on Global Accelerator's UpdateAcceleratorAttributes flow-logs path. All three must be closed before this issue is submitted. (The open issue 20261228T182036Z-globalaccelerator-global-accelerator-tag-state-and-invalidargumentexception-validation-diverge.md covers tag state and cross-account-attachment validation only; it does not cover any of the causes below.)

Cause 1 of 3 - enabling flow logs does not add the log-delivery statements to the destination bucket's policy.
AWS: Smithy: UpdateAcceleratorAttributes input {AcceleratorArn @required, FlowLogsEnabled, FlowLogsS3Bucket @length 0..255, FlowLogsS3Prefix @length 0..255}; member doc for FlowLogsS3Bucket: "The name of the Amazon S3 bucket for the flow logs. Attribute is required if FlowLogsEnabled is true. The bucket must exist and have a bucket policy that grants Global Accelerator permission to write to the bucket." Recorded behavior: when flow logs are turned on toward a bucket the caller owns, Global Accelerator adds exactly two statements with Principal {"Service": "delivery.logs.amazonaws.com"} to that bucket's OWN policy, leaving any statement the owner already had in place: (a) an Allow of the single action s3:PutObject whose Resource is arn:aws:s3:::<bucket>/<prefix>/AWSLogs/<account-id>/* and that carries Condition.StringEquals["s3:x-amz-acl"] = "bucket-owner-full-control", and (b) an Allow of the single action s3:GetBucketAcl whose Resource is the bucket ARN itself (arn:aws:s3:::<bucket>). The bucket name, prefix and account id are taken from the request and the caller's account; the principal, actions, resource templates and the ACL condition are fixed.
Emulator: UpdateAcceleratorAttributes answers 200 with the attributes set (FlowLogsEnabled true, bucket, prefix), but the bucket's policy is left exactly as the owner wrote it - after the enable, GetBucketPolicy returns only the caller's pre-existing statement and NO delivery.logs.amazonaws.com statements at all. Replay detail: "expected one PutObject and one GetBucketAcl statement for {'Service': 'delivery.logs.amazonaws.com'}; the policy holds [{'Sid': 'OwnerReadsTagging', ...}]" (that Sid/bucket/account are this run's fill-in values).
Why: a client that enables flow logs and then audits or diffs the destination bucket policy - the documented way to confirm delivery is actually permitted, and the basis of policy-as-code drift checks and least-privilege reviews - sees no grant at all, so it concludes delivery is misconfigured (or, worse, writes its own grant and then diverges from AWS on the next read). Tooling that asserts the two managed statements exist, or that strips/compares them, never matches.
Fix: the UpdateAcceleratorAttributes handler's flow-logs enable path and the S3 bucket-policy state it must mutate - on a successful enable the handler must merge the two delivery statements into the named bucket's stored policy (creating the policy if the bucket has none) using the resource templates above, and must not disturb statements already present.
Traces: globalaccelerator__s3.flow-logs-enable-adds-delivery-statements-to-bucket-policy (the delivery-path half of globalaccelerator__s3.flow-logs-prefix-required-and-slash-doubles-delivery-path asserts the same grant for prefix "/" and is blocked behind cause 3).

Cause 2 of 3 - enabling flow logs toward a bucket that does not exist is accepted with 200 instead of being refused.
AWS: Smithy: UpdateAcceleratorAttributes modeled errors include InvalidArgumentException (client, httpError 400); FlowLogsS3Bucket's doc states "The bucket must exist and have a bucket policy that grants Global Accelerator permission to write to the bucket." Recorded behavior: enabling flow logs toward a bucket name that was never created is refused with HTTP 400, error code InvalidArgumentException and the message "Looks like your S3 bucket has some permissions issue or does not exist." - that message is entirely fixed text, with no value from the request in it. Nothing is persisted: a following DescribeAcceleratorAttributes still reports FlowLogsEnabled false with no FlowLogsS3Bucket, and the bucket does not come into existence (HeadBucket on the name answers 404).
Emulator: the call succeeds - HTTP 200 with AcceleratorAttributes {FlowLogsEnabled: true, FlowLogsS3Bucket: <the absent name>, FlowLogsS3Prefix: <prefix>}; no existence check on the named bucket is performed, and the bogus destination is persisted into the accelerator's attributes.
Why: a caller validating its flow-logs configuration (typo'd bucket name, bucket in the wrong account, bucket not yet created) gets success from the emulator and ships a configuration real AWS rejects at the API boundary; its error handling for InvalidArgumentException is never exercised, and its state now records a destination that cannot receive logs.
Fix: UpdateAcceleratorAttributes input validation in its handler - when FlowLogsEnabled is true, resolve FlowLogsS3Bucket against S3 bucket state before persisting anything and raise InvalidArgumentException (400) with the fixed message above when the bucket is absent (or not writable by log delivery), leaving the accelerator's attributes untouched.
Traces: globalaccelerator__s3.flow-logs-enable-refuses-bucket-that-does-not-exist.

Cause 3 of 3 - the empty-flow-logs-prefix refusal carries the wrong message text.
AWS: Smithy: UpdateAcceleratorAttributes.FlowLogsS3Prefix @length 0..255; modeled error InvalidArgumentException (client, 400). Recorded behavior: enabling flow logs with FlowLogsS3Bucket set but no FlowLogsS3Prefix is refused with HTTP 400, code InvalidArgumentException and the message "Flow logs prefix should not be empty." - the whole message is fixed text, with no request-derived parts.
Emulator: the status (400) and code (InvalidArgumentException) match, but the message is "Flow logs s3 prefix should not be empty." - the emulator inserts the word "s3" that AWS's message does not contain.
Why: the error message is part of the contract: clients, log scrapers and test assertions that match AWS's wording on this refusal (and human operators reading it) see text AWS never emits, so message-equality checks fail and message-based branching misfires even though the code is right.
Fix: the UpdateAcceleratorAttributes validation that raises InvalidArgumentException for a missing/empty prefix - correct its literal message to "Flow logs prefix should not be empty.".
Traces: globalaccelerator__s3.flow-logs-prefix-required-and-slash-doubles-delivery-path.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator: 13/18 passed, 5 mismatched. Service globalaccelerator__s3 scored 1/4 (25%), 3 failed; plain globalaccelerator scored 10/10. None of the three failures is marked ALREADY FILED or OWNED.

1) [mismatch] globalaccelerator__s3.flow-logs-enable-adds-delivery-statements-to-bucket-policy
   AssertionError: expected one PutObject and one GetBucketAcl statement for {'Service': 'delivery.logs.amazonaws.com'}; the policy holds [{'Sid': 'OwnerReadsTagging', 'Effect': 'Allow', 'Principal': {'AWS': 'arn:aws:iam::000000000000:root'}, 'Action': 's3:GetBucketTagging', 'Resource': 'arn:aws:s3:::sim2real-gapol-1ecaa1646524'}]
   Expected (per the check): exactly two Principal={'Service':'delivery.logs.amazonaws.com'} statements - Allow s3:PutObject on arn:aws:s3:::<bucket>/<prefix>/AWSLogs/<account>/* with Condition.StringEquals['s3:x-amz-acl']='bucket-owner-full-control', and Allow s3:GetBucketAcl on arn:aws:s3:::<bucket>. Actual: zero such statements. (Bucket name and account id above are this run's values.)

2) [mismatch] globalaccelerator__s3.flow-logs-enable-refuses-bucket-that-does-not-exist
   AssertionError: the call was expected to be refused but returned {'AcceleratorAttributes': {'FlowLogsEnabled': True, 'FlowLogsS3Bucket': 'sim2real-ganone-9e7ed861ad7c', 'FlowLogsS3Prefix': 'edge-flows'}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
   Expected: HTTP 400, Error.Code 'InvalidArgumentException', Error.Message 'Looks like your S3 bucket has some permissions issue or does not exist.' Actual: HTTP 200 and the absent bucket persisted as the flow-logs destination.

3) [mismatch] globalaccelerator__s3.flow-logs-prefix-required-and-slash-doubles-delivery-path
   AssertionError: enabling flow logs toward 'sim2real-gaslash-0ce515a16414' with no prefix answered ('InvalidArgumentException', 'Flow logs s3 prefix should not be empty.')
   Expected: ('InvalidArgumentException', 'Flow logs prefix should not be empty.'). Actual message inserts 's3 '. (This check then also asserts the prefix '/' grant arn:aws:s3:::<bucket>//AWSLogs/<account>/*, i.e. cause 1's statement, which it never reaches.)

Model grounding (services/service-com-amazonaws-globalaccelerator-globalaccelerator-v20180706/smithy-model/com-amazonaws-globalaccelerator-globalaccelerator-v20180706.json): UpdateAcceleratorAttributes input {AcceleratorArn @required @length 0..255, FlowLogsEnabled, FlowLogsS3Bucket @length 0..255, FlowLogsS3Prefix @length 0..255}, errors AcceleratorNotFoundException(404), AccessDeniedException(403), InternalServiceErrorException(500), InvalidArgumentException(400), TransactionInProgressException(409); FlowLogsS3Bucket doc requires the bucket to exist and to carry a policy granting Global Accelerator write permission.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite simparity-behavioral-aws-v1 and inspect the globalaccelerator__s3 checks.

Per cause:
Cause 1: replay globalaccelerator__s3.flow-logs-enable-adds-delivery-statements-to-bucket-policy - CreateBucket, PutBucketPolicy with one owner statement, CreateAccelerator (Enabled=false) and wait for DEPLOYED, then UpdateAcceleratorAttributes(AcceleratorArn, FlowLogsEnabled=true, FlowLogsS3Bucket=<bucket>, FlowLogsS3Prefix=<prefix>), then GetBucketPolicy(<bucket>). Expect the owner statement plus the two delivery.logs.amazonaws.com statements (s3:PutObject on <bucket-arn>/<prefix>/AWSLogs/<account>/* with the bucket-owner-full-control ACL condition, and s3:GetBucketAcl on <bucket-arn>); the emulator returns the owner statement only.
Cause 2: replay globalaccelerator__s3.flow-logs-enable-refuses-bucket-that-does-not-exist - with a DEPLOYED accelerator, call UpdateAcceleratorAttributes(FlowLogsEnabled=true, FlowLogsS3Bucket=<a bucket name never created>, FlowLogsS3Prefix='edge-flows'). Expect 400 InvalidArgumentException 'Looks like your S3 bucket has some permissions issue or does not exist.', then DescribeAcceleratorAttributes still FlowLogsEnabled=false with no bucket; the emulator returns 200 and records the absent bucket.
Cause 3: replay globalaccelerator__s3.flow-logs-prefix-required-and-slash-doubles-delivery-path - with a DEPLOYED accelerator and an owned bucket, call UpdateAcceleratorAttributes(FlowLogsEnabled=true, FlowLogsS3Bucket=<bucket>) with NO FlowLogsS3Prefix. Expect 400 InvalidArgumentException 'Flow logs prefix should not be empty.'; the emulator answers 'Flow logs s3 prefix should not be empty.'. Then repeat with FlowLogsS3Prefix='/' and read GetBucketPolicy: expect the delivery PutObject resource arn:aws:s3:::<bucket>//AWSLogs/<account>/* (cause 1).
