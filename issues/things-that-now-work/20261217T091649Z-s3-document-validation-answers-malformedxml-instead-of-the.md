Issue-Source: trace-sweep-divergence
Issue-Trace: s3-accelerate-request-payment-logging-tagging-and-default-class-settings
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-accelerate-request-payment-logging-tagging-and-default-class-settings s3-bucket-default-storage-class-applies-to-new-writes s3-bucket-default-storage-class-refuses-classes-outside-its-two-values s3-bucket-settings s3-bucket-settings-2 s3-bucket-settings-defaults-and-closed-enums s3-bucket-settings-torrents-tag-deletes-and-missing-keys s3-configuration-deletes-and-low-coverage-writes s3-default-storage-class-and-ownership s3-default-storage-class-and-ownership-2 s3-acl-documents s3-acl-documents-2 s3-acl-documents-as-returned s3-complete-multipart-unknown-upload-id-body-forms s3-conditional-deletes s3-acls-and-ownership-2 s3-bucket-policy-missing-resource-element s3-bucket-policy-refusals-and-explicit-deny-on-a-prefix s3-cfoac-oac-grant-policy-document-mistakes s3-policies-1 s3-policies-2 s3-policies-3 s3-policies-4 s3-cors-documents-and-origin-reads s3-cors-rule-methods-wildcards-ids-and-counts s3-cors-rules-1
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutBucketDefaultStorageClass|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutBucketDefaultStorageClass|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|PutBucketDefaultStorageClass|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketDefaultStorageClass|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObjectAcl|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketAcl|4xx->4xx|$.Error.Code
Issue-Key: s3|PutObjectAcl|4xx->4xx|$.Error.Message
Issue-Key: s3|PutBucketAccelerateConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketAccelerateConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.Code
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.Message
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.UploadId
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|status
Issue-Key: s3|DeleteObjects|4xx->5xx|$.Error.Code
Issue-Key: s3|DeleteObjects|4xx->5xx|$.Error.Message
Issue-Key: s3|DeleteObjects|4xx->5xx|status
Issue-Key: s3|PutBucketAcl|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutBucketPolicy|4xx->4xx|$.Error.Detail
Issue-Key: s3|PutBucketCors|2xx->4xx|$
Issue-Key: s3|PutBucketCors|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# s3 document validation answers MalformedXML instead of the element-specific AWS refusal

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketDefaultStorageClass

## Description
Ten net-new causes, one fault: for XML request documents the emulator reports a single generic schema failure (or the wrong domain error) where AWS distinguishes a schema failure from a semantically invalid element and names the element. S3's errors are not modeled in Smithy, so each AWS side is recorded behavior only; enum value sets are cited from the model. Messages below are fixed text except interpolated names/values from the submitted document.

