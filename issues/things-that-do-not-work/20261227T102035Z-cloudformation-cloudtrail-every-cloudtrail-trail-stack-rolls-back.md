Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudtrail.deploy-trail-on-bucket-without-cloudtrail-write-grant-rejected cloudformation__cloudtrail.deploy-trail-update-applies-in-place-then-stack-delete-removes-it
Issue-Key: cloudformation__cloudtrail.deploy-trail-on-bucket-without-cloudtrail-write-grant-rejected|run#11|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__cloudtrail.deploy-trail-update-applies-in-place-then-stack-delete-removes-it|run#10|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# cloudformation__cloudtrail: every CloudTrail trail stack rolls back because its AWS::S3::Bucket log-destination resource ends CREATE_FAILED, so no CFN-deployed trail is ever provisioned

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack that declares the canonical CloudTrail deploy shape — an AWS::S3::Bucket log destination, an AWS::S3::BucketPolicy carrying CloudTrail's delivery grant, and an AWS::CloudTrail::Trail that DependsOn that policy — never reaches CREATE_COMPLETE. The bucket resource itself ends CREATE_FAILED and CloudFormation rolls the whole stack back to ROLLBACK_COMPLETE, so the Trail resource is never attempted. Failing checks: cloudformation__cloudtrail.deploy-trail-on-bucket-without-cloudtrail-write-grant-rejected, cloudformation__cloudtrail.deploy-trail-update-applies-in-place-then-stack-delete-removes-it.

