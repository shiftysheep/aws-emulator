Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__s3.config-bucket-logging-rule-marks-the-unlogged-bucket-non-compliant-and-the-logged-twin-compliant config__s3.config-replication-rule-grades-each-bucket-by-whether-its-replication-rule-is-enabled config__s3.delivery-channel-key-prefix-outside-the-role-grant-rejected config__s3.snapshot-follows-the-delivery-channel-to-its-new-bucket config__s3.snapshot-holds-each-recorded-bucket-with-its-versioning-state
Issue-Key: config__s3.config-bucket-logging-rule-marks-the-unlogged-bucket-non-compliant-and-the-logged-twin-compliant|_wait_for#18|AssertionError|raise AssertionError(f"{what} did not happen in time; last read {seen!r}")
Issue-Key: config__s3.config-replication-rule-grades-each-bucket-by-whether-its-replication-rule-is-enabled|_wait_for#16|AssertionError|raise AssertionError(f"{what} did not happen in time; last read {seen!r}")
Issue-Key: config__s3.delivery-channel-key-prefix-outside-the-role-grant-rejected|_wait#12|AssertionError|raise AssertionError(f"{what}: not reached within {timeout_s:.0f}s; last {value!r}")
Issue-Key: config__s3.snapshot-follows-the-delivery-channel-to-its-new-bucket|_wait#12|AssertionError|raise AssertionError(f"{what}: not reached within {timeout_s:.0f}s; last {value!r}")
Issue-Key: config__s3.snapshot-holds-each-recorded-bucket-with-its-versioning-state|run#18|AssertionError|assert isinstance(snapshot_id, str) and _SNAPSHOT_ID.fullmatch(snapshot_id), (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# AWS Config over S3: rules never evaluate, the delivery-channel writability probe never runs, and the snapshot id is not a UUID

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigRule

## Description
Three net-new root causes in the config service's S3-facing behaviour.

Cause 1 of 3: managed rules never produce a compliance evaluation for recorded S3 buckets.
AWS: once a managed rule (e.g. S3_BUCKET_LOGGING_ENABLED, S3_BUCKET_REPLICATION_ENABLED) is created and the recorder is on, Config evaluates each recorded bucket and GetComplianceDetailsByConfigRule / DescribeComplianceByConfigRule report COMPLIANT for a bucket that satisfies the rule and NON_COMPLIANT for one that does not. Smithy: PutConfigRule / GetComplianceDetailsByConfigRule / StartConfigRulesEvaluation; the evaluation itself is recorded behavior only.
Emulator: the compliance read stays (None, None) / (None, None, None) for the whole wait — no evaluation result is ever produced for any bucket.
Why: a client that gates on Config compliance can never observe a verdict; a non-compliant bucket is never flagged and a compliance dashboard stays empty.
Fix: the config handler's rule-evaluation engine and its evaluation store.
Traces: config__s3.config-bucket-logging-rule-marks-the-unlogged-bucket-non-compliant-and-the-logged-twin-compliant, config__s3.config-replication-rule-grades-each-bucket-by-whether-its-replication-rule-is-enabled.

Cause 2 of 3: PutDeliveryChannel never writes the writability probe object into the delivery bucket.
AWS: Config verifies a delivery channel by writing a probe object under the channel's s3BucketName/s3KeyPrefix as the Config delivery principal; when the role/bucket policy does not allow the write under the configured prefix the call is refused with InsufficientDeliveryPolicyException, and when it does the probe object appears in the bucket.
Emulator: no object appears in the bucket within the wait window (last listing empty), so neither the success nor the refusal path is exercised.
Why: a client that relies on PutDeliveryChannel validating the destination gets a channel that reports configured while nothing can be delivered, and a prefix outside the role's grant is accepted.
Fix: the PutDeliveryChannel handler — perform the delivery-principal probe write against S3 state and raise InsufficientDeliveryPolicyException when it is denied.
Traces: config__s3.delivery-channel-key-prefix-outside-the-role-grant-rejected, config__s3.snapshot-follows-the-delivery-channel-to-its-new-bucket.

Cause 3 of 3: DeliverConfigSnapshot returns a configSnapshotId that is not a lowercase UUID.
AWS: DeliverConfigSnapshotResponse.configSnapshotId is a lowercase UUID (8-4-4-4-12 hex), and the delivered snapshot object's key carries that same id. Smithy: DeliverConfigSnapshot returns configSnapshotId as a String; the UUID form is recorded behavior only.
Emulator: it returns the opaque token 'gclu9m1dauyr7535'.
Why: a client that parses or correlates the snapshot id (or locates the delivered object by it) fails on a value that is not in the documented shape.
Fix: the DeliverConfigSnapshot handler's id minting.
Traces: config__s3.snapshot-holds-each-recorded-bucket-with-its-versioning-state.

## Evidence
config-bucket-logging-rule-...: AssertionError: rule '<name>' grades the logged bucket COMPLIANT and the unlogged one NON_COMPLIANT did not happen in time; last read (None, None).
config-replication-rule-...: last read (None, None, None).
delivery-channel-key-prefix-outside-the-role-grant-rejected: AssertionError: Config's writability probe under the granted prefix: not reached within 30s; last [].
snapshot-follows-the-delivery-channel-to-its-new-bucket: AssertionError: Config's writability probe in the first bucket: not reached within 30s; last [].
snapshot-holds-each-recorded-bucket-with-its-versioning-state: AssertionError: DeliverConfigSnapshot returned 'gclu9m1dauyr7535', not a lowercase UUID.

## Steps to Reproduce
1. Turn on the configuration recorder, create two S3 buckets (one with logging/replication enabled, one without) and create the corresponding managed Config rule; poll GetComplianceDetailsByConfigRule and observe no evaluation ever arrives.
2. Call PutDeliveryChannel with an s3KeyPrefix outside the delivery role's grant and list the bucket: no probe object is written and the call is not refused.
3. Call DeliverConfigSnapshot and inspect configSnapshotId.
