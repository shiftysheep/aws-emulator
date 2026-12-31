Issue-Source: trace-sweep-divergence
Issue-Trace: s3-acl-headers-on-object-writes-to-an-enforced-bucket
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-acl-headers-on-object-writes-to-an-enforced-bucket s3-bucket-creation s3-bucket-creation-2 s3-directory-bucket-header-refusals-and-missing-elements s3-object-acl-writes-on-enforced-and-enabled-buckets s3-put-object-acl-canned-value-case s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-put-object s3-two-broken-headers-check-order-on-object-operations s3-two-broken-headers-check-order-on-object-operations-continued s3-two-broken-query-parameters-on-list-operations s3-copy-source-conditions-2
Issue-Trace-Total: 14
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CreateBucket|4xx->4xx|$.Error.Code
Issue-Key: s3|CreateBucket|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObjectAcl|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutObjectAcl|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|PutObject|4xx->4xx|$.Error.Code
Issue-Key: s3|PutObject|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObject|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.Message
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|UploadPartCopy|4xx->4xx|$.Error.Code
Issue-Key: s3|UploadPartCopy|4xx->4xx|$.Error.Message
Issue-Key: s3|ListObjectsV2|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|ListObjectsV2|4xx->4xx|$.Error.Message
Issue-Key: s3|UploadPartCopy|4xx->4xx|$.Error.Condition
Issue-Related: 20261225T220311Z-s3-5-net-new-wire-causes-browser-origin.md
Issue-Related: 20261229T125217Z-s3-bucket-level-deny-and-expected-bucket-owner.md
Issue-Related: 20261229T125217Z-s3-bucket-policy-explicit-deny-is-not-enforced.md
Issue-Related: 20261229T125217Z-s3-request-validation-runs-body-digest-checks-before.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 3db020753d80353d4f1d1ca632080de696005854

# s3 request-header validation refuses the wrong header: 10 check-order causes across ACL, object-lock, range and list parameters

> _Note: this issue was identified against the code base at commit `3db020753d80353d4f1d1ca632080de696005854`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMultipartUpload

## Description
When a request carries more than one invalid header (or query parameter), S3 refuses a specific one of them. This emulator evaluates its checks in a different order on ten request paths, so the refusal it returns names the wrong header and carries the wrong error code and message. Ten causes, all in s3's request-header/parameter validation ordering. (10 causes; each must be closed.)

Cause 1 of 10 — CreateMultipartUpload, canned ACL together with grant headers on an ACL-disabled bucket.
AWS: when x-amz-acl is sent alongside any x-amz-grant-* header, the combination itself is refused first: 400 with Error.Code 'InvalidRequest' and Error.Message 'Specifying both Canned ACLs and Header Grants is not allowed' (fixed text, no variable part), regardless of the bucket's ObjectOwnership setting. Smithy: CreateMultipartUpload input binds ACL -> x-amz-acl and GrantFullControl/GrantRead/GrantReadACP/GrantWriteACP -> x-amz-grant-*; recorded behavior supplies the message text.
Emulator: answers 400 with Error.Code 'AccessControlListNotSupported' and Error.Message 'The bucket does not allow ACLs' — it applies the bucket's ACLs-disabled check before the mutually-exclusive-ACL-input check.
Why: a client that sends both forms of ACL input is told to stop using ACLs on that bucket rather than that the two inputs conflict, so retrying on an ACL-enabled bucket still fails and the conflict is never diagnosed.
Fix: the CreateMultipartUpload handler's ACL header validation — order the canned-ACL/grant-header conflict check ahead of the bucket ObjectOwnership check.
Traces: s3-acl-headers-on-object-writes-to-an-enforced-bucket#task#4 (also task#14, task#15, task#16); s3-grant-metadata-encryption-and-if-match-headers-beside-other-broken-headers-on-multipart-creates#task#27, #task#32, #task#36.

Cause 2 of 10 — CreateBucket, canned ACL together with grant headers.
AWS: same precedence: 400 'InvalidRequest' / 'Specifying both Canned ACLs and Header Grants is not allowed' is returned before any ObjectOwnership compatibility check.
Emulator: answers 400 'InvalidBucketAclWithObjectOwnership' / "Bucket cannot have ACLs set with ObjectOwnership's BucketOwnerEnforced setting".
Why: the caller is pointed at the bucket's ownership setting instead of at the two conflicting ACL inputs it actually sent, so the request is not fixable from the response.
Fix: the CreateBucket handler's ACL header validation — same ordering as cause 1.
Traces: s3-acl-headers-on-object-writes-to-an-enforced-bucket#task#17; s3-bucket-creation#task#8, #task#15; s3-bucket-creation-2#task#9; s3-directory-bucket-header-refusals-and-missing-elements#task#3.

