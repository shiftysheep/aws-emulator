Issue-Source: trace-sweep-divergence
Issue-Trace: s3-deny-with-condition-bucket-policies
Issue-Step: task#53
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-deny-with-condition-bucket-policies s3-deny-with-condition-remaining-branches s3-object-read-write-condition-orders s3-explicit-deny-on-object-and-multipart-operations s3-suspended-writes-and-object-attributes s3-wire-mutations-3 s3-copy-source-owner-before-the-source-lookup-and-malformed-owner-values s3-copy-source-owner-version-branch-and-malformed-values s3-customer-key-header-sets-on-uploads-copies-and-reads s3-customer-key-object-reads-copies-and-header-conflicts s3-sse-c-headers-2 s3-sse-c-reads-3 s3-cors-preflights-without-origin-and-origin-on-heads-puts-and-misses
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Condition
Issue-Key: s3|GetObjectAttributes|4xx->2xx|$.Error
Issue-Key: s3|GetObjectAttributes|4xx->2xx|status
Issue-Key: s3|HeadObject|4xx->4xx|status
Issue-Related: 20261225T220311Z-s3-5-net-new-wire-causes-browser-origin.md
Issue-Related: 20261229T125217Z-s3-bucket-level-deny-and-expected-bucket-owner.md
Issue-Related: 20261229T125217Z-s3-bucket-policy-explicit-deny-is-not-enforced.md
Issue-Related: 20261229T125217Z-s3-cors-response-headers-are-dropped-and-cross.md
Issue-Related: 20261230T182544Z-s3-request-header-validation-refuses-the-wrong-header.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 3db020753d80353d4f1d1ca632080de696005854

# s3 access checks and object lookup are preempted: 7 causes where authorization, preconditions and 404s are skipped

> _Note: this issue was identified against the code base at commit `3db020753d80353d4f1d1ca632080de696005854`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
S3 decides authorization, request preconditions and object existence before it touches encryption key material. This emulator resolves the SSE-KMS key (and in other paths skips the check entirely), so requests that AWS refuses with 403 AccessDenied, 412 PreconditionFailed or 404 come back as an unrelated KMS error, a 200, or the wrong status class. Seven causes. (7 causes; each must be closed.)

Cause 1 of 7 — PutObject under a bucket policy with an explicit deny, on a bucket whose default encryption names a KMS key.
AWS: policy evaluation precedes any encryption work. An explicit deny is refused 403 with Error.Code 'AccessDenied' and a message of the form 'User: <caller principal ARN> is not authorized to perform: <action> on resource: "<resource ARN>" with an explicit deny in a resource-based policy' — the sentence is fixed text, and the principal ARN, the action (s3:PutObject) and the quoted resource ARN come from the request and the evaluated policy. Smithy: recorded behavior only for the message text; AccessDenied is s3's common client error.
Emulator: answers 400 with Error.Code 'KMS.NotFoundException' and message "Key '<kms key arn>' does not exist" — it resolves the bucket's default-encryption key before evaluating the bucket policy, and its own placeholder key is unresolvable.
Why: a denied caller receives neither the 403 status nor AccessDenied, so SDK retry/credential-refresh logic and any access-denied alarm never fire; worse, the response implies a broken KMS configuration that does not exist.
Fix: PutObject's handler — evaluate bucket-policy authorization before resolving the SSE-KMS key, and keep the KMS lookup out of the refusal path entirely.
Traces: s3-deny-with-condition-bucket-policies#task#53; s3-deny-with-condition-remaining-branches#task#45, #task#46, #task#47, #task#48.

Cause 2 of 7 — CopyObject with a failing x-amz-copy-source-If-Match, on a KMS-encrypted destination.
AWS: copy-source preconditions are evaluated before the destination's encryption is set up: 412 with Error.Code 'PreconditionFailed', Error.Message 'At least one of the pre-conditions you specified did not hold' (fixed) and Error.Condition 'x-amz-copy-source-If-Match'.
Emulator: answers 400 'KMS.NotFoundException' / "Key '<kms key arn>' does not exist" with no Condition member.
Why: a conditional copy cannot distinguish a lost race (retry with a fresh ETag) from an infrastructure error, so optimistic-concurrency loops break.
Fix: CopyObject's handler — order precondition evaluation ahead of destination key resolution.
Traces: s3-object-read-write-condition-orders#task#18, #task#19, #task#20.

Cause 3 of 7 — GetObjectAttributes against an object denied by an explicit deny.
AWS: refuses 403 'AccessDenied' with the explicit-deny sentence described in cause 1, with the action s3:GetObjectAttributes and the quoted object ARN taken from the request. Smithy: GetObjectAttributes models only NoSuchKey (404); AccessDenied is the service-common refusal.
Emulator: answers 200 and serves the attributes — no Error element at all.
Why: this is an authorization bypass: data a resource policy denies is returned to the caller, so any test or control that relies on the deny being enforced passes against the emulator and fails against AWS.
Fix: GetObjectAttributes' handler — run the bucket-policy/ACL authorization check before serving.
Traces: s3-explicit-deny-on-object-and-multipart-operations#task#19.

