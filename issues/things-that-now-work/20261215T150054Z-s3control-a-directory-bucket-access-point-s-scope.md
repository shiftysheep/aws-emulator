Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3control.directory-access-point-scope-refuses-write-outside-prefix-rejected
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control.directory-access-point-scope-refuses-write-outside-prefix-rejected|_error#25|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: f639c1c7e9cdee69828e396867706878a68cef13

# s3control: a directory-bucket access point's Scope is stored but never enforced — a PutObject outside the scoped prefix is admitted with 200 instead of AccessDenied (1 cause)

> _Note: this issue was identified against the code base at commit `f639c1c7e9cdee69828e396867706878a68cef13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAccessPointScope

## Description
Cause 1 of 1: the access point Scope set by PutAccessPointScope is recorded and read back faithfully, but it is not consulted when a data-plane request is resolved through the access point alias, so it restricts nothing. Failing check: s3control.directory-access-point-scope-refuses-write-outside-prefix-rejected.

AWS: Smithy (s3control, com-amazonaws-s3control-awss3controlservicev20180820): PutAccessPointScope PUT /v20180820/accesspoint/{Name}/scope with required member Scope; GetAccessPointScope GET and DeleteAccessPointScope DELETE on the same URI. Shape Scope is documented as "You can use the access point scope to restrict access to specific prefixes, API operations, or a combination of both." So for a directory-bucket access point whose scope is Prefixes=[<prefix>] and Permissions=[PutObject, GetObject], an S3 PutObject addressed to that access point's alias for a key that does NOT start with <prefix> is REFUSED: HTTP 403 with error code AccessDenied and message "Access Denied". That message is wholly fixed text for this class — it carries no request- or state-derived variable part. A write whose key IS under the scoped prefix is admitted, and once DeleteAccessPointScope has cleared the scope the identical out-of-prefix write is admitted too (recorded behavior; the model states the restriction, not the per-request wording, so the code/message pair above is taken from the recorded refusal).

Emulator: the s3control half behaves — CreateAccessPoint returns arn:aws:s3express:<region>:<account>:accesspoint/<name> with Alias == <name>, PutAccessPointScope is accepted, and GetAccessPointScope returns exactly {"Prefixes": [<prefix>], "Permissions": ["PutObject", "GetObject"]}. The in-scope PutObject through the alias succeeds and reads back. But the PutObject for the key OUTSIDE the scoped prefix also succeeds: HTTP 200 with an ETag, ChecksumCRC32/ChecksumType and ServerSideEncryption, and the object is actually stored (the check's follow-up assertion that the bucket holds only the in-prefix key never runs because the call never raised). No AccessDenied, no 403 — the scope is inert.

Why: the access point scope is an authorization boundary, not a hint. A client that fronts a directory bucket with a prefix-scoped access point and hands that alias to a less-trusted writer believes writes are confined to the scoped prefix and to the listed API operations; against this emulator that writer can place objects anywhere in the bucket. Guardrail tests and policy-review tooling that assert the deny pass against the emulator and then fail against AWS (or, worse, ship a configuration whose only confinement was the scope).

Fix: the S3 data-plane authorization path for requests addressed to an access point alias (both the general-purpose and the s3express/directory-bucket arm) must read the access point's stored Scope from s3control state and refuse a request whose key falls outside Scope.Prefixes, or whose operation is absent from Scope.Permissions, with 403 AccessDenied / "Access Denied"; an access point with no scope (never set, or cleared by DeleteAccessPointScope) places no restriction. The scope state itself and the Put/Get/Delete handlers are already correct — the missing piece is the consult on the request path, which belongs in the alias-resolution/authorization step of the object handlers rather than in the s3control scope handlers.

Note: the open issue 20261203T211401Z-s3control-createaccesspoint-and-every-account-scoped-operation-is.md (account-scoped operations unreachable via the '{AccountId}.' host prefix) does NOT cover this: in this check every s3control call, including CreateAccessPoint and PutAccessPointScope, was answered successfully, and the divergence is the data-plane enforcement of the resulting scope.

Traces: s3control.directory-access-point-scope-refuses-write-outside-prefix-rejected.

## Evidence
Check s3control.directory-access-point-scope-refuses-write-outside-prefix-rejected, line 72 of the check:
    refused = _error(lambda: data.put_object(Bucket=alias, Key=outside_key, Body=outside_body))
Expected (AWS): ClientError with Error.Code == "AccessDenied", Error.Message == "Access Denied", HTTP 403.
Actual (emulator): AssertionError: the call was expected to be refused but succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'ETag': '"..."', 'ChecksumCRC32': '...', 'ChecksumType': 'FULL_OBJECT', 'ServerSideEncryption': 'AES256'} — i.e. HTTP 200 and the object written. (The etag/request-id/host-id/date values in that response are per-run and are not part of the requirement.)
Preceding steps all passed: CreateAccessPoint returned the s3express accesspoint ARN with Alias == the access point name; PutAccessPointScope was accepted; GetAccessPointScope returned {'Prefixes': ['inbox/'], 'Permissions': ['PutObject', 'GetObject']}; the in-prefix PutObject and GetObject through the alias succeeded. So state and the scope round-trip are fine; only the enforcement is missing.

## Steps to Reproduce
1. s3 CreateBucket for a directory bucket: Bucket=<name>--<azid>--x-s3, CreateBucketConfiguration={Location:{Type:AvailabilityZone,Name:<azid>}, Bucket:{DataRedundancy:SingleAvailabilityZone,Type:Directory}}.
2. s3control CreateAccessPoint(AccountId=<account>, Name=<point>--<azid>--xa-s3, Bucket=<that bucket>); note the returned Alias.
3. s3control PutAccessPointScope(AccountId=<account>, Name=<point>, Scope={Prefixes:["inbox/"], Permissions:["PutObject","GetObject"]}); confirm with GetAccessPointScope.
4. s3 PutObject(Bucket=<Alias>, Key="inbox/kept.txt", Body=...) — admitted (positive control).
5. s3 PutObject(Bucket=<Alias>, Key="elsewhere/blocked.txt", Body=...) — AWS refuses with 403 AccessDenied / "Access Denied"; the emulator answers 200 and stores the object.
6. s3 ListObjectsV2(Bucket=<bucket>) — AWS lists only "inbox/kept.txt"; the emulator also lists "elsewhere/blocked.txt".
7. s3control DeleteAccessPointScope then repeat step 5 — it should now be admitted (the emulator cannot distinguish this state, since it admits the write either way).
