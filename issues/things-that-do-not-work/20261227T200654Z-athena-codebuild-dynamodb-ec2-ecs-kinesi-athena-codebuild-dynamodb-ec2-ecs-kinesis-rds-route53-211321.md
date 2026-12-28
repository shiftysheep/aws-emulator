Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys
Issue-Key: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys|_run_cli#37|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.rds#AmazonRDSv19 com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: c6907a0c85de63b6e875b376a29c8575a663d7f2

# athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm: `cdk destroy --all` exits 1 — deleting a DynamoDB table that carries a resource-based policy is refused ResourceInUseException ('pending resource-based policy update') forever, so the StreamTables stack ends DELETE_FAILED

> _Note: this issue was identified against the code base at commit `c6907a0c85de63b6e875b376a29c8575a663d7f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteTable

## Description
THIS BUNDLE CONTAINS 1 CAUSE. It must be closed before this issue is submitted. The failing check is marked neither ALREADY FILED nor OWNED.

Cause 1 of 1: a DynamoDB table that has a resource-based policy attached can never be deleted. The table is held in the 'pending previous resource-based policy update' state indefinitely, so every DeleteTable against it — including the one CloudFormation issues when deleting the stack that owns it — is refused 400 ResourceInUseException with 'Attempt to change a resource which is still in use: Table: <table> has a pending resource-based policy update.' The AWS::DynamoDB::Table resource handler surfaces that as a terminal ResourceConflict, the stack ends DELETE_FAILED, and `cdk destroy --all` exits 1 with the estate still standing.
Failing check id: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys.

AWS: Smithy (com-amazonaws-dynamodb-dynamodb-20120810) binds ResourceInUseException (client, HTTP 400) to DeleteTable, and the recording does show that refusal — but only for the brief window in which a just-written resource policy is still settling (the DynamoDB constraints guide documents roughly 15 s); the message's fixed head is 'Attempt to change a resource which is still in use: Table: ' and its fixed tail ' has a pending resource-based policy update.', with the table name taken from the request. Recorded behavior for the estate itself: with the policy written minutes earlier at deploy time, `cdk destroy --all` deletes every stack, each AWS::DynamoDB::Table (policied or not) reaches DELETE_COMPLETE, and the CLI exits 0.
Emulator: the hold never lapses, so the delete issued long after the policy was applied is still refused. Replay tail: '❌  <stack>-StreamTables: destroy failed DeploymentError: The stack named <stack>-StreamTables is in a failed state ... : DELETE_FAILED (The following resource(s) failed to delete: [TableWithPolicyAFCF9324]. ): Resource handler returned message: "Attempt to change a resource which is still in use: Table: <table>-with-policy has a pending resource-based policy update." (HandlerErrorCode: ResourceConflict)', and `cdk destroy --all` exits 1 where 0 is required.
Why: every teardown of an estate containing a policied table is permanently stuck. Test fixtures, CI pipelines, CloudFormation/CDK destroy and any replacement that requires deleting the table leak the resource and leave a stack a client cannot remove; worse, the failure is reported as terminal (ResourceConflict), so CloudFormation does not retry it.
Fix: the dynamodb service crate's pending-resource-policy mark — it must clear once the policy write settles, so DeleteTable (and further policy writes) stop being refused; and the AWS::DynamoDB::Table resource provider's delete path should treat a ResourceInUseException naming a pending policy update as retryable rather than a terminal ResourceConflict. The same hold is reported from the DynamoDB API side in the companion issue filed in this sweep for dynamodb.put-resource-policy-revision-id-conflict-rejected / dynamodb.resource-policy-revision-mismatch; the hold itself was introduced by fixed issue 20261222T181422Z-dynamodb-a-table-s-resource-based-policy-write.md, whose cause 2 required exactly this refusal for the settle window only.
Related but NOT covering this: open issue 20261227T075830Z-athena-codebuild-dynamodb-ec2-ecs-kinesi-...-r6.md reports `cdk bootstrap` failing for this same check on the toolkit StagingBucket's S3 calls; in this run bootstrap and `cdk deploy --all` both succeeded and the run reached `cdk destroy --all`, so that issue's cause is not what fails here and it does not carry this replay key.
Traces: the failing check id above.

## Evidence
Behavioral suite replay against the emulator built from this checkout: 2759/2829 (97.5%). The `### athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm` heading answers 0/1, and the single check carries verdict 'mismatch', marked neither ALREADY FILED nor OWNED.

[mismatch] athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys
  Raised at _run_cli: assert result.returncode == 0
  AssertionError: `cdk destroy --all` exited 1, expected 0; output tail: '... ❌  sim2real-ds-5187fb2aebb8-StreamTables: destroy failed DeploymentError: The stack named sim2real-ds-5187fb2aebb8-StreamTables is in a failed state. You may need to delete it from the AWS console : DELETE_FAILED (The following resource(s) failed to delete: [TableWithPolicyAFCF9324]. ): Resource handler returned message: "Attempt to change a resource which is still in use: Table: sim2real-ds-5187fb2aebb8-with-policy has a pending resource-based policy update." (RequestToken: ea9710f1-..., HandlerErrorCode: ResourceConflict)'
  Legs that PASSED and must keep passing: `cdk bootstrap`, `cdk deploy --all` for the whole two-region storage estate, and the serve phase ahead of the destroy.
  expected: `cdk destroy --all` exits 0; the StreamTables stack reaches DELETE_COMPLETE with its policied table deleted.
  actual:   exit 1; stack DELETE_FAILED on the AWS::DynamoDB::Table logical id TableWithPolicy..., refused with HTTP 400 ResourceInUseException and the pending-policy message, reported to CloudFormation as HandlerErrorCode ResourceConflict.

Fixed text vs values: 'Attempt to change a resource which is still in use: Table: ' and ' has a pending resource-based policy update.' are fixed text; the table name, stack name, logical-id suffix and RequestToken are this run's values. The requirement is that the delete succeeds once the policy write has settled, not any particular one of those values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Minimal reproduction, no CDK needed: CreateTable(TableName=<t>, BillingMode=PAY_PER_REQUEST, KeySchema=[{pk,HASH}]); wait table_exists; PutResourcePolicy(ResourceArn=<arn>, Policy=<valid account-root Allow document>).
3. Wait well past the documented settle window (e.g. 60 s), then call DeleteTable(TableName=<t>).
   Expected: 200 with TableStatus DELETING, and DescribeTable eventually ResourceNotFoundException.
   Actual: 400 ResourceInUseException 'Attempt to change a resource which is still in use: Table: <t> has a pending resource-based policy update.' — repeatably, with no lapse.
4. Full path: synthesize the CDK storage estate, `cdk bootstrap`, `cdk deploy --all` (both succeed), then `cdk destroy --all`. The StreamTables stack ends DELETE_FAILED on its AWS::DynamoDB::Table carrying a resource policy and the CLI exits 1.
5. Required: the pending-policy mark lapses after the write settles, DeleteTable then succeeds, and a ResourceInUseException naming a pending policy update is retried by the AWS::DynamoDB::Table delete handler rather than reported as terminal ResourceConflict.
6. Or replay the check id in trace_ids.