Cause 4 of 7 — GetObjectAttributes with an empty x-amz-object-attributes header.
AWS: the required attribute list is validated before anything is read: 400 'InvalidArgument' with Error.Message 'Invalid attribute name specified.' (fixed text, with its terminating full stop), Error.ArgumentName 'x-amz-object-attributes' and Error.ArgumentValue carrying the rejected header value. Smithy: GetObjectAttributes.ObjectAttributes is @required and bound to header x-amz-object-attributes.
Emulator: answers 200 with a normal attributes body and no Error element.
Why: a client sending an unsupported or empty attribute name is told the request succeeded, and silently reads whatever default projection the emulator chose.
Fix: GetObjectAttributes' input validation for the ObjectAttributes header.
Traces: s3-object-read-write-condition-orders#task#11, #task#12; s3-suspended-writes-and-object-attributes#task#29; s3-wire-mutations-3#task#13.

Cause 5 of 7 — UploadPartCopy with a malformed x-amz-source-expected-bucket-owner.
AWS: the source-owner assertion fails closed before the value's syntax is reported: 403 with Error.Code 'AccessDenied' and Error.Message 'Access Denied' (fixed text). Smithy: UploadPartCopy.ExpectedSourceBucketOwner targets AccountId bound to x-amz-source-expected-bucket-owner.
Emulator: answers 400 'InvalidBucketOwnerAWSAccountID' / 'The value of the expected bucket owner parameter must be an AWS Account ID... [<supplied value>]', echoing the supplied value.
Why: the cross-account guard leaks whether a value is syntactically acceptable instead of uniformly denying, and clients keyed on 403/AccessDenied for owner mismatches do not react.
Fix: UploadPartCopy's copy-source owner check — refuse AccessDenied for any source-owner assertion that does not match, before the value-shape check.
Traces: s3-copy-source-owner-before-the-source-lookup-and-malformed-owner-values#task#28; s3-copy-source-owner-version-branch-and-malformed-values#task#24, #task#25, #task#26, #task#27.

Cause 6 of 7 — HeadObject for a key that does not exist, with SSE-C headers present.
AWS: object existence is resolved first, so a HEAD for a missing key is 404 (no body on HEAD) whatever SSE-C headers accompany it. Smithy: GetObjectAttributes/HeadObject model NoSuchKey at httpError 404; the SSECustomer* headers are optional inputs.
Emulator: answers 400 — it validates/consumes the customer-key headers before looking the object up.
Why: a client probing for existence (the normal use of HeadObject) sees a malformed-request status instead of 'not found', so existence checks and conditional-create flows misbehave.
Fix: HeadObject's handler — order the object lookup ahead of SSE-C header handling.
Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#17; s3-customer-key-object-reads-copies-and-header-conflicts#task#13; s3-sse-c-headers-2#task#6; s3-sse-c-reads-3#task#10, #task#16.

Cause 7 of 7 — HeadObject with an Origin header for a key that does not exist on a CORS-configured bucket.
AWS: the request is answered 404, and because the bucket has a matching CORS rule the response still carries the CORS headers — access-control-allow-origin echoing the request's Origin, access-control-allow-methods, access-control-expose-headers, access-control-max-age from the rule's MaxAgeSeconds, access-control-allow-credentials, and Vary. CORS headers are attached to error responses too.
Emulator: answers 403 with none of those headers.
Why: a browser cannot read the response at all — the missing access-control-allow-origin turns a well-defined 404 into an opaque network error in the fetch/XHR layer, and the status is wrong besides.
Fix: HeadObject's handler and the CORS response decoration — resolve existence to 404 and attach the matched CORS rule's headers to error responses.
Traces: s3-cors-preflights-without-origin-and-origin-on-heads-puts-and-misses#task#43.

## Evidence
Replay of simparity-wire-aws-v1. Representative: fixture 's3-deny-with-condition-bucket-policies' step 'task#53' (divergence_key service=s3|PutObject|status=403->400) — expected 403 AccessDenied 'User: arn:...:user/emulator is not authorized to perform: s3:PutObject on resource: "arn:aws:s3:::<bucket>/<key>" with an explicit deny in a resource-based policy', got 400 'KMS.NotFoundException' / "Key '<kms arn>' does not exist". Other causes, expected -> actual: CopyObject 412 PreconditionFailed + Condition 'x-amz-copy-source-If-Match' -> 400 KMS.NotFoundException; GetObjectAttributes 403 AccessDenied -> 200 with no Error; GetObjectAttributes 400 InvalidArgument 'Invalid attribute name specified.' + ArgumentName 'x-amz-object-attributes' -> 200 with no Error; UploadPartCopy 403 AccessDenied 'Access Denied' -> 400 InvalidBucketOwnerAWSAccountID echoing the supplied owner value; HeadObject 404 -> 400 (SSE-C headers on a missing key); HeadObject 404 with access-control-allow-origin/-methods/-expose-headers/-max-age/-allow-credentials and Vary -> 403 with none of them.

## Steps to Reproduce
1) Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2) Representative: fixture 's3-deny-with-condition-bucket-policies', step 'task#53' — PutObject into a bucket whose policy explicitly denies s3:PutObject and whose default encryption names a KMS key; observe 400 KMS.NotFoundException instead of 403 AccessDenied.
3) Replay the other bundled causes named in trace_ids: s3-object-read-write-condition-orders#task#18 and #task#11, s3-explicit-deny-on-object-and-multipart-operations#task#19, s3-copy-source-owner-before-the-source-lookup-and-malformed-owner-values#task#28, s3-customer-key-header-sets-on-uploads-copies-and-reads#task#17, s3-cors-preflights-without-origin-and-origin-on-heads-puts-and-misses#task#43.
4) All seven must pass before the issue is closed.
