Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.deploy-trail-cloudformation-behaves cloudtrail.deploy-trail-cloudformation-logging-behaves
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.deploy-trail-cloudformation-behaves|_wait_for_stack#15|AssertionError|raise AssertionError(f"stack {stack_name} ended in {status}, expected {ok_status}")
Issue-Key: cloudtrail.deploy-trail-cloudformation-logging-behaves|run#11|WaiterError|cfn.get_waiter("stack_create_complete").wait(StackName=stack_name, WaiterConfig={"Delay": 2, "MaxAttempts": 1800})
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# cloudtrail: a CloudFormation-deployed AWS::CloudTrail::Trail is never provisioned — the stack's AWS::S3::Bucket resource fails and the stack ends ROLLBACK_COMPLETE, so StartLogging/IsLogging and the deployed EventSelectors are unreachable

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: both CloudTrail deploy checks build the documented trail template — AWS::S3::Bucket + AWS::S3::BucketPolicy with CloudTrail's delivery grant + AWS::CloudTrail::Trail DependsOn that policy — and in both the stack settles ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so GetTrail/GetTrailStatus/StartLogging and the deployed EventSelectors are never reached. Failing checks: cloudtrail.deploy-trail-cloudformation-behaves, cloudtrail.deploy-trail-cloudformation-logging-behaves.

AWS: CloudFormation provisions AWS::S3::Bucket with an S3 CreateBucket in the stack's own region, signed for that region, and the resource reaches CREATE_COMPLETE; the bucket policy and the AWS::CloudTrail::Trail (IsLogging false) are then created, after which CloudTrail GetTrail returns the trail, GetTrailStatus reports IsLogging=false, and StartLogging flips IsLogging to true. Smithy (s3): CreateBucket declares exactly BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409); AuthorizationHeaderMalformed is not a modeled error of it — it is S3's unmodeled 400 signing-mismatch refusal, raised only when the authorization header's credential-scope region does not match the region the addressed endpoint serves, and never for CloudFormation's own CreateBucket. Smithy (cloudformation): CreateStack declares only AlreadyExistsException / InsufficientCapabilitiesException / LimitExceededException / TokenAlreadyExistsException (400); the divergence is in resource provisioning after an accepted create, observable via DescribeStacks and DescribeStackEvents.

Emulator: the stack reaches ROLLBACK_COMPLETE. cloudtrail.deploy-trail-cloudformation-behaves asserts the terminal status directly ("stack <name> ended in ROLLBACK_COMPLETE, expected CREATE_COMPLETE"); cloudtrail.deploy-trail-cloudformation-logging-behaves uses the StackCreateComplete waiter, which raises WaiterError "Waiter encountered a terminal failure state: For expression \"Stacks[].StackStatus\" we matched expected path: \"ROLLBACK_COMPLETE\"". Neither check prints resource reasons, so only the terminal status is asserted here. Hypothesis: the first resource in both templates is an AWS::S3::Bucket (Properties just BucketName / {"Ref": "BucketName"}), and sibling clusters that DID print the reason for exactly this resource type record it as the emulator's own S3 answering HTTP 400 AuthorizationHeaderMalformed, wrapped as `Resource handler returned message: "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>' (Service: S3, Status Code: 400, ...)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)` — fixed text "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'", with both region tokens and the ids per-run values. Not covered by an open issue for this service: the same root cause is filed only under other service headings (20261227T074216Z-emr-glue-s3-every-cloudformation-stack-carrying-an.md, 20261227T075343Z-cloudformation-s3-s3control-an-aws-s3-bucket-in.md, 20261227T082950Z-cloudformation-s3-sts-the-aws-s3-bucketpolicy-lifecycle.md), and no open cloudtrail issue covers the CREATE of a CloudFormation trail stack.

Why: a client that deploys CloudTrail the documented way — through CloudFormation, with the log bucket and delivery policy in the same template — gets no trail at all, and the failure it is shown is a signing error no AWS deployment produces. CREATE_COMPLETE never happens, so the trail is not describable, StartLogging cannot be called, IsLogging never becomes true, and any EventSelectors declared in the template are never live. Infrastructure-as-code for audit logging is unusable against the emulator.

Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it uses for CreateBucket/DeleteBucket) and the S3 request-authorization region check must agree on the region this deployment serves, so the bucket reaches CREATE_COMPLETE; the AWS::S3::BucketPolicy and AWS::CloudTrail::Trail providers behind it must then create the trail with IsLogging honoured, so GetTrailStatus/StartLogging operate on a real trail.

Traces: cloudtrail.deploy-trail-cloudformation-behaves (_wait_for_stack, line 143), cloudtrail.deploy-trail-cloudformation-logging-behaves (botocore StackCreateComplete waiter).

## Evidence
Expected (AWS): StackStatus CREATE_COMPLETE; then GetTrail(Name) returns the trail, GetTrailStatus(Name).IsLogging is false, StartLogging(Name) succeeds and IsLogging becomes true within a minute.

Actual (emulator):
  cloudtrail.deploy-trail-cloudformation-behaves ->
    AssertionError: stack sim2real-cfn-trailstack-<id> ended in ROLLBACK_COMPLETE, expected CREATE_COMPLETE
  cloudtrail.deploy-trail-cloudformation-logging-behaves ->
    botocore.exceptions.WaiterError: Waiter StackCreateComplete failed: Waiter encountered a terminal failure state: For expression "Stacks[].StackStatus" we matched expected path: "ROLLBACK_COMPLETE" at least once
(the stack names are per-run values, not requirements)

Template resource that fails first, in both checks:
  "TrailBucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": <name or {"Ref": "BucketName"}>}}
followed by AWS::S3::BucketPolicy (CloudTrail AclCheck + Write statements) and AWS::CloudTrail::Trail with DependsOn the policy and IsLogging false.

Smithy: s3 CreateBucket errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409]; cloudformation CreateStack errors = [AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException, TokenAlreadyExistsException] (all 400).

## Steps to Reproduce
1. CreateStack (Capabilities CAPABILITY_IAM) with a template of three resources: AWS::S3::Bucket with just BucketName; AWS::S3::BucketPolicy on {"Ref": "TrailBucket"} granting cloudtrail.amazonaws.com s3:GetBucketAcl on the bucket ARN and s3:PutObject on <bucket>/AWSLogs/<account>/* ; AWS::CloudTrail::Trail with DependsOn the policy, S3BucketName {"Ref": "TrailBucket"}, IsLogging false, IsMultiRegionTrail false, IncludeGlobalServiceEvents true.
2. Poll DescribeStacks (or use the StackCreateComplete waiter) until terminal.
3. Observe ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
4. DescribeStackEvents: the AWS::S3::Bucket resource is the only one attempted and is CREATE_FAILED; read its ResourceStatusReason.
5. Call S3 CreateBucket directly with the same session/region for contrast: it succeeds.
6. Replay cloudtrail.deploy-trail-cloudformation-behaves and cloudtrail.deploy-trail-cloudformation-logging-behaves.
