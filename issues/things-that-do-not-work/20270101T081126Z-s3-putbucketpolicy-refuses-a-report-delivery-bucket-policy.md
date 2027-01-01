Issue-Source: trace-sweep-divergence
Issue-Trace: backup-report-jobs-listing
Issue-Step: setup#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: backup-report-jobs-listing
Issue-Shape-Id: com.amazonaws.backup#CryoControllerUserManager
Issue-Key: s3|PutBucketPolicy|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager
Issue-Commit: 31dce0bc9035c62daee514a34b14f5baeb714cd2

# s3 PutBucketPolicy refuses a report-delivery bucket policy granting a service-linked role principal

> _Note: this issue was identified against the code base at commit `31dce0bc9035c62daee514a34b14f5baeb714cd2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketPolicy

## Description
1 cause.

Cause 1 of 1: a PutBucketPolicy that AWS accepts is refused with a 400, so the report-delivery bucket never receives its policy.

AWS: PutBucketPolicy replaces the bucket's policy and answers a success with NO body (Smithy: PutBucketPolicy, input Bucket @httpLabel @required and Policy @httpPayload @required, http PUT /{Bucket}?policy, output Unit, errors: none modeled — S3 words its refusals as unmodeled REST-XML errors). The recorded step expects HTTP 204 (recorded behavior only for the exact success status, which the model records as 200 while S3 answers 204 on the wire and the emulator's own PUT_BUCKET_POLICY_SUCCESS_STATUS agrees). The document in this step is the standard AWS Backup report-delivery bucket policy: it grants the AWS Backup reports service-linked role (arn:aws:iam::<account>:role/aws-service-role/reports.backup.amazonaws.com/AWSServiceRoleForBackupReports) s3:PutObject on the delivery prefix. AWS stores it and answers 204.

Emulator: the step answers HTTP 400 instead of 204, so nothing is stored. PutBucketPolicy resolves every Principal of the document against the live IAM store before storing it (services/service-com-amazonaws-s3-amazons3/src/ops/put_bucket_policy.rs -> crate::service::policy_principals::ungrantable_principal -> unresolvable_iam_identity, which refuses a role ARN the IAM store holds no record for) and answers the 400 MalformedPolicy whose message is the fixed text "Invalid principal in policy" with the offending value in <Detail>. The role principal this policy grants to is exactly the service-linked role the emulator never provisions (see the companion iam GetRole divergence in the same fixture, setup#5, where GetRole AWSServiceRoleForBackupReports answers 404 NoSuchEntity). So a principal AWS resolves is unresolvable here and a valid policy is rejected. Hypothesis: the 400 is this principal-resolution refusal rather than one of the handler's other MalformedPolicy clauses — the replay reports only the status for this step, and the other clauses (size, policy grammar, action/resource/condition-key faults) all accept this document's shape; whichever clause fires, the requirement is that the recorded document is ACCEPTED with 204 and an empty body.

Why: a client provisioning AWS Backup report delivery cannot grant the report writer access to its bucket. The put fails, the bucket keeps whatever policy it had, and every later report job that would write to the bucket is unauthorized — while the client has no valid document it could substitute, because the principal it is told is invalid is the one AWS itself publishes for this feature.

Fix: PutBucketPolicy's pre-store validation — specifically the principal-resolution gate in src/service/policy_principals.rs as reached from src/ops/put_bucket_policy.rs — must resolve an AWS service-linked role principal that the account legitimately holds (which requires the IAM side of the same fault to provision it); the success path itself (204 with no body) is already correct.

Traces: backup-report-jobs-listing#setup#6 (PutBucketPolicy, expected 204, got 400); related iam divergence backup-report-jobs-listing#setup#5.

## Evidence
Fixture backup-report-jobs-listing, step setup#6, operation s3 PutBucketPolicy.
Expected: HTTP 204, empty body, bucket policy stored.
Actual: HTTP 400 (replay detail: "status: expected 204, got 400"), nothing stored.
Model: PutBucketPolicy declares no errors, output Unit, PUT /{Bucket}?policy; the success carries no body.
Code: put_bucket_policy.rs refuses a document with code MalformedPolicy / status 400 / message "Invalid principal in policy" (const INVALID_PRINCIPAL_MESSAGE) when service/policy_principals.rs::ungrantable_principal cannot resolve a Principal; unresolvable_iam_identity returns true for any role ARN absent from the IAM store, and AWSServiceRoleForBackupReports is absent (same fixture, setup#5 GetRole -> 404 NoSuchEntity).

## Steps to Reproduce
1. Replay fixture backup-report-jobs-listing against the emulator.
2. Run its setup through the report-delivery bucket creation and step setup#5 (GetRole AWSServiceRoleForBackupReports).
3. Call s3 PutBucketPolicy on the report-delivery bucket with the recorded AWS Backup report-delivery policy, whose statement's Principal.AWS is arn:aws:iam::<account>:role/aws-service-role/reports.backup.amazonaws.com/AWSServiceRoleForBackupReports.
4. Observe HTTP 400 instead of HTTP 204, and that GetBucketPolicy still reports no policy for the bucket.