AWS: CloudFormation provisions an AWS::S3::Bucket by calling S3 CreateBucket in the stack's own region, signed for that same region; the resource reaches CREATE_COMPLETE and its logical id resolves through Ref/Fn::GetAtt to the bucket name and ARN. Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/...json): CreateStack declares only AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException (all 400) — the create itself is accepted here, the divergence is in the resource provisioning that follows, observable through DescribeStackEvents (no modeled errors). Smithy (s3): CreateBucket PUT /{Bucket} declares exactly BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409); AuthorizationHeaderMalformed is not a modeled error of that operation — it is S3's unmodeled 400 signing-mismatch refusal, raised only when the authorization header's credential-scope region is not the region the addressed endpoint serves, and AWS never raises it for CloudFormation's own CreateBucket. Expected per-resource outcome in both checks: LogBucket/Logs CREATE_COMPLETE, then LogBucketPolicy/LogsPolicy CREATE_COMPLETE, then the Trail created (deploy-trail-on-bucket-without-cloudtrail-write-grant-rejected needs the WRITE-GRANTED control stack to reach CREATE_COMPLETE so the no-write-grant twin's CloudTrail refusal is falsifiable; deploy-trail-update-applies-in-place-then-stack-delete-removes-it needs CREATE_COMPLETE before it can exercise the in-place update and the delete).

Emulator: DescribeStackEvents shows the bucket resource going straight to CREATE_FAILED and then DELETE_COMPLETE, with the stack ending ROLLBACK_COMPLETE — [('LogBucket','CREATE_FAILED'), ('LogBucket','DELETE_COMPLETE'), (<stack>,'ROLLBACK_COMPLETE')] and [('Logs','CREATE_FAILED'), ('Logs','DELETE_COMPLETE'), (<stack>,'ROLLBACK_COMPLETE')]. The bucket is the only resource attempted; the BucketPolicy and the Trail are never created. Hypothesis (same symptom and same resource type as the already-filed clusters named below, which DID print the reason): the CREATE_FAILED reason is the emulator's own S3 answering HTTP 400 AuthorizationHeaderMalformed, wrapped as `Resource handler returned message: "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<endpoint-region>' (Service: S3, Status Code: 400, ...)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)` — in that message the fixed text is "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'" and both region tokens, the request ids and the stack name are per-run values. These two checks do not print the resource reason, so the reason is not asserted here, only the CREATE_FAILED/ROLLBACK_COMPLETE outcome is. Neither template's bucket is unusual: BucketName plus a PublicAccessBlockConfiguration with all four flags true. Not covered by any open issue for this service: the same root cause is filed for OTHER service headings (20261227T074216Z-emr-glue-s3-every-cloudformation-stack-carrying-an.md, 20261227T075343Z-cloudformation-s3-s3control-an-aws-s3-bucket-in.md, 20261227T092052Z-athena-glue-s3-every-cloudformation-deploy-rolls-back.md), and the trail-stack checks are additionally distinct from 20261216T202136Z-cloudformation-cloudtrail-cloudformation-trail-stack-updates-never-settle-or-never.md, which owns the UPDATE-phase failures of this suite and not the CREATE of a trail stack.

Why: a client cannot deploy a CloudTrail trail through CloudFormation at all — the documented reference template (bucket + delivery bucket policy + trail) rolls back on its first resource. Every downstream contract becomes unobservable: the trail is never created, its in-place update is never exercised, DeleteStack never has a trail to remove, and the negative check's control arm cannot establish that the WRITE-granted deploy succeeds, so the no-write-grant refusal cannot be distinguished from this unrelated failure. Worse, an operator reading stack events is told the request was mis-signed rather than which property AWS rejected.

Fix: CloudFormation's AWS::S3::Bucket resource provider (the internal S3 client it issues CreateBucket/DeleteBucket through) and the S3 request-authorization path must agree on the region this deployment serves — the provider must address and sign S3 in the stack's own region and the S3 handler must accept that region rather than a fixed one. No CloudFormation-issued CreateBucket may be answered AuthorizationHeaderMalformed, and the bucket resource must reach CREATE_COMPLETE so AWS::S3::BucketPolicy and AWS::CloudTrail::Trail are provisioned behind it.

Traces: cloudformation__cloudtrail.deploy-trail-on-bucket-without-cloudtrail-write-grant-rejected (assert at line 285: control stack ended ROLLBACK_COMPLETE), cloudformation__cloudtrail.deploy-trail-update-applies-in-place-then-stack-delete-removes-it (assert at line 288: stack ended ROLLBACK_COMPLETE).

## Evidence
Expected (AWS): StackStatus CREATE_COMPLETE, with resource statuses LogBucket/Logs = CREATE_COMPLETE, LogBucketPolicy/LogsPolicy = CREATE_COMPLETE, Trail/AuditTrail = CREATE_COMPLETE.

Actual (emulator):
  cloudformation__cloudtrail.deploy-trail-on-bucket-without-cloudtrail-write-grant-rejected ->
    AssertionError: control stack ended 'ROLLBACK_COMPLETE': [('LogBucket', 'CREATE_FAILED'), ('LogBucket', 'DELETE_COMPLETE'), ('sim2real-xsvc-ctgrant-okstk-<id>', 'ROLLBACK_COMPLETE')]
  cloudformation__cloudtrail.deploy-trail-update-applies-in-place-then-stack-delete-removes-it ->
    AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Logs', 'CREATE_FAILED'), ('Logs', 'DELETE_COMPLETE'), ('sim2real-xsvc-ctupd-<id>', 'ROLLBACK_COMPLETE')]
(the stack names shown are per-run values, not requirements)

Template resource under test, identical in both checks:
  "LogBucket"/"Logs": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": <name>, "PublicAccessBlockConfiguration": {"BlockPublicAcls": true, "BlockPublicPolicy": true, "IgnorePublicAcls": true, "RestrictPublicBuckets": true}}}

Smithy: s3 CreateBucket errors = [BucketAlreadyExists 409, BucketAlreadyOwnedByYou 409]; AuthorizationHeaderMalformed is not among them. cloudformation CreateStack errors = [AlreadyExistsException 400, InsufficientCapabilitiesException 400, LimitExceededException 400, TokenAlreadyExistsException 400]; DescribeStackEvents declares no errors.

## Steps to Reproduce
1. CreateStack with a template whose Resources are: an AWS::S3::Bucket with BucketName and PublicAccessBlockConfiguration (all four flags true); an AWS::S3::BucketPolicy whose Bucket is {"Ref": "<bucket>"} and whose PolicyDocument grants cloudtrail.amazonaws.com s3:GetBucketAcl on the bucket ARN and s3:PutObject on <bucket-arn>/AWSLogs/${AWS::AccountId}/*; and an AWS::CloudTrail::Trail with DependsOn the policy, S3BucketName {"Ref": "<bucket>"}, IsLogging false, IsMultiRegionTrail false.
2. Poll DescribeStacks by StackId until the status is terminal.
3. Observe StackStatus = ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
4. Call DescribeStackEvents: the bucket resource is CREATE_FAILED then DELETE_COMPLETE and no other resource was ever attempted; read its ResourceStatusReason.
5. For contrast, call S3 CreateBucket directly with the same client session and region: it succeeds, showing only the CloudFormation-internal S3 call is refused.
6. Replay the two checks in trace_ids.
