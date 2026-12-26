Issue-Source: trace-sweep-divergence
Issue-Trace: s3-empty-token-annotation-role-and-encryption-root
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-empty-token-annotation-role-and-encryption-root s3-metadata-role-and-sse-forms s3-metadata-configuration-error-codes s3-metadata-encryption-key-forms s3-low-coverage-deletes-torrents-and-tag-sets
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|UpdateBucketMetadataAnnotationTableConfiguration|4xx->4xx|status
Issue-Key: s3|UpdateBucketMetadataJournalTableConfiguration|4xx->4xx|$.Error.BucketName
Issue-Key: s3|UpdateBucketMetadataJournalTableConfiguration|4xx->4xx|status
Issue-Key: s3|UpdateBucketMetadataInventoryTableConfiguration|4xx->4xx|$.Error.BucketName
Issue-Key: s3|UpdateBucketMetadataInventoryTableConfiguration|4xx->4xx|status
Issue-Key: s3|UpdateBucketMetadataAnnotationTableConfiguration|4xx->4xx|$.Error.BucketName
Issue-Key: s3|CreateBucketMetadataConfiguration|4xx->4xx|status
Issue-Key: s3|DeleteBucketMetricsConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|DeleteBucketMetricsConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteBucketMetricsConfiguration|4xx->4xx|status
Issue-Related: 20261217T210340Z-s3-request-value-parse-failures-leak-validationexception-instead.md
Issue-Related: 20261217T210340Z-s3-schema-validation-preempts-the-semantic-refusal-aws.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 bucket metadata configuration operations answer the wrong status identity

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateBucketMetadataAnnotationTableConfiguration

## Description
10 causes on the bucket metadata-configuration surface (and one neighbouring configuration delete). The handlers resolve the configuration's existence and its table's lifecycle status before validating the request, so a request-shape refusal is reported as a state refusal and vice versa, and the emulator substitutes its own sentences for AWS's.

Cause 1 of 10 (malformed Role ARN). AWS: recorded behavior only — 400 Code 'InvalidRequest', Message 'The specified Role ARN isn\'t valid. Role ARNs must be in this format: "arn:<partition>:iam::<account-id>:role/<role-name>".' — the whole sentence including the format template is fixed text. Emulator: 404 Code 'MetadataConfigurationNotFound', Message 'The metadata configuration was not found'. Fix: validate the Role ARN before resolving the configuration. Traces: s3-empty-token-annotation-role-and-encryption-root#task#13.

Cause 2 of 10 (CreateBucketMetadataConfiguration RecordExpiration). AWS: recorded behavior only — 400 InvalidRequest with the short Message 'Request invalid'. Emulator: emits its own long remediation sentence about the Days value. Why: an error message is a requirement; the client sees text AWS never sends. Fix: the metadata-configuration validator's message. Traces: s3-metadata-configuration-error-codes#task#16.

Cause 3 of 10 (UpdateBucketMetadataJournalTableConfiguration with no configuration present). AWS: 404 Code 'MetadataConfigurationNotFound', Message 'The metadata configuration was not found' with Error.BucketName set to the requested bucket. Emulator: 400 InvalidRequest with an emulator-authored sentence about waiting for the journal table to become ACTIVE. Fix: the not-found path, before any table-status check. Traces: s3-metadata-configuration-error-codes#task#22.

Cause 4 of 10 (UpdateBucketMetadataInventoryTableConfiguration, same case). AWS/Emulator: as cause 3. Fix: same. Traces: s3-metadata-configuration-error-codes#task#26.

Cause 5 of 10 (UpdateBucketMetadataAnnotationTableConfiguration, same case). AWS/Emulator: as cause 3. Fix: same. Traces: s3-metadata-configuration-error-codes#task#30.

Cause 6 of 10 (CreateBucketMetadataConfiguration, invalid KMS ARN on a bucket that already has a configuration). AWS: 400 InvalidRequest "The specified KMS key ARN isn't valid. Double-check the format of your KMS key ARN, and then try again.". Emulator: 409 Code 'MetadataConfigurationAlreadyExists', Message 'The metadata configuration already exists' — the conflict check runs first. Fix: validate the request before the conflict check. Traces: s3-metadata-encryption-key-forms#task#9.

Cause 7 of 10 (UpdateBucketMetadataInventoryTableConfiguration, invalid KMS ARN). AWS: the same KMS-ARN sentence. Emulator: the journal-table-status sentence. Fix: as cause 6, on the inventory-table update path. Traces: s3-metadata-encryption-key-forms#task#12.

Cause 8 of 10 (unauthorized annotation-table update). AWS: 403 Code 'AccessDenied', Message 'Access Denied' (fixed text). Emulator: 404 MetadataConfigurationNotFound. Why: the client cannot distinguish an authorization failure from a missing configuration, and 403 is the status its retry/escalation logic keys on. Fix: the authorization gate must precede the configuration lookup. Traces: s3-metadata-role-and-sse-forms#task#4.

Cause 9 of 10 (sseAlgorithm AES256 combined with KmsKeyArn). AWS: 400 InvalidRequest, Message 'When sseAlgorithm is set to "AES256", you can\'t specify a value for KmsKeyArn. Either set sseAlgorithm to "aws:kms", or remove the KmsKeyArn value, and then try again.' — fixed text. Emulator: 404 MetadataConfigurationNotFound. Fix: validate the encryption pair before the configuration lookup. Traces: s3-metadata-role-and-sse-forms#task#13.

Cause 10 of 10 (DeleteBucketMetricsConfiguration with an invalid id). AWS: recorded behavior only — 400 Code 'InvalidConfigurationId', Message 'The specified configuration id is invalid.' (fixed text). Emulator: 404 Code 'NoSuchConfiguration', Message 'The specified configuration does not exist.'. Why: an id that cannot be valid is reported as absent, so a client treats a permanent input error as a transient miss. Fix: DeleteBucketMetricsConfiguration's id validation. Traces: s3-low-coverage-deletes-torrents-and-tag-sets#task#19.

## Evidence
Representative: UpdateBucketMetadataAnnotationTableConfiguration with a malformed Role ARN — expected 400 InvalidRequest with AWS's Role-ARN format sentence; got 404 MetadataConfigurationNotFound 'The metadata configuration was not found'. The bundle also shows 400-for-404 inversions on three Update* operations (which additionally drop Error.BucketName), 409 MetadataConfigurationAlreadyExists in place of the KMS-ARN refusal, 404 in place of 403 AccessDenied, and 404 NoSuchConfiguration in place of 400 InvalidConfigurationId.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-empty-token-annotation-role-and-encryption-root#task#13 and the nine fixture#step pairs in trace_ids; assert the recorded status, Error.Code, Error.Message and Error.BucketName.
