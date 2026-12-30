Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__serverlessrepo.source-code-archive-over-50-mib-rejected
Issue-Key: s3__serverlessrepo|PutObject|413
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.serverlessapplicationrepository#ServerlessApplicationRepository
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# S3 PutObject answers 413 Request Entity Too Large for a serverlessrepo source archive over 50 MiB

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
Cause 1 of 1: the S3 data plane refuses large single-part uploads with a bare HTTP 413 instead of storing them, so the serverlessrepo size-limit behaviour cannot be reached.
AWS: S3 accepts a single PutObject body up to 5 GiB, so a source archive just over 50 MiB is stored successfully; serverlessrepo then refuses to create the application version from it with its own 400 error naming the 50 MiB source-code-archive limit. Smithy: PutObject's Body is a StreamingBlob with no modeled size cap, and 413 is not among the operation's modeled errors (EncryptionTypeMismatch, InvalidRequest, InvalidWriteOffset, TooManyParts).
Emulator: PutObject answers ClientError (413) 'Request Entity Too Large', so the archive is never stored and the serverlessrepo limit is never exercised. A related s3-side issue (20261118T090000Z-s3-2-causes-left-open-a-32-mib-putobject-...) covers the 32 MiB PutObject ceiling for service s3; this check is listed under s3__serverlessrepo with no owner, so it is filed here.
Why: any client uploading a payload above the emulator's hidden body ceiling gets a transport-level 413 with no S3 error code or XML body to parse, and every workflow built on large artifacts (application archives, build bundles, model payloads) is blocked.
Fix: the S3 request-body ceiling in the s3 data-plane handler — accept bodies to S3's documented single-PUT limit, and reserve any refusal for a modeled S3 error.
Traces: s3__serverlessrepo.source-code-archive-over-50-mib-rejected.

## Evidence
botocore.exceptions.ClientError: An error occurred (413) when calling the PutObject operation: Request Entity Too Large — raised while uploading the >50 MiB source archive, before serverlessrepo was called at all.

## Steps to Reproduce
1. Build a source archive slightly larger than 50 MiB.
2. PutObject it into an S3 bucket in a single request.
3. Observe HTTP 413 'Request Entity Too Large' instead of a stored object; serverlessrepo's own 50 MiB refusal is therefore unreachable.
