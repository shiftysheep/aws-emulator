Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudwatch__s3__sns__sqs.cfn-changeset-include-nested-stacks-lists-child-resource-changes
Issue-Key: cloudformation__cloudwatch__s3__sns__sqs.cfn-changeset-include-nested-stacks-lists-child-resource-changes|run#13|AssertionError|assert status == "CREATE_COMPLETE", f"the parent stack ended in {status!r}"
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.s3#AmazonS3 com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# cloudformation__cloudwatch__s3__sns__sqs: a parent stack whose only resource is an AWS::CloudFormation::Stack with an S3 TemplateURL rolls back, so IncludeNestedStacks change sets are never graded

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack on a parent template whose single resource is an AWS::CloudFormation::Stack pointing at a child template object in S3 (TemplateURL) ends ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so the nested child stack is never created and the whole IncludeNestedStacks change-set contract is unreachable. The bucket and both child template objects are created successfully by the check's own S3 client calls (create_bucket with CreateBucketConfiguration.LocationConstraint=<region> and put_object both succeed), so the failure is in the S3 read CloudFormation performs for itself when resolving TemplateURL.

AWS: a parent stack with a nested AWS::CloudFormation::Stack reaches CREATE_COMPLETE, the child queue is created with VisibilityTimeout 30, and CreateChangeSet(ChangeSetType=UPDATE, IncludeNestedStacks=True) then surfaces exactly one nested ChangeSetId whose own Changes name the child's modified resource (ChildQueue); executing it sets the previewed VisibilityTimeout without replacing the queue. Smithy (cloudformation): CreateChangeSet.IncludeNestedStacks, DescribeChangeSet -> Changes[].ResourceChange.ChangeSetId. A TemplateURL in the caller's own region is fetched by the service and accepted.

Emulator: the parent stack reaches ROLLBACK_COMPLETE. Across this run every S3 call the emulator's CloudFormation makes for itself is refused with 400 AuthorizationHeaderMalformed "The authorization header is malformed; the region '<caller region>' is wrong; expecting 'us-east-1'" (fixed sentence frame; the two region names are its only variable parts), which is exactly the TemplateURL-fetch path this nested stack needs.

Why: nested stacks and every TemplateURL-based workflow (change sets, SAM/CDK packaged templates) are unusable; a client gets a rolled-back parent stack and no indication that the child template was readable.

Fix: the S3 client CloudFormation uses internally to fetch TemplateURL (and the S3 request-authorization region gate it hits) must sign for the request's own region; the nested AWS::CloudFormation::Stack resource handler then has to create and report the child stack.

Note: open issue 20261227T075830Z-cloudformation-dynamodb-s3-every-s3-call-cloudformation-makes.md reports the same 'expecting us-east-1' gate on CloudFormation's own S3 calls under a different service heading; it does not carry this check's replay key.

Traces: the failing check below.

## Evidence
Expected (AWS): the parent stack reaches CREATE_COMPLETE; the child's ChildQueue reports VisibilityTimeout '30'; the parent change set created with IncludeNestedStacks=True exposes one nested ChangeSetId whose Changes list ['ChildQueue'].
Actual (emulator): AssertionError: the parent stack ended in 'ROLLBACK_COMPLETE' — nothing after the deploy is graded. The emulator's own S3 reads in this run are refused 400 AuthorizationHeaderMalformed ('the region us-west-2 is wrong; expecting us-east-1'), while the check's direct create_bucket/put_object of the child templates succeed.

## Steps to Reproduce
1. In a non-us-east-1 region, create a bucket (CreateBucketConfiguration.LocationConstraint=<region>) and PutObject two child templates (child-v1.json with VisibilityTimeout 30, child-v2.json with 45).
2. CreateStack with a parent template whose only resource is AWS::CloudFormation::Stack with TemplateURL={Ref: ChildTemplateUrl} pointing at child-v1.json, Capabilities CAPABILITY_IAM/CAPABILITY_NAMED_IAM/CAPABILITY_AUTO_EXPAND.
3. Poll DescribeStacks: the parent ends ROLLBACK_COMPLETE; DescribeStackEvents shows the nested-stack resource failing on the TemplateURL fetch.
4. (Never reached) CreateChangeSet(ChangeSetType=UPDATE, UsePreviousTemplate=True, IncludeNestedStacks=True, ChildTemplateUrl=child-v2.json) and inspect the nested change set's Changes.
