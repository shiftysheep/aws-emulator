Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__quicksight.deploy-quicksight-direct-query-dataset-round-trip-then-stack-delete
Issue-Key: cloudformation__quicksight.deploy-quicksight-direct-query-dataset-round-trip-then-stack-delete|run#14|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.quicksight#QuickSight_20180401
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.quicksight#QuickSight_20180401
Issue-Commit: 6c7f33a9fb1b404dc3607f04b8eb553134125642

# cloudformation__quicksight: the direct-query dataset stack's AWS::S3::Bucket resource ends CREATE_FAILED, so the whole stack rolls back (ROLLBACK_COMPLETE) and no QuickSight dataset is ever provisioned

> _Note: this issue was identified against the code base at commit `6c7f33a9fb1b404dc3607f04b8eb553134125642`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause in this service's deploy suite. It is NOT covered by the open issue 20261216T231539Z-cloudformation-quicksight-7-net-new-causes-no-aws.md: that issue's Cause 7 describes this same check as never settling (the stack kept reporting an *_IN_PROGRESS status until the check budget expired, replay key `...|until#19|Timeout`). The stack now goes terminal promptly, but terminal in the WRONG state, and the failing resource is the plain S3 bucket, not a QuickSight resource — a different defect in a different component, so it is filed here.

