Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__iam__s3.gjwr-bucket-name-reuse-from-the-expected-region-rejected
Issue-Key: glue__iam__s3.gjwr-bucket-name-reuse-from-the-expected-region-rejected|run#6|AssertionError|assert code == "BucketAlreadyOwnedByYou", (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3
Issue-Commit: edf3629b29a6980370186f37f824b2a23a2db350

# s3 CreateBucket: re-creating a bucket name you already own in another region is refused IllegalLocationConstraintException instead of BucketAlreadyOwnedByYou

> _Note: this issue was identified against the code base at commit `edf3629b29a6980370186f37f824b2a23a2db350`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucket

## Description
Cause 1 of 1: CreateBucket does not treat the S3 bucket namespace as global across regions — a second CreateBucket for a name the SAME account already owns in a DIFFERENT region is refused as a location-constraint error instead of as an already-owned bucket.

  AWS: Smithy (com.amazonaws.s3#AmazonS3, CreateBucket): the operation binds PUT /{Bucket} with success code 200 and models exactly TWO errors — `BucketAlreadyExists` (@error client, httpError 409) and `BucketAlreadyOwnedByYou` (@error client, httpError 409). `IllegalLocationConstraintException` is NOT a modeled error of CreateBucket. The Smithy doc of `BucketAlreadyOwnedByYou` states the rule directly: "The bucket you tried to create already exists, and you own it. Amazon S3 returns this error in all Amazon Web Services Regions except in the North Virginia Region. For legacy compatibility, if you re-create an existing bucket that you already own in the North Virginia Region, Amazon S3 ...". So outside us-east-1 the required refusal is HTTP 409, `Error.Code` = `BucketAlreadyOwnedByYou`, `Error.Message` = `Your previous request to create the named bucket succeeded and you already own it.` — that message is entirely FIXED text for this error class; it carries no request- or state-derived part (the bucket name appears only in the `Error.BucketName`/`Resource` field, not in the sentence). The bucket's location is unaffected by the refused create: a following GetBucketLocation still reports the region the bucket was FIRST created in (reported as a null/absent LocationConstraint when that region is us-east-1).

  Emulator: the second CreateBucket, issued against the region the caller is talking to with `CreateBucketConfiguration.LocationConstraint` set to that same region, is refused with `Error.Code` = `IllegalLocationConstraintException` — an error that is not modeled on CreateBucket at all, and which S3 raises only when the LocationConstraint in the body disagrees with the endpoint being addressed (it does not here; the constraint equals the caller's region). The emulator is evidently matching the existing bucket's recorded region against the requesting region and reporting that as a bad location constraint, rather than recognising that the name is already taken by this same account.

  Why: S3 bucket names are a single global namespace, and clients depend on CreateBucket being idempotent-ish for a name they already own: provisioning and bootstrap code (CDK/Terraform/CloudFormation-style ensure-bucket helpers, and the Glue job/temp-dir bucket setup this check exercises) calls CreateBucket unconditionally and treats `BucketAlreadyOwnedByYou` as "already provisioned, continue". With `IllegalLocationConstraintException` instead, those callers see an unretryable client fault of a different class: they either abort the whole deployment or conclude the request body was malformed and retry with a different LocationConstraint, which can never succeed. The error is also unmodeled for this operation, so a strictly-generated SDK client cannot map it to a typed exception at all. Clients also lose the ability to distinguish "name taken by another account" (`BucketAlreadyExists`) from "name already mine" (`BucketAlreadyOwnedByYou`).

  Fix: the CreateBucket handler's pre-create validation order and its name lookup in the bucket state (services/service-com-amazonaws-s3-amazons3/src/ops/create_bucket.rs). Existence of the name must be resolved against the GLOBAL bucket namespace before any region/LocationConstraint comparison: if the name exists and is owned by the calling account, refuse with BucketAlreadyOwnedByYou (409) and AWS's fixed sentence; if it exists under another owner, BucketAlreadyExists; only a LocationConstraint that disagrees with the addressed endpoint may raise IllegalLocationConstraintException. The refused create must leave the bucket's stored location untouched so GetBucketLocation keeps reporting the creation region. Note: the open issue 20261221T005927Z-s3-2-net-new-causes-copyobject-echoes-the.md also concerns CreateBucket refusals, but its Cause 2 is about a bucket NAME/CreateBucketConfiguration BODY shape mismatch answering InvalidBucketName instead of MalformedXML; it does not carry this check's replay key and does not cover cross-region name reuse.

  Traces: glue__iam__s3.gjwr-bucket-name-reuse-from-the-expected-region-rejected

## Evidence
Check: glue__iam__s3.gjwr-bucket-name-reuse-from-the-expected-region-rejected [mismatch]

Sequence: CreateBucket(Bucket=<name>) in region A (us-east-1 in this run) succeeds; then CreateBucket(Bucket=<same name>, CreateBucketConfiguration={'LocationConstraint': B}) against region B (us-west-2 in this run, i.e. the caller's own region, so the constraint matches the endpoint).

  expected (real AWS, recorded): HTTP 409, Error.Code = 'BucketAlreadyOwnedByYou',
                                Error.Message = 'Your previous request to create the named bucket succeeded and you already own it.'
                                (fixed sentence, no request-derived part), and a following
                                GetBucketLocation still reports region A.
  actual (emulator):            Error.Code = 'IllegalLocationConstraintException'

Harness assertion:
  File "check_glue__iam__s3_gjwr_bucket_name_reuse_from_the_expected_region_rejected.py", line 35, in run
    assert code == "BucketAlreadyOwnedByYou", (...)
  AssertionError: CreateBucket 'sim2real-gjwr-bkt-<id>' in us-west-2 while it exists in us-east-1 raised 'IllegalLocationConstraintException', expected BucketAlreadyOwnedByYou

(The bucket name, the generated id suffix and the particular region pair above are one run's values; the requirement is the refusal class. The check derives its region pair from ctx.region, so ANY two distinct commercial regions grade the same claim.)

Model citation: Smithy CreateBucket errors = [BucketAlreadyExists (client, httpError 409), BucketAlreadyOwnedByYou (client, httpError 409)]; http = PUT /{Bucket}, code 200. IllegalLocationConstraintException is absent from that error list.

Because the create is refused with the wrong class, the two assertions after it (the fixed refusal message, and GetBucketLocation still reporting the creation region) are never reached and are unverified — both are part of this requirement.

## Steps to Reproduce
1. Pick two distinct commercial regions A and B (e.g. A = us-east-1, B = us-west-2).
2. CreateBucket a fresh, globally-unique name in region A (no CreateBucketConfiguration when A is us-east-1, otherwise LocationConstraint=A). It succeeds.
3. With the SAME account/credentials, call CreateBucket for that same name against region B, with CreateBucketConfiguration={'LocationConstraint': B} (omit the configuration if B is us-east-1) — i.e. the body's constraint agrees with the endpoint addressed.
4. Observe the refusal: Error.Code is 'IllegalLocationConstraintException'. Required: HTTP 409 with Error.Code 'BucketAlreadyOwnedByYou' and Error.Message 'Your previous request to create the named bucket succeeded and you already own it.' (when B is not us-east-1).
5. After the refused create, call GetBucketLocation for the name from region B: it must still report region A (null/absent LocationConstraint if A is us-east-1).
