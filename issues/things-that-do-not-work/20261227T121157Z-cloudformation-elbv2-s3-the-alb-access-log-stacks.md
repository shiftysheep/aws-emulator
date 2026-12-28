Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack cloudformation__elbv2__s3.cfn-alb-access-logs-to-s3-create-complete-and-listener-created cloudformation__elbv2__s3.deploy-alb-access-logs-tls-only-bucket-refuses-a-grant-to-a-non-elb-account
Issue-Key: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack|_failed_reason#11|AssertionError|assert len(rows) == 1, f"expected one CREATE_FAILED row for {logical_id}, got {rows!r}"
Issue-Key: cloudformation__elbv2__s3.cfn-alb-access-logs-to-s3-create-complete-and-listener-created|run#11|AssertionError|assert status == "CREATE_COMPLETE", f"the stack reached {status!r}, not CREATE_COMPLETE"
Issue-Key: cloudformation__elbv2__s3.deploy-alb-access-logs-tls-only-bucket-refuses-a-grant-to-a-non-elb-account|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__elbv2__s3: the ALB access-log stacks roll back because the log-destination AWS::S3::Bucket is refused by the emulator's own S3 ('expecting us-east-1')

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause in this service, grounded in 3 failing checks.

Cause 1 of 1: the AWS::S3::Bucket that receives the load balancer's access logs ends CREATE_FAILED, so the stack rolls back before the ALB or its listener is graded.
AWS: CreateBucket against a Regional endpoint places the bucket in that Region; later us-west-2-scoped requests are authorized, the bucket reaches CREATE_COMPLETE and the stack reaches CREATE_COMPLETE, after which access logging is enabled on the ALB, a listener is created, and a bucket without the ELB service grant (or with a TLS-only policy) produces the ALB's own CREATE_FAILED row. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's Region.
Emulator: the log bucket row is CREATE_FAILED with "Resource handler returned message: \"The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...)\" (HandlerErrorCode: InvalidRequest)" and the stack ends ROLLBACK_COMPLETE; the no-grant negative sees no CREATE_FAILED row for the ALB at all.
Why: no ALB with S3 access logging can be deployed against the emulator outside us-east-1, and the bucket-policy-grant negative can no longer attribute its failure to the missing grant.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, reached through the AWS::S3::Bucket resource handler.
Traces: cloudformation__elbv2__s3.cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack, cloudformation__elbv2__s3.cfn-alb-access-logs-to-s3-create-complete-and-listener-created, cloudformation__elbv2__s3.deploy-alb-access-logs-tls-only-bucket-refuses-a-grant-to-a-non-elb-account

## Evidence
cfn-alb-access-logs-enabled-without-bucket-policy-grant-rolls-back-stack:
  expected: one CREATE_FAILED row for the Alb
  actual:   AssertionError: expected one CREATE_FAILED row for Alb, got []

cfn-alb-access-logs-to-s3-create-complete-and-listener-created:
  expected: CREATE_COMPLETE
  actual:   AssertionError: the stack reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE

deploy-alb-access-logs-tls-only-bucket-refuses-a-grant-to-a-non-elb-account:
  expected: the ELB-granting stack CREATE_COMPLETE
  actual:   AssertionError: the stack granting the ELB service ended 'ROLLBACK_COMPLETE': [('Logs', 'Resource handler returned message: "The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...)" (HandlerErrorCode: InvalidRequest)')]

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateStack on a template with a plain AWS::S3::Bucket + AWS::S3::BucketPolicy granting the ELB service, an AWS::ElasticLoadBalancingV2::LoadBalancer with access_logs.s3.enabled, and a listener.
3. Wait: the stack ends ROLLBACK_COMPLETE with the Logs bucket CREATE_FAILED and the S3 400 'authorization header is malformed ... expecting us-east-1' message.
