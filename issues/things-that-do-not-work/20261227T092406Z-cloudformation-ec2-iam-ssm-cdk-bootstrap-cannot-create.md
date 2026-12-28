Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__iam__ssm.cdk-vpc-context-lookup-denied-lookup-role-fails-synth
Issue-Key: cloudformation__ec2__iam__ssm.cdk-vpc-context-lookup-denied-lookup-role-fails-synth|_bootstrap#21|AssertionError|assert r.returncode == 0, (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# cloudformation__ec2__iam__ssm: `cdk bootstrap` cannot create the toolkit StagingBucket — the AWS::S3::Bucket handler's S3 calls are refused with AuthorizationHeaderMalformed 'expecting us-east-1', so no CDK context lookup or synth can run

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under the suite heading `### cloudformation__ec2__iam__ssm`, grounded in the failing check in trace_ids, which the replay did not mark ALREADY FILED or OWNED.

=== Cause 1 of 1: the AWS::S3::Bucket resource handler's S3 calls are answered AuthorizationHeaderMalformed, so the CDK toolkit stack's StagingBucket reaches CREATE_FAILED and `cdk bootstrap` exits non-zero ===
AWS: AWS::S3::Bucket in the CDK toolkit template creates the staging bucket in the bootstrap Region and reaches CREATE_COMPLETE; the toolkit stack settles at DescribeStacks StackStatus CREATE_COMPLETE (Smithy: DescribeStacks -> Stack$StackStatus, enum StackStatus value CREATE_COMPLETE) and `cdk bootstrap` exits 0. S3's AuthorizationHeaderMalformed (HTTP 400, message "The authorization header is malformed; the region '<signed region>' is wrong; expecting '<bucket region>'" — the two Region names are the only values, the rest is fixed text) is served ONLY when the request's SigV4 credential-scope Region differs from the Region the addressed bucket actually lives in, which is not the case here. Resource-type properties are not Smithy members, so the provider behaviour itself is recorded behavior.
Emulator: the StagingBucket resource fails and CloudFormation relays the handler's reason verbatim: 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest)'. Note the handler's CreateBucket itself succeeded ("the bucket it created") and the follow-up configuration call and the rollback DeleteBucket are both refused, so the gate is on calls that address an existing bucket. The Region names, request ids and RequestToken are per-run values; the requirement is that no such refusal is served at all. `cdk bootstrap` therefore exits rc=1.
Why: the CDK toolkit cannot be bootstrapped, so nothing downstream of it runs: no asset publishing, no `cdk deploy`, and — as here — no context-provider behaviour (a denied lookup role must still let `cdk synth` write a template carrying the dummy vpc-12345 and exit non-zero). Every CDK-based client is blocked at its first command.
Fix: the AWS::S3::Bucket resource handler in the CloudFormation crate and the Region its S3 client resolves and signs for; equivalently the S3 SigV4 credential-scope Region check that insists on us-east-1 for a bucket created with LocationConstraint = the request Region.
Traces (check ids): cloudformation__ec2__iam__ssm.cdk-vpc-context-lookup-denied-lookup-role-fails-synth.

No open issue carries this replay key. 20261227T075830Z-cloudformation-dynamodb-lambda-cdk-bootstrap-cannot-create-the.md reports the same StagingBucket failure under the `cloudformation__dynamodb__lambda` heading, and 20261227T075830Z-cloudformation-dynamodb-s3-every-s3-call-cloudformation-makes.md under `cloudformation__dynamodb__s3`; both carry a disjoint set of check ids.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 1398/1614 passed (86.6%). The `### cloudformation__ec2__iam__ssm` heading scored 0/1, and the single failure is in trace_ids and is not marked ALREADY FILED or OWNED.

- cdk-vpc-context-lookup-denied-lookup-role-fails-synth [mismatch]: AssertionError: cdk bootstrap failed rc=1: '4/StagingBucket  (AWS::S3::Bucket StagingBucket) Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: 44579AB11EEB332A, Extended Request ID: 04351dda...) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: 98B2D51805C52A64, ...) (SDK Attempt Count: 1)" (RequestToken: 9e80cb24-2373-1225-4a7b-e216525d989e, HandlerErrorCode: InvalidRequest)'
- The failure is in the check's `_bootstrap` helper at its `assert r.returncode == 0`, i.e. before any of the VPC build, the three synths or the inline teardown the check exists to grade. Request ids, the RequestToken and the toolkit qualifier prefix are per-run values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. With Region = us-west-2 and a toolkit qualifier, run `cdk bootstrap` against the emulator. It must exit 0 and the toolkit stack must reach CREATE_COMPLETE; the emulator fails StagingBucket and exits rc=1.
3. Minimal repro without the CDK: CreateStack in us-west-2 with TemplateBody {"AWSTemplateFormatVersion":"2010-09-09","Resources":{"StagingBucket":{"Type":"AWS::S3::Bucket","Properties":{"BucketName":"<unique>"}}}} and poll DescribeStacks until terminal — it must be CREATE_COMPLETE. Read DescribeStackEvents for logical id 'StagingBucket' and inspect ResourceStatusReason for the relayed AuthorizationHeaderMalformed sentence.
4. Once bootstrap succeeds, confirm what it gates: with the CDK lookup role denied, `cdk synth` must still write a template containing the dummy vpc id 'vpc-12345' and exit non-zero.
