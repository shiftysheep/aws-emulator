Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam__lakeformation__s3.deploy-cfn-lakeformation-resource-round-trip-and-delete cloudformation__iam__lakeformation__s3.deploy-cfn-lakeformation-resource-invalid-role-arn-rejected
Issue-Key: cloudformation__iam__lakeformation__s3.deploy-cfn-lakeformation-resource-round-trip-and-delete|run#9|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__iam__lakeformation__s3.deploy-cfn-lakeformation-resource-invalid-role-arn-rejected|run#15|AssertionError|assert rows == want, f"validation rows {rows!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lakeformation#AWSLakeFormation com.amazonaws.s3#AmazonS3
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# cloudformation__iam__lakeformation__s3: 2 causes — a stack declaring AWS::S3::Bucket ends ROLLBACK_COMPLETE because the bucket handler's S3 calls are refused, and DescribeEvents emits no VALIDATION_ERROR OperationEvents for a property-pattern failure

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes under the suite heading `### cloudformation__iam__lakeformation__s3`, grounded in the two failing checks in trace_ids. Neither is marked ALREADY FILED or OWNED by the replay. Both causes must be closed before this issue is submitted.

=== Cause 1 of 2: an AWS::S3::Bucket resource cannot be created, so the whole stack settles at ROLLBACK_COMPLETE ===
AWS: AWS::S3::Bucket with an explicit BucketName creates the bucket in the stack's Region and reaches CREATE_COMPLETE; the stack reaches DescribeStacks StackStatus CREATE_COMPLETE (Smithy: DescribeStacks -> Stack$StackStatus, enum StackStatus value CREATE_COMPLETE) and resources ordered behind it (here an AWS::IAM::Role and an AWS::LakeFormation::Resource with DependsOn both) are then created. Resource-type properties are not Smithy members, so the provider behaviour itself is recorded behavior; the sibling CDK checks in this suite captured the handler's own reason verbatim.
Emulator: the bucket's create fails and the stack rolls back. DescribeStackEvents' decisive rows read [('Bucket', 'CREATE_FAILED'), ('Bucket', 'DELETE_COMPLETE'), ('<stack>', 'ROLLBACK_COMPLETE')], i.e. the bucket is the first and only resource to fail and everything behind it is never attempted. The reason this emulator relays for the same handler elsewhere in this replay is 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)' — the two Region names and the ids are per-run values; the requirement is that no such refusal is served. Hypothesis: the bucket handler's S3 client, or the S3 credential-scope check answering it, resolves the bucket's Region as us-east-1 regardless of the stack's Region.
Why: no stack containing an S3 bucket deploys, so Lake Formation data-lake registration — which always registers an S3 location — cannot be provisioned by CloudFormation at all, and the LakeFormation::Resource / IAM::Role resources behind the bucket are never exercised.
Fix: the AWS::S3::Bucket resource handler in the CloudFormation crate and the Region its S3 client resolves and signs for; equivalently the S3 SigV4 credential-scope gate it is refused by.
Traces (check ids): cloudformation__iam__lakeformation__s3.deploy-cfn-lakeformation-resource-round-trip-and-delete.

=== Cause 2 of 2: DescribeEvents returns no VALIDATION_ERROR OperationEvent for a resource property that violates its resource type's pattern ===
AWS: when a template property fails the resource type's schema validation, CloudFormation records a pre-provision validation event and DescribeEvents(StackName=<StackId>) serves it among OperationEvents. Smithy (cloudformation): DescribeEvents -> DescribeEventsOutput$OperationEvents (paginated on NextToken/OperationEvents); OperationEvent carries EventType (enum EventType, value VALIDATION_ERROR), LogicalResourceId, ValidationName, ValidationStatus (enum ValidationStatus, value FAILED), ValidationFailureMode (enum HookFailureMode, value FAIL), ValidationStatusReason and ValidationPath. For AWS::LakeFormation::Resource with RoleArn='not-a-valid-role-arn' the row is LogicalResourceId='LFResource', ValidationName='PROPERTY_VALIDATION', ValidationStatus='FAILED', ValidationFailureMode='FAIL', ValidationStatusReason='Property value [not-a-valid-role-arn] does not match pattern: ^arn:[a-z-]+:iam::([0-9]{12})?:.+$', ValidationPath='/Resources/LFResource/Properties/RoleArn'. In that reason the fixed text is 'Property value [' ... '] does not match pattern: ' and the pattern itself, which comes from the resource type's schema; the bracketed value is the rejected property value from the request, and the path is built from the logical id and property name in the request.
Emulator: the stack does settle at ROLLBACK_COMPLETE, but DescribeEvents serves no OperationEvents of EventType VALIDATION_ERROR at all — the filtered row list is empty, so every one of the six members above is absent. This is a distinct cause from Cause 1: closing the bucket handler will still leave the validation event unreported.
Why: a client cannot learn WHICH property of which resource was rejected or why. The whole point of DescribeEvents' validation rows is to name the offending path and pattern; with none served, a rolled-back stack is indistinguishable from any other rollback and tooling that reads ValidationStatusReason to surface template errors shows nothing.
Fix: the CloudFormation crate's pre-provision property validation (resource-type schema pattern checks) and the DescribeEvents handler/state that records and serves VALIDATION_ERROR OperationEvents.
Traces (check ids): cloudformation__iam__lakeformation__s3.deploy-cfn-lakeformation-resource-invalid-role-arn-rejected.

