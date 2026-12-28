Issue-Source: trace-sweep-divergence
Issue-Trace: s3-notification-documents-3
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-notification-documents-3 s3-tagging-and-annotations-4 s3-subresource-deletes-torrents-and-delete-markers s3-version-id-shapes s3-lifecycle-size-flag-header-case-and-website-codes s3-complete-multipart-1 s3-complete-multipart-2 s3-complete-multipart-size-order-and-part-list-check-order
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObjectTagging|4xx->4xx|$.Error.Code
Issue-Key: s3|PutObjectTagging|4xx->4xx|$.Error.Message
Issue-Key: s3|GetObjectTagging|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|GetObjectTagging|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|GetObjectTagging|4xx->4xx|$.Error.Code
Issue-Key: s3|GetObjectTagging|4xx->4xx|$.Error.Message
Issue-Key: s3|GetObjectTagging|4xx->4xx|status
Issue-Key: s3|DeleteObject|4xx->4xx|$.Error.Code
Issue-Key: s3|DeleteObject|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteObject|4xx->4xx|status
Issue-Key: s3|PutBucketWebsite|2xx->4xx|$
Issue-Key: s3|PutBucketWebsite|2xx->4xx|status
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.ETag
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.MinSizeAllowed
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.PartNumber
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.ProposedSize
Issue-Related: 20261102T111455Z-s3-refusal-envelopes-omit-aws-contextual-error-members.md
Issue-Related: 20261217T091649Z-s3-document-validation-answers-malformedxml-instead-of-the.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 1d1eac792140fb0632e51a7df1e5bb74b4a79afe

# S3 request validation misclassifies errors and checks them out of order

