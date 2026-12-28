Issue-Source: trace-sweep-divergence
Issue-Trace: s3-get-part-follows-the-completed-object-it-built
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-get-part-follows-the-completed-object-it-built s3-get-part-open-upload-range-past-the-part-and-two-ranges-refused s3-get-part-reads-in-progress-and-completed-uploads s3-get-part-refusals-absent-bucket-foreign-key-and-part-number-range s3-get-part-on-open-and-completed-uploads s3-get-part-request-payer-and-checksum-mode-outside-their-enums s3-multipart-upload-keeps-the-default-class-it-started-with s3-list-parts-part-number-marker s3-multipart-attributes-and-check-order s3-listing-parameters-of-parts-uploads-and-versions s3-upload-part-checksum-algorithm-against-the-declared-one
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetPart|4xx->4xx|$.Error.PartNumber
Issue-Key: s3|GetPart|4xx->4xx|$.Error.UploadId
Issue-Key: s3|GetPart|4xx->2xx|$
Issue-Key: s3|GetPart|4xx->2xx|$headers.content-type
Issue-Key: s3|GetPart|4xx->2xx|status
Issue-Key: s3|GetPart|2xx->2xx|$headers.x-amz-checksum-crc64nvme
Issue-Key: s3|GetPart|2xx->4xx|status
Issue-Key: s3|ListParts|2xx->2xx|$.ListPartsResult.NextPartNumberMarker
Issue-Key: s3|ListParts|2xx->2xx|$.ListPartsResult.EncodingType
Issue-Key: s3|ListParts|2xx->2xx|$.ListPartsResult.IsTruncated
Issue-Key: s3|ListParts|2xx->2xx|$.ListPartsResult.Part
Issue-Related: 20261217T210340Z-s3-request-value-parse-failures-leak-validationexception-instead.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 GetPart and ListParts messages markers and pagination fields diverge

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPart

## Description
10 causes on the part-read and part-listing surface. Smithy: GetPart models NoSuchUpload (404), NoSuchPart (404), NoSuchBucket (404) and InvalidObjectState (403), and declares Range/ChecksumMode as httpHeader inputs and the x-amz-checksum-* family as httpHeader outputs; ListParts is paginated on PartNumberMarker -> NextPartNumberMarker with pageSize MaxParts. Related open issue '20261217T035410Z-s3-8-net-new-causes-in-getpart-listmultipartuploads.md' covers a different GetPart set and does not carry these replay keys.

Cause 1 of 10 (GetPart NoSuchUpload wording). AWS: 404 NoSuchUpload whose Message ends '...the upload may have been aborted or deleted.' — the whole sentence is fixed text. Emulator: ends '...aborted or completed.'. Why: an error message is a requirement; a client asserting on the sentence mis-classifies the failure. Fix: the NoSuchUpload message in GetPart's handler. Traces: s3-get-part-follows-the-completed-object-it-built#task#7.

Cause 2 of 10 (GetPart NoSuchPart wording and members). AWS: 404 whose Message is 'The specified part does not exist.' with Error.UploadId set to the upload id from the request and Error.PartNumber to the requested part number. Emulator: an emulator-authored two-sentence explanation and neither member. Fix: the NoSuchPart construction and serializer. Traces: s3-get-part-on-open-and-completed-uploads#task#5.

Cause 3 of 10 (GetPart with a multi-range Range accepted). AWS: 400 Code 'InvalidArgument', Message 'The requested range is not valid.' with ArgumentName 'range' and ArgumentValue the supplied Range value, Content-Type application/xml. Emulator: 200 serving the part body as application/octet-stream. Why: a client sending a multi-range header silently receives one range. Fix: GetPart's Range validation. Traces: s3-get-part-open-upload-range-past-the-part-and-two-ranges-refused#task#6.

Cause 4 of 10 (GetPart omits x-amz-checksum-crc64nvme). AWS: the 200 carries the part's x-amz-checksum-crc64nvme (Smithy declares ChecksumCRC64NVME as an httpHeader output member). Emulator: the header is absent. Fix: GetPart's response serializer. Traces: s3-get-part-refusals-absent-bucket-foreign-key-and-part-number-range#task#9.

Cause 5 of 10 (GetPart answers 403). AWS: 200 for this part read. Emulator: 403. Why: a readable part is reported as access-denied/invalid-state. Fix: GetPart's authorization/state gate on uploads that kept their initiating storage class. Traces: s3-multipart-upload-keeps-the-default-class-it-started-with#task#9.

Cause 6 of 10 (ListParts NextPartNumberMarker on a complete page). AWS: on a page that is not truncated NextPartNumberMarker is '0'. Emulator: emits the last part number. Why: a paginating client issues another request and re-reads parts. Fix: ListParts' pagination state. Traces: s3-list-parts-part-number-marker#task#6.

Cause 7 of 10 (ListParts NextPartNumberMarker plus missing EncodingType). AWS: NextPartNumberMarker '0' and an EncodingType element of 'url' when encoding-type=url was requested. Emulator: a non-zero marker and no EncodingType. Fix: as cause 6 plus the EncodingType echo. Traces: s3-listing-parameters-of-parts-uploads-and-versions#task#14.

Cause 8 of 10 (ListParts omits EncodingType). AWS: the result echoes EncodingType 'url'. Emulator: the element is absent. Fix: ListParts' response serializer. Traces: s3-listing-parameters-of-parts-uploads-and-versions#task#11.

Cause 9 of 10 (ListParts IsTruncated on a complete page). AWS: IsTruncated 'false'. Emulator: 'true'. Fix: ListParts' truncation computation. Traces: s3-multipart-attributes-and-check-order#task#50.

Cause 10 of 10 (ListParts returns parts beyond the page and the wrong marker). AWS: with the recorded max-parts the result holds one Part element and NextPartNumberMarker '1'. Emulator: returns every uploaded part and NextPartNumberMarker '2'. Why: max-parts is not honoured, so a client paging a large upload receives the whole set in one page. Fix: ListParts' page-size handling. Traces: s3-upload-part-checksum-algorithm-against-the-declared-one#task#26.

## Evidence
Representative: GetPart against a completed upload — expected Message 'The specified upload does not exist. The upload ID may be invalid, or the upload may have been aborted or deleted.'; got '...aborted or completed.'. The bundle also shows NoSuchPart missing UploadId/PartNumber, a multi-range GetPart answered 200 instead of 400 InvalidArgument, a missing x-amz-checksum-crc64nvme header, a 403 where 200 is recorded, and four ListParts pagination fields (NextPartNumberMarker, IsTruncated, EncodingType, Part set) that do not match the recording.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-get-part-follows-the-completed-object-it-built#task#7 and the nine fixture#step pairs in trace_ids; assert the recorded Error.Message/UploadId/PartNumber, the GetPart status and checksum headers, and the ListParts NextPartNumberMarker/IsTruncated/EncodingType/Part elements.
