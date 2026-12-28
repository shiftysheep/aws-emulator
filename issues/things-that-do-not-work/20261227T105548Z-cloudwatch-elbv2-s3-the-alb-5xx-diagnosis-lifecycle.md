Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__elbv2__s3.e2e-diagnose-alb-five-xx-errors-lifecycle
Issue-Key: cloudwatch__elbv2__s3.e2e-diagnose-alb-five-xx-errors-lifecycle|phase#9|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# cloudwatch__elbv2__s3: the ALB 5xx diagnosis lifecycle stops in phase 1 — its AWS::S3::Bucket (ALBLogsBucket) is refused by S3 with 400 AuthorizationHeaderMalformed ('expecting us-east-1')

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the deploy phase of the ALB-5xx diagnosis lifecycle ends ROLLBACK_COMPLETE because its AWS::S3::Bucket resource (ALBLogsBucket, the access-log destination) ends CREATE_FAILED: the bucket handler's own S3 CreateBucket is refused 400 AuthorizationHeaderMalformed claiming the caller's region is wrong and us-east-1 is expected, and the rollback DeleteBucket of the bucket it had created is refused identically. No load balancer, target group, alarm or access log is created, so all five phases of the lifecycle reach no verdict.

AWS: CreateStack on a template carrying an access-log bucket plus the ELBv2 estate reaches CREATE_COMPLETE in the caller's own region; S3 CreateBucket in that region with a matching SigV4 credential scope succeeds (200). S3 answers 400 AuthorizationHeaderMalformed "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'" only when the credential-scope region genuinely differs from the bucket's region — that sentence is the fixed text and the two region names are its only variable parts (recorded behavior only for the exact wording; the 400/AuthorizationHeaderMalformed pair is the S3 REST contract).

Emulator: the resource fails with that message with signed region = the caller's region and expected = us-east-1, CloudFormation reports HandlerErrorCode InvalidRequest, and the stack rolls back.

Why: every CloudWatch/ELBv2 investigation that needs an S3 access-log bucket is undeployable outside us-east-1; a client sees a rolled-back stack whose only error is an authorization-header complaint about a region it never used.

Fix: the AWS::S3::Bucket resource handler's internal S3 client signing region / S3's request-authorization region gate — accept the endpoint's own region for a bucket created in it, and sign the rollback DeleteBucket with the same scope.

Note: the same refusal is filed for other service headings (e.g. 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md); none carries this check's replay key. The open cloudwatch__elbv2__s3 issue 20261226T085721Z-cloudwatch-elbv2-s3-a-getmetricdata-metric-math-expression.md is a different cause.

Traces: the failing check below.

## Evidence
Expected (AWS): [phase 1/5 deploy] reaches CREATE_COMPLETE with the ALBLogsBucket created.
Actual (emulator): AssertionError: [phase 1/5 deploy] stack sim2real-tig-... reached 'ROLLBACK_COMPLETE'; failed resources [('ALBLogsBucket', 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." (HandlerErrorCode: InvalidRequest)')].

## Steps to Reproduce
1. Against a non-us-east-1 endpoint region, CreateStack with a template containing an AWS::S3::Bucket for ALB access logs plus the ELBv2/alarm estate.
2. Poll DescribeStacks: the stack ends ROLLBACK_COMPLETE.
3. DescribeStackEvents: ALBLogsBucket is CREATE_FAILED with the S3 AuthorizationHeaderMalformed 'the region <caller region> is wrong; expecting us-east-1' message, and the rollback delete of the bucket is refused the same way.
