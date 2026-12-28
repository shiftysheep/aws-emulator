Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-workflow cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-alarm-config-workflow
Issue-Key: cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-workflow|_deploy_cfn#16|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Key: cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-alarm-config-workflow|_deploy_cfn#16|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.s3#AmazonS3
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# cloudwatch__iam__lambda__logs__opensearch__s3: the search-indexing pipeline stack ends ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so the whole OpenSearch indexing and alarm workflow is unreachable

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under the suite heading `### cloudwatch__iam__lambda__logs__opensearch__s3`, grounded in the two failing checks in trace_ids. Neither is marked ALREADY FILED or OWNED by the replay.

=== Cause 1 of 1: the deployed search-pipeline stack settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE ===
AWS: CreateStack mints a StackId and the stack settles at DescribeStacks StackStatus CREATE_COMPLETE (Smithy: CreateStack output CreateStackOutput$StackId; DescribeStacks -> Stack$StackStatus, enum StackStatus value CREATE_COMPLETE), after which the pipeline it declares — the S3 source bucket, the indexing Lambda and its role, the log group and the CloudWatch alarm — is live and the workflow's ordering assertions can run. Resource-type properties are not Smithy members, so the per-resource provider behaviour is recorded behavior.
Emulator: the stack rolls back on its very first deploy; both checks fail inside their `_deploy_cfn` helper at `raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")` with 'ROLLBACK_COMPLETE', so nothing the checks exist to grade (deployment ordering, the broken read-only-role variant, the alarm configuration) is ever exercised. These checks assert only the terminal StackStatus, so the per-resource reason is not in the replay output. Hypothesis: the stack's S3 source bucket is the failing resource — elsewhere in this same replay the AWS::S3::Bucket handler relays 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)', i.e. the handler's S3 calls are answered as though every bucket lived in us-east-1 regardless of the stack's Region. Re-read DescribeStackEvents for the CREATE_FAILED row to confirm which resource and reason.
Why: a client cannot provision a search-indexing pipeline by CloudFormation at all, and a rollback is reported where AWS reports success. Everything the deployment orders behind the failing resource — the Lambda, the log group, the alarm — is never created, so no part of the workflow can be reproduced.
Fix: the CloudFormation crate's resource handlers for the stack's resources and the Region they resolve and sign for — in particular the AWS::S3::Bucket handler's S3 client; equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a bucket created with LocationConstraint = the request Region.
Traces (check ids): cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-workflow, cloudwatch__iam__lambda__logs__opensearch__s3.cfn-search-indexing-pipeline-alarm-config-workflow.

No open issue carries these replay keys; 20261227T075830Z-cloudformation-dynamodb-s3-every-s3-call-cloudformation-makes.md reports a matching bucket-handler cause under a different heading with a disjoint set of check ids.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 1398/1614 passed (86.6%). The `### cloudwatch__iam__lambda__logs__opensearch__s3` heading shows both of its failures in trace_ids, neither marked ALREADY FILED or OWNED.

- cfn-search-indexing-pipeline-workflow [mismatch]: AssertionError: Stack sim2real-xsvc-stk-<token> ended in ROLLBACK_COMPLETE, raised from `_deploy_cfn` on the first deploy (the check's deployments/search-pipeline.yaml / search-domain.yaml templates).
- cfn-search-indexing-pipeline-alarm-config-workflow [mismatch]: AssertionError: Stack sim2real-xsvc-stk-<token> ended in ROLLBACK_COMPLETE, same helper, same first deploy.

Stack names and the token in them are per-run values; the requirement is the terminal StackStatus and, behind it, that no resource handler is refused.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running exactly the two check ids in trace_ids.
2. In the request Region (us-west-2 in the replay), deploy the checks' deployments/search-domain.yaml followed by deployments/search-pipeline.yaml via CreateStack and poll DescribeStacks until terminal. AWS reaches CREATE_COMPLETE; the emulator settles at ROLLBACK_COMPLETE.
3. Call DescribeStackEvents(StackName=<StackId>) and read the CREATE_FAILED row: note its LogicalResourceId and ResourceStatusReason. If it is the S3 source bucket, reduce further with CreateStack of TemplateBody {"AWSTemplateFormatVersion":"2010-09-09","Resources":{"Bucket":{"Type":"AWS::S3::Bucket","Properties":{"BucketName":"<unique>"}}}} in the same Region, which must reach CREATE_COMPLETE.
4. Once the stack reaches CREATE_COMPLETE, confirm what it gates: the indexing Lambda, its log group and the CloudWatch alarm are created in the declared order, and the read-only-role variant (deployments/search-pipeline-readonly-role.yaml) fails where the workflow expects it to.
