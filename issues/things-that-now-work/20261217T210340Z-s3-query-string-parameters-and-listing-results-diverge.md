Issue-Source: trace-sweep-divergence
Issue-Trace: s3-list-object-versions-empty-encoding-type
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-list-object-versions-empty-encoding-type s3-listing-and-upload-query-parameter-refusals s3-listing-parameters-of-parts-uploads-and-versions s3-object-versions-markers-and-delimiters s3-version-id-shapes s3-version-listing-markers-and-parameters s3-versioning-and-listing-6 s3-list-objects-empty-encoding-type s3-multipart-aborts-and-upload-listing s3-multipart-attributes-and-check-order s3-multipart-upload-listing s3-multipart-upload-listing-2 s3-upload-listing-markers-and-parameters s3-multipart-part-number-bounds-and-completion-documents s3-null-version-after-versioning-changes s3-object-key-relative-path-segments s3-lifecycle-size-flag-header-case-and-website-codes s3-get-object-two-subresources s3-get-object-range-with-space s3-head-object-range-with-space-and-response-override
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|ListObjectVersions|4xx->2xx|$.Error
Issue-Key: s3|ListObjectVersions|4xx->2xx|status
Issue-Key: s3|ListObjects|4xx->2xx|$.Error
Issue-Key: s3|ListObjects|4xx->2xx|status
Issue-Key: s3|ListMultipartUploads|2xx->2xx|$.ListMultipartUploadsResult.UploadIdMarker
Issue-Key: s3|ListMultipartUploads|4xx->2xx|$.Error
Issue-Key: s3|ListMultipartUploads|4xx->2xx|status
Issue-Key: s3|ListObjectVersions|2xx->2xx|$.ListVersionsResult.Version[*]
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.CommonPrefixes
Issue-Key: s3|GetBucketWebsite|2xx->2xx|$.WebsiteConfiguration.RoutingRules.RoutingRule.Redirect.HttpRedirectCode
Issue-Key: s3|GetObject|4xx->2xx|$.Error
Issue-Key: s3|GetObject|4xx->2xx|status
Issue-Key: s3|GetObject|2xx->2xx|$
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-checksum-type
Issue-Key: s3|GetObject|2xx->2xx|status
Issue-Key: s3|HeadObject|2xx->2xx|status
Issue-Related: 20261215T215056Z-s3-listobjectsv2-a-completed-omics-read-set-export.md
Issue-Related: 20261217T091649Z-s3-multipart-completion-checksum-verification-and-upload-lookup.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 query-string parameters and listing results diverge from AWS

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectVersions

## Description
10 causes. The query-string layer accepts values AWS refuses, echoes markers it should blank, and the listing results do not match the recorded documents.

Cause 1 of 10 (ListObjectVersions with an empty encoding-type). AWS: recorded behavior only — 400 Code 'InvalidArgument', Message 'Invalid Encoding Method specified in Request' (fixed text), ArgumentName 'encoding-type', ArgumentValue the supplied value (empty here). Emulator: 200. Fix: the encoding-type query validation shared by the listing operations. Traces: s3-list-object-versions-empty-encoding-type#task#6.

Cause 2 of 10 (ListObjects with an empty encoding-type). AWS/Emulator: as cause 1. Fix: same validator, reached from ListObjects. Traces: s3-list-objects-empty-encoding-type#task#6.

Cause 3 of 10 (ListMultipartUploads echoes upload-id-marker). AWS: recorded behavior only — when the request's upload-id-marker is not applicable the result's UploadIdMarker element is empty. Emulator: echoes the supplied value. Why: a client resuming from the echoed marker restarts from a marker AWS never issued. Fix: ListMultipartUploads' response serializer. Traces: s3-listing-and-upload-query-parameter-refusals#task#17.

Cause 4 of 10 (ListMultipartUploads with a bad upload-id-marker). AWS: recorded behavior only — 400 InvalidArgument, Message 'Invalid uploadId marker' (fixed text), ArgumentName 'upload-id-marker', ArgumentValue the supplied marker. Emulator: 200. Fix: ListMultipartUploads' marker validation. Traces: s3-listing-parameters-of-parts-uploads-and-versions#task#20.

Cause 5 of 10 (ListObjectVersions reports an extra 'null' version). AWS: recorded behavior only — after versioning is enabled and then suspended, the version list holds exactly the versions AWS kept; the emulator's extra entry (VersionId 'null', IsLatest false) is not among them. Emulator: emits one additional Version element. Why: a client reconciling versions sees an object version that does not exist. Fix: the versioning state transition that retires the null version. Traces: s3-null-version-after-versioning-changes#task#9.

Cause 6 of 10 (ListObjectsV2 with relative path segments in keys). AWS: recorded behavior only — the listing reports KeyCount 2 with one Contents entry and one CommonPrefixes entry. Emulator: KeyCount 0 and neither element. Why: objects written under keys containing relative segments are invisible to listings. Fix: the key normalization used by the object index and ListObjectsV2. Traces: s3-object-key-relative-path-segments#task#11.

Cause 7 of 10 (GetBucketWebsite serves an out-of-range redirect code). AWS: recorded behavior only — the stored RoutingRule's Redirect.HttpRedirectCode reads back as a 3xx code (307 in the recording); a value outside the permitted range is never stored. Emulator: serves back 350. Why: a client applying the rule emits a status that is not a redirect. Fix: the website-document validation plus the GetBucketWebsite serializer. Traces: s3-lifecycle-size-flag-header-case-and-website-codes#task#27.

Cause 8 of 10 (GetObject with two conflicting subresource query parameters). AWS: recorded behavior only — 400 InvalidArgument, Message 'Conflicting query string parameters: acl, tagging' where the parameter names come from the request, with ArgumentName 'ResourceType' and ArgumentValue the first conflicting subresource. Emulator: 200, serving the object. Fix: the subresource router's conflict detection. Traces: s3-get-object-two-subresources#task#5.

Cause 9 of 10 (GetObject with a Range containing a space). AWS: recorded behavior only — a Range header the service cannot parse is ignored: 200 with the full body and the object's x-amz-checksum-crc32 and x-amz-checksum-type: FULL_OBJECT headers. Emulator: 206 with a truncated body and neither checksum header. Why: the client silently receives a partial object it believes is whole. Fix: the Range parser — an unparsable Range must be ignored, not best-effort parsed. Traces: s3-get-object-range-with-space#task#5.

Cause 10 of 10 (HeadObject, same unparsable Range). AWS: 200. Emulator: 206. Fix: same parser on the HEAD path. Traces: s3-head-object-range-with-space-and-response-override#task#5.

## Evidence
Representative: ListObjectVersions with encoding-type= (empty) — expected 400 InvalidArgument 'Invalid Encoding Method specified in Request' with ArgumentName=encoding-type and ArgumentValue=''; got 200. The bundle also shows an echoed UploadIdMarker where '' is recorded, an accepted bad upload-id-marker, an extra 'null' Version element, KeyCount 0 where 2 is recorded, a stored HttpRedirectCode of 350, an accepted conflicting-subresource GET, and two unparsable-Range reads answered 206 where 200 is recorded.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-list-object-versions-empty-encoding-type#task#6 and the nine fixture#step pairs in trace_ids; assert the recorded status, Error.Code/Message/ArgumentName/ArgumentValue, the listing elements (KeyCount, Contents, CommonPrefixes, Version, UploadIdMarker, HttpRedirectCode) and the x-amz-checksum-* headers.
