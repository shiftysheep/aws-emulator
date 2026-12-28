Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__s3.sseinv-e2e-report-unencrypted-s-buckets-lifecycle
Issue-Key: kms__s3.sseinv-e2e-report-unencrypted-s-buckets-lifecycle|phase#3|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3
Issue-Commit: 950c744759884d531fedc428da4d427cc07697e8

# kms__s3: the SSE-inventory reference stack cannot be deployed — CreateStack ends ROLLBACK_COMPLETE, so all five lifecycle phases stop in phase 1

> _Note: this issue was identified against the code base at commit `950c744759884d531fedc428da4d427cc07697e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
ONE net-new root cause under this service heading.

Cause 1 of 1 — the SSE-inventory stack (buckets with differing default encryption plus the KMS key that encrypts one of them) rolls back during create. Failing check: kms__s3.sseinv-e2e-report-unencrypted-s-buckets-lifecycle.
AWS: CreateStack with this template provisions every declared AWS::S3::Bucket and AWS::KMS::Key — CloudFormation calls S3 CreateBucket in the stack's own region, signed for that region — and the stack reaches CREATE_COMPLETE, after which the scenario seeds sample.csv into the KMS-encrypted bucket and answers with s3.ListBuckets, s3.GetBucketLocation and s3.GetBucketEncryption, then destroys the stack cleanly. Smithy (services/service-com-amazonaws-s3-amazons3): CreateBucket PUT /{Bucket} models only BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409).
Emulator: the stack settles in ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so phase 1 of 5 ('deploy') fails and setup, solve, cleanup and destroy never run. Hypothesis: the stack's AWS::S3::Bucket resources are the ones refused, by the same CloudFormation→S3 signing-region mismatch already filed as 20261227T092052Z-codecommit-codepipeline-glue-iam-lambda-the-refarch-glue.md (ArtifactBucket CREATE_FAILED wrapping S3 400 AuthorizationHeaderMalformed, "the region 'us-west-2' is wrong; expecting 'us-east-1'"), which is filed under another service heading and does not carry this check's replay key; the same rollback signature appears in this replay under appintegrations__cloudformation__kms__s3, where the failing resource IS named as the stack's S3 bucket. The recording here reports only the stack's terminal status, so this cause is grounded in the rollback itself.
Why: the whole estate a caller needs to ask 'which of my buckets are unencrypted' cannot be created, so GetBucketEncryption is never asked of any of them and a valid template is reported as a failed deployment.
Fix: the CloudFormation AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and S3's request-authorization region check must agree on the region this deployment serves, so the declared buckets reach CREATE_COMPLETE.

## Evidence
Expected (AWS): phase 1 'deploy' ends with the stack in CREATE_COMPLETE.
Actual (emulator):
  AssertionError: [phase 1/5 deploy] stack sim2real-sseinv-e2e-<id> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE -- read its stack events for the resource that failed
The stack name is a per-run value; the requirement is the terminal status CREATE_COMPLETE for this template.

## Steps to Reproduce
1. Boot the emulator in a non-us-east-1 region (the suite replays us-west-2).
2. CreateStack with the check's deployments/cfn-sse-inventory/template.json (several AWS::S3::Bucket resources with differing default encryption, plus an AWS::KMS::Key).
3. Poll DescribeStacks until terminal: it reports ROLLBACK_COMPLETE rather than CREATE_COMPLETE.
4. Read DescribeStackEvents for the CREATE_FAILED resource and its handler reason; then call S3 CreateBucket directly in the same region to confirm the direct path succeeds.
