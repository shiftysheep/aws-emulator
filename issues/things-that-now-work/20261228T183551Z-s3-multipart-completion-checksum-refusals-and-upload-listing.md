Issue-Source: trace-sweep-divergence
Issue-Trace: s3-completion-whole-object-checksum-of-another-algorithm
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-completion-whole-object-checksum-of-another-algorithm s3-customer-key-header-sets-on-uploads-copies-and-reads s3-unknown-checksum-header-names-on-writes-and-completions s3-upload-part-checksum-algorithm-against-the-declared-one s3-multipart-attributes-and-check-order s3-multipart-upload-listing s3-upload-listing-markers-and-parameters
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.Code
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.Message
Issue-Key: s3|ListMultipartUploads|2xx->2xx|$.ListMultipartUploadsResult.NextKeyMarker
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 1fa44aa654b9ac5784e8670be9865fc2ef15cbfb

# s3 multipart completion checksum refusals and upload listing markers diverge

> _Note: this issue was identified against the code base at commit `1fa44aa654b9ac5784e8670be9865fc2ef15cbfb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteMultipartUpload

## Description
This bundle carries 3 causes in the multipart-upload surface: two CompleteMultipartUpload refusals whose code/message misstate what is wrong with the completion request, and one ListMultipartUploads response that emits a continuation marker on a non-truncated page.

Cause 1 of 3: an unrecognised x-amz-checksum-* algorithm on CompleteMultipartUpload is reported as a missing part.
AWS: Smithy: CompleteMultipartUpload, POST /{Bucket}/{Key+}?uploadId=..., accepts exactly the modeled checksum headers x-amz-checksum-crc32 / -crc32c / -crc64nvme / -sha1 / -sha256 / -sha512 / -md5 / -xxhash64 / -xxhash3 / -xxhash128. Recorded behavior: a completion carrying an x-amz-checksum- header whose algorithm is not one of those is refused 400 with Error.Code 'InvalidRequest' and Error.Message 'The algorithm type you specified in x-amz-checksum- header is invalid.' — the message is fixed text naming the header family.
Emulator: answers 400 but with Error.Code 'InvalidPart' and the part-mismatch message "One or more of the specified parts could not be found.  The part may not have been uploaded, or the specified entity tag may not match the part's entity tag."
Why: InvalidPart tells the caller its part list or part ETags are wrong, so the client re-uploads or re-lists parts — work that cannot fix anything, because the actual fault is one request header. The upload is never completed and the multipart state leaks.
Fix: the CompleteMultipartUpload handler's request validation — validate the checksum header name against the modeled algorithm set and refuse with InvalidRequest before the part-matching stage runs.
Traces: s3-completion-whole-object-checksum-of-another-algorithm#task#10 and #task#20, s3-customer-key-header-sets-on-uploads-copies-and-reads#task#32, s3-unknown-checksum-header-names-on-writes-and-completions#task#7/#task#8/#task#9/#task#10/#task#12, s3-upload-part-checksum-algorithm-against-the-declared-one#task#25 and #task#37.

Cause 2 of 3: the checksum-mode mismatch message names the wrong mode for the upload.
AWS: Smithy: ChecksumType enum values COMPOSITE | FULL_OBJECT; CompleteMultipartUpload input ChecksumType is carried in header x-amz-checksum-type. Recorded behavior: when the completion's checksum mode differs from the mode the upload was created with, S3 refuses 400 with the message 'The upload was created using the <mode> checksum mode. The complete request must use the same checksum mode.' The two sentences are fixed text; the variable part is the mode recorded on the upload at CreateMultipartUpload time — here that mode is unset, which S3 renders as 'null'.
Emulator: refuses with the same sentence shape but substitutes 'FULL_OBJECT' where the upload's recorded mode belongs.
Why: the message is the only place the caller learns which mode the upload was created with, and the emulator reports a mode the upload does not have. A client that obeys the message — resending with FULL_OBJECT — is refused again, because the upload carries no checksum mode at all.
Fix: the CompleteMultipartUpload handler's checksum-mode comparison and its multipart-upload state — the message must interpolate the mode stored on the upload record (rendering an unset mode as 'null') rather than the mode the handler defaulted to.
Traces: s3-completion-whole-object-checksum-of-another-algorithm#task#21.

Cause 3 of 3: ListMultipartUploads emits a NextKeyMarker on a page that is not truncated.
AWS: Smithy: ListMultipartUploads, GET /{Bucket}?uploads, output ListMultipartUploadsOutput serialized as <ListMultipartUploadsResult> with KeyMarker, UploadIdMarker, NextKeyMarker, NextUploadIdMarker and IsTruncated. NextKeyMarker is the resumption point for the next page; when the listing is complete S3 returns it empty.
Emulator: returns a non-empty NextKeyMarker (the prefix-like value 'list.') on a page where the recorded response returns ''.
Why: paginating clients treat a non-empty NextKeyMarker as 'there is more', so they issue another ListMultipartUploads with that marker; the enumeration either loops or reports uploads that do not exist. SDK paginators keyed on the marker rather than IsTruncated never terminate.
Fix: the ListMultipartUploads handler's pagination/serialization — NextKeyMarker must be emitted empty when the page is not truncated, instead of always echoing the last key or prefix examined. Only the emptiness rule is the requirement; the particular key value in any one recording is per-fixture data.
Traces: s3-multipart-attributes-and-check-order#task#56, s3-multipart-upload-listing#task#13, s3-upload-listing-markers-and-parameters#task#11.

## Evidence
Cause 1 — CompleteMultipartUpload, fixture s3-completion-whole-object-checksum-of-another-algorithm step task#10 (cluster of 10 steps across 4 fixtures): status 400 both sides; $.Error.Code expected 'InvalidRequest', got 'InvalidPart'; $.Error.Message expected 'The algorithm type you specified in x-amz-checksum- header is invalid.', got "One or more of the specified parts could not be found.  The part may not have been uploaded, or the specified entity tag may not match the part's entity tag."

Cause 2 — CompleteMultipartUpload, fixture s3-completion-whole-object-checksum-of-another-algorithm step task#21: status 400 both sides; $.Error.Message expected 'The upload was created using the null checksum mode. The complete request must use the same checksum mode.', got 'The upload was created using the FULL_OBJECT checksum mode. The complete request must use the same checksum mode.'

Cause 3 — ListMultipartUploads, fixture s3-multipart-attributes-and-check-order step task#56 (also s3-multipart-upload-listing#task#13 and s3-upload-listing-markers-and-parameters#task#11): status 200 both sides; $.ListMultipartUploadsResult.NextKeyMarker expected '' (empty), got 'list.'

## Steps to Reproduce
1. Replay the wire corpus simparity-wire-aws-v1 against the emulator built from this checkout.
2. Cause 1: fixture s3-completion-whole-object-checksum-of-another-algorithm, step task#10 — CompleteMultipartUpload carrying an x-amz-checksum-<unknown-algorithm> header; inspect Error.Code/Error.Message.
3. Cause 2: fixture s3-completion-whole-object-checksum-of-another-algorithm, step task#21 — create a multipart upload with no checksum mode, then complete it with a differing x-amz-checksum-type; read the mode named in Error.Message.
4. Cause 3: fixture s3-multipart-attributes-and-check-order, step task#56 — ListMultipartUploads on a bucket whose uploads fit in one page; inspect NextKeyMarker in the ListMultipartUploadsResult.