No open issue carries either replay key. 20261227T075830Z-cloudformation-dynamodb-s3-every-s3-call-cloudformation-makes.md describes a matching bucket-handler cause but under the `cloudformation__dynamodb__s3` heading with a disjoint set of check ids, and nothing filed concerns DescribeEvents' validation rows.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 1398/1614 passed (86.6%). The `### cloudformation__iam__lakeformation__s3` heading scored 0/2 — both failures are in trace_ids and neither is marked ALREADY FILED or OWNED.

Cause 1:
- deploy-cfn-lakeformation-resource-round-trip-and-delete [mismatch]: AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Bucket', 'CREATE_FAILED'), ('Bucket', 'DELETE_COMPLETE'), ('sim2real-behav-cfn-lfres-<token>', 'ROLLBACK_COMPLETE')]. The template is {Bucket: AWS::S3::Bucket with BucketName, ResourceRole: AWS::IAM::Role trusting lakeformation.amazonaws.com with an s3 read/write inline policy, LFResource: AWS::LakeFormation::Resource DependsOn [ResourceRole, Bucket]}; expected DescribeStacks StackStatus 'CREATE_COMPLETE'. Stack and bucket names are per-run values.

Cause 2:
- deploy-cfn-lakeformation-resource-invalid-role-arn-rejected [mismatch]: AssertionError: validation rows [], expected [('LFResource', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', 'Property value [not-a-valid-role-arn] does not match pattern: ^arn:[a-z-]+:iam::([0-9]{12})?:.+$', '/Resources/LFResource/Properties/RoleArn')]. The rows are built by paginating DescribeEvents(StackName=<StackId>) over OperationEvents and keeping EventType == 'VALIDATION_ERROR', reading LogicalResourceId, ValidationName, ValidationStatus, ValidationFailureMode, ValidationStatusReason and ValidationPath. The preceding assertion — that the stack settles at ROLLBACK_COMPLETE — passed, so the stack status is right and only the validation event is missing.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running exactly the two check ids in trace_ids.
2. Cause 1 (Region = us-west-2): CreateStack with Capabilities=['CAPABILITY_NAMED_IAM'] and a template whose Resources are an AWS::S3::Bucket with an explicit BucketName, an AWS::IAM::Role trusting lakeformation.amazonaws.com, and an AWS::LakeFormation::Resource (ResourceArn = arn:aws:s3:::<bucket>, RoleArn = the role's Arn, UseServiceLinkedRole false) DependsOn both. Poll DescribeStacks until terminal: it must be CREATE_COMPLETE. The emulator settles at ROLLBACK_COMPLETE; read DescribeStackEvents and confirm logical id 'Bucket' is the CREATE_FAILED row and read its ResourceStatusReason.
3. Cause 2: CreateStack the same template with RoleArn literally 'not-a-valid-role-arn'. The stack correctly settles at ROLLBACK_COMPLETE; now paginate DescribeEvents(StackName=<StackId>) and filter OperationEvents to EventType == 'VALIDATION_ERROR'. AWS serves exactly one row with LogicalResourceId 'LFResource', ValidationName 'PROPERTY_VALIDATION', ValidationStatus 'FAILED', ValidationFailureMode 'FAIL', ValidationStatusReason 'Property value [not-a-valid-role-arn] does not match pattern: ^arn:[a-z-]+:iam::([0-9]{12})?:.+$' and ValidationPath '/Resources/LFResource/Properties/RoleArn'; the emulator serves none.
4. Confirm the surrounding invariants still hold: DescribeStackResources on the rejected stack returns [], LakeFormation DescribeResource on the bucket ARN raises EntityNotFoundException and IAM GetRole on the role name raises NoSuchEntity.
