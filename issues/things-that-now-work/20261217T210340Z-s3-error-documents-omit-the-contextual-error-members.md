Issue-Source: trace-sweep-divergence
Issue-Trace: s3-copy-check-order-and-replaced-attributes
Issue-Step: task#37
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-copy-check-order-and-replaced-attributes s3-copy-conditions-and-part-copy-range-overflow s3-copy-source-conditions-directives-and-part-ranges s3-customer-key-part-copy-ranges-and-source-keys s3-part-copy-ranges-and-source-conditions s3-upload-part-copy-inverted-range s3-create-bucket-tags-and-config-3 s3-create-bucket-tags-and-name-edge-rules s3-list-buckets-bucket-region-values-and-order s3-update-object-encryption-flags-order-and-missing-objects s3-update-object-encryption-key-arns-and-documents s3-if-none-match-values-on-writes-and-completions
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CreateBucket|4xx->4xx|$.Error.TagKey
Issue-Key: s3|ListBuckets|4xx->4xx|$.Error.Message
Issue-Key: s3|CompleteMultipartUpload|5xx->5xx|$.Error.additionalMessage
Issue-Related: 20261102T111455Z-s3-refusal-envelopes-omit-aws-contextual-error-members.md
Issue-Related: 20261217T091649Z-s3-write-refusals-drop-the-contextual-members-aws.md
Issue-Related: 20261217T210340Z-s3-schema-validation-preempts-the-semantic-refusal-aws.md
Issue-Related: 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 error documents omit the contextual Error members AWS includes

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UploadPartCopy

## Description
6 causes. These refusals carry the right status but an <Error> element that is missing the contextual members AWS attaches, or a message whose variable part is filled from the wrong source. Related open issue '20261217T091649Z-s3-write-refusals-drop-the-contextual-members-aws.md' owns the clusters that carry its replay key; the six below do not.

Cause 1 of 6 (UploadPartCopy, inverted x-amz-copy-source-range). AWS: recorded behavior only — 400 whose Message is the form description 'The x-amz-copy-source-range value must be of the form bytes=first-last where first and last are the zero-based offsets of the first and last bytes to copy' (entirely fixed text), with ArgumentName 'x-amz-copy-source-range' and ArgumentValue the supplied range. Emulator: 'Range specified is not valid for source object of size: 11' — a size-based sentence that reports a different fault, and no Argument members. Why: the client is told the range is out of bounds when the range is syntactically inverted. Fix: UploadPartCopy's copy-source-range parser — a syntactic failure must be reported before the bounds check and must carry the Argument members. Traces: s3-copy-check-order-and-replaced-attributes#task#37.

Cause 2 of 6 (CreateBucket with an empty tag key). AWS: recorded behavior only — the 400 Error carries a TagKey member holding the offending key (empty in this request). Emulator: the member is absent. Why: a client reporting which tag failed has nothing to name. Fix: the CreateBucket tag-validation error serializer. Traces: s3-create-bucket-tags-and-config-3#task#8.

Cause 3 of 6 (ListBuckets with bucket-region). AWS: recorded behavior only — 400 whose Message is 'Requests with bucket-region specified must be made to the corresponding regional endpoint' (fixed text) with ArgumentName 'bucket-region'. Emulator: 'The continuation token provided is incorrect' and no ArgumentName — a wholly different parameter is blamed. Fix: ListBuckets' query validation. Traces: s3-list-buckets-bucket-region-values-and-order#task#16.

Cause 4 of 6 (UpdateObjectEncryption NoSuchKey Error.Key form). AWS: recorded behavior only — Error.Key is the bucket-qualified path '<bucket>/<key>' on this operation. Smithy models NoSuchKey at httpError 404 for UpdateObjectEncryption. Emulator: emits the bare key. Fix: the UpdateObjectEncryption error serializer's Key construction. Traces: s3-update-object-encryption-flags-order-and-missing-objects#task#13.

Cause 5 of 6 (UpdateObjectEncryption invalid keyId message). AWS: recorded behavior only — Message 'Invalid keyId <key-id>' where the variable part is the key id alone, taken from the submitted ARN. Emulator: quotes the whole ARN instead. Fix: the key-id extraction in the UpdateObjectEncryption validator's message. Traces: s3-update-object-encryption-flags-order-and-missing-objects#task#20.

Cause 6 of 6 (CompleteMultipartUpload NotImplemented). AWS: recorded behavior only — the 501 Error carries an additionalMessage member "We don't accept the provided value of If-None-Match header for this API" (fixed text) alongside the standard Code/Message. Emulator: the member is absent. Why: the detail that names the unsupported header value is lost. Fix: the CompleteMultipartUpload error serializer. Traces: s3-if-none-match-values-on-writes-and-completions#task#11.

## Evidence
Representative: UploadPartCopy with x-amz-copy-source-range=bytes=5-2 — expected Message 'The x-amz-copy-source-range value must be of the form bytes=first-last where first and last are the zero-based offsets of the first and last bytes to copy' with ArgumentName=x-amz-copy-source-range and ArgumentValue=the supplied range; got 'Range specified is not valid for source object of size: 11' with neither member. The other five drop Error.TagKey, Error.ArgumentName, additionalMessage, or fill Error.Key / the keyId message from the wrong source.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-copy-check-order-and-replaced-attributes#task#37 and the five fixture#step pairs in trace_ids; assert Error.Message plus Error.ArgumentName/ArgumentValue, Error.TagKey, Error.Key and Error.additionalMessage against the recordings.
