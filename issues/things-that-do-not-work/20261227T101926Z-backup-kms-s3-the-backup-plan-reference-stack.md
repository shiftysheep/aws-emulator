Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__kms__s3.refarch-bkp-e2e-review-backup-plan-cross-region-lifecycle
Issue-Key: backup__kms__s3.refarch-bkp-e2e-review-backup-plan-cross-region-lifecycle|phase#3|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3
Issue-Commit: 950c744759884d531fedc428da4d427cc07697e8

# backup__kms__s3: the Backup-plan reference stack cannot be deployed — CreateStack ends ROLLBACK_COMPLETE, so the whole four-phase lifecycle stops in phase 1

> _Note: this issue was identified against the code base at commit `950c744759884d531fedc428da4d427cc07697e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
ONE net-new root cause under this service heading.

Cause 1 of 1 — the reference-architecture stack for a Backup plan with a versioned, KMS-encrypted S3 bucket rolls back during create. Failing check: backup__kms__s3.refarch-bkp-e2e-review-backup-plan-cross-region-lifecycle.
AWS: CreateStack with this template provisions every resource it declares (the KMS key, the versioned S3 bucket, the backup vault, the backup plan and its selection) and the stack reaches CREATE_COMPLETE, after which GetBackupPlan / ListBackupSelections / GetBackupSelection answer the plan's service defaults and S3 GetBucketEncryption reports the bucket's SSE algorithm; the stack then destroys cleanly. Recorded behavior only for the template's contents — the recording shows the deploy phase completing.
Emulator: the stack settles in ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so phase 1 of 4 ('deploy') fails and the solve, cleanup and destroy phases never run. Hypothesis: the stack's S3 bucket is the resource refused, by the same CloudFormation→S3 signing-region mismatch already filed as 20261227T092052Z-codecommit-codepipeline-glue-iam-lambda-the-refarch-glue.md (ArtifactBucket CREATE_FAILED wrapping S3 400 AuthorizationHeaderMalformed, "the region 'us-west-2' is wrong; expecting 'us-east-1'") and visible in this same replay under appintegrations__cloudformation__kms__s3; that issue is filed under another service heading and does not carry this check's replay key. The replay records only the stack's terminal status, so this cause is grounded in the rollback itself.
Why: a client following the Backup reference architecture gets a rolled-back stack for a valid template and no Backup estate at all — no vault, no plan, no selection — so every downstream read it would make is unanswerable.
Fix: the CloudFormation resource providers this template uses (and the internal S3/KMS/Backup clients they call through) must provision each declared resource so the stack reaches CREATE_COMPLETE; start with the stack's AWS::S3::Bucket provider and the region it signs for.

## Evidence
Expected (AWS): phase 1 'deploy' ends with the stack in CREATE_COMPLETE.
Actual (emulator):
  AssertionError: [phase 1/4 deploy] stack sim2real-bkp-e2e-<id> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE -- read its stack events for the resource that failed
The stack name is a per-run value; the requirement is the terminal status CREATE_COMPLETE for this template.

## Steps to Reproduce
1. Boot the emulator in a non-us-east-1 region (the suite replays us-west-2).
2. CreateStack with the check's deployments/cfn-backup-plan-s3/template.json (KMS key + versioned S3 bucket + Backup vault + plan + selection).
3. Poll DescribeStacks until terminal: it reports ROLLBACK_COMPLETE rather than CREATE_COMPLETE.
4. Read DescribeStackEvents for the CREATE_FAILED resource and its handler reason.
