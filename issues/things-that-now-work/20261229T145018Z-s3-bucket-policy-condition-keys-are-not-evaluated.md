Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.batch-delete-under-if-match-policy-denies-only-unconditional-entries s3.bucket-namespace-condition-key-denied-global-create s3.bucket-policy-auth-type-condition-presigned-get-rejected s3.bucket-policy-request-object-tag-keys-unlisted-key-rejected s3.bucket-tag-condition-key-admits-reads-only-from-the-matching-tagged-bucket-rejected-elsewhere s3.bucket-tag-condition-list-on-a-differently-tagged-twin-denied s3.request-object-tag-condition-denies-tagged-upload-rejected s3.version-id-condition-denies-reads-of-one-version-rejected
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.batch-delete-under-if-match-policy-denies-only-unconditional-entries|run#22|AssertionError|assert deleted == ["any.txt", "tagged.txt"], f"Deleted holds {deleted!r}"
Issue-Key: s3|CreateBucket|AccessDenied
Issue-Key: s3.bucket-policy-auth-type-condition-presigned-get-rejected|_until#17|AssertionError|raise AssertionError(f"{what}: not reached within {cap:.0f}s or {_MAX_PROBES} calls, "
Issue-Key: s3.bucket-policy-request-object-tag-keys-unlisted-key-rejected|_until#14|AssertionError|raise AssertionError(f"{what}: not reached within {cap:.0f}s or {_MAX_PROBES} calls, "
Issue-Key: s3.bucket-tag-condition-key-admits-reads-only-from-the-matching-tagged-bucket-rejected-elsewhere|_read_when_allowed#18|AssertionError|raise AssertionError(f"{key!r} stayed AccessDenied for {budget_s:.0f}s: {last!r}")
Issue-Key: s3|ListObjectsV2|AccessDenied
Issue-Key: s3.request-object-tag-condition-denies-tagged-upload-rejected|_policy_in_force#10|AssertionError|raise AssertionError(f"no enforced denial within {wait_cap:.0f}s, last {latest!r}")
Issue-Key: s3.version-id-condition-denies-reads-of-one-version-rejected|run#20|AssertionError|raise AssertionError(f"the version read was not denied within {budget:.0f}s: {last!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# S3 bucket-policy condition keys are not evaluated: tag, auth-type, version-id and namespace conditions never take effect

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Cause 1 of 1: S3 authorization ignores the request/resource condition keys a bucket policy is written against, so both Allow-scoping and Deny statements built on them have no effect.
AWS: S3 evaluates a bucket policy's Condition block against the request context, and a statement keyed on s3:RequestObjectTagKeys, s3:ExistingObjectTag/s3:ResourceTag (bucket tags), s3:authType, s3:versionid, s3:if-match (conditional writes) or the bucket-namespace condition key takes effect on the very next request: a matching Deny answers 403 AccessDenied and a scoped Allow admits only the matching resource. The AccessDenied message AWS returns for a resource-policy Deny reads "User: <principal arn> is not authorized to perform: <action> on resource: \"<resource arn>\" with an explicit deny in a resource-based policy" — fixed text with the principal, action and resource taken from the request; for a non-matching scoped Allow it is the implicit-deny wording.
Emulator: every such condition is inert. A presigned (query-string signed) GET under an s3:authType Deny is served 200; a PutObject carrying an unlisted tag key under an s3:RequestObjectTagKeys Deny is accepted 200; a tagged upload under a request-object-tag Deny is accepted; a DeleteObjects batch under an If-Match-scoped policy deletes nothing of what it should and reports Deleted []; a read of a specific version under an s3:versionid Deny is served; and a bucket-tag-scoped Allow keeps answering AccessDenied for the bucket it does match (the message given is the implicit-deny "because no identity-based policy allows the s3:GetObject action"), while the differently-tagged twin is not distinguished at all.
Why: this is the core of S3 access control. A client that fences data with condition keys — tag-based access control, HTTPS/auth-type restrictions, version pinning, conditional-write enforcement — has no fence: requests AWS refuses are served and requests AWS serves are refused, with the wrong denial wording in both directions. Every negative authorization test built on bucket-policy conditions passes vacuously.
Fix: the S3 authorization engine's policy evaluation — populate the request context (object tags on the request and on the resource, bucket tags, auth type, version id, conditional-write headers, bucket namespace) and evaluate Condition blocks, including explicit Deny precedence and the resource-based-policy denial message.
Traces: s3.batch-delete-under-if-match-policy-denies-only-unconditional-entries, s3.bucket-namespace-condition-key-denied-global-create, s3.bucket-policy-auth-type-condition-presigned-get-rejected, s3.bucket-policy-request-object-tag-keys-unlisted-key-rejected, s3.bucket-tag-condition-key-admits-reads-only-from-the-matching-tagged-bucket-rejected-elsewhere, s3.bucket-tag-condition-list-on-a-differently-tagged-twin-denied, s3.request-object-tag-condition-denies-tagged-upload-rejected, s3.version-id-condition-denies-reads-of-one-version-rejected.

## Evidence
bucket-policy-auth-type-condition-presigned-get-rejected: AssertionError: the auth-type Deny takes effect: not reached within 5s or 25 calls, last result (200, b'query-string-signed-read').
bucket-policy-request-object-tag-keys-unlisted-key-rejected: the tag-key Deny takes effect: not reached within 5s or 25 calls, last result ('OK', {... 'HTTPStatusCode': 200 ...}).
bucket-tag-condition-key-admits-reads-only-from-the-matching-tagged-bucket-rejected-elsewhere: 'reports/q1.json' stayed AccessDenied for 20s: 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: s3:GetObject on resource: "arn:aws:s3:::<bucket>/reports/q1.json" because no identity-based policy allows the s3:GetObject action'.
batch-delete-under-if-match-policy-denies-only-unconditional-entries: Deleted holds [].
request-object-tag-condition-denies-tagged-upload-rejected: no enforced denial within 30s, last ('accepted', {... 'HTTPStatusCode': 200 ...}).
version-id-condition-denies-reads-of-one-version-rejected: the version read was not denied within 30s: ('served', b'draft terms').

## Steps to Reproduce
1. Put a bucket policy with a Deny on s3:GetObject conditioned on s3:authType StringEquals REST-QUERY-STRING; fetch the object with a presigned URL — it is served 200.
2. Put a Deny on s3:PutObject conditioned on s3:RequestObjectTagKeys ForAnyValue and upload with an unlisted tag key — accepted 200.
3. Tag two buckets differently and scope a role's Allow with a bucket-tag condition; reads from the matching bucket stay AccessDenied and the twin is not distinguished.
4. Scope a policy on s3:versionid and read that version; it is served. Scope one on s3:if-match and call DeleteObjects; the result set is empty.