Cause 3 of 10 — PutObjectAcl, malformed canned-ACL value on an ACL-disabled bucket.
AWS: the x-amz-acl value is parsed first; an unrecognised canned-ACL token is refused 400 with Error.Code 'InvalidArgument', an empty Error.Message, Error.ArgumentName 'x-amz-acl' (fixed) and Error.ArgumentValue set to the rejected header value from the request. Smithy: PutObjectAcl.ACL targets the ObjectCannedACL enum bound to header x-amz-acl.
Emulator: answers 400 'AccessControlListNotSupported' / 'The bucket does not allow ACLs' with no ArgumentName/ArgumentValue members.
Why: a client sending a wrongly-cased or misspelled canned ACL gets no indication which header value was rejected, and the ArgumentName/ArgumentValue members SDK error parsers surface are absent.
Fix: PutObjectAcl's ACL validation — validate the canned-ACL enum value before consulting bucket ObjectOwnership, and emit the InvalidArgument body with both Argument members.
Traces: s3-object-acl-writes-on-enforced-and-enabled-buckets#task#15; s3-put-object-acl-canned-value-case#task#5.

Cause 4 of 10 — PutObject, ACLs-disabled bucket plus a malformed legal-hold header.
AWS: on a bucket with ACLs disabled, an ACL header is refused first: 400 'AccessControlListNotSupported' / 'The bucket does not allow ACLs' (fixed text), even when x-amz-object-lock-legal-hold also carries an invalid value.
Emulator: answers 400 'InvalidArgument' / "Legal Hold must be either of 'ON' or 'OFF'" — the legal-hold value check runs before the ACL check (the inverse of causes 1-3, confirming the ordering is arbitrary rather than uniformly shifted).
Why: the response blames an unrelated header, so a caller that fixes the legal-hold value still gets a refusal on the next attempt.
Fix: PutObject's header validation ordering.
Traces: s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-put-object#task#40, #task#45.

Cause 5 of 10 — PutObject, object-lock retain-until-date without a mode, alongside a bad legal-hold value.
AWS: the retain-until-date/mode pairing is checked first: 400 'InvalidArgument' with Error.Message 'x-amz-object-lock-retain-until-date and x-amz-object-lock-mode must both be supplied' (fixed text) and Error.ArgumentName 'x-amz-object-lock-retain-until-date'.
Emulator: answers Error.Message "Legal Hold must be either of 'ON' or 'OFF'" with Error.ArgumentName 'x-amz-object-lock-legal-hold'.
Why: the mandatory header pairing is never reported, so a client cannot learn it must also send x-amz-object-lock-mode.
Fix: PutObject's object-lock header validation ordering.
Traces: s3-two-broken-headers-check-order-on-object-operations#task#11; s3-two-broken-headers-check-order-on-object-operations-continued#task#15, #task#25.

Cause 6 of 10 — CreateMultipartUpload, same object-lock pairing versus legal-hold ordering.
AWS: as cause 5 — 400 'InvalidArgument', message 'x-amz-object-lock-retain-until-date and x-amz-object-lock-mode must both be supplied', ArgumentName 'x-amz-object-lock-retain-until-date'.
Emulator: returns the legal-hold message and ArgumentName 'x-amz-object-lock-legal-hold'.
Why: same as cause 5, on the multipart create path.
Fix: CreateMultipartUpload's object-lock header validation ordering.
Traces: s3-two-broken-headers-check-order-on-object-operations#task#29, #task#35; s3-two-broken-headers-check-order-on-object-operations-continued#task#40.

Cause 7 of 10 — CopyObject, same object-lock pairing versus legal-hold ordering.
AWS: as cause 5.
Emulator: returns the legal-hold message and ArgumentName 'x-amz-object-lock-legal-hold'.
Why: same as cause 5, on the copy path.
Fix: CopyObject's object-lock header validation ordering.
Traces: s3-two-broken-headers-check-order-on-object-operations#task#39, #task#48; s3-two-broken-headers-check-order-on-object-operations-continued#task#69, #task#70, #task#71.

