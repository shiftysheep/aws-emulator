Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__s3.bap-e2e-check-s-bucket-access-profiles-lifecycle
Issue-Key: iam__s3.bap-e2e-check-s-bucket-access-profiles-lifecycle|phase#6|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# iam__s3: the bucket-access-profiles stack ends ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so the IAM/S3 access-profile read-only replay never starts

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under the suite heading `### iam__s3`, grounded in the failing check in trace_ids, which the replay did not mark ALREADY FILED or OWNED (the heading's other two failures are OWNED and excluded).

=== Cause 1 of 1: a stack declaring an S3 bucket plus two IAM profile users settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE ===
AWS: CreateStack mints a StackId and the stack settles at DescribeStacks StackStatus CREATE_COMPLETE (Smithy: CreateStack output CreateStackOutput$StackId; DescribeStacks -> Stack$StackStatus, enum StackStatus value CREATE_COMPLETE); the bucket and both IAM users then exist and answer their own services' reads, which is what the replay's remaining four phases depend on. Resource-type properties are not Smithy members, so the per-resource provider behaviour is recorded behavior.
Emulator: the stack rolls back in phase 1 of 5 ('deploy'), so the seed upload, the frozen read-only derivation from live policy and identity reads, the cleanup and the destroy phases never run. The check asserts only the terminal StackStatus, so the per-resource reason is not in the replay output. Hypothesis: the AWS::S3::Bucket resource is the failing one — elsewhere in this same replay that handler relays 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)', i.e. the handler's S3 calls are answered as though every bucket lived in us-east-1 regardless of the stack's Region. Re-read DescribeStackEvents for the CREATE_FAILED row to confirm which resource and reason.
Why: a client cannot provision a bucket plus the identities that read it through CloudFormation, so no bucket-access-profile estate can be stood up and a rollback is reported where AWS reports success. Every resource ordered behind the failing one is skipped.
Fix: the CloudFormation crate's resource handlers for the stack's resources and the Region they resolve and sign for — in particular the AWS::S3::Bucket handler's S3 client; equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a bucket created with LocationConstraint = the request Region.
Traces (check ids): iam__s3.bap-e2e-check-s-bucket-access-profiles-lifecycle.

No open issue carries this replay key; 20261227T075830Z-cloudformation-dynamodb-s3-every-s3-call-cloudformation-makes.md reports a matching bucket-handler cause under a different heading with a disjoint set of check ids.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 1398/1614 passed (86.6%). The `### iam__s3` heading scored 4/7 with 3 failures; the one in trace_ids is the only one the replay did not mark ALREADY FILED or OWNED.

- bap-e2e-check-s-bucket-access-profiles-lifecycle [mismatch]: AssertionError: [phase 1/5 deploy] stack sim2real-bap-lc-<token> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE -- read its stack events. The template under test is the check's deployments/bucket-access-profiles/template.json, which declares one bucket and two IAM profile users. Stack names and the token in them are per-run values; the requirement is the terminal StackStatus.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. In the request Region (us-west-2 in the replay), CreateStack the check's deployments/bucket-access-profiles/template.json with the IAM capability it needs and poll DescribeStacks until terminal. AWS reaches CREATE_COMPLETE; the emulator settles at ROLLBACK_COMPLETE.
3. Call DescribeStackEvents(StackName=<StackId>) and read the CREATE_FAILED row: note its LogicalResourceId and ResourceStatusReason. If it is the bucket, reduce further with CreateStack of TemplateBody {"AWSTemplateFormatVersion":"2010-09-09","Resources":{"Bucket":{"Type":"AWS::S3::Bucket","Properties":{"BucketName":"<unique>"}}}} in the same Region, which must reach CREATE_COMPLETE with HeadBucket answering 200 on the Ref value.
4. Once the deploy phase reaches CREATE_COMPLETE, confirm what it gates: upload the seed test-data.json object, then replay the read-only sequence that derives each user's effective bucket access from live IAM and S3 policy reads, then the cleanup and destroy phases.
