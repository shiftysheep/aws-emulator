Issue-Source: trace-sweep-divergence
Issue-Trace: s3-conditional-deletes
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-conditional-deletes s3-conditional-deletes-versions-and-batches s3-copy-object-future-modified-and-unmodified-since s3-copy-source-and-destination-conditions s3-customer-key-copy-source-and-destination-headers s3-customer-key-part-headers-and-copy-algorithm s3-part-copy-ranges-and-source-conditions s3-copy-object-unquoted-if-none-match s3-conditions-with-overrides-parts-and-writes s3-wire-mutations-3
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|DeleteObject|4xx->4xx|$.Error.Code
Issue-Key: s3|DeleteObject|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteObject|4xx->4xx|status
Issue-Key: s3|CopyObject|2xx->4xx|$.CopyObjectResult
Issue-Key: s3|CopyObject|2xx->4xx|$headers.x-amz-server-side-encryption
Issue-Key: s3|CopyObject|2xx->4xx|status
Issue-Key: s3|UploadPartCopy|2xx->4xx|$.CopyPartResult
Issue-Key: s3|UploadPartCopy|2xx->4xx|$headers.x-amz-server-side-encryption
Issue-Key: s3|UploadPartCopy|2xx->4xx|status
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Condition
Issue-Key: s3|GetObject|3xx->3xx|$headers.content-disposition
Issue-Key: s3|GetObject|3xx->3xx|$headers.expires
Issue-Key: s3|HeadObject|3xx->3xx|$headers.x-amz-mp-parts-count
Issue-Key: s3|HeadObject|3xx->3xx|$headers.content-language
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Error.Code
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Error.Message
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Error[Key="e5.txt"]
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Error[Key="gone.txt"].Code
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Error[Key="gone.txt"].Message
Issue-Related: 20261102T111455Z-s3-refusal-envelopes-omit-aws-contextual-error-members.md
Issue-Related: 20261217T091649Z-s3-accepts-requests-aws-refuses-ten-write-and.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# s3 conditional headers are mis-evaluated on reads, copies, deletes and 304 responses

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteObject

## Description
Ten net-new causes in one component: the precondition evaluator and the response builder for conditional requests. S3 models no errors, so each AWS side is recorded behavior only; the conditional members (IfMatch/IfNoneMatch and the x-amz-copy-source-* variants) are modeled header bindings.

Cause 1 of 10: DeleteObject with an If-Match that does not match the current ETag. AWS: 412 'PreconditionFailed', 'At least one of the pre-conditions you specified did not hold', <Condition> 'If-Match', content-type application/xml, and the object is NOT deleted. Emulator: 204 with an empty body and the delete is performed. Fix: DeleteObject precondition evaluation. Traces: s3-conditional-deletes#task#13 (+2 steps).

Cause 2 of 10: DeleteObject with an empty If-Match. AWS: 400 'InvalidArgument', 'The value provided for the If-Match query parameter cannot be empty for this API.', ArgumentName 'If-Match'. Emulator: 412 PreconditionFailed — it evaluates the empty value as a failed condition instead of refusing it. Fix: DeleteObject header validation before evaluation. Traces: s3-conditional-deletes#task#15 (+1 step).

Cause 3 of 10: CopyObject whose x-amz-copy-source-If-Unmodified-Since is in the future (condition holds). AWS: 200 with CopyObjectResult and x-amz-server-side-encryption AES256. Emulator: 412 PreconditionFailed — the comparison's sense is inverted for future dates. Fix: CopyObject source-condition evaluation. Traces: s3-copy-object-future-modified-and-unmodified-since#task#5 (+3 steps).

Cause 4 of 10: UploadPartCopy with source conditions that hold. AWS: 200 with CopyPartResult. Emulator: 412. Fix: UploadPartCopy source-condition evaluation. Traces: s3-copy-source-and-destination-conditions#task#32 (+1 step).