Cause 8 of 10 — UploadPartCopy, malformed x-amz-copy-source-range evaluated after the copy-source preconditions.
AWS: the range header's syntax is validated before the copy-source preconditions are evaluated: 400 'InvalidArgument' with Error.Message 'The x-amz-copy-source-range value must be of the form bytes=first-last where first and last are the zero-based offsets of the first and last bytes to copy' (fixed text), Error.ArgumentName 'x-amz-copy-source-range' and Error.ArgumentValue carrying the rejected range from the request. Smithy: UploadPartCopy binds CopySourceRange -> x-amz-copy-source-range and the four CopySourceIf* precondition headers.
Emulator: answers 412 'PreconditionFailed' / 'At least one of the pre-conditions you specified did not hold' — a different HTTP status class entirely.
Why: a client sees a retryable-looking precondition failure instead of a permanent request-syntax error, and retries a request that can never succeed.
Fix: UploadPartCopy's header validation — syntax-validate CopySourceRange before evaluating preconditions.
Traces: s3-two-broken-headers-check-order-on-object-operations#task#51.

Cause 9 of 10 — ListObjectsV2, precedence between an invalid continuation-token and an invalid max-keys.
AWS: when both continuation-token and max-keys are invalid, the continuation token is reported: 400 'InvalidArgument' with Error.Message 'The continuation token provided is incorrect' (fixed text) and Error.ArgumentName 'continuation-token'.
Emulator: reports Error.Message 'Argument maxKeys must be an integer between 0 and 2147483647' with Error.ArgumentName 'maxKeys'.
Why: a paginating client is told its page size is wrong when the real fault is the cursor it replayed, so it never discards the stale token.
Fix: ListObjectsV2's query-parameter validation ordering.
Traces: s3-two-broken-query-parameters-on-list-operations#task#8.

Cause 10 of 10 — UploadPartCopy, which copy-source precondition is named in a 412.
AWS: when several copy-source preconditions fail, the 412 PreconditionFailed body's Error.Condition names the precondition AWS evaluates first — here x-amz-copy-source-If-Unmodified-Since. The member is the fixed header name of the failing condition.
Emulator: returns the same 412 but reports Error.Condition 'x-amz-copy-source-If-None-Match'.
Why: a conditional-copy client that branches on Error.Condition retries against the wrong precondition (re-reading an ETag when the timestamp is what moved).
Fix: UploadPartCopy's copy-source precondition evaluation order and the Condition member it serializes.
Traces: s3-copy-source-conditions-2#task#17.

## Evidence
Replay of simparity-wire-aws-v1 (910 fixtures, 16932 steps). Representative: fixture 's3-acl-headers-on-object-writes-to-an-enforced-bucket' step 'task#4' (divergence_key service=s3|CreateMultipartUpload|status=400->400|keys=$.Error.Code,$.Error.Message) — expected Error.Code 'InvalidRequest' / Message 'Specifying both Canned ACLs and Header Grants is not allowed', got 'AccessControlListNotSupported' / 'The bucket does not allow ACLs'. Other causes, expected -> actual: CreateBucket 'InvalidRequest' -> 'InvalidBucketAclWithObjectOwnership'; PutObjectAcl 'InvalidArgument'+ArgumentName 'x-amz-acl'/ArgumentValue -> 'AccessControlListNotSupported' with no Argument members; PutObject 'AccessControlListNotSupported' -> 'InvalidArgument'/"Legal Hold must be either of 'ON' or 'OFF'"; PutObject, CreateMultipartUpload and CopyObject expected 'x-amz-object-lock-retain-until-date and x-amz-object-lock-mode must both be supplied' + ArgumentName 'x-amz-object-lock-retain-until-date' -> legal-hold message + ArgumentName 'x-amz-object-lock-legal-hold'; UploadPartCopy expected 400 'InvalidArgument' copy-source-range form message -> 412 'PreconditionFailed'; ListObjectsV2 expected 'The continuation token provided is incorrect' + ArgumentName 'continuation-token' -> maxKeys message + ArgumentName 'maxKeys'; UploadPartCopy 412 Error.Condition expected 'x-amz-copy-source-If-Unmodified-Since' -> 'x-amz-copy-source-If-None-Match'.

## Steps to Reproduce
1) Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2) Representative: fixture 's3-acl-headers-on-object-writes-to-an-enforced-bucket', step 'task#4' — PUT ?uploads on an ACLs-disabled bucket with both x-amz-acl and x-amz-grant-read; observe Error.Code 'AccessControlListNotSupported' instead of 'InvalidRequest'.
3) Replay the remaining bundled causes named in trace_ids: s3-acl-headers-on-object-writes-to-an-enforced-bucket#task#17, s3-object-acl-writes-on-enforced-and-enabled-buckets#task#15, s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-put-object#task#40, s3-two-broken-headers-check-order-on-object-operations#task#11/#task#29/#task#39/#task#51, s3-two-broken-query-parameters-on-list-operations#task#8, s3-copy-source-conditions-2#task#17.
4) All ten must pass before the issue is closed.
