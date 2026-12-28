Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__logs__s3.e2e-check-vpc-flow-log-destinations-lifecycle
Issue-Key: ec2__logs__s3.e2e-check-vpc-flow-log-destinations-lifecycle|phase#5|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# ec2__logs__s3: the VPC flow-log estate stack ends ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so the whole flow-log destination lifecycle replay stops in its deploy phase

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack of the flow-log estate template (a VPC, an S3 flow-log destination bucket, one S3-destined AWS::EC2::FlowLog and two flow-log-named log groups) never reaches CREATE_COMPLETE — it settles at ROLLBACK_COMPLETE, so phase 1 of the four-phase lifecycle check fails and the frozen read trajectory (DescribeFlowLogs / DescribeLogGroups / DescribeLogStreams), the cleanup phase and the destroy phase are never exercised.

  AWS: recorded behavior only for the template's per-resource outcome: on real AWS this template's CreateStack reaches CREATE_COMPLETE and publishes exactly the outputs FlowLogId, LogGroup1, LogGroup2, VpcFlowLogsBucketName and VpcId; the VPC is readable with CidrBlock 10.2.0.0/16 and GetBucketLocation on the output bucket reports the stack's own region. Smithy (s3): CreateBucket — the create the stack's AWS::S3::Bucket resource performs — is PUT /{Bucket} with success code 200 and models only BucketAlreadyExists (409) and BucketAlreadyOwnedByYou (409) as errors, so a bucket create issued for the caller's own region cannot fail with a credential-scope error. A stack whose resources all create successfully is never rolled back, and a stack that IS rolled back must carry a CREATE_FAILED event naming the resource that failed and the provider's reason.
  Emulator: CreateStack for this template ends 'ROLLBACK_COMPLETE', not CREATE_COMPLETE, and the check's deploy phase fails with `stack sim2real-fl-e2e-<id> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE`. Hypothesis: the failing resource is the template's AWS::S3::Bucket (the flow-log destination bucket), which this run shows being refused elsewhere by the emulator's own S3 with HTTP 400 AuthorizationHeaderMalformed "The authorization header is malformed; the region '<client region>' is wrong; expecting 'us-east-1'" whenever a CloudFormation resource handler creates a bucket — the same cause already observed for the CDK StagingBucket in this same replay. The replay output for this check carries only the stack's terminal status, so the failing resource is not named in it.
  Why: a client gets a rolled-back stack instead of its VPC flow-log estate, with no usable outputs: every downstream read (DescribeFlowLogs for the destination type/aggregation interval/traffic type, DescribeLogGroups for retention, DescribeLogStreams for stream counts) and the delete path are unreachable. An entire deploy-and-read workflow is dead at step one.
  Fix: the CloudFormation resource handlers this template uses — first the AWS::S3::Bucket handler's own S3 Create/Delete calls (they must address the stack's region's S3 endpoint and sign with that region's credential scope) and the S3 front door's credential-scope gate (expected region from the receiving endpoint, not a us-east-1 default) — so the stack creates all resources and reaches CREATE_COMPLETE; the CREATE_FAILED event must also name the failing logical resource and relay its provider reason.
  Note: the AuthorizationHeaderMalformed bucket-handler refusal is filed for other service headings (e.g. 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md, 20261227T074935Z-cloudwatch-events-lambda-logs-s3-ses-every-cdk.md) and the ec2__s3 flow-log-to-S3 delivery defects in 20261226T211341Z-ec2-s3-5-net-new-causes-vpc-flow.md; none of those covers this check, which the replay did not mark as owned.
  Traces: ec2__logs__s3.e2e-check-vpc-flow-log-destinations-lifecycle.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), check ec2__logs__s3.e2e-check-vpc-flow-log-destinations-lifecycle, verdict mismatch.

Expected: phase 1 (deploy) — CreateStack of deployments/flow-log-estate/template.json reaches CREATE_COMPLETE with outputs exactly [FlowLogId, LogGroup1, LogGroup2, VpcFlowLogsBucketName, VpcId]; DescribeVpcs reports CidrBlock 10.2.0.0/16; GetBucketLocation on the output bucket reports the client's region.

Actual: AssertionError: [phase 1/4 deploy] stack sim2real-fl-e2e-2cf9610e63b8 reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE -- read its stack events. No outputs were published, so the solve, cleanup and destroy phases never ran.

(The stack name suffix is a per-run value and not part of the requirement; the terminal status CREATE_COMPLETE vs ROLLBACK_COMPLETE and the published output set are.)

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, and point a client at it with the suite's default region.
2. CreateStack with the flow-log estate template: an AWS::EC2::VPC (10.2.0.0/16), an AWS::S3::Bucket flow-log destination, an AWS::EC2::FlowLog with LogDestinationType=s3 pointing at that bucket, and two AWS::Logs::LogGroup resources whose names contain VpcFlowLog.
3. Wait for the stack to reach a terminal status and observe 'ROLLBACK_COMPLETE' rather than CREATE_COMPLETE; no stack outputs are published.
4. Read DescribeStackEvents for that stack and note the CREATE_FAILED resource and its reason (in this run's sibling checks the same shape of failure is an S3 400 AuthorizationHeaderMalformed "the region '<client region>' is wrong; expecting 'us-east-1'" raised by the AWS::S3::Bucket handler's own S3 call).