Cause 1 of 10: PutBucketDefaultStorageClass with a class outside the two it accepts. AWS: 400 'InvalidArgument', 'The storage class specified is not valid for default storage class configuration.', ArgumentName 'StorageClass', ArgumentValue the submitted class (the StorageClass enum is wider than this operation's accepted subset). Emulator: 400 'MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema'. Fix: PutBucketDefaultStorageClass validation. Traces: s3-accelerate-request-payment-logging-tagging-and-default-class-settings#task#17 (+9 steps).

Cause 2 of 10: PutObjectAcl with a structurally bad AccessControlPolicy. AWS: 400 'MalformedACLError'. Emulator: 400 'MalformedXML'. Fix: PutObjectAcl ACL-document parsing. Traces: s3-acl-documents#task#10 (+1 step).

Cause 3 of 10: PutBucketAcl, same document class. AWS: MalformedACLError; emulator: MalformedXML. Fix: PutBucketAcl ACL parsing. Traces: s3-acl-documents#task#16.

Cause 4 of 10: PutObjectAcl with a bad ACL document on a bucket whose ownership disallows ACLs. AWS: 400 MalformedACLError with the schema sentence — the document is parsed before the bucket's ACL policy is consulted. Emulator: 400 'AccessControlListNotSupported', 'The bucket does not allow ACLs'. Fix: PutObjectAcl check ordering. Traces: s3-acl-documents-as-returned#task#31.

Cause 5 of 10: PutBucketAccelerateConfiguration whose document omits the Status element. AWS: 400 'IllegalAccelerateConfigurationException', 'The Accelerate element must be specified'. Emulator: 400 MalformedXML. Fix: PutBucketAccelerateConfiguration validation. Traces: s3-configuration-deletes-and-low-coverage-writes#task#41.

Cause 6 of 10: CompleteMultipartUpload for an unknown uploadId with an unusual body. AWS: 404 'NoSuchUpload', 'The specified upload does not exist. The upload ID may be invalid, or the upload may have been aborted or completed.', <UploadId> the submitted id — the upload is resolved before the body is schema-checked. Emulator: 400 MalformedXML. Status diverges 404 -> 400. Fix: CompleteMultipartUpload check ordering. Traces: s3-complete-multipart-unknown-upload-id-body-forms#task#5 (+1 step).

Cause 7 of 10: DeleteObjects whose Delete document is malformed while an unimplemented header is also present. AWS: 400 MalformedXML. Emulator: 501 'NotImplemented', 'A header you provided implies functionality that is not implemented'. Status diverges 400 -> 501. Fix: DeleteObjects validation ordering. Traces: s3-conditional-deletes#task#20 (+3 steps).

Cause 8 of 10: PutBucketAcl with an invalid grantee id. AWS names the element in ArgumentName as 'id'. Emulator: 'CanonicalUser/ID' — an emulator-authored path, not AWS's element name. Fix: PutBucketAcl grantee validation. Traces: s3-acls-and-ownership-2#task#13.

Cause 9 of 10: PutBucketPolicy whose statement omits Resource. AWS: <Detail> 'Statement "NO_ID-0" is missing "Resource" element' — fixed text around the statement's id (or the NO_ID-<index> placeholder AWS mints when the statement has no Sid). Emulator: 'Action "s3:GetObject" in Statement ""' — a different defect, reported against a different statement member. Fix: PutBucketPolicy policy validation. Traces: s3-bucket-policy-missing-resource-element#task#2 (+13 steps).

Cause 10 of 10: PutBucketCors whose rule carries a negative MaxAgeSeconds. AWS accepts it: 200 with an empty body. Emulator refuses 400 'InvalidRequest', 'The MaxAgeSeconds of a CORS rule should not be negative.' — a rule AWS does not enforce. Fix: PutBucketCors validation. Traces: s3-cors-documents-and-origin-reads#task#20 (+3 steps).

Why: a client cannot tell a malformed document from a rejected value, so it retries an unchanged document (cause 10 it cannot store a configuration AWS accepts at all), and tooling that keys on MalformedACLError / IllegalAccelerateConfigurationException / NoSuchUpload never matches.

## Evidence
Ten mismatch clusters (expected -> actual):
1. s3-accelerate-request-payment-logging-tagging-and-default-class-settings#task#17: InvalidArgument + ArgumentName 'StorageClass'/ArgumentValue -> MalformedXML, members absent (10 steps).
2. s3-acl-documents#task#10 PutObjectAcl: MalformedACLError -> MalformedXML.
3. s3-acl-documents#task#16 PutBucketAcl: MalformedACLError -> MalformedXML.
4. s3-acl-documents-as-returned#task#31: MalformedACLError/schema sentence -> AccessControlListNotSupported/'The bucket does not allow ACLs'.
5. s3-configuration-deletes-and-low-coverage-writes#task#41: IllegalAccelerateConfigurationException/'The Accelerate element must be specified' -> MalformedXML.
6. s3-complete-multipart-unknown-upload-id-body-forms#task#5: 404 NoSuchUpload + UploadId -> 400 MalformedXML.
7. s3-conditional-deletes#task#20: 400 MalformedXML -> 501 NotImplemented.
8. s3-acls-and-ownership-2#task#13: ArgumentName 'id' -> 'CanonicalUser/ID'.
9. s3-bucket-policy-missing-resource-element#task#2: Detail 'Statement "NO_ID-0" is missing "Resource" element' -> 'Action "s3:GetObject" in Statement ""' (14 steps).
10. s3-cors-documents-and-origin-reads#task#20: 200 empty body -> 400 InvalidRequest MaxAgeSeconds sentence (4 steps).

## Steps to Reproduce
Replay the listed fixture steps and compare status/Code/Message with the recorded AWS response. Equivalently: PUT a bucket ACL with a malformed AccessControlPolicy (expect MalformedACLError), or PUT a CORS configuration with MaxAgeSeconds -1 (expect 200).