> _Note: this issue was identified against the code base at commit `1d1eac792140fb0632e51a7df1e5bb74b4a79afe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketNotificationConfiguration

## Description
Six net-new causes, all in s3 request validation: the emulator picks a different error class than S3 does for the same bad request, refuses a request S3 accepts, and runs its existence checks before its argument checks so the wrong failure is reported. These are distinct from the already-open issues 'S3 request-document validation returns the wrong error code and message' (20261221T043001Z-s3-request-document-validation-returns-the-wrong-error.md), 's3 parameter validation answers wrong codes for checksum-type, retain-until-date, tagging and max-keys' (20261220T015424Z-s3-parameter-validation-answers-wrong-codes-for-checksum.md) and 's3 object-lock, copy-source and multipart errors use the wrong code and status' (20261220T194417Z-s3-object-lock-copy-source-and-multipart-errors.md): none of those carries the replay keys below, and two of the causes here are the OPPOSITE direction of the MalformedXML issue the replay reports as owned (20261217T091649Z-s3-document-validation-answers-malformedxml-instead-of-the.md) — here the emulator answers a specific code where S3 answers the generic schema error.

Cause 1 of 6: PutBucketNotificationConfiguration with a configuration Id longer than the allowed 255 characters. (fixture s3-notification-documents-3, step task#12)
AWS: recorded behavior only — the S3 model (PutBucketNotificationConfiguration, input NotificationConfiguration @httpPayload, no modeled errors; S3 declares its errors out-of-band) states no Id length rule, and the recording shows S3 rejecting an over-long Id as a schema violation of the request document: HTTP 400 with Error.Code 'MalformedXML' and the fixed message 'The XML you provided was not well-formed or did not validate against our published schema' (that text is entirely fixed — it carries no request-derived values).
Emulator: HTTP 400 with Error.Code 'InvalidArgument' and message 'ID length exceeded allowed limit of 255'.
Why: a client that retries or surfaces schema problems distinctly from argument problems branches on the wrong code; SDK/CLI error handling keyed on MalformedXML for a bad notification document never fires, and the emulator's message is text AWS never emits.
Fix: the PutBucketNotificationConfiguration request-document validator — document-schema violations must be reported as MalformedXML rather than as per-member argument errors.
Traces: s3-notification-documents-3#task#12.

Cause 2 of 6: PutObjectTagging with a tag value the tagging schema rejects. (fixture s3-tagging-and-annotations-4, step task#12)
AWS: recorded behavior only — the model binds Tagging as a required @httpPayload document and declares no errors for PutObjectTagging; the recording shows S3 answering HTTP 400 Error.Code 'MalformedXML' with the same fixed message 'The XML you provided was not well-formed or did not validate against our published schema'.
Emulator: HTTP 400 with Error.Code 'InvalidTag' and message 'The TagValue you have provided is invalid'.
Why: InvalidTag is the code S3 uses for a tag that is well-formed but semantically rejected, so a client cannot tell a malformed tagging document from a rejected tag and retry logic keyed on either code behaves wrongly.
Fix: the PutObjectTagging request-document validation — a Tagging document that fails schema validation must yield MalformedXML, not the per-tag InvalidTag path.
Traces: s3-tagging-and-annotations-4#task#12.

Cause 3 of 6: GetObjectTagging sent with both the partNumber and tagging query parameters. (fixture s3-subresource-deletes-torrents-and-delete-markers, step task#46)
AWS: recorded behavior only — the model binds GetObjectTagging to GET /{Bucket}/{Key+}?tagging and VersionId to ?versionId; partNumber is not a member of this operation. S3 reports the combination as a conflicting-query-string argument error: HTTP 400, Error.Code 'InvalidArgument', Error.Message 'Conflicting query string parameters: partNumber, tagging', Error.ArgumentName 'ResourceType', Error.ArgumentValue 'partNumber'. Fixed text: 'Conflicting query string parameters: '; the variable part is the list of the conflicting parameter names taken from the request query string, and ArgumentValue is the offending parameter name from the request.
Emulator: HTTP 405 with Error.Code 'MethodNotAllowed' and message 'The specified method is not allowed against this resource.', and no ArgumentName/ArgumentValue members at all.
Why: a 405 is a routing verdict, not a validation verdict — clients treat it as 'wrong verb/resource' and never see which query parameters conflicted; the status class is also wrong (4xx-client-argument vs method rejection), so request-signing and retry layers misreport the fault.
Fix: the object subresource request router/validator — conflicting subresource query parameters must be detected before method dispatch and reported as InvalidArgument with ArgumentName/ArgumentValue.
Traces: s3-subresource-deletes-torrents-and-delete-markers#task#46.

Cause 4 of 6: DeleteObject with a versionId that is not a well-formed version id. (fixture s3-version-id-shapes, step task#29)
AWS: recorded behavior only — the model binds VersionId (target ObjectVersionId) to the versionId query parameter with no pattern, and the recording shows S3 validating the version-id shape BEFORE looking the object up: HTTP 400, Error.Code 'InvalidArgument', Error.Message 'Invalid version id specified' (fixed text, no interpolation), Error.ArgumentName 'versionId', Error.ArgumentValue set to the rejected version id from the request.
Emulator: HTTP 404 with Error.Code 'NoSuchKey' and message 'The specified key does not exist.', and no ArgumentName/ArgumentValue.
Why: the emulator reports a missing object where AWS reports a malformed request, so a client doing 'delete if present' treats a programming error as a benign absence and silently skips the delete; the status class flips from 400 to 404.
Fix: DeleteObject's argument validation — validate the versionId shape before resolving the key, and emit the InvalidArgument error with its ArgumentName/ArgumentValue members.
Traces: s3-version-id-shapes#task#29.

Cause 5 of 6: PutBucketWebsite with a website configuration AWS accepts is refused. (fixture s3-lifecycle-size-flag-header-case-and-website-codes, step task#12)
AWS: recorded behavior only — the model makes WebsiteConfiguration a required @httpPayload and PutBucketWebsite returns HTTP 200 with an empty body; the recording shows exactly that, an empty 200, for this configuration document.
Emulator: HTTP 400 with Error.Code 'InvalidRequest' and message 'A host name must be provided to redirect all requests (e.g. "example.com").'
Why: a valid website configuration cannot be installed at all, so every downstream website-routing behavior the client configures is unreachable — this is a false rejection of a well-formed request, the most damaging direction of a validation defect. Hypothesis: the RedirectAllRequestsTo host-name presence check in the website-configuration validator does not see the HostName the document carries (element matched too strictly, e.g. by case or namespace), so a document that does supply a host is treated as supplying none.
Fix: the PutBucketWebsite request-document validation — the host-name requirement must be evaluated against the parsed WebsiteConfiguration, and must not reject a document that carries RedirectAllRequestsTo.HostName.
Traces: s3-lifecycle-size-flag-header-case-and-website-codes#task#12.

Cause 6 of 6: CompleteMultipartUpload reports a missing part instead of the minimum-part-size violation. (fixture s3-complete-multipart-1, step task#9)
AWS: recorded behavior only — the model declares no errors for CompleteMultipartUpload; the recording shows S3 validating part sizes across the submitted part list and failing on the first undersized non-final part with HTTP 400, Error.Code 'EntityTooSmall', Error.Message 'Your proposed upload is smaller than the minimum allowed size' (fixed text), plus Error.ProposedSize (the offending part's byte size, from state), Error.MinSizeAllowed (S3's 5 MiB minimum, i.e. 5242880), Error.PartNumber (the offending part's number from the request) and Error.ETag (that part's entity tag from state).
Emulator: HTTP 400 with Error.Code 'InvalidPart' and message "One or more of the specified parts could not be found.  The part may not have been uploaded, or the specified entity tag may not match the part's entity tag.", naming a different, later part number and its ETag, and omitting ProposedSize and MinSizeAllowed entirely.
Why: the client is told its part list or ETags are wrong (which invites a re-upload of the wrong part) when the real fault is that a part is below the 5 MiB minimum; the diagnostic members a client needs to fix the upload (ProposedSize, MinSizeAllowed) are absent.
Fix: the CompleteMultipartUpload handler's check order — evaluate the minimum-part-size rule over the submitted parts before/ahead of the part-existence and ETag-match check, and serialize the EntityTooSmall detail members.
Traces: s3-complete-multipart-1#task#9 (cluster also covers s3-complete-multipart-2#task#9 and s3-complete-multipart-size-order-and-part-list-check-order#task#8, #task#9).

## Evidence
Replayed against trace set simparity-wire-aws-v1 (809 fixtures, 13527 steps, 95.1% pass). Six net-new divergence clusters, service=s3:

1. PutBucketNotificationConfiguration — s3-notification-documents-3#task#12, status 400->400: $.Error.Code expected 'MalformedXML', got 'InvalidArgument'; $.Error.Message expected 'The XML you provided was not well-formed or did not validate against our published schema', got 'ID length exceeded allowed limit of 255'.
2. PutObjectTagging — s3-tagging-and-annotations-4#task#12, status 400->400: $.Error.Code expected 'MalformedXML', got 'InvalidTag'; $.Error.Message expected 'The XML you provided was not well-formed or did not validate against our published schema', got 'The TagValue you have provided is invalid'.
3. GetObjectTagging — s3-subresource-deletes-torrents-and-delete-markers#task#46, status expected 400, got 405: $.Error.Code expected 'InvalidArgument', got 'MethodNotAllowed'; $.Error.Message expected 'Conflicting query string parameters: partNumber, tagging', got 'The specified method is not allowed against this resource.'; $.Error.ArgumentName expected 'ResourceType', got None; $.Error.ArgumentValue expected 'partNumber', got None.
4. DeleteObject — s3-version-id-shapes#task#29, status expected 400, got 404: $.Error.Code expected 'InvalidArgument', got 'NoSuchKey'; $.Error.Message expected 'Invalid version id specified', got 'The specified key does not exist.'; $.Error.ArgumentName expected 'versionId', got None; $.Error.ArgumentValue expected the submitted version id, got None.
5. PutBucketWebsite — s3-lifecycle-size-flag-header-case-and-website-codes#task#12, status expected 200, got 400: body expected {} (empty success), got {'Error': {'Code': 'InvalidRequest', 'Message': 'A host name must be provided to redirect all requests (e.g. "example.com").'}}.
6. CompleteMultipartUpload — s3-complete-multipart-1#task#9 (4 steps in cluster), status 400->400: $.Error.Code expected 'EntityTooSmall', got 'InvalidPart'; $.Error.Message expected 'Your proposed upload is smaller than the minimum allowed size', got "One or more of the specified parts could not be found.  The part may not have been uploaded, or the specified entity tag may not match the part's entity tag."; $.Error.ProposedSize missing (expected the undersized part's size); $.Error.MinSizeAllowed missing (expected 5242880); $.Error.PartNumber and $.Error.ETag name a different part than the undersized one.

Request ids, host ids and per-run ETags/sizes in the recordings are environment values, not requirements; the statuses, error codes, fixed message texts and the presence of the ArgumentName/ArgumentValue/ProposedSize/MinSizeAllowed members are.

## Steps to Reproduce
1. git clone the repo and boot the emulator from this checkout.
2. Replay trace set simparity-wire-aws-v1.
3. Inspect the representative step s3-notification-documents-3#task#12 (PutBucketNotificationConfiguration) and the five further bindings in trace_ids: s3-tagging-and-annotations-4#task#12, s3-subresource-deletes-torrents-and-delete-markers#task#46, s3-version-id-shapes#task#29, s3-lifecycle-size-flag-header-case-and-website-codes#task#12, s3-complete-multipart-1#task#9.
4. Each step compares the recorded S3 response against the emulator's; all six report a different HTTP status and/or Error.Code than AWS for the same request. All six must pass before this issue is closed.
