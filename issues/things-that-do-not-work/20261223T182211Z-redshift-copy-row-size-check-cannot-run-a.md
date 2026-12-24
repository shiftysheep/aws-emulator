Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.copy-loads-a-64000000-byte-record-and-refuses-a-64-mib-record
Issue-Key: redshift|PutObject|413
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: b3ed96a20562afeaec7459f828c0de78c56c8c8f

# redshift COPY row-size check cannot run: a 64,000,000-byte S3 PutObject is refused with a bare HTTP 413 "Request Entity Too Large" by the core request-body cap

> _Note: this issue was identified against the code base at commit `b3ed96a20562afeaec7459f828c0de78c56c8c8f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
Cause 1 of 1: the single PutObject that stages the COPY fixture — a 64,000,000-byte object (and the 64 MiB one beside it) — is refused with a bare HTTP 413 before S3 ever sees it, so the whole COPY max-record-size scenario of the redshift suite never reaches its first Redshift call.

AWS: Smithy (com.amazonaws.s3#AmazonS3) PutObject takes `Body: StreamingBlob` as the @httpPayload with NO length constraint, and `ContentLength` is a plain long; a single PUT carries up to 5 GiB. PutObject models exactly four errors — EncryptionTypeMismatch, InvalidRequest, InvalidWriteOffset, TooManyParts, all httpError 400 — and no capacity/entity-too-large error at all. A 64,000,000-byte (and a 67,108,864-byte) body must therefore be stored and answered 200 with an ETag, and read back byte-exact. 413 is a status AWS does not return for an ordinary single-part object write.

Emulator: `botocore.exceptions.ClientError: An error occurred (413) when calling the PutObject operation: Request Entity Too Large`. The answer is a bare status with the reason phrase as its whole body — no `<Error><Code>...</Code></Error>` envelope — so a client has no AWS error code to branch on. The refusal is produced on the shared serve path before the request is dispatched to the claiming service, so the S3 crate's own budgets are not what rejects it and no service crate can word the refusal.

Why: a client that stages ordinary-sized objects (log bundles, archives, COPY input files) above the cap gets a status AWS never sends for that call, with no parseable error document, so SDK retry/branching on an AWS error code is impossible and every workflow whose first step is a large upload — here the entire Redshift COPY max-record-size behaviour, which needs a 64 MB and a 64 MiB input object — reaches no verdict at all.

Fix: the core's request-body cap on the production serve path (the fixed maximum applied before the operation's service is reached). Raise it or make it configurable so a service's own documented limits bound a write, and render any over-cap refusal in the claiming service's error envelope (an S3 `<Error>` document) rather than as a bare HTTP status with a reason phrase. The same cap is already recorded for the plain S3 checks in the open issue 20261118T090000Z-s3-2-causes-left-open-a-32-mib-putobject-and-the-v1-metadata-table-sentence.md (cause 1: a 32 MiB PutObject, Issue-Key s3|PutObject|413, and a 20 MiB UploadPart); that issue does not carry this check's replay key, and the failure here is reported under the redshift service, so it is filed separately and named here rather than re-diagnosed.

Traces: redshift.copy-loads-a-64000000-byte-record-and-refuses-a-64-mib-record.

## Evidence
Expected (AWS): `PutObject(Bucket=<bucket>, Key='fits/record.txt', Body=<64,000,000 'r' bytes + newline>)` answers HTTP 200 with an ETag, and likewise for `Key='too-long/record.txt'` with 67,108,864 bytes; the objects then read back byte-exact so COPY can be exercised against them.

Actual (emulator): HTTP 413, body is the reason phrase `Request Entity Too Large` only, no `<Error>` document. Surfaced by botocore as:
`botocore.exceptions.ClientError: An error occurred (413) when calling the PutObject operation: Request Entity Too Large`
raised from `client.py` `_make_api_call` at the check's staging loop
`s3.put_object(Bucket=bucket, Key=f"{label}/record.txt", Body=b"r" * size + b"\n")`.

Fixed text vs variable parts: there is no AWS error code or message to reproduce here, because AWS does not refuse this call — the requirement is a 200 with the object's ETag. In the emulator's answer, `413` and `Request Entity Too Large` are the fixed text it emits; the bucket name, key and object size are values from the request and differ per run (the ~64 MB/64 MiB sizes are the only request values that matter, since they are what crosses the cap).

No Redshift assertion in the check is reached: the cluster, the COPY, the table counts and the stl_load_errors row are all downstream of this upload.

## Steps to Reproduce
1. CreateBucket (with CreateBucketConfiguration.LocationConstraint = the region outside us-east-1).
2. PutObject a single body of 64,000,000 bytes (e.g. b"r" * 64_000_000 + b"\n") to `fits/record.txt`.
3. Observe HTTP 413 with the reason phrase `Request Entity Too Large` and no S3 `<Error>` body, instead of 200 + ETag. A body under the core cap is served, which locates the boundary.
4. Because step 2 fails, the rest of the behavioral check — create the single-node cluster, CREATE TABLE payload VARCHAR(65535), COPY from s3://<bucket>/fits/ and s3://<bucket>/too-long/ with TRUNCATECOLUMNS, then assert the 64,000,000-byte record loads as one row truncated to 65535 characters while the 64 MiB record fails the COPY with "ERROR: Load into table '<table>' failed.  Check 'stl_load_errors' system table for details." and logs err_code 1216 "Record exceeds max record size" — is never exercised.