Cause 5 of 10: CopyObject refused on an unquoted x-amz-copy-source-If-None-Match. AWS reports <Condition> 'x-amz-copy-source-If-None-Match' — the header actually evaluated. Emulator reports 'x-amz-copy-source-If-Unmodified-Since'. Fix: the Condition member must name the failing header. Traces: s3-copy-object-unquoted-if-none-match#task#5.

Cause 6 of 10: GetObject answering 304 Not Modified with response-header overrides in the query. AWS still returns the overridden content-disposition and expires headers on the 304. Emulator omits both. Fix: GetObject 304 response builder. Traces: s3-conditions-with-overrides-parts-and-writes#task#8.

Cause 7 of 10: HeadObject answering 304 for a multipart object. AWS returns x-amz-mp-parts-count. Emulator omits it. Fix: HeadObject 304 response builder. Traces: s3-conditions-with-overrides-parts-and-writes#task#13.

Cause 8 of 10: HeadObject answering 304 for an object with Content-Language. AWS returns content-language. Emulator omits it. Fix: same builder. Traces: s3-wire-mutations-3#task#19.

Cause 9 of 10: DeleteObjects where a keyed delete carries an unimplemented form field. AWS reports that key's per-key error as 'NotImplemented', 'A form field you provided implies functionality that is not implemented'. Emulator reports 'PreconditionFailed', 'At least one of the pre-conditions you specified did not hold'. Fix: DeleteObjects per-key error construction. Traces: s3-conditional-deletes-versions-and-batches#task#14 (+1 step).

Cause 10 of 10: DeleteObjects where several keys carry that field. AWS emits one <Error> row per key with that Code/Message (keys and VersionIds from the request). Emulator emits no row for one key and no Code/Message for another. Fix: DeleteObjects result assembly. Traces: s3-conditional-deletes-versions-and-batches#task#15.

Why: cause 1 is data loss — a client using If-Match for optimistic concurrency reads 204 and believes it deleted the version it checked, while the emulator deleted whatever was current; causes 3 and 4 fail copies that AWS performs; causes 6-8 break 304 revalidation for clients that read metadata off the not-modified response; causes 9-10 make a batch delete look partially or wholly successful.

## Evidence
Ten mismatch clusters (expected -> actual):
1. s3-conditional-deletes#task#13 DeleteObject: 412 PreconditionFailed body -> 204 empty body (3 steps).
2. s3-conditional-deletes#task#15 DeleteObject: 400 InvalidArgument 'The value provided for the If-Match query parameter cannot be empty for this API.' + ArgumentName -> 412 PreconditionFailed.
3. s3-copy-object-future-modified-and-unmodified-since#task#5 CopyObject: 200 CopyObjectResult -> 412 (4 steps).
4. s3-copy-source-and-destination-conditions#task#32 UploadPartCopy: 200 CopyPartResult -> 412 (2 steps).
5. s3-copy-object-unquoted-if-none-match#task#5: Condition 'x-amz-copy-source-If-None-Match' -> 'x-amz-copy-source-If-Unmodified-Since'.
6. s3-conditions-with-overrides-parts-and-writes#task#8 GetObject 304: content-disposition and expires absent.
7. ...#task#13 HeadObject 304: x-amz-mp-parts-count absent.
8. s3-wire-mutations-3#task#19 HeadObject 304: content-language absent.
9. s3-conditional-deletes-versions-and-batches#task#14 DeleteObjects: per-key Code NotImplemented -> PreconditionFailed (2 steps).
10. ...#task#15 DeleteObjects: Error row for one key missing, Code/Message None for another.

## Steps to Reproduce
Replay the listed steps. Equivalently: PUT an object, then DELETE it with If-Match set to a stale ETag — AWS answers 412 and keeps the object, the emulator answers 204 and deletes it; or COPY with x-amz-copy-source-if-unmodified-since set to a future date and observe 412 instead of 200.
