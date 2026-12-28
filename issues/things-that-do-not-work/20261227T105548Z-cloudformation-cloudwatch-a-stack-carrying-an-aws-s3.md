Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudwatch.cfn-metric-stream-getatt-state-and-dates
Issue-Key: cloudformation__cloudwatch.cfn-metric-stream-getatt-state-and-dates|run#10|AssertionError|assert status == "CREATE_COMPLETE", f"stack create ended in {status!r}"
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# cloudformation__cloudwatch: a stack carrying an AWS::S3::Bucket beside the Firehose/MetricStream resources ends ROLLBACK_COMPLETE, so AWS::CloudWatch::MetricStream GetAtt State/CreationDate/LastUpdateDate are never read back

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack on a template whose first resource is a plain AWS::S3::Bucket (BucketName only) fails that resource and rolls the whole stack back, so the AWS::CloudWatch::MetricStream that depends on it is never created and its Fn::GetAtt attributes are never produced.

AWS: a stack of Bucket -> IAM Role -> AWS::KinesisFirehose::DeliveryStream -> AWS::CloudWatch::MetricStream reaches CREATE_COMPLETE in the caller's own region, and Fn::GetAtt on the MetricStream yields Arn, State, CreationDate and LastUpdateDate that agree with GetMetricStream — State "running", and both dates non-empty. Smithy (cloudwatch): GetMetricStream -> {Arn, Name, FirehoseArn, RoleArn, State (MetricStreamState), CreationDate, LastUpdateDate, OutputFormat}. The CREATE of the bucket itself is an S3 CreateBucket in the stack's own region, which AWS accepts; S3 answers 400 AuthorizationHeaderMalformed only when the request's SigV4 credential-scope region genuinely differs from the bucket's region.

Emulator: the stack reaches ROLLBACK_COMPLETE instead of CREATE_COMPLETE. Sibling checks in this same run that print their failed resources show the cause verbatim on the bucket resource: CREATE_FAILED with 'Resource handler returned message: "The authorization header is malformed; the region <caller region> is wrong; expecting <us-east-1> (Service: S3, Status Code: 400 ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed ..." (HandlerErrorCode: InvalidRequest)' — the AWS::S3::Bucket handler's own S3 calls are signed/validated against a fixed us-east-1 scope, so both the create and the rollback delete are refused. The fixed text is "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'"; the two region names are the only variable parts, and in AWS this sentence is reachable only on a real region mismatch.

Why: no CloudFormation template that contains a bucket can be deployed outside us-east-1, so every MetricStream/Firehose deploy contract (GetAtt State and dates, the stream's lifecycle) is unreachable for clients.

Fix: the AWS::S3::Bucket resource handler's internal S3 client must sign for the stack's own region (and S3's request-authorization region gate must accept the endpoint's region for a bucket created in it) before the CloudWatch MetricStream GetAtt attributes can be graded.

Note: the same refusal is already filed for other service headings (e.g. 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md, 20261227T074935Z-events-firehose-s3-every-cloudformation-deploy-in-this.md); none of them carries this check's replay key.

Traces: the failing check below.

## Evidence
Expected (AWS): stack status CREATE_COMPLETE; Outputs State == GetMetricStream State == "running"; Outputs CreationDate and LastUpdateDate non-empty.
Actual (emulator): AssertionError: stack create ended in 'ROLLBACK_COMPLETE' (no Outputs at all). Failed resource in the sibling checks of this run: ('Bucket', 'CREATE_FAILED', 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...)" ... HandlerErrorCode: InvalidRequest').

## Steps to Reproduce
1. Against a non-us-east-1 endpoint region, CreateStack with a template containing: AWS::S3::Bucket (BucketName only), an IAM role for firehose, an AWS::KinesisFirehose::DeliveryStream with ExtendedS3DestinationConfiguration pointing at the bucket Arn, a metric-stream role, and an AWS::CloudWatch::MetricStream with FirehoseArn/RoleArn/OutputFormat=json and Outputs for Fn::GetAtt Arn/State/CreationDate/LastUpdateDate.
2. Poll DescribeStacks: the stack ends ROLLBACK_COMPLETE.
3. DescribeStackEvents: the Bucket resource is CREATE_FAILED with the S3 AuthorizationHeaderMalformed 'expecting us-east-1' message.
