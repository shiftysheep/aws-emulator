Issue-Source: trace-sweep-divergence
Issue-Trace: s3-metadata-table-update-documents-and-id-configuration-filters
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-metadata-table-update-documents-and-id-configuration-filters
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|UpdateBucketMetadataJournalTableConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateBucketMetadataJournalTableConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|UpdateBucketMetadataJournalTableConfiguration|4xx->4xx|status
Issue-Key: s3|UpdateBucketMetadataInventoryTableConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateBucketMetadataInventoryTableConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|UpdateBucketMetadataInventoryTableConfiguration|4xx->4xx|status
Issue-Key: s3|UpdateBucketMetadataAnnotationTableConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateBucketMetadataAnnotationTableConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|UpdateBucketMetadataAnnotationTableConfiguration|4xx->4xx|status
Issue-Key: s3|PutBucketInventoryConfiguration|4xx->4xx|$.Error.Message
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3 metadata table configuration updates answer MetadataConfigurationNotFound instead of InvalidRequest

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateBucketMetadataJournalTableConfiguration

## Description
The bucket metadata-table configuration updates check for an existing configuration before validating the submitted document, so a malformed update answers a 404 'not found' where AWS answers a 400 'request invalid'; and the inventory-table ARN validation words its message with 'vendor' where AWS writes 'service'. 4 causes.

Cause 1 of 4: UpdateBucketMetadataJournalTableConfiguration with an invalid JournalTableConfiguration document.
  AWS: Smithy: UpdateBucketMetadataJournalTableConfiguration takes JournalTableConfiguration (@required, httpPayload) on PUT /{Bucket}?metadataJournalTable and models NO errors, so the refusal shape comes from the recording: 400 Error.Code 'InvalidRequest', Error.Message 'Request invalid' - fixed text, no variable part.
  Emulator: 404 Error.Code 'MetadataConfigurationNotFound', Error.Message 'The metadata configuration was not found' - the existence lookup precedes document validation.
  Why: the caller is told the configuration is absent (a state problem it cannot fix by changing the request) rather than that its document is invalid; 404 vs 400 also changes SDK retry classification.
  Fix: validate the payload document in the handler before looking the configuration up.
  Traces: s3-metadata-table-update-documents-and-id-configuration-filters#task#5

Cause 2 of 4: UpdateBucketMetadataInventoryTableConfiguration, same pattern.
  AWS: recording: 400 InvalidRequest 'Request invalid'.
  Emulator: 404 MetadataConfigurationNotFound 'The metadata configuration was not found'.
  Why: as cause 1.
  Fix: same ordering in the inventory-table handler.
  Traces: s3-metadata-table-update-documents-and-id-configuration-filters#task#11

Cause 3 of 4: UpdateBucketMetadataAnnotationTableConfiguration, same pattern.
  AWS: recording: 400 InvalidRequest 'Request invalid'.
  Emulator: 404 MetadataConfigurationNotFound 'The metadata configuration was not found'.
  Why: as cause 1.
  Fix: same ordering in the annotation-table handler.
  Traces: s3-metadata-table-update-documents-and-id-configuration-filters#task#17

Cause 4 of 4: PutBucketInventoryConfiguration refusing a destination bucket ARN whose service field is not s3.
  AWS: recording: 400 with Error.Message 'Bucket ARN must have the s3 service.' - fixed text; the word AWS uses for the third ARN field is 'service'.
  Emulator: 'Bucket ARN must have the s3 vendor.'
  Why: a message-matching client does not recognise the refusal, and 'vendor' is not AWS's name for that ARN field.
  Fix: the ARN validation message in the PutBucketInventoryConfiguration validation.
  Traces: s3-metadata-table-update-documents-and-id-configuration-filters#task#26

## Evidence
Replay clusters index 117,118,119,120 (service 's3', verdict 'mismatch', owned_by empty, stub_path empty).

UpdateBucketMetadataJournalTableConfiguration, s3-metadata-table-update-documents-and-id-configuration-filters#task#5: status expected 400, got 404; Code expected 'InvalidRequest', got 'MetadataConfigurationNotFound'; Message expected 'Request invalid', got 'The metadata configuration was not found'.
UpdateBucketMetadataInventoryTableConfiguration, ...#task#11: identical expected/actual pair.
UpdateBucketMetadataAnnotationTableConfiguration, ...#task#17: identical expected/actual pair.
PutBucketInventoryConfiguration, ...#task#26: $.Error.Message expected 'Bucket ARN must have the s3 service.', got 'Bucket ARN must have the s3 vendor.'

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture s3-metadata-table-update-documents-and-id-configuration-filters.
3. Compare steps task#5, task#11 and task#17 (each PUTs an invalid metadata-table configuration document to a bucket with no such configuration) and step task#26 (a destination bucket ARN whose service field is not s3).
