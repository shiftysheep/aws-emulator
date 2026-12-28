Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__mwaa.deploy-mwaa-environment-round-trip-and-delete cloudformation__mwaa.deploy-mwaa-environment-network-configuration-single-subnet-rejected
Issue-Key: cloudformation__mwaa.deploy-mwaa-environment-round-trip-and-delete|run#9|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__mwaa.deploy-mwaa-environment-network-configuration-single-subnet-rejected|failed_reason#14|AssertionError|assert len(rows) == 1, f"expected one {status} row for {logical_id}, got {rows!r}"
Issue-Finder-Service: com.amazonaws.mwaa#AmazonMWAA
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.mwaa#AmazonMWAA
Issue-Commit: 4fe709437c13a9436fe2da4f0447925938735ef5

# cloudformation__mwaa: the plain AWS::S3::Bucket in both MWAA deploy templates ends CREATE_FAILED, so every MWAA stack rolls back (ROLLBACK_COMPLETE) and neither the environment round-trip nor the SubnetIds rejection is ever reached

> _Note: this issue was identified against the code base at commit `4fe709437c13a9436fe2da4f0447925938735ef5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a template resource of type AWS::S3::Bucket declared with no BucketName (only VersioningConfiguration.Status=Enabled and Tags) fails to create inside CloudFormation's own provisioning path, which fails the resource, rolls the whole stack back, and therefore prevents every resource that depends on the bucket — here the AWS::MWAA::Environment, whose SourceBucketArn is Fn::GetAtt [Bucket, Arn] — from ever being attempted.

Failing check ids for this cause: cloudformation__mwaa.deploy-mwaa-environment-round-trip-and-delete, cloudformation__mwaa.deploy-mwaa-environment-network-configuration-single-subnet-rejected

AWS: recorded behavior only (an AWS::S3::Bucket is a CloudFormation resource type, not a Smithy-modelled operation). A template resource `"Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"VersioningConfiguration": {"Status": "Enabled"}, "Tags": [...]}}` is valid: BucketName is OPTIONAL and CloudFormation generates the physical bucket name itself (stack name + logical id + a random suffix, lower-cased) and creates the bucket in the stack's own Region. The resource reaches CREATE_COMPLETE, Fn::GetAtt [Bucket, Arn] resolves to arn:<partition>:s3:::<generated-name>, and the stack goes on to create the resources that depend on it. The MWAA half of the recording then holds: the two-subnet stack reaches CREATE_COMPLETE with the environment AVAILABLE, and the one-subnet stack reaches ROLLBACK_COMPLETE with exactly one CREATE_FAILED event row for LogicalResourceId MwaaEnvironment carrying the property-validation reason (Smithy, mwaa: NetworkConfiguration.SubnetIds -> SubnetList @length min 2 max 2 is the underlying bound). Nothing in either recording shows the bucket itself failing.

