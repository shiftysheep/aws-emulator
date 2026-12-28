Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__synthetics.cfn-synthetics-canary-properties-and-getatt-read-back-then-resources-removed-on-delete
Issue-Key: cloudformation__synthetics.cfn-synthetics-canary-properties-and-getatt-read-back-then-resources-removed-on-delete|run#11|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.synthetics#Synthetics
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.synthetics#Synthetics
Issue-Commit: b67c690bd9d8a6af22ad47c178534c0850b6c78c

# cloudformation__synthetics: the AWS::S3::Bucket beside the canary ends CREATE_FAILED, so the whole canary stack rolls back (ROLLBACK_COMPLETE) and the canary is never provisioned

> _Note: this issue was identified against the code base at commit `b67c690bd9d8a6af22ad47c178534c0850b6c78c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares an AWS::S3::Bucket carrying nothing but an explicit, valid BucketName — alongside a Lambda-trust AWS::IAM::Role and an AWS::Synthetics::Canary whose ArtifactS3Location is {"Fn::Sub": "s3://${Bucket}"} and whose ExecutionRoleArn is {"Fn::GetAtt": ["Role", "Arn"]} — fails that bucket resource and drives the stack to ROLLBACK_COMPLETE. Failing check: cloudformation__synthetics.cfn-synthetics-canary-properties-and-getatt-read-back-then-resources-removed-on-delete.

AWS: recorded behavior only for the resource-type semantics (these are CloudFormation resource properties, not Smithy members). An AWS::S3::Bucket whose only property is a syntactically valid, unused, lower-case BucketName is the plainest declaration of that type: CloudFormation calls S3 CreateBucket for that name in the stack's region, propagates the stack's Tags onto it, the resource reaches CREATE_COMPLETE and Ref returns the bucket name. With the bucket, the named role and the canary all created, DescribeStacks settles the stack at StackStatus CREATE_COMPLETE and the canary is real at Synthetics (Smithy: cloudformation#StackStatus carries both CREATE_COMPLETE and ROLLBACK_COMPLETE and cloudformation#ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED — the status values are well-formed; it is the terminal state that is wrong). ROLLBACK_COMPLETE is reserved for a stack whose creation genuinely failed, and AWS has no reason to refuse a CreateBucket for a fresh name of this form.

Emulator: DescribeStacks settles the stack at ROLLBACK_COMPLETE. The decisive (non *_IN_PROGRESS) DescribeStackEvents rows are, in order, ('Bucket', 'CREATE_FAILED'), ('Role', 'CREATE_COMPLETE'), then the rollback's ('Bucket', 'DELETE_COMPLETE'), ('Role', 'DELETE_COMPLETE') and (<stack name>, 'ROLLBACK_COMPLETE'). The per-resource CREATE_FAILED row IS recorded against the bucket's logical id, so only the bucket's creation is refused; 'Canary' appears in no row at all, because its ArtifactS3Location/Fn::Sub dependency on the bucket was never satisfied and its create was never attempted. The check's row dump carries no ResourceStatusReason, so the exact S3 refusal code/message the emulator recorded is not in the replay output; what is deterministic is that the bucket resource fails and the stack rolls back. Hypothesis (stated neither by the model nor by the recording): the AWS::S3::Bucket create arm is refused by the in-process S3 call it makes — services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/data_and_storage.rs:2626 create_bucket (CreateBucket, with CreateBucketConfiguration.LocationConstraint set at line 2636 whenever region != DEFAULT_REGION) or the follow-up configure_bucket (line 2739), of which the propagated-tag PutBucketTagging is the only call a property-less declaration reaches; the refusal is reported after discard_created_bucket (line 2707) deletes the bucket again, which matches the rollback leaving no bucket behind. Many already-open issues in other service headings record that this refusal is S3's own AuthorizationHeaderMalformed ('expecting us-east-1') SigV4 region gate.

Why: a client cannot deploy a CloudWatch Synthetics canary the documented way. A canary must name an artifact bucket, and the standard template puts that bucket in the same stack; because the bucket is the canary's dependency, the entire stack is lost and no canary, role or bucket survives. The client gets ROLLBACK_COMPLETE with every created resource torn down instead of a working estate, and every one of the canary's declared properties (Ref, Fn::GetAtt Id/State, Handler, ArtifactS3Location, Schedule, RuntimeVersion, ProvisionedResourceCleanup) and the delete-time cleanup of the canary's provisioned resources are unobservable.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm (state/provisioner/data_and_storage.rs: create_bucket and configure_bucket) and the in-process S3 transport those calls go through — a declaration carrying only BucketName must create the bucket and reach CREATE_COMPLETE so the dependent canary is then provisioned; file and line citations are under Evidence.

Note: this failure is NOT covered by the open issue 20261203T064047Z-cloudformation-synthetics-3-net-new-causes-getcanary-keeps.md. That issue carries the same check id but a different replay key (its assertion is the later `assert got == want and want["State"] == "READY"` GetCanary read-back, which the check can only reach after the stack reaches CREATE_COMPLETE); it describes ArtifactS3Location/schedule normalization and a missing NAME_CONFLICT_VALIDATION row, not a failing bucket resource. The stack now fails strictly earlier than that issue's assertions.

Traces: cloudformation__synthetics.cfn-synthetics-canary-properties-and-getatt-read-back-then-resources-removed-on-delete.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 28/29 checks passed (96.6%), 1 mismatched. cloudformation__synthetics scored 2/3 with this one failure; synthetics itself scored 26/26.

Expected (AWS): DescribeStacks(StackName=<stack id>).Stacks[0].StackStatus == "CREATE_COMPLETE", with a ('Bucket', 'CREATE_COMPLETE') event row, a ('Canary', 'CREATE_COMPLETE') row, and Outputs resolving CanaryName (Ref Canary), CanaryId/CanaryState (Fn::GetAtt) and RoleArn.

Actual (emulator):
  File "check_cloudformation__synthetics_cfn_synthetics_canary_properties_and_getatt_read_back_then_resources_removed_on_delete.py", line 245, in run
    assert status == "CREATE_COMPLETE", (
  AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Bucket', 'CREATE_FAILED'), ('Role', 'CREATE_COMPLETE'), ('Bucket', 'DELETE_COMPLETE'), ('Role', 'DELETE_COMPLETE'), ('sim2real-behav-cfn-syncny-863e6c8937a8', 'ROLLBACK_COMPLETE')]

The stack name, bucket name, role name and canary name in that line are per-run generated values and are not part of the requirement; the requirements are the terminal status CREATE_COMPLETE and a CREATE_COMPLETE row for the Bucket resource (and consequently for Canary). Note that 'Canary' appears in no row: its create was never attempted because its Fn::Sub/Fn::GetAtt dependency on the failed bucket was unresolved.

Code the hypothesis points at, in services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/data_and_storage.rs: line 2626 `pub(super) async fn create_bucket` (CreateBucket; LocationConstraint set at line 2636 for every region other than DEFAULT_REGION), line 2684 the boxed `configure_bucket` call, line 2739 `async fn configure_bucket` (the propagated-tag PutBucketTagging is the only call a BucketName-only declaration reaches), and line 2707 `discard_created_bucket`, which deletes the bucket again when any follow-up call is refused.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running cloudformation__synthetics.cfn-synthetics-canary-properties-and-getatt-read-back-then-resources-removed-on-delete.
2. Or, directly: CreateStack(StackName=<unique>, Capabilities=["CAPABILITY_NAMED_IAM"], Tags=[{Key: sim2real, Value: <stack name>}], TemplateBody=JSON with Resources = {"Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique lower-case name, <=63 chars>"}}, "Role": {"Type": "AWS::IAM::Role", "Properties": {"RoleName": "<unique>", "AssumeRolePolicyDocument": lambda.amazonaws.com sts:AssumeRole trust policy}}, "Canary": {"Type": "AWS::Synthetics::Canary", "Properties": {"Name": "<unique>", "Code": {"Handler": "index.handler", "Script": "<SyntheticsLogger script>"}, "ArtifactS3Location": {"Fn::Sub": "s3://${Bucket}"}, "ExecutionRoleArn": {"Fn::GetAtt": ["Role", "Arn"]}, "Schedule": {"Expression": "rate(0 minute)"}, "RuntimeVersion": "syn-nodejs-puppeteer-9.0", "StartCanaryAfterCreation": false, "ProvisionedResourceCleanup": "AUTOMATIC"}}} and Outputs taking Ref Canary plus Fn::GetAtt of Canary.Id, Canary.State and Role.Arn.
3. Poll DescribeStacks(StackName=<StackId>) every 2 s until the status is terminal.
4. Observe ROLLBACK_COMPLETE instead of CREATE_COMPLETE and DescribeStackEvents showing ('Bucket', 'CREATE_FAILED') with no event at all for 'Canary'; read that event's ResourceStatusReason to see the S3 refusal the provisioner recorded.
5. The requirement: the bucket resource reaches CREATE_COMPLETE, the canary resource is then provisioned, the stack reaches CREATE_COMPLETE, synthetics DescribeCanaries(Names=[<canary name>]) lists it and GetCanary answers the declared properties with Status.State READY; DeleteStack then removes all three resources and GetCanary answers ResourceNotFoundException "Canary not found."
