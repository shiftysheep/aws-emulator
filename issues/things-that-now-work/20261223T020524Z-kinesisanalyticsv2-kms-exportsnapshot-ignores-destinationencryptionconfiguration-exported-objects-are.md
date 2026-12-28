Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesisanalyticsv2__kms.snapshot-export-under-a-customer-managed-key-encrypts-every-exported-object
Issue-Key: kinesisanalyticsv2__kms.snapshot-export-under-a-customer-managed-key-encrypts-every-exported-object|run#51|AssertionError|assert not wrong, f"{len(wrong)} of {len(keys)} exported objects are not under the key: {wrong!r}"
Issue-Finder-Service: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Trace-Services: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523 com.amazonaws.kms#TrentService
Issue-Commit: f02388c3a3a88528b2563bb13ac39bc2bcd99551

# kinesisanalyticsv2__kms: ExportSnapshot ignores DestinationEncryptionConfiguration — exported objects are written with SSE-S3 (AES256) instead of the requested customer-managed KMS key

> _Note: this issue was identified against the code base at commit `f02388c3a3a88528b2563bb13ac39bc2bcd99551`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportSnapshot

## Description
Cause 1 of 1: a snapshot export requested with a customer-managed KMS key writes its objects under S3-managed encryption instead of that key, even though the operation echoes the requested configuration back.
AWS: Smithy ExportSnapshot's ExportDestinationConfiguration.DestinationEncryptionConfiguration targets SnapshotEncryptionConfiguration {KeyType (required, enum), KeyId (@length 1..2048, 'The KMS key used for encryption. KeyId is used only when KeyType is CUSTOMER_MANAGED_KEY')} and is documented "The encryption configuration of the exported snapshot data. If you don't specify this parameter, Managed Service for Apache Flink uses a key of type AWS_OWNED_KEY. If you specify a KMS key, you must specify the key ARN." The effect on the written objects is recorded behavior only: when DestinationEncryptionConfiguration is {KeyType: CUSTOMER_MANAGED_KEY, KeyId: <key arn>}, EVERY object the export writes under the reported ExportedPrefix heads back with ServerSideEncryption 'aws:kms' and SSEKMSKeyId equal to that key ARN, and the `_metadata` object reads back non-empty through that key.
Emulator: the operation settles SUCCESSFUL and DescribeSnapshotOperation echoes DestinationEncryptionConfigurationDescription {KeyType: CUSTOMER_MANAGED_KEY, KeyId: <key arn>} faithfully, but the object actually written under ExportedPrefix heads back with ServerSideEncryption 'AES256' and no SSEKMSKeyId — the export writes with the bucket's default S3-managed encryption and the requested KMS key is never used. The configuration is therefore recorded in the operation's description only, with no effect on the destination write.
Why: the whole point of specifying a CMK on an export is that the exported state is protected by a key the customer controls and can revoke or audit. A client that proves to an auditor that every exported object is encrypted under its own CMK, that relies on the key's grants/policy to gate who can read the savepoint, or that expects reads to fail once the key is disabled, gets objects readable by anyone with plain s3:GetObject — a silent downgrade of encryption-at-rest reported as success.
Fix: the ExportSnapshot handler's destination write must apply the requested DestinationEncryptionConfiguration to every object it puts under ExportedPrefix (SSE-KMS with the given key ARN when KeyType is CUSTOMER_MANAGED_KEY), rather than only echoing it into the snapshot-operation state.
Traces: kinesisanalyticsv2__kms.snapshot-export-under-a-customer-managed-key-encrypts-every-exported-object.

Not covered by the open issue 20261222T191105Z-kinesisanalyticsv2-kms-2-causes-a-running-application-s.md: its export cause is that NO objects were written at all (its replay key is the `any(... == "_metadata")` assertion), and the check has now advanced past that assertion to the per-object encryption headers.

## Evidence
ExportSnapshot of a READY snapshot of a RUNNING FLINK-1_20 application (ApplicationSnapshotConfiguration {SnapshotsEnabled: true, SnapshotMode: ENHANCED_SNAPSHOTS}) with ExportDestinationConfiguration {DestinationType: S3, ExportRoleArn: <role>, DestinationEncryptionConfiguration: {KeyType: CUSTOMER_MANAGED_KEY, KeyId: <cmk arn>}, DestinationS3PrefixLocation: {BucketARN: <bucket arn>, KeyPrefix: <prefix>}}: DescribeSnapshotOperation reads SnapshotOperationStatus SUCCESSFUL and DestinationEncryptionConfigurationDescription equal to the requested {KeyType: CUSTOMER_MANAGED_KEY, KeyId: <cmk arn>}, and one object is listable under ExportedPrefix. HeadObject on it reports (ServerSideEncryption, SSEKMSKeyId) = ('AES256', None); expected ('aws:kms', '<cmk arn>') for that object and for every other object under the prefix — '1 of 1 exported objects are not under the key'. The bucket, prefix, exported-prefix segment and key ARN above are this run's values filling the template; the divergence is the encryption pair itself.

## Steps to Reproduce
Replay the listed kinesisanalyticsv2__kms behavioral check against the emulator. In outline: create a KMS customer-managed key and an S3 bucket in the same account/region; create a FLINK-1_20 application with ApplicationSnapshotConfiguration {SnapshotsEnabled: true, SnapshotMode: ENHANCED_SNAPSHOTS}; StartApplication and wait for RUNNING; CreateSnapshot and poll until READY; call ExportSnapshot with DestinationEncryptionConfiguration {KeyType: CUSTOMER_MANAGED_KEY, KeyId: <key arn>} and a DestinationS3PrefixLocation in that bucket; poll DescribeSnapshotOperation to SUCCESSFUL; then ListObjectsV2 under the reported ExportedPrefix and HeadObject each key — every one must report ServerSideEncryption 'aws:kms' and SSEKMSKeyId equal to the requested key ARN, and GetObject of the `_metadata` key must return a non-empty body.
