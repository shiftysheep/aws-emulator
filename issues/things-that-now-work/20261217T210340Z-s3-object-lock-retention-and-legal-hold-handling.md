Issue-Source: trace-sweep-divergence
Issue-Trace: s3-object-lock-date-forms-and-default-retention-values
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-object-lock-date-forms-and-default-retention-values s3-object-lock-governance-retention-and-legal-hold-documents s3-object-lock-governance-retention-and-legal-holds s3-object-lock-mode-and-date-header-pairs s3-object-lock-reads-2 s3-object-lock-retention-3 s3-object-lock-retention-4 s3-retention-and-legal-hold-without-object-lock s3-lock-reads-context-and-bypass-without-lock s3-write-header-refusal-order-adjacent-pairs
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|HeadObject|2xx->2xx|$headers.x-amz-object-lock-retain-until-date
Issue-Key: s3|PutObjectRetention|4xx->4xx|$.Error.Code
Issue-Key: s3|PutObjectRetention|4xx->4xx|$.Error.Message
Issue-Key: s3|GetObjectLegalHold|4xx->4xx|$.Error.Code
Issue-Key: s3|GetObjectLegalHold|4xx->4xx|$.Error.Message
Issue-Key: s3|GetObjectLegalHold|4xx->4xx|$.Error.Method
Issue-Key: s3|GetObjectLegalHold|4xx->4xx|$.Error.ResourceType
Issue-Key: s3|GetObjectLegalHold|4xx->4xx|$headers.x-amz-delete-marker
Issue-Key: s3|GetObjectLegalHold|4xx->4xx|$headers.x-amz-version-id
Issue-Key: s3|GetObjectLegalHold|4xx->4xx|status
Issue-Key: s3|DeleteObject|4xx->2xx|$.Error
Issue-Related: 20261217T091649Z-s3-accepts-requests-aws-refuses-ten-write-and.md
Issue-Related: 20261217T210340Z-s3-request-value-parse-failures-leak-validationexception-instead.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 object-lock retention and legal-hold handling diverges from AWS

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObjectLockConfiguration

## Description
6 causes on the Object Lock surface: the retain-until-date is re-rendered from the wrong value, the refusals drop their Argument members or use the wrong code, a delete marker is not recognised, and the bypass-governance header is accepted on a bucket with no lock configuration.

Cause 1 of 6 (HeadObject x-amz-object-lock-retain-until-date). AWS: recorded behavior only — the header echoes the retain-until date the object was written with, in the date-time form the write supplied (Smithy: ObjectLockRetainUntilDate is an httpHeader output member with timestampFormat date-time). Emulator: returns a different instant, rendered without the sub-second component. Why: a client comparing the retention deadline it set against the one reported sees a mismatch, so it cannot tell whether the lock took. Fix: the object-lock retention state store and the HeadObject header serializer. Traces: s3-object-lock-date-forms-and-default-retention-values#task#10.

Cause 2 of 6 (PutObjectLockConfiguration with a zero Days). AWS: recorded behavior only — the 400 Error carries ArgumentName 'Days' and ArgumentValue the submitted value. Emulator: both members are absent. Fix: the ObjectLockConfiguration validator's error construction. Traces: s3-object-lock-date-forms-and-default-retention-values#task#21.

Cause 3 of 6 (PutObjectRetention with Mode and no RetainUntilDate). AWS: recorded behavior only — 400 Code 'MalformedXML', Message 'The XML you provided was not well-formed or did not validate against our published schema' (the document does not satisfy the schema). Emulator: 400 Code 'InvalidArgument', Message 'RetainUntilDate and Mode must both be supplied' — an emulator-authored sentence under the wrong code. Fix: the Retention document validator. Traces: s3-object-lock-governance-retention-and-legal-hold-documents#task#11.

Cause 4 of 6 (GetObjectLegalHold on a delete marker). AWS: recorded behavior only — 405 Code 'MethodNotAllowed', Message 'The specified method is not allowed against this resource.' (fixed text) with Error.Method 'GET' and Error.ResourceType 'DeleteMarker', plus response headers x-amz-delete-marker: true and x-amz-version-id for the marker. Emulator: 404 NoSuchKey 'The specified key does not exist.' with none of those. Why: the client cannot tell the latest version is a delete marker. Fix: the delete-marker branch of the object-lock read path. Traces: s3-object-lock-governance-retention-and-legal-holds#task#24.

Cause 5 of 6 (DeleteObject with x-amz-bypass-governance-retention on a bucket with no Object Lock). AWS: recorded behavior only — 400 Code 'InvalidArgument', Message 'x-amz-bypass-governance-retention is only applicable to Object Lock enabled buckets.' (fixed text) with ArgumentName 'x-amz-bypass-governance-retention', Content-Type application/xml. Emulator: 204 — the delete proceeds. Why: a request AWS refuses deletes data. Fix: DeleteObject's bypass-governance header check. Traces: s3-lock-reads-context-and-bypass-without-lock#task#22.

Cause 6 of 6 (CreateMultipartUpload refusal omits ArgumentName). AWS: recorded behavior only — the 400 Error carries ArgumentName 'x-amz-server-side-encryption'. Emulator: the member is absent. Fix: the CreateMultipartUpload header-refusal serializer. Traces: s3-lock-reads-context-and-bypass-without-lock#task#15.

## Evidence
Representative: HeadObject on an object written with a retain-until date — expected x-amz-object-lock-retain-until-date echoing the written date-time with its sub-second component; got a different instant rendered without it. The bundle also shows missing ArgumentName/ArgumentValue on two refusals, InvalidArgument in place of MalformedXML, 404 NoSuchKey in place of 405 MethodNotAllowed with Method/ResourceType and the delete-marker headers, and a 204 delete where 400 InvalidArgument is recorded.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-object-lock-date-forms-and-default-retention-values#task#10 and the five fixture#step pairs in trace_ids; assert x-amz-object-lock-retain-until-date, the recorded status and Error.Code/Message, and Error.ArgumentName/ArgumentValue/Method/ResourceType plus x-amz-delete-marker/x-amz-version-id.
