Issue-Source: trace-sweep-divergence
Issue-Trace: s3-bucket-name-documented-prefix-suffix-and-address-forms
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-bucket-name-documented-prefix-suffix-and-address-forms s3-bucket-name-suffix-separator-and-reserved-rules s3-create-bucket-tag-limits-directory-elements-and-name-heads s3-configuration-reads-of-invalid-bucket-names s3-bucket-name-syntax-1 s3-bucket-name-syntax-2 s3-bucket-name-syntax-against-header-and-location-checks s3-bucket-settings-torrents-tag-deletes-and-missing-keys s3-create-bucket-document-elements-and-tag-values s3-create-bucket-tags-and-configuration-errors s3-directory-bucket-configuration-order-and-session-modes s3-directory-bucket-create-3 s3-directory-bucket-create-4 s3-directory-bucket-header-refusals-and-missing-elements s3-directory-bucket-zone-and-configuration-elements s3-directory-bucket-zones-1 s3-directory-bucket-zones-2 s3-create-bucket-tags-and-config-3 s3-create-bucket-tags-and-config-4 s3-configuration-deletes-and-low-coverage-writes s3-low-coverage-deletes-torrents-and-tag-sets replication-destination-multi-region-key-status-outside-enum s3-website-blank-host-name-refusals s3-website-routing-rule-status-code-ranges
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|HeadBucket|4xx->4xx|status
Issue-Key: s3|GetBucketEncryption|4xx->4xx|$.Error.Code
Issue-Key: s3|GetBucketEncryption|4xx->4xx|$.Error.Message
Issue-Key: s3|GetBucketEncryption|4xx->4xx|$.Error.Method
Issue-Key: s3|GetBucketEncryption|4xx->4xx|$.Error.ResourceType
Issue-Key: s3|GetBucketEncryption|4xx->4xx|status
Issue-Key: s3|CreateBucket|4xx->4xx|$.Error.Code
Issue-Key: s3|CreateBucket|4xx->4xx|$.Error.Message
Issue-Key: s3|CreateBucket|4xx->4xx|$.Error.LocationConstraint
Issue-Key: s3|DeleteBucketInventoryConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|DeleteBucketInventoryConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteBucketInventoryConfiguration|4xx->4xx|status
Issue-Key: s3|DeleteBucketIntelligentTieringConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|DeleteBucketIntelligentTieringConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteBucketIntelligentTieringConfiguration|4xx->4xx|status
Issue-Key: s3|GetBucketReplication|4xx->2xx|$.Error
Issue-Key: s3|GetBucketReplication|4xx->2xx|status
Issue-Key: s3|PutBucketReplication|4xx->2xx|$
Issue-Key: s3|PutBucketReplication|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketReplication|4xx->2xx|status
Issue-Key: s3|GetBucketWebsite|4xx->2xx|$.Error
Issue-Key: s3|GetBucketWebsite|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# s3 bucket-scoped reads answer the wrong not-found or invalid-name verdict

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
HeadBucket

## Description
Ten net-new causes, one fault: bucket-scoped operations pick the wrong verdict between 'name is invalid', 'bucket/configuration does not exist', 'method not allowed' and 'no refusal at all'. S3 models no errors (CreateBucket models only BucketAlreadyExists/BucketAlreadyOwnedByYou), so each AWS side is recorded behavior only; messages are fixed text with the bucket name, location constraint, method and resource type interpolated from the request.

Cause 1 of 10: HeadBucket on a syntactically invalid bucket name. AWS: 400 (name validation precedes existence). Emulator: 404. Fix: HeadBucket name validation. Traces: s3-bucket-name-documented-prefix-suffix-and-address-forms#task#12 (+3 steps).

Cause 2 of 10: GetBucketEncryption addressed so that the method is not allowed for the resource. AWS: 405 'MethodNotAllowed', 'The specified method is not allowed against this resource.', <Method> the request method and <ResourceType> the subresource ('ENCRYPTION'). Emulator: 404 'NoSuchBucket', 'The specified bucket does not exist', both members absent. Fix: bucket subresource routing. Traces: s3-configuration-reads-of-invalid-bucket-names#task#9.

Cause 3 of 10: GetBucketEncryption on a well-formed but absent bucket. AWS: 404 NoSuchBucket 'The specified bucket does not exist'. Emulator: 400 'InvalidBucketName', 'The specified bucket is not valid.' — it rejects a name AWS accepts as syntactically valid. Fix: bucket-name validator. Traces: ...#task#12.

