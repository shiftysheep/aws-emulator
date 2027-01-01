Issue-Source: trace-sweep-divergence
Issue-Trace: s3-directory-bucket-listing-bounds-writes-and-rename
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-directory-bucket-listing-bounds-writes-and-rename s3-rename-object-conditions-on-a-directory-bucket s3-directory-rename-and-objects s3-directory-rename-and-objects-2 s3-rename-object-source-header-and-matching-conditions
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|RenameObject|4xx->4xx|$.Error.Condition
Issue-Key: s3|RenameObject|4xx->4xx|$.Error.Code
Issue-Key: s3|RenameObject|4xx->4xx|$.Error.Message
Issue-Key: s3|RenameObject|4xx->4xx|status
Issue-Key: s3|RenameObject|4xx->2xx|$.Error
Issue-Key: s3|RenameObject|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|RenameObject|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|RenameObject|2xx->5xx|$
Issue-Key: s3|RenameObject|2xx->5xx|status
Issue-Related: 20261217T210340Z-s3-directory-bucket-sessions-listings-and-renamed-object.md
Issue-Related: 20261217T210340Z-s3-precondition-and-range-evaluation-order-diverges-on.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 RenameObject source header conditions and not-found verdicts diverge

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RenameObject

## Description
8 causes. RenameObject's handler validates in the wrong order, names the wrong condition header in its error, refuses a header AWS honours, and answers 404 for a rename that succeeds. Smithy: RenameObject.RenameSource is httpHeader 'x-amz-rename-source', required, pattern ^\/?.+\/.+$; the destination conditions bind to If-Match/If-None-Match/If-Modified-Since/If-Unmodified-Since and the source conditions to x-amz-rename-source-if-*; the only modeled error is IdempotencyParameterMismatch (400), so everything else is recorded behavior only.

Cause 1 of 8 (Error.Condition names the S3 request header, not the condition). AWS: on a 412 PreconditionFailed the Error.Condition member names the generic condition — 'If-Match'. Emulator: emits 'x-amz-rename-source-if-match'. Why: a client switching on Condition sees a token AWS never sends. Fix: the RenameObject error serializer's Condition mapping. Traces: s3-directory-bucket-listing-bounds-writes-and-rename#task#12.

Cause 2 of 8 (failing source condition on an absent destination). AWS: 404 Code 'NoSuchKey', Message 'The specified key does not exist.' with Error.Key set to the fully-qualified '/<bucket>/<key>'. Emulator: 412 Code 'PreconditionFailed', Message 'At least one of the pre-conditions you specified did not hold', no Key. Fix: the existence check must precede the source-condition evaluation. Traces: s3-directory-rename-and-objects#task#9.

Cause 3 of 8 (missing x-amz-rename-source accepted). AWS: 400 Code 'InvalidRequest', Message 'The request is missing the x-amz-rename-source header.' (fixed text), Content-Type application/xml. Emulator: 200 with an empty body. Why: a request with no source is reported as a successful rename. Fix: enforce the required RenameSource member. Traces: s3-rename-object-conditions-on-a-directory-bucket#task#12.

Cause 4 of 8 (missing x-amz-rename-source reported as a missing key). AWS: 400 InvalidRequest with the same sentence. Emulator: 404 NoSuchKey 'The specified key does not exist.'. Fix: same required-member check, before object lookup. Traces: s3-rename-object-source-header-and-matching-conditions#task#6.

Cause 5 of 8 (empty x-amz-rename-source). AWS: 400 Code 'InvalidArgument', Message 'Invalid rename source object key' (fixed text) with ArgumentName 'x-amz-rename-source' and ArgumentValue the supplied value (empty here). Emulator: Code 'InvalidRequest' with the generic sentence "A parameter or header in your request isn't valid. For details, see the description of this API operation." and no Argument members. Fix: validate RenameSource against its modeled pattern and emit the InvalidArgument form. Traces: s3-rename-object-source-header-and-matching-conditions#task#9.

Cause 6 of 8 (failing condition on an existing object). AWS: 412 PreconditionFailed with Error.Condition 'If-Match'. Emulator: 404 NoSuchKey. Why: the client retries a rename it believes targets a missing object. Fix: the condition evaluation must see the resolved source. Traces: s3-rename-object-source-header-and-matching-conditions#task#11.

Cause 7 of 8 (a rename AWS performs answers 404). AWS: 200 with an empty body. Emulator: 404 NoSuchKey with Error.Key the bare source key. Fix: the source resolution in RenameObject's handler. Traces: s3-rename-object-source-header-and-matching-conditions#task#13.

Cause 8 of 8 (If-None-Match on the destination refused as unimplemented). AWS: 200 with an empty body — the destination If-None-Match is honoured. Emulator: 501 Code 'NotImplemented', Message 'A header you provided implies functionality that is not implemented' with Error.Header 'If-None-Match'. Why: a conditional create-if-absent rename cannot be issued at all. Fix: implement the destination If-None-Match condition in RenameObject. Traces: s3-rename-object-source-header-and-matching-conditions#task#15.

## Evidence
Representative: a 412 from RenameObject — expected Error.Condition 'If-Match'; got 'x-amz-rename-source-if-match'. The other seven show 412 where 404 NoSuchKey is recorded, 404 where 412 is recorded, 200 where 400 InvalidRequest 'The request is missing the x-amz-rename-source header.' is recorded, 404 where a successful 200 is recorded, and 501 NotImplemented where 200 is recorded.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-directory-bucket-listing-bounds-writes-and-rename#task#12 and the seven fixture#step pairs in trace_ids; assert the recorded status, Error.Code/Message, Error.Condition, Error.Key and Error.ArgumentName/ArgumentValue.
