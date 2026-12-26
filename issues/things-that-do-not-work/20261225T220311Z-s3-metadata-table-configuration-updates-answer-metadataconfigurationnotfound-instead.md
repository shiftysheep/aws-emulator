Issue-Source: trace-sweep-divergence
Issue-Trace: s3-metadata-configuration-error-codes
Issue-Step: task#23
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-metadata-configuration-error-codes s3-metadata-encryption-key-forms s3-metadata-role-and-sse-forms
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|UpdateBucketMetadataJournalTableConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateBucketMetadataJournalTableConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|UpdateBucketMetadataInventoryTableConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateBucketMetadataInventoryTableConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|UpdateBucketMetadataAnnotationTableConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateBucketMetadataAnnotationTableConfiguration|4xx->4xx|$.Error.Message
Issue-Related: 20261217T210340Z-s3-bucket-metadata-configuration-operations-answer-the-wrong.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 2ee3d9702019ec4969c7215e1221dc5fc2f2545d

# s3 metadata table configuration updates answer MetadataConfigurationNotFound instead of validating the request document

> _Note: this issue was identified against the code base at commit `2ee3d9702019ec4969c7215e1221dc5fc2f2545d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateBucketMetadataJournalTableConfiguration

## Description
Three net-new wire causes, one shared fault: every `UpdateBucketMetadata*TableConfiguration` operation answers a state-dependent HTTP 404 `MetadataConfigurationNotFound` instead of refusing an invalid request document with HTTP 400 `InvalidRequest`. None of these clusters was reported with a stub_path or an owned_by in the replay report.

Cause 1 of 3: UpdateBucketMetadataJournalTableConfiguration with RecordExpiration=ENABLED and no Days value.
AWS: Smithy: UpdateBucketMetadataJournalTableConfiguration — PUT /{Bucket}?metadataJournalTable, input members Bucket (@httpLabel, @required) and JournalTableConfiguration (@httpPayload, @required, target JournalTableConfigurationUpdates); the operation declares no modeled errors, so S3's generic XML error document carries the refusal. Recorded behavior: a journal-table update whose RecordExpiration is ENABLED without a Days value is refused HTTP 400 with Code `InvalidRequest` and Message `When RecordExpiration is set to ENABLED, the Days value must be specified. This value must be a whole number from 7 to 2147483647. Specify a valid Days value, and then try again.` — that sentence is entirely fixed text for this error class (no request- or state-derived parts).
Emulator: HTTP 404 with Code `MetadataConfigurationNotFound` and Message `The metadata configuration was not found` (also entirely fixed text). The request document is never examined.
Why: a client that mis-fills the journal configuration is told the bucket has no metadata configuration at all. 404 is a "the thing is gone" answer that SDK retry/branching logic treats as a missing resource, so the caller re-runs creation rather than correcting the Days value, and the actionable validation sentence that names the offending member is never seen.
Fix: the UpdateBucketMetadataJournalTableConfiguration handler's ordering/validation — validate the JournalTableConfiguration payload (RecordExpiration/Days coupling) and raise InvalidRequest/400 before resolving the bucket's metadata-configuration state; and confirm the configuration written by CreateBucketMetadataConfiguration is actually persisted and found by the update path (either ordering or lost state produces this 404).
Traces: s3-metadata-configuration-error-codes#task#23.

Cause 2 of 3: UpdateBucketMetadataInventoryTableConfiguration with sseAlgorithm="aws:kms" and no KmsKeyArn.
AWS: Smithy: UpdateBucketMetadataInventoryTableConfiguration — PUT /{Bucket}?metadataInventoryTable, Bucket (@httpLabel, @required) + InventoryTableConfiguration (@httpPayload, @required, target InventoryTableConfigurationUpdates), no modeled errors. Recorded behavior: an inventory-table update whose encryption configuration sets sseAlgorithm to aws:kms without a KmsKeyArn is refused HTTP 400, Code `InvalidRequest`, Message `When sseAlgorithm is set to "aws:kms", you must specify a value for KmsKeyArn. Either set sseAlgorithm to "AES256", or specify the KmsKeyArn value, and then try again.` — fixed text for this error class.
Emulator: HTTP 404, Code `MetadataConfigurationNotFound`, Message `The metadata configuration was not found`.
Why: same as cause 1 — the SSE coupling rule is unenforced and the caller is misdirected to resource creation instead of to the missing KmsKeyArn, so an inventory table that should have been refused looks like a missing configuration.
Fix: the UpdateBucketMetadataInventoryTableConfiguration handler's payload validation (sseAlgorithm/KmsKeyArn coupling), ahead of the metadata-configuration lookup.
Traces: s3-metadata-encryption-key-forms#task#13, s3-metadata-role-and-sse-forms#task#16.

Cause 3 of 3: UpdateBucketMetadataAnnotationTableConfiguration with an invalid annotation-table document.
AWS: Smithy: UpdateBucketMetadataAnnotationTableConfiguration — PUT /{Bucket}?metadataAnnotationTable, Bucket (@httpLabel, @required) + AnnotationTableConfiguration (@httpPayload, @required, target AnnotationTableConfigurationUpdates), no modeled errors. Recorded behavior: the invalid annotation-table update is refused HTTP 400, Code `InvalidRequest`, Message `Request invalid` (fixed text, no variable parts).
Emulator: HTTP 404, Code `MetadataConfigurationNotFound`, Message `The metadata configuration was not found`.
Why: a 4xx class change (400 request-fault vs 404 missing-resource) on the same request; clients cannot distinguish a bad document from an absent configuration.
Fix: the UpdateBucketMetadataAnnotationTableConfiguration handler's payload validation, ahead of the metadata-configuration lookup.
Traces: s3-metadata-role-and-sse-forms#task#15.

Related but not covering: open issue 20261221T043001Z-s3-object-mutations-check-object-existence-before-validating.md describes the same ordering fault for object mutations, and 20261223T053450Z-s3-request-validation-misclassifies-errors-and-checks-them.md for general request validation; neither carries these three clusters' replay keys, so they do not close these.

## Evidence
Cause 1 — step s3-metadata-configuration-error-codes#task#23 (UpdateBucketMetadataJournalTableConfiguration). Expected: status 400, $.Error.Code='InvalidRequest', $.Error.Message='When RecordExpiration is set to ENABLED, the Days value must be specified. This value must be a whole number from 7 to 2147483647. Specify a valid Days value, and then try again.'. Actual: status 404, $.Error.Code='MetadataConfigurationNotFound', $.Error.Message='The metadata configuration was not found'.

Cause 2 — steps s3-metadata-encryption-key-forms#task#13 and s3-metadata-role-and-sse-forms#task#16 (UpdateBucketMetadataInventoryTableConfiguration). Expected: status 400, $.Error.Code='InvalidRequest', $.Error.Message='When sseAlgorithm is set to "aws:kms", you must specify a value for KmsKeyArn. Either set sseAlgorithm to "AES256", or specify the KmsKeyArn value, and then try again.'. Actual: status 404, $.Error.Code='MetadataConfigurationNotFound', $.Error.Message='The metadata configuration was not found'.

Cause 3 — step s3-metadata-role-and-sse-forms#task#15 (UpdateBucketMetadataAnnotationTableConfiguration). Expected: status 400, $.Error.Code='InvalidRequest', $.Error.Message='Request invalid'. Actual: status 404, $.Error.Code='MetadataConfigurationNotFound', $.Error.Message='The metadata configuration was not found'.

## Steps to Reproduce
1. CreateBucket, then CreateBucketMetadataConfiguration on that bucket (this step replays clean).
2. Cause 1: PUT /{bucket}?metadataJournalTable with a JournalTableConfiguration whose RecordExpiration.Expiration=ENABLED and no Days member. Emulator answers 404 MetadataConfigurationNotFound; AWS answers 400 InvalidRequest with the Days sentence.
3. Cause 2: PUT /{bucket}?metadataInventoryTable with an InventoryTableConfiguration whose EncryptionConfiguration.SseAlgorithm='aws:kms' and no KmsKeyArn. Emulator answers 404 MetadataConfigurationNotFound; AWS answers 400 InvalidRequest with the KmsKeyArn sentence.
4. Cause 3: PUT /{bucket}?metadataAnnotationTable with an invalid AnnotationTableConfiguration document. Emulator answers 404 MetadataConfigurationNotFound; AWS answers 400 InvalidRequest 'Request invalid'.
5. Replay fixtures s3-metadata-configuration-error-codes (task#23), s3-metadata-encryption-key-forms (task#13), s3-metadata-role-and-sse-forms (task#15, task#16).