=== Cause 1 of 1: a plain AWS::S3::Bucket resource in a CloudFormation template fails to create, rolling the stack back ===
AWS: a CreateStack whose template declares `AWS::S3::Bucket` with `BucketName` and a `PublicAccessBlockConfiguration` (all four flags true) creates the bucket and that resource reaches CREATE_RESOURCE/CREATE_COMPLETE; with every other resource of the template (AWS::Athena::WorkGroup, AWS::IAM::Role, AWS::QuickSight::DataSource, AWS::QuickSight::DataSet) also succeeding, DescribeStacks reports StackStatus `CREATE_COMPLETE` and the stack's Outputs resolve. Smithy (cloudformation): CreateStack returns CreateStackOutput{StackId}; DescribeStacks reports Stack{StackStatus} and a resource that cannot be created surfaces as a resource-level CREATE_FAILED event carrying a ResourceStatusReason, which then drives ROLLBACK. Recorded behavior: the recording for this check completes the create (CREATE_COMPLETE), then the rename UpdateStack (UPDATE_COMPLETE), then the DeleteStack (DELETE_COMPLETE); a plain S3 bucket is never the resource that fails.
Emulator: DescribeStacks settles the stack at `ROLLBACK_COMPLETE`. The decisive DescribeStackEvents rows are, oldest first: (`Results`, `CREATE_FAILED`), (`Results`, `DELETE_COMPLETE`), (`<stack-name>`, `ROLLBACK_COMPLETE`) — `Results` is the template's `AWS::S3::Bucket`, and it is the FIRST and ONLY resource that fails; nothing downstream of it (the Athena workgroup, the IAM role, the QuickSight DataSource and DataSet) is ever attempted. Hypothesis: the AWS::S3::Bucket provider's own CreateBucket call into the emulator's S3 is refused — the same shape already filed for other services as 400 AuthorizationHeaderMalformed ("expecting 'us-east-1'"), see the open issues 20261227T075343Z-cloudformation-s3-s3control-an-aws-s3-bucket-in.md, 20261227T074935Z-events-firehose-s3-every-cloudformation-deploy-in-this.md and 20261227T082420Z-cloudformation-synthetics-the-aws-s3-bucket-beside-the.md, none of which carry this service or this check; the replay here records only the resource status, not its reason, because the stack never reached CREATE_COMPLETE.
Why: a client cannot deploy ANY stack that pairs QuickSight resources with the S3 bucket they need (an Athena workgroup's query-results location is an S3 bucket, so every direct-query QuickSight estate needs one). The stack is rolled back and deleted, so the entire direct-query dataset surface — ListDataSets/DescribeDataSet readback by id and ARN, the CustomSql physical table and its declared and derived OutputColumns, the GetAtt Arn outputs, the stack's propagated `aws:cloudformation:*`/`sim2real` tags, the rename update that must keep the same dataset and CreatedTime, and the dataset's removal on stack delete — is unreachable. A caller sees a stack that "completed" into ROLLBACK_COMPLETE with no actionable reason for a resource AWS creates without difficulty.
Fix: the AWS::S3::Bucket resource provider's create path in the CloudFormation provisioning layer (and whatever it signs/addresses its own S3 CreateBucket with); the resource must reach CREATE_COMPLETE for a BucketName + PublicAccessBlockConfiguration property set, and when it genuinely cannot, the CREATE_FAILED event must carry S3's error code and message verbatim as the ResourceStatusReason so the rollback is diagnosable.
Traces: cloudformation__quicksight.deploy-quicksight-direct-query-dataset-round-trip-then-stack-delete

## Evidence
Suite: 27/49 passed; cloudformation__quicksight 0/17 (0%).

[mismatch] cloudformation__quicksight.deploy-quicksight-direct-query-dataset-round-trip-then-stack-delete
  File "check_cloudformation__quicksight_deploy_quicksight_direct_query_dataset_round_trip_then_stack_delete.py", line 375, in run
    assert status == "CREATE_COMPLETE", (
  AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Results', 'CREATE_FAILED'), ('Results', 'DELETE_COMPLETE'), ('sim2real-cfnqs-ds-<suffix>', 'ROLLBACK_COMPLETE')]
  (the stack name suffix is per-run and is not part of the requirement; the requirement is that `Results`, an AWS::S3::Bucket, does not fail)

Template resource that fails (from the check):
  "Results": {"Type": "AWS::S3::Bucket", "Properties": {
      "BucketName": <unique name>,
      "PublicAccessBlockConfiguration": {"BlockPublicAcls": true, "BlockPublicPolicy": true,
                                         "IgnorePublicAcls": true, "RestrictPublicBuckets": true}}}

Expected (AWS / the recording): DescribeStacks(StackName=StackId).Stacks[0].StackStatus == "CREATE_COMPLETE" within the create budget, with `Results` reaching CREATE_COMPLETE and the Athena workgroup, IAM role, QuickSight DataSource and DataSet all created after it; Outputs DataSetRef = `<AwsAccountId>|<DataSetId>`, DataSetArn = `arn:<partition>:quicksight:<region>:<account>:dataset/<DataSetId>`, SourceArn = `arn:<partition>:quicksight:<region>:<account>:datasource/<DataSourceId>`.
Actual: StackStatus "ROLLBACK_COMPLETE", `Results` CREATE_FAILED then DELETE_COMPLETE, no QuickSight resource attempted.

Note: this check previously failed with a different signature (budget timeout while the stack stayed *_IN_PROGRESS), recorded as Issue-Key `cloudformation__quicksight.deploy-quicksight-direct-query-dataset-round-trip-then-stack-delete|until#19|Timeout` on the open issue 20261216T231539Z-cloudformation-quicksight-7-net-new-causes-no-aws.md. The suite does not mark the current failure as owned by it.

## Steps to Reproduce
1. Boot the emulator and replay cloudformation__quicksight.deploy-quicksight-direct-query-dataset-round-trip-then-stack-delete.
2. Or directly: CreateStack(StackName=<name>, Capabilities=["CAPABILITY_NAMED_IAM"], Tags=[{sim2real:<name>}]) with a template whose Resources are an AWS::S3::Bucket named `Results` (BucketName set, PublicAccessBlockConfiguration with all four flags true), an AWS::Athena::WorkGroup whose ResultConfiguration.OutputLocation is Fn::Sub "s3://${Results}/out/", an AWS::IAM::Role, an AWS::QuickSight::DataSource (Type ATHENA) and an AWS::QuickSight::DataSet (ImportMode DIRECT_QUERY, CustomSql physical table).
3. Poll DescribeStacks(StackName=<StackId>) until the status is terminal.
4. Observe StackStatus `ROLLBACK_COMPLETE` instead of `CREATE_COMPLETE`.
5. Call DescribeStackEvents(StackName=<StackId>) and observe (`Results`, `CREATE_FAILED`) as the first non-IN_PROGRESS row; check the row's ResourceStatusReason for the S3 refusal behind it.
6. A minimal reproduction is a template with the `Results` bucket alone — the QuickSight resources are never reached.
