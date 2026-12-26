Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: databrew__kms.profile-job-naming-a-missing-kms-key-rejected databrew__kms.recipe-job-under-a-kms-key-its-role-may-not-use-rejected
Issue-Key: databrew__kms.profile-job-naming-a-missing-kms-key-rejected|_refusal#15|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: databrew__kms.recipe-job-under-a-kms-key-its-role-may-not-use-rejected|_refusal#23|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew com.amazonaws.kms#TrentService
Issue-Commit: 421aa6a1696254e339c3888bf541332a390cb40b

# databrew__kms: 2 net-new causes — CreateProfileJob and CreateRecipeJob accept SSE-KMS jobs without ever exercising the named KMS key as the job role, so a nonexistent key and a key the role may not use are both created instead of refused

> _Note: this issue was identified against the code base at commit `421aa6a1696254e339c3888bf541332a390cb40b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfileJob

## Description
Two distinct, net-new root causes: neither DataBrew job-create operation performs the write-probe against the named encryption key that AWS performs, so both out-of-band KMS refusal classes are missing. Both are grounded in failing behavioral checks of this suite and are not covered by any open issue.

Cause 1 of 2: CreateProfileJob with EncryptionMode SSE-KMS and an EncryptionKeyArn naming a key that does not exist is accepted.
AWS: Smithy: databrew CreateProfileJob takes EncryptionMode (enum, SSE-KMS | SSE-S3) and EncryptionKeyArn (@length 20..2048) and declares ValidationException (httpError 400) and AccessDeniedException (httpError 403) among its errors; the model does not express key existence, so the behavior is recorded behavior only, per https://docs.aws.amazon.com/databrew/latest/dg/encryption-at-rest.html. At create time DataBrew assumes the job's RoleArn and attempts a probe s3:PutObject under the named key into the job's OutputLocation. A key ARN that resolves to no key makes that probe fail, and the create is refused with HTTP 400, code ValidationException, message "<RoleArn> received an error when calling s3:PutObject with key <EncryptionKeyArn> for location s3://<OutputLocation.Bucket>/<OutputLocation.Key>. Error: Key '<EncryptionKeyArn>' does not exist" — the fixed text is "... received an error when calling s3:PutObject with key ... for location s3://... . Error: Key '...' does not exist", with the role ARN, key ARN and output location taken from the request. Nothing is created: DescribeJob for that name is then refused ResourceNotFoundException "Job <name> wasn't found.", and ListJobs(DatasetName=...) holds only the control job created with a live key.
Emulator: the request is answered HTTP 200 with the job name (e.g. {'Name': '<job>'} at content-length 45) — the key is never resolved against KMS, no probe is performed, and the job is persisted, so the follow-on DescribeJob succeeds where AWS 404s and ListJobs holds a job AWS never created.
Why: a client that relies on create-time validation to catch a mistyped, deleted or cross-account key ARN gets a job that looks healthy and only fails later at run time (or silently writes unencrypted); the emulator cannot be used to exercise the key-validation branch of a deployment pipeline, and inventory assertions over ListJobs diverge.
Fix: the CreateProfileJob handler's validation (services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/create_profile_job.rs) — when EncryptionMode is SSE-KMS it must resolve EncryptionKeyArn against KMS state before persisting anything and raise the ValidationException above for a key that does not exist, leaving no job behind.
Traces: databrew__kms.profile-job-naming-a-missing-kms-key-rejected.

Cause 2 of 2: CreateRecipeJob with EncryptionMode SSE-KMS under a key the job role may not use is accepted.
AWS: Smithy: databrew CreateRecipeJob declares AccessDeniedException (httpError 403) and ValidationException (httpError 400); authorization against the key is not expressible in the model, so this too is recorded behavior only. The same create-time probe runs as the assumed job role, so when the role's identity policy does not allow kms:GenerateDataKey on the named key the create is refused with HTTP 403, code AccessDeniedException, message "Access denied to s3:PutObject with key <EncryptionKeyArn> for <RoleArn> for location s3://<bucket>/<output key>. Error: User: arn:<partition>:sts::<account>:assumed-role/<role name>/DataBrewAccessTestSession is not authorized to perform: kms:GenerateDataKey on resource: <EncryptionKeyArn> because no identity-based policy allows the kms:GenerateDataKey action" — fixed text as quoted, with the key ARN, role ARN, output location, account and role name taken from the request and the caller's identity (the session name DataBrewAccessTestSession is fixed text). Nothing is created: DescribeJob is refused ResourceNotFoundException "Job <name> wasn't found." Once the role's policy is amended to allow that key, the byte-identical request is accepted and DescribeJob reads back EncryptionMode SSE-KMS with that EncryptionKeyArn.
Emulator: the request is answered HTTP 200 with the job name — the role's permissions on the key are never evaluated, so the refusal never occurs and the before/after-grant distinction that defines this behavior disappears.
Why: a client that tests least-privilege job roles against the emulator sees every key accepted, so a misconfigured role ships and fails in production at run time; no AccessDeniedException is ever produced for the KMS authorization class, and the retry-until-accepted pattern clients use around IAM propagation cannot be exercised.
Fix: the CreateRecipeJob handler's validation (services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/create_recipe_job.rs) — for EncryptionMode SSE-KMS it must evaluate the job role's identity policy for kms:GenerateDataKey on the named key and raise the AccessDeniedException above when it is not allowed, persisting no job. Cause 1's existence check belongs on this path too, and Cause 2's authorization check on CreateProfileJob's; the shared probe is best factored into one encryption-validation helper both handlers call.
Traces: databrew__kms.recipe-job-under-a-kms-key-its-role-may-not-use-rejected.

## Evidence
Cause 1 — databrew__kms.profile-job-naming-a-missing-kms-key-rejected
  Request: CreateProfileJob(Name=<job>, DatasetName=<ds>, RoleArn=<role>, LogSubscription=DISABLE, EncryptionMode="SSE-KMS", EncryptionKeyArn=arn:aws:kms:<region>:<account>:key/00000000-0000-4000-8000-000000000000, OutputLocation={Bucket:<bucket>, Key:"profile/"})
  Expected: ("ValidationException", "<RoleArn> received an error when calling s3:PutObject with key <key> for location s3://<bucket>/profile/. Error: Key '<key>' does not exist"), and then DescribeJob(Name=<job>) -> ("ResourceNotFoundException", "Job <job> wasn't found.")
  Actual: HTTP 200 — AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'Name': 'sim2real-xsvc-brew-pj-<suffix>'}

Cause 2 — databrew__kms.recipe-job-under-a-kms-key-its-role-may-not-use-rejected
  Request: CreateRecipeJob(Name=<job>, DatasetName=<ds>, RoleArn=<role>, LogSubscription=DISABLE, EncryptionMode="SSE-KMS", EncryptionKeyArn=<key the role's policy omits>, RecipeReference={Name:<recipe>, RecipeVersion:"1.0"}, Outputs=[{Format:CSV, Location:{Bucket:<bucket>, Key:"out/"}}])
  Expected: ("AccessDeniedException", "Access denied to s3:PutObject with key <key> for <RoleArn> for location s3://<bucket>/out/. Error: User: arn:<partition>:sts::<account>:assumed-role/<role>/DataBrewAccessTestSession is not authorized to perform: kms:GenerateDataKey on resource: <key> because no identity-based policy allows the kms:GenerateDataKey action"), then DescribeJob -> ("ResourceNotFoundException", "Job <job> wasn't found.")
  Actual: HTTP 200 — AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'Name': 'sim2real-xsvc-brew-rj-<suffix>'}
  (The control job created under the key the role IS granted is accepted in both AWS and the emulator; the identifiers above are this run's values filling the message template.)

## Steps to Reproduce
Cause 1:
1. kms CreateKey -> <key_arn>; s3 CreateBucket -> <bucket>; PutObject <bucket>/in/rows.csv; iam CreateRole trusting databrew.amazonaws.com with s3 read/write on <bucket> and kms:GenerateDataKey/kms:Decrypt on "*" -> <role_arn>.
2. databrew CreateDataset over s3://<bucket>/in/rows.csv.
3. databrew CreateProfileJob(Name=<n>, DatasetName=<ds>, RoleArn=<role_arn>, LogSubscription=DISABLE, EncryptionMode="SSE-KMS", EncryptionKeyArn="arn:aws:kms:<region>:<account>:key/00000000-0000-4000-8000-000000000000", OutputLocation={Bucket:<bucket>, Key:"profile/"}). Observed: HTTP 200 {"Name": "<n>"}. Expected: HTTP 400 ValidationException with the "...Error: Key '<key>' does not exist" message and no job created.
4. databrew DescribeJob(Name=<n>) — expected ResourceNotFoundException "Job <n> wasn't found."; ListJobs(DatasetName=<ds>) must hold only the control job created with the live <key_arn>.

Cause 2:
1. kms CreateKey twice -> <granted>, <withheld>; CreateBucket <bucket> + PutObject in/rows.csv; CreateRole trusting databrew.amazonaws.com and attach a policy granting s3 access on <bucket> and kms:GenerateDataKey/kms:Decrypt on <granted> ONLY.
2. databrew CreateDataset over the object; CreateRecipe with one UPPER_CASE step; PublishRecipe.
3. CreateRecipeJob under <granted> — accepted (control).
4. CreateRecipeJob(Name=<n>, ..., EncryptionMode="SSE-KMS", EncryptionKeyArn=<withheld>, Outputs=[{Format:CSV, Location:{Bucket:<bucket>, Key:"out/"}}]). Observed: HTTP 200 {"Name": "<n>"}. Expected: HTTP 403 AccessDeniedException with the kms:GenerateDataKey message and no job created (DescribeJob -> ResourceNotFoundException).
5. Amend the role's policy to also allow <withheld>, re-issue the identical request: it must now be accepted and DescribeJob must read EncryptionMode "SSE-KMS" and EncryptionKeyArn <withheld>.