Emulator: the Bucket resource ends CREATE_FAILED and the stack rolls back. In the round-trip check DescribeStackEvents shows ('Vpc','CREATE_COMPLETE'), ('Bucket','CREATE_FAILED'), every other resource CREATE_COMPLETE, then the full DELETE_COMPLETE sweep and the stack row ROLLBACK_COMPLETE — so the stack ends ROLLBACK_COMPLETE instead of CREATE_COMPLETE and no MWAA environment is ever created (the check never reaches ListEnvironments/GetEnvironment, the GetAtt comparison, or the delete half). In the single-subnet-rejection check the same Bucket resource fails first; the stack does reach ROLLBACK_COMPLETE, but MwaaEnvironment is never attempted, so DescribeStackEvents has NO CREATE_FAILED row for it at all (`expected one CREATE_FAILED row for MwaaEnvironment, got []`) and the property-validation reason can no longer be graded. Hypothesis: this is the same bucket-provisioning failure a large family of open issues already reports for other services — e.g. 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md (an AWS::S3::Bucket with no BucketName ends CREATE_FAILED), 20261227T074216Z-emr-glue-s3-every-cloudformation-stack-carrying-an.md and 20261227T075343Z-cloudformation-s3-s3control-an-aws-s3-bucket-in.md (the bucket handler's own S3 call is refused 400 AuthorizationHeaderMalformed, "expecting 'us-east-1'") — none of which carries these two MWAA check ids, so neither covers them; the replay here reports only the resource status, not the reason text.

Note also open issue 20261112T024755Z-cloudformation-mwaa-a-template-property-that-violates-the.md: it lists the single-subnet check id and reports a WRONG CREATE_FAILED reason for MwaaEnvironment. That failure mode is no longer reachable — the check now dies earlier, on the missing CREATE_FAILED row, because the bucket fails before MWAA is called. This issue is the upstream blocker, not that reason-text defect.

Why: a client cannot deploy any MWAA environment at all through CloudFormation, because every documented MWAA template carries the DAG source bucket in the same stack and the environment's SourceBucketArn points at it. CreateStack is accepted and then silently rolled back, so IaC pipelines (CDK, SAM, change-set review, CI deploys) see a ROLLBACK_COMPLETE for a template AWS accepts, with the failure attributed to the bucket rather than to anything the user wrote. Every downstream contract of the stack — Ref/GetAtt outputs, the environment's AVAILABLE status, the stack-delete teardown, and CloudFormation's own property-validation reason for a bad resource property — becomes unobservable.

Fix: the AWS::S3::Bucket resource handler in CloudFormation's resource-provisioning path — the create handler must generate a physical bucket name when BucketName is absent and must issue its own S3 CreateBucket against the stack's Region with correctly signed/region-scoped credentials, so the resource reaches CREATE_COMPLETE and Fn::GetAtt Arn resolves; the CREATE_FAILED event writer should surface the underlying S3 refusal in the resource's ResourceStatusReason.

Traces: cloudformation__mwaa.deploy-mwaa-environment-round-trip-and-delete (assertion at check line 350: stack ended 'ROLLBACK_COMPLETE' with ('Bucket','CREATE_FAILED')); cloudformation__mwaa.deploy-mwaa-environment-network-configuration-single-subnet-rejected (assertion in failed_reason at check line 117/326: no CREATE_FAILED row for MwaaEnvironment).

## Evidence
Check cloudformation__mwaa.deploy-mwaa-environment-round-trip-and-delete (mismatch), assertion at line 350:
  AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Vpc', 'CREATE_COMPLETE'), ('Bucket', 'CREATE_FAILED'), ('Sg', 'CREATE_COMPLETE'), ('PrivateRouteTable', 'CREATE_COMPLETE'), ('PrivateSubnet2', 'CREATE_COMPLETE'), ('PrivateSubnet1', 'CREATE_COMPLETE'), ... every VPC endpoint 'CREATE_COMPLETE' ..., ('Bucket', 'DELETE_COMPLETE'), ... full delete sweep ..., (<stack>, 'ROLLBACK_COMPLETE')]
  Expected (AWS): stack status CREATE_COMPLETE, Bucket CREATE_COMPLETE, MwaaEnvironment CREATE_COMPLETE and GetEnvironment Status == 'AVAILABLE'.
  Actual (emulator): Bucket CREATE_FAILED; MwaaEnvironment never appears in the event list at all; stack ROLLBACK_COMPLETE.

Check cloudformation__mwaa.deploy-mwaa-environment-network-configuration-single-subnet-rejected (mismatch), assertion in failed_reason (line 117) reached from line 326:
  AssertionError: expected one CREATE_FAILED row for MwaaEnvironment, got []
  Expected (AWS): exactly one CREATE_FAILED event for LogicalResourceId MwaaEnvironment whose ResourceStatusReason is
    "Properties validation failed for resource MwaaEnvironment with message:\n#/NetworkConfiguration/SubnetIds: expected minimum item count: 2, found: 1"
  (fixed text: "Properties validation failed for resource ", " with message:", the newline, "#", ": expected minimum item count: ", ", found: "; variable parts taken from the template and the resource schema: the logical id, the JSON pointer of the offending property, the schema minimum and the supplied count).
  Actual (emulator): no CREATE_FAILED row for MwaaEnvironment exists, because the stack had already rolled back on the same unnamed AWS::S3::Bucket resource (identical Bucket declaration to the round-trip template: VersioningConfiguration.Status=Enabled plus Tags, no BucketName). The stack status assertion (ROLLBACK_COMPLETE) passed, as did the positive-control two-subnet CREATE change set.

The bucket declaration common to both templates:
  "Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"VersioningConfiguration": {"Status": "Enabled"}, "Tags": [{"Key": "sim2real-env", "Value": <env name>}]}}
and the dependency that makes it fatal:
  "MwaaEnvironment".Properties.SourceBucketArn = {"Fn::GetAtt": ["Bucket", "Arn"]}

Stack names, environment names, generated bucket names and request tokens in the replay are per-run values and are not part of the requirement.

Smithy (mwaa): NetworkConfiguration.SubnetIds -> SubnetList, @length min 2 max 2, member SubnetId pattern ^subnet-[a-zA-Z0-9\-._]+$ — the bound behind the reason text that is now unreachable.

## Steps to Reproduce
1. CreateStack with a template containing an AWS::EC2::VPC, two private subnets, a security group, an AWS::IAM::Role, and an AWS::S3::Bucket declared WITHOUT BucketName:
     "Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"VersioningConfiguration": {"Status": "Enabled"}, "Tags": [{"Key": "k", "Value": "v"}]}}
   plus an AWS::MWAA::Environment whose SourceBucketArn is {"Fn::GetAtt": ["Bucket", "Arn"]} and whose NetworkConfiguration.SubnetIds names BOTH subnets; pass Capabilities=["CAPABILITY_IAM"].
2. Poll DescribeStacks(StackName=<StackId>) until terminal.
   Observed: ROLLBACK_COMPLETE. Expected: CREATE_COMPLETE.
3. Page DescribeStackEvents(StackName=<StackId>): the Bucket row is CREATE_FAILED while every EC2 resource is CREATE_COMPLETE, and MwaaEnvironment never appears. Expected: Bucket CREATE_COMPLETE with a CloudFormation-generated physical bucket name, MwaaEnvironment CREATE_COMPLETE.
4. On a CREATE_COMPLETE stack, mwaa GetEnvironment(Name=<env name>) should report Status 'AVAILABLE' with the declared EnvironmentClass/WebserverAccessMode/DagS3Path/SourceBucketArn/MinWorkers/MaxWorkers, and the stack's GetAtt outputs (Arn, CeleryExecutorQueue, DatabaseVpcEndpointService, WebserverVpcEndpointService, WebserverUrl) should equal MWAA's own values. None of this is reachable today.
5. Negative twin: submit the same template with NetworkConfiguration.SubnetIds naming only ONE subnet. The stack does reach ROLLBACK_COMPLETE, but DescribeStackEvents contains no CREATE_FAILED row for MwaaEnvironment (the bucket failed first), so CloudFormation's property-validation reason "Properties validation failed for resource MwaaEnvironment with message:\n#/NetworkConfiguration/SubnetIds: expected minimum item count: 2, found: 1" can never be observed.
