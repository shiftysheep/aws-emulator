Issue-Source: trace-sweep-divergence
Issue-Trace: s3-default-encryption-rule-elements
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-default-encryption-rule-elements s3-inventory-required-unknown-and-encryption-elements s3-object-lock-governance-retention-and-legal-hold-documents s3-object-tag-set-limits-header-and-directive s3-ownership-controls-and-acl-document-shapes s3-tagging-and-annotations-3 s3-unconfigured-bucket-subresources-and-empty-notifications s3-lifecycle-size-flag-header-case-and-website-codes s3-website-and-cors-empty-doubled-and-unknown-elements s3-website-blank-host-name-refusals s3-website-document-schema-and-limits s3-website-index-error-and-redirect-all-documents s3-website-redirect-host-elements-and-codes s3-website-routing-rule-redirect-and-condition-values s3-website-routing-rule-status-code-ranges s3-lifecycle-object-size-and-and-filter-bounds s3-lifecycle-object-size-filter-value-bounds s3-lifecycle-transition-pairs-and-filter-descriptions s3-metadata-configuration-error-codes s3-metadata-encryption-key-forms
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutBucketEncryption|4xx->2xx|$
Issue-Key: s3|PutBucketEncryption|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketEncryption|4xx->2xx|status
Issue-Key: s3|PutBucketInventoryConfiguration|4xx->2xx|$
Issue-Key: s3|PutBucketInventoryConfiguration|4xx->2xx|$headers.content-length
Issue-Key: s3|PutBucketInventoryConfiguration|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketInventoryConfiguration|4xx->2xx|status
Issue-Key: s3|PutObjectRetention|4xx->2xx|$.Error
Issue-Key: s3|PutObjectRetention|4xx->2xx|$headers.content-type
Issue-Key: s3|PutObjectRetention|4xx->2xx|status
Issue-Key: s3|PutObjectTagging|4xx->2xx|$
Issue-Key: s3|PutObjectTagging|4xx->2xx|$headers.content-type
Issue-Key: s3|PutObjectTagging|4xx->2xx|status
Issue-Key: s3|PutBucketOwnershipControls|4xx->2xx|$
Issue-Key: s3|PutBucketOwnershipControls|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketOwnershipControls|4xx->2xx|status
Issue-Key: s3|PutBucketTagging|4xx->2xx|$
Issue-Key: s3|PutBucketTagging|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketTagging|4xx->2xx|status
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->2xx|$
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->2xx|status
Issue-Key: s3|PutBucketWebsite|4xx->2xx|$
Issue-Key: s3|PutBucketWebsite|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketWebsite|4xx->2xx|status
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->2xx|$
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->2xx|status
Issue-Key: s3|CreateBucketMetadataConfiguration|4xx->2xx|$
Issue-Key: s3|CreateBucketMetadataConfiguration|4xx->2xx|$headers.content-type
Issue-Key: s3|CreateBucketMetadataConfiguration|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 write and configuration operations accept documents AWS refuses

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketEncryption

## Description
10 causes. Each of these write/configuration operations stores a document that AWS refuses, answering the operation's success status with an empty body instead of a 400 <Error>. The shared fault is that the request-document validator for these subresources is absent: the document is deserialized far enough to persist and never schema- or bounds-checked. Related open issue '20261217T091649Z-s3-accepts-requests-aws-refuses-ten-write-and.md' names a different ten validations; none of the clusters below carry its replay key.

Cause 1 of 10 (PutBucketEncryption). AWS: recorded behavior only — 400, Content-Type application/xml, Code 'MalformedXML', Message 'The XML you provided was not well-formed or did not validate against our published schema' (fixed text; no variable part). Emulator: 200, empty body, no content-type. Why: the client believes default encryption is configured; a later GetBucketEncryption serves a document AWS would never have stored. Fix: PutBucketEncryption's document validation. Traces: s3-default-encryption-rule-elements#task#4.

Cause 2 of 10 (PutBucketInventoryConfiguration). AWS: recorded behavior only — 400 MalformedXML (same fixed sentence), application/xml. Emulator: 204, empty body. Fix: PutBucketInventoryConfiguration's document validation. Traces: s3-inventory-required-unknown-and-encryption-elements#task#11.

Cause 3 of 10 (PutObjectRetention). AWS: recorded behavior only — 400 MalformedXML. Emulator: 200. Why: a retention the service rejected is recorded against the object, so a later delete is blocked by state AWS does not have. Fix: the Retention document validator. Traces: s3-object-lock-governance-retention-and-legal-hold-documents#task#14.

Cause 4 of 10 (PutObjectTagging). AWS: recorded behavior only — 400 MalformedXML. Emulator: 200. Fix: the Tagging document validator. Traces: s3-object-tag-set-limits-header-and-directive#task#13.

Cause 5 of 10 (PutBucketOwnershipControls). AWS: recorded behavior only — 400 MalformedXML. Emulator: 200. Why: ownership controls govern whether ACLs are accepted at all, so an unvalidated document silently changes the bucket's ACL behavior. Fix: the OwnershipControls document validator. Traces: s3-ownership-controls-and-acl-document-shapes#task#8.

Cause 6 of 10 (PutBucketTagging). AWS: recorded behavior only — 400 MalformedXML. Emulator: 204. Fix: the bucket Tagging document validator. Traces: s3-tagging-and-annotations-3#task#11.

Cause 7 of 10 (PutBucketNotificationConfiguration). AWS: recorded behavior only — 400 MalformedXML. Emulator: 200. Fix: the NotificationConfiguration document validator. Traces: s3-unconfigured-bucket-subresources-and-empty-notifications#task#16.

Cause 8 of 10 (PutBucketWebsite with RedirectAllRequestsTo and no HostName). AWS: recorded behavior only — 400, Code 'InvalidRequest', Message 'A host name must be provided to redirect all requests (e.g. "example.com").' — the whole sentence is fixed text. Emulator: 200. Why: the bucket's website configuration is left in a state that cannot redirect. Fix: the WebsiteConfiguration validator. Traces: s3-lifecycle-size-flag-header-case-and-website-codes#task#11.

Cause 9 of 10 (PutBucketLifecycleConfiguration, ObjectSizeLessThan out of range). AWS: recorded behavior only — 400 InvalidRequest, Message "'ObjectSizeLessThan' should be between 1 and 1099511627776000." The element name and the two bounds are the fixed parts of the template; nothing is taken from the request. Emulator: 200. Fix: the lifecycle filter bounds check. Traces: s3-lifecycle-object-size-and-and-filter-bounds#task#7.

Cause 10 of 10 (CreateBucketMetadataConfiguration, malformed KMS key ARN). AWS: recorded behavior only — 400 InvalidRequest, Message "The specified KMS key ARN isn't valid. Double-check the format of your KMS key ARN, and then try again." (fixed text). Emulator: 200. Fix: the metadata-configuration encryption validator. Traces: s3-metadata-configuration-error-codes#task#15.

## Evidence
Representative: PutBucketEncryption with invalid rule elements — expected 400 with Content-Type application/xml and body {'Error': {'Code': 'MalformedXML', 'Message': 'The XML you provided was not well-formed or did not validate against our published schema', ...}}; got 200 with an empty body and no content-type. The other nine answer 200/204 with an empty body where the recording shows 400 MalformedXML or 400 InvalidRequest with the sentence quoted per cause.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run fixture s3-default-encryption-rule-elements step task#4 and the nine fixture#step pairs in trace_ids; for each, assert the recorded 4xx status, Content-Type application/xml and the recorded Error.Code/Error.Message instead of the emulator's success status.
