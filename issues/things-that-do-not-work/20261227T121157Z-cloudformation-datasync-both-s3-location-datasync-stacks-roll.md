Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__datasync.deploy-cfn-datasync-s3-locations-and-task-round-trip-and-delete cloudformation__datasync.deploy-cfn-datasync-task-same-source-and-destination-location-rejected
Issue-Key: cloudformation__datasync.deploy-cfn-datasync-s3-locations-and-task-round-trip-and-delete|run#7|AssertionError|assert status == "CREATE_COMPLETE", f"stack {stack!r} ended {status!r}, expected CREATE_COMPLETE"
Issue-Key: cloudformation__datasync.deploy-cfn-datasync-task-same-source-and-destination-location-rejected|run#10|AssertionError|assert good_status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.datasync#FmrsService
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__datasync: both S3-location DataSync stacks roll back — the template's AWS::S3::Bucket is refused by the emulator's own S3 ('expecting us-east-1')

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service.

Cause 1 of 1: the AWS::S3::Bucket backing the DataSync S3 locations ends CREATE_FAILED, so both stacks roll back and neither the S3 location/task round trip nor the same-source-and-destination refusal is graded.
AWS: CreateBucket against a Regional endpoint places the bucket in that Region; later us-west-2-scoped requests are authorized, the bucket reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE, after which AWS::DataSync::LocationS3 and AWS::DataSync::Task round trip and a task whose SourceLocationArn equals its DestinationLocationArn is refused by DataSync. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's Region.
Emulator: both stacks (including the control arm of the negative) end ROLLBACK_COMPLETE.
Why: no DataSync estate with an S3 location can be deployed against the emulator outside us-east-1, and the negative check can no longer attribute its failure to the duplicate location ARN it probes.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, reached through the AWS::S3::Bucket resource handler.
Traces: cloudformation__datasync.deploy-cfn-datasync-s3-locations-and-task-round-trip-and-delete, cloudformation__datasync.deploy-cfn-datasync-task-same-source-and-destination-location-rejected

## Evidence
deploy-cfn-datasync-s3-locations-and-task-round-trip-and-delete:
  expected: CREATE_COMPLETE
  actual:   AssertionError: stack 'sim2real-ds-s3task-b7a1993d522f' ended 'ROLLBACK_COMPLETE', expected CREATE_COMPLETE

deploy-cfn-datasync-task-same-source-and-destination-location-rejected:
  expected: the control stack CREATE_COMPLETE
  actual:   AssertionError: control stack 'sim2real-ds-badtask-ctl-5a1b8532fab7' ended 'ROLLBACK_COMPLETE', expected CREATE_COMPLETE

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateStack on a template holding a plain AWS::S3::Bucket plus two AWS::DataSync::LocationS3 resources and an AWS::DataSync::Task.
3. Wait: the stack ends ROLLBACK_COMPLETE; the bucket row is CREATE_FAILED with the S3 400 'authorization header is malformed ... expecting us-east-1' message.