Cause 4 of 10: CreateBucket whose LocationConstraint names a region the endpoint does not serve. AWS: 400 'IllegalLocationConstraintException', 'The <region> location constraint is incompatible for the region specific endpoint this request was sent to.' Emulator: 400 'InvalidBucketName', 'The specified bucket is not valid.' Fix: CreateBucket location handling. Traces: s3-bucket-name-syntax-1#task#14 (+21 steps).

Cause 5 of 10: CreateBucket with tagging plus a cross-region LocationConstraint. AWS: 400 'InvalidLocationConstraint', 'The specified location-constraint is not valid with tagging in this region.', <LocationConstraint> the submitted region. Emulator: 400 IllegalLocationConstraintException with the endpoint sentence and no LocationConstraint member — the two location refusals are swapped. Fix: CreateBucket location/tagging validation. Traces: s3-create-bucket-document-elements-and-tag-values#task#12 (+5 steps).

Cause 6 of 10: DeleteBucketInventoryConfiguration with an id that is not a legal configuration id. AWS: 400 'InvalidConfigurationId', 'The specified configuration id is invalid.' Emulator: 404 'NoSuchConfiguration', 'The specified configuration does not exist.' Fix: inventory-configuration id validation. Traces: s3-configuration-deletes-and-low-coverage-writes#task#16.

Cause 7 of 10: DeleteBucketIntelligentTieringConfiguration, same. Fix: tiering-configuration id validation. Traces: ...#task#31 (+1 step).

Cause 8 of 10: GetBucketReplication on a bucket with no replication configuration. AWS: 404 'ReplicationConfigurationNotFoundError', 'The replication configuration was not found', <BucketName> the bucket. Emulator: 200. Fix: GetBucketReplication handler. Traces: replication-destination-multi-region-key-status-outside-enum#task#10.

Cause 9 of 10: PutBucketReplication whose Destination carries EncryptionConfiguration without SseKmsEncryptedObjects. AWS: 400 'InvalidRequest', 'SseKmsEncryptedObjects must be specified if EncryptionConfiguration is present.', content-type application/xml. Emulator: 200, stored. Fix: PutBucketReplication document validation. Traces: ...#task#9.

Cause 10 of 10: GetBucketWebsite on a bucket with no website configuration. AWS: 404 'NoSuchWebsiteConfiguration', 'The specified bucket does not have a website configuration', <BucketName>. Emulator: 200. Fix: GetBucketWebsite handler. Traces: s3-website-blank-host-name-refusals#task#5 (+1 step).

Why: these verdicts drive control flow. 404 vs 400 decides whether a client creates the bucket or fixes the name; NoSuchWebsiteConfiguration/ReplicationConfigurationNotFoundError are how tools detect 'not configured', so a 200 with no document makes them treat an unconfigured bucket as configured and skip the create.

## Evidence
Ten mismatch clusters (expected -> actual):
1. s3-bucket-name-documented-prefix-suffix-and-address-forms#task#12 HeadBucket: 400 -> 404 (4 steps).
2. s3-configuration-reads-of-invalid-bucket-names#task#9 GetBucketEncryption: 405 MethodNotAllowed + Method 'GET'/ResourceType 'ENCRYPTION' -> 404 NoSuchBucket.
3. ...#task#12: 404 NoSuchBucket -> 400 InvalidBucketName.
4. s3-bucket-name-syntax-1#task#14 CreateBucket: IllegalLocationConstraintException -> InvalidBucketName (22 steps).
5. s3-create-bucket-document-elements-and-tag-values#task#12: InvalidLocationConstraint + LocationConstraint -> IllegalLocationConstraintException (6 steps).
6. s3-configuration-deletes-and-low-coverage-writes#task#16: 400 InvalidConfigurationId -> 404 NoSuchConfiguration.
7. ...#task#31: same for intelligent tiering (2 steps).
8. replication-destination-multi-region-key-status-outside-enum#task#10 GetBucketReplication: 404 ReplicationConfigurationNotFoundError -> 200.
9. ...#task#9 PutBucketReplication: 400 InvalidRequest SseKmsEncryptedObjects -> 200.
10. s3-website-blank-host-name-refusals#task#5 GetBucketWebsite: 404 NoSuchWebsiteConfiguration -> 200 (2 steps).

## Steps to Reproduce
Replay the listed fixture steps and compare status/Code/Message. Equivalently: GET ?website on a fresh bucket (expect 404 NoSuchWebsiteConfiguration), or CreateBucket with LocationConstraint us-west-9 (expect IllegalLocationConstraintException).
